use crate::line_file::LineFile;
use crate::names::named;
use crate::{SceneOutcome, Transition, json};
use serde_json::{Map, Value};
use stalker_session::Result;
use std::collections::BTreeMap;
use std::path::Path;

/// The value of a field of a [`SceneEvent`].
#[derive(Clone, Debug, PartialEq)]
pub enum FieldValue {
    Text(String),
    Bool(bool),
    Int(i64),
    Numbers(Vec<f64>),
}

impl FieldValue {
    fn json(&self) -> Value {
        match self {
            Self::Text(text) => Value::from(text.as_str()),
            Self::Bool(value) => Value::from(*value),
            Self::Int(value) => Value::from(*value),
            Self::Numbers(values) => values.iter().copied().map(json::number).collect(),
        }
    }
}

impl From<&str> for FieldValue {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<bool> for FieldValue {
    fn from(value: bool) -> Self {
        Self::Bool(value)
    }
}

impl From<i64> for FieldValue {
    fn from(value: i64) -> Self {
        Self::Int(value)
    }
}

named! {
    /// Where an action came from.
    pub enum Source {
        Midi = "midi",
        Keyboard = "keyboard",
        Menu = "menu",
        Panel = "panel",
        /// The camera guide over the recorded screen.
        Overlay = "overlay",
        /// Written by Stalker at the start.
        Recording = "recording",
    }
}

/// One line of `scene.ndjson`.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneEvent {
    /// µs since the session epoch.
    pub t: i64,
    /// `marker`, `pip_layout`, `scene`, `pip`, `lights`…
    pub kind: String,
    pub source: Source,
    /// The control of the controller's profile, or its address, when it came from MIDI.
    pub control: Option<String>,
    /// Whatever else the kind has. A field named like one of the above is not written.
    pub fields: BTreeMap<String, FieldValue>,
}

impl SceneEvent {
    pub fn new(t: i64, kind: &str, source: Source) -> Self {
        Self {
            t,
            kind: kind.to_owned(),
            source,
            control: None,
            fields: BTreeMap::new(),
        }
    }

    pub fn with_control(mut self, control: Option<&str>) -> Self {
        self.control = control.map(str::to_owned);
        self
    }

    pub fn with(mut self, field: &str, value: impl Into<FieldValue>) -> Self {
        self.fields.insert(field.to_owned(), value.into());
        self
    }

    /// The line of what a change did to the scene.
    pub fn scene(outcome: &SceneOutcome, t: i64, source: Source, control: Option<&str>) -> Self {
        let event = match outcome {
            SceneOutcome::Scene { id, transition } => {
                let event = Self::new(t, "scene", source)
                    .with("scene", id.as_str())
                    .with("transition", transition.kind.as_str());
                if transition.kind == Transition::Fade {
                    event.with("ms", transition.ms)
                } else {
                    event
                }
            }
            SceneOutcome::Pip { visible, corner } => Self::new(t, "pip", source)
                .with("visible", *visible)
                .with("corner", corner.as_str()),
        };
        event.with_control(control)
    }

    /// Its JSON with sorted keys and a `\n`.
    pub fn line(&self) -> Vec<u8> {
        let mut object = Map::new();
        for (name, value) in &self.fields {
            object.insert(name.clone(), value.json());
        }
        object.insert("t".to_owned(), Value::from(self.t));
        object.insert("type".to_owned(), Value::from(self.kind.as_str()));
        object.insert("source".to_owned(), Value::from(self.source.as_str()));
        if let Some(control) = &self.control {
            object.insert("control".to_owned(), Value::from(control.as_str()));
        }
        json::line(object)
    }
}

/// `scene.ndjson`: one line per action, from the first one on. The app writes it and the capture never waits
/// for it. It must be closed before the session is completed.
#[derive(Debug)]
pub struct SceneEventLog {
    file: LineFile,
    count: usize,
}

impl SceneEventLog {
    pub const FILE_NAME: &'static str = "scene.ndjson";

    pub fn new(session: &Path) -> Self {
        Self {
            file: LineFile::new(session, Self::FILE_NAME),
            count: 0,
        }
    }

    pub fn path(&self) -> &Path {
        self.file.path()
    }

    pub fn count(&self) -> usize {
        self.count
    }

    pub fn append(&mut self, event: &SceneEvent) -> Result<()> {
        self.file.append(&event.line())?;
        self.count += 1;
        Ok(())
    }

    pub fn close(&mut self) -> Result<()> {
        self.file.close()
    }
}
