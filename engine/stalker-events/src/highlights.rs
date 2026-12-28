//! `highlights.json`: a summary of the log, with the same times. Clipper may derive its own.

use crate::ClipboardFile;
use serde::{Deserialize, Serialize};
use stalker_session::Real;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Shortcut {
    pub t: i64,
    pub combo: String,
    pub key: String,
    pub mods: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TypingRun {
    pub start: i64,
    pub end: i64,
    /// Absent at the keyboard level `shortcuts`: rhythm only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    pub keystrokes: i64,
    pub submitted: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeySequence {
    pub start: i64,
    pub end: i64,
    pub keys: Vec<String>,
    pub symbols: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClickBurst {
    pub start: i64,
    pub end: i64,
    pub count: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pt: Option<[Real; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<[Real; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ModifiedClick {
    pub t: i64,
    pub combo: String,
    pub button: String,
    pub mods: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pt: Option<[Real; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub n: Option<[Real; 2]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AppRange {
    pub start: i64,
    pub end: i64,
    pub bundle: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    pub start: i64,
    pub end: i64,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClipboardPaste {
    pub t: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
}

/// One copied content: its repeated copies within 3 s count as `repeats` (a nervous triple copy is one item),
/// and every paste of it is listed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClipboardItem {
    pub clip: i64,
    pub t: i64,
    /// `copy`, `cut`, `change`, or `existing` (pasted content copied before recording).
    pub op: String,
    pub repeats: i64,
    pub kinds: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub files: Option<Vec<ClipboardFile>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_chars: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preview: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub redacted: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app: Option<String>,
    pub pastes: Vec<ClipboardPaste>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InputHighlights {
    pub schema: String,
    pub timescale: i64,
    pub shortcuts: Vec<Shortcut>,
    pub typing_runs: Vec<TypingRun>,
    pub key_sequences: Vec<KeySequence>,
    pub click_bursts: Vec<ClickBurst>,
    pub modified_clicks: Vec<ModifiedClick>,
    pub apps: Vec<AppRange>,
    pub gaps: Vec<Gap>,
    pub clipboard: Vec<ClipboardItem>,
}

impl InputHighlights {
    pub const SCHEMA: &str = "stalker-highlights/1";
}

impl Default for InputHighlights {
    fn default() -> Self {
        Self {
            schema: Self::SCHEMA.to_owned(),
            timescale: 1_000_000,
            shortcuts: Vec::new(),
            typing_runs: Vec::new(),
            key_sequences: Vec::new(),
            click_bursts: Vec::new(),
            modified_clicks: Vec::new(),
            apps: Vec::new(),
            gaps: Vec::new(),
            clipboard: Vec::new(),
        }
    }
}
