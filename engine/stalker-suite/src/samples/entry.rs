//! `samples.json` as the Mac writes it. What Stalker does not know in it is kept.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use stalker_session::Timestamp;

pub(super) const CONTRACT: &str = "stalker-samples/1";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Plays once to the end.
    #[default]
    OneShot,
    /// Repeats until the pad is pressed again.
    Loop,
    /// Plays while the pad is held.
    Hold,
}

/// Where a sample came from, when it was not added whole from a file of the person's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SampleOrigin {
    /// The app that published it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The original file, where it was when added.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    pub sha256: String,
    /// The stretch of the original that was kept, in seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SampleEntry {
    pub id: String,
    pub name: String,
    /// Relative to the `Samples` folder.
    pub file: String,
    pub sha256: String,
    /// Seconds.
    pub duration: f64,
    pub channels: u16,
    pub sample_rate: f64,
    /// dB applied when it plays.
    pub gain: f64,
    pub mode: Mode,
    pub tags: Vec<String>,
    /// The pad's color. Only Windows writes it, and the Mac drops it when it saves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<SampleOrigin>,
    pub added: Timestamp,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SampleIndex {
    pub contract: String,
    pub samples: Vec<SampleEntry>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Default for SampleIndex {
    fn default() -> Self {
        Self {
            contract: CONTRACT.into(),
            samples: Vec::new(),
            extra: Map::new(),
        }
    }
}
