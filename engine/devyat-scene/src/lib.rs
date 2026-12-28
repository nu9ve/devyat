//! What was done live during a session (`scene.ndjson`, `midi.ndjson`), where the camera goes in the edit
//! ([`CameraGuide`]), and the person's scenes (`scenes.json`) with their live state and layout. No picture is
//! drawn and no camera is opened here.
//!
//! The rules are those of `apps/mac/Sources/DevyatCore` (`SceneEventLog.swift`, `MIDISessionLog.swift`,
//! `CameraGuide.swift`, `SceneStore.swift`) and `apps/mac/Sources/Nu9veScene` (`SceneDocument.swift`,
//! `SceneState.swift`). Times are parameters: `t` in µs since the session epoch, or seconds of the caller's
//! clock where a type says so.

mod composition;
mod document;
mod fields;
mod geometry;
mod guide;
mod json;
mod layer;
mod layout;
mod line_file;
mod midi;
mod names;
mod scene_log;
mod settler;
mod state;
mod store;

pub use composition::Composition;
pub use document::{Problem, SceneDocument, SceneLights, ScenePreset, SceneTransition};
pub use geometry::{Rect, Size};
pub use guide::{CameraGuide, GuideAspect, GuideCanvas, GuideCorner, GuideLayout, GuideSize};
pub use layer::{Fit, Mask, Role, SceneCorner, SceneLayer, SceneRect, SceneSourceRef, Transition};
pub use layout::{Placement, SceneLayout};
pub use midi::{MidiKey, MidiKind, MidiMessage, MidiSessionLog};
pub use scene_log::{FieldValue, SceneEvent, SceneEventLog, Source};
pub use settler::{CameraGuideSettler, SettledGuide};
pub use state::{SceneChange, SceneOutcome, SceneState};
pub use store::{Loaded, SceneStore};

/// The `code` of the errors only this crate gives; file system failures use `devyat_session::code::STORAGE`.
pub mod code {
    /// `scenes.json` breaks its rules or cannot be read. The message says where.
    pub const INVALID_SCENES: &str = "invalid_scenes";
}
