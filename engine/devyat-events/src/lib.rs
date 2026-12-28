//! `events.ndjson` and `highlights.json` of a session: the event types, what each privacy level lets through,
//! modifier snapshots, ordering, trimming and the derivation of highlights. Nothing here talks to the system.
//!
//! The rules are those of `apps/mac/Sources/DevyatCore/InputEvents.swift`, `ModifierEventState.swift` and
//! `InputEventRecorder.swift`, and the format is `docs/input-events.md`. What differs between systems is chosen
//! by [`Platform`], never assumed.
//!
//! A hook feeds [`Recorder`] with values it already read, each with its time in µs since the session epoch.
//! [`EventLog`] puts the recorder and its file behind locks: the hook thread only takes the recorder's, for as
//! long as one event takes, and [`EventLog::flush`] writes from another thread once per second.

mod clicks;
mod clipboard;
mod derive;
mod event;
mod file;
mod highlights;
mod keys;
mod log;
mod modifiers;
mod recorder;
mod text;
mod tracker;
pub mod windows;

pub use clicks::ClickCounter;
pub use clipboard::{
    ClipboardOp, CopiedFile, Description, MAXIMUM_LISTED_FILES, PREVIEW_LENGTH, Snapshot,
    clipboard_op, describe, is_concealed, looks_secret, preview,
};
pub use derive::{Derived, Rules, derive, write_highlights};
/// The system the input comes from: it decides key codes, shortcuts and the clock's name.
pub use devyat_session::Platform;
pub use event::{
    ClipboardFile, InputEvent, InputEventKind, InputEventsHeader, InputScreen, MouseButton,
};
pub use file::{EventLog, EventsSummary};
pub use highlights::{
    AppRange, ClickBurst, ClipboardItem, ClipboardPaste, Gap, InputHighlights, KeySequence,
    ModifiedClick, Shortcut, TypingRun,
};
pub use keys::{
    Modifiers, combo, is_command_like, is_modifier_code, is_navigation, modifier_name, special_key,
    symbol,
};
pub use log::{Contents, encode_event, encode_header, parse, read};
pub use modifiers::ModifierState;
pub use recorder::{GapReason, HotKey, KeyInput, Pointer, Recorder, RecorderConfig};

/// The `code` of the errors only this crate gives; file system failures use `devyat_session::code::STORAGE`.
pub mod code {
    /// `events.ndjson` has no header of this schema, or a value cannot be written.
    pub const INVALID_EVENTS: &str = "invalid_events";
}
