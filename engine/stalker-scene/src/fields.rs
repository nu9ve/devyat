//! Reading objects of `scenes.json` field by field, so the ones this version does not know survive a save.

use crate::Problem;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// An object being read. What nobody takes is [`Fields::rest`].
pub(crate) struct Fields {
    map: Map<String, Value>,
    /// Where it is in the file, for the message.
    place: String,
}

impl Fields {
    pub(crate) fn new(value: Value, place: &str) -> Result<Self, Problem> {
        match value {
            Value::Object(map) => Ok(Self {
                map,
                place: place.to_owned(),
            }),
            _ => Err(Problem::Unreadable(format!("{place} no es un objeto"))),
        }
    }

    pub(crate) fn place(&self) -> &str {
        &self.place
    }

    /// `null` is the same as absent, as in Swift.
    pub(crate) fn optional<T: DeserializeOwned>(
        &mut self,
        name: &str,
    ) -> Result<Option<T>, Problem> {
        match self.map.remove(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => serde_json::from_value(value)
                .map(Some)
                .map_err(|error| Problem::Unreadable(format!("{}.{name}: {error}", self.place))),
        }
    }

    pub(crate) fn required<T: DeserializeOwned>(&mut self, name: &str) -> Result<T, Problem> {
        self.optional(name)?
            .ok_or_else(|| Problem::Unreadable(format!("falta {}.{name}", self.place)))
    }

    /// The object inside `name`. Its unknown fields go back with [`Fields::keep`].
    pub(crate) fn nested(&mut self, name: &str) -> Result<Option<Self>, Problem> {
        let place = format!("{}.{name}", self.place);
        self.optional::<Value>(name)?
            .map(|value| Self::new(value, &place))
            .transpose()
    }

    /// Leaves what was not known of a nested object where it was.
    pub(crate) fn keep(&mut self, name: &str, nested: Self) {
        if !nested.map.is_empty() {
            self.map.insert(name.to_owned(), Value::Object(nested.map));
        }
    }

    pub(crate) fn rest(self) -> Map<String, Value> {
        self.map
    }
}

/// `known` over what was not known, going into nested objects.
pub(crate) fn merge(mut extra: Map<String, Value>, known: Map<String, Value>) -> Value {
    for (name, value) in known {
        let merged = match (extra.remove(&name), value) {
            (Some(Value::Object(extra)), Value::Object(known)) => merge(extra, known),
            (_, value) => value,
        };
        extra.insert(name, merged);
    }
    Value::Object(extra)
}
