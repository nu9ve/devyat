//! Why a method did not do what was asked.

use devyat_session::Error;
use serde_json::{Map, Value};

/// The `error` of the envelope: a `code`, a `message` for the person and, for some codes, more fields
/// (nu9ve-engine-v1 §3).
#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    pub code: String,
    pub message: String,
    pub details: Map<String, Value>,
}

/// What a method answers.
pub type Answer<T = Value> = Result<T, Failure>;

/// The codes only the engine gives. The rest come from the crate that failed.
pub mod code {
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const INVALID_PARAMS: &str = "invalid_params";
    /// The method is in the contract and this version does not have it yet.
    pub const NOT_AVAILABLE: &str = "not_available";
    /// Not in this phase of the recording.
    pub const BUSY: &str = "busy";
    /// The engine is closing.
    pub const CLOSING: &str = "closing";
    pub const NOT_RECORDING: &str = "not_recording";
    /// The meters are off.
    pub const NOT_RUNNING: &str = "not_running";
    /// With `available_bytes` and `estimated_minutes`.
    pub const LOW_SPACE: &str = "low_space";
    /// `presets.json` does not read; `library_reset_presets` makes it again.
    pub const PRESETS_UNREADABLE: &str = "presets_unreadable";
    pub const NOT_FOUND: &str = "not_found";
    /// The preset records a window and none is chosen.
    pub const SOURCE_MISSING: &str = "source_missing";
    /// The input of the preset is not connected, and there are others.
    pub const MICROPHONE_MISSING: &str = "microphone_missing";
    pub use devyat_capture::audio::code::{MICROPHONE_BLOCKED, NO_MICROPHONE};
    /// What the person can fix from the panel: the `obstacle` of the state.
    pub const OBSTACLES: &[&str] = &[
        SOURCE_MISSING,
        MICROPHONE_MISSING,
        MICROPHONE_BLOCKED,
        NO_MICROPHONE,
    ];
    pub const LAST_PRESET: &str = "last_preset";
    pub const FOLDER_UNAVAILABLE: &str = "folder_unavailable";
    pub const INTERNAL: &str = "internal_error";
}

impl Failure {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            details: Map::new(),
        }
    }

    pub fn with(mut self, field: &str, value: impl Into<Value>) -> Self {
        self.details.insert(field.to_owned(), value.into());
        self
    }

    pub fn invalid(message: impl Into<String>) -> Self {
        Self::new(code::INVALID_PARAMS, message)
    }

    /// `what` starts the sentence: «Las notas de voz».
    pub fn not_available(what: &str) -> Self {
        Self::new(
            code::NOT_AVAILABLE,
            format!("{what} todavía no está en devyat para Windows."),
        )
    }
}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::new(&error.code, error.message)
    }
}
