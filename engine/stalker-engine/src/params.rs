//! The parameters of a method, read with an error the person can understand. A key nobody knows is ignored.

use crate::error::{Answer, Failure};
use serde_json::{Map, Value};
use stalker_session::Uuid;

#[derive(Clone, Copy, Debug)]
pub struct Params<'a> {
    map: &'a Map<String, Value>,
    /// The request's idempotency key.
    pub key: Option<&'a str>,
}

impl<'a> Params<'a> {
    pub fn new(map: &'a Map<String, Value>, key: Option<&'a str>) -> Self {
        Self { map, key }
    }

    pub fn map(&self) -> &'a Map<String, Value> {
        self.map
    }

    /// `None` when it is absent or null.
    pub fn get(&self, name: &str) -> Option<&'a Value> {
        self.map.get(name).filter(|value| !value.is_null())
    }

    /// As it came, null included, for a value whose null means something.
    pub fn required(&self, name: &str) -> Answer<&'a Value> {
        self.map
            .get(name)
            .ok_or_else(|| Failure::invalid(format!("Falta {name}.")))
    }

    pub fn optional_text(&self, name: &str) -> Answer<Option<&'a str>> {
        self.get(name)
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| Failure::invalid(format!("{name} tiene que ser texto.")))
            })
            .transpose()
    }

    pub fn text(&self, name: &str) -> Answer<&'a str> {
        self.optional_text(name)?
            .ok_or_else(|| Failure::invalid(format!("Falta {name}.")))
    }

    pub fn optional_flag(&self, name: &str) -> Answer<Option<bool>> {
        self.get(name)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| Failure::invalid(format!("{name} tiene que ser sí o no.")))
            })
            .transpose()
    }

    pub fn flag(&self, name: &str) -> Answer<bool> {
        self.optional_flag(name)?
            .ok_or_else(|| Failure::invalid(format!("Falta {name}.")))
    }

    /// A whole number from 0; `default` when it is absent.
    pub fn count(&self, name: &str, default: u64) -> Answer<u64> {
        self.get(name).map_or(Ok(default), |value| {
            value
                .as_u64()
                .ok_or_else(|| Failure::invalid(format!("{name} tiene que ser un entero desde 0.")))
        })
    }

    pub fn id(&self, name: &str) -> Answer<Uuid> {
        Uuid::parse(self.text(name)?)
            .ok_or_else(|| Failure::invalid(format!("{name} no es un identificador.")))
    }
}
