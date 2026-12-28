//! A devyat session on disk: `manifest.json` v3, the bundle's layout and media names, the durable
//! `completed` transition and what recovery needs; and the library the sessions go to: `presets.json`,
//! `library.json`, the rules of a preset and the space left. No media is opened here, and nothing is captured.
//!
//! The rules are those of `apps/mac/Sources/DevyatCore` (`SessionManifest.swift`, `MediaNaming.swift`,
//! `Preset.swift`, `PresetStore.swift`) and of `docs/clipper-contract.md`. Until the Mac adopts this crate (W2)
//! there are two implementations, tied by shared vectors.
//!
//! The API is meant to sit behind a C ABI: every call is synchronous, takes borrowed data, returns owned
//! data, keeps no state between calls and reports failures as [`Error`] (`code` for programs, `message` for
//! people). A manifest crosses as its JSON bytes. The caller resolves the time zone and passes the UTC
//! offset in effect at `createdAt`, so the crate needs no zone database.

pub mod capture_names;
mod files;
pub mod json;
pub mod layout;
mod library;
mod manifest;
pub mod naming;
mod preset;
mod producer;
pub mod recovery;
mod rules;
mod space;
mod time;
mod uuid;

pub use files::{Completed, MANIFEST, complete, create, save};
pub use json::Real;
pub use layout::Container;
pub use library::{LibraryPointer, PresetLibrary, PresetStore, RecentSession};
pub use manifest::{
    ManifestCanvas, MediaTime, ScreenAudioAttachment, ScreenAudioMethod, ScreenAudioState,
    ScreenGeometry, ScreenTarget, SessionManifest, SessionOutputs, SessionProject, SessionStatus,
    TimeGap, TrackKind, TrackManifest, VoiceRendering,
};
pub use nu9ve_json::{Error, Result};
pub use preset::{
    Canvas, CaptureMode, CaptureRegion, ClipboardCapture, InputCaptureSettings, KeyboardCapture,
    MicrophonePurpose, Platform, RecordingPreset, SystemAudioScope, VideoCodec, VoiceLevelMode,
    VoiceProcessing,
};
pub use producer::Producer;
pub use rules::video_dimensions;
pub use space::{AudioSpace, LibrarySpace, bytes_per_minute, volume_folder};
pub use time::Timestamp;
pub use uuid::Uuid;

/// The `code` of every [`Error`] this crate returns.
pub mod code {
    /// The manifest breaks the contract, or its JSON cannot be read or written.
    pub const INVALID_MANIFEST: &str = "invalid_manifest";
    /// The project or country does not give a name.
    pub const INVALID_PROJECT: &str = "invalid_project";
    /// A preset breaks a rule, or cannot start a recording as it is.
    pub const INVALID_PRESET: &str = "invalid_preset";
    /// `presets.json` is damaged or of a later version. It stays as it is until the person resets it.
    pub const INVALID_LIBRARY: &str = "invalid_library";
    /// Another writer holds this session.
    pub const SESSION_BUSY: &str = "session_busy";
    /// The session is already `completed`, or only [`crate::complete`] may write that status.
    pub const SESSION_COMPLETED: &str = "session_completed";
    /// The folder belongs to another session.
    pub const SESSION_MISMATCH: &str = "session_mismatch";
    /// The library's volume is not mounted.
    pub const VOLUME_UNAVAILABLE: &str = "volume_unavailable";
    /// A path leaves the session, or an output would land inside one or replace a file.
    pub const UNSAFE_PATH: &str = "unsafe_path";
    /// The new manifest is in place but its folder could not be synchronized.
    pub const RENAMED_NOT_DURABLE: &str = "renamed_not_durable";
    /// Any other file system failure.
    pub const STORAGE: &str = "storage";
    /// The system's random generator failed (from `nu9ve-json`).
    pub const RANDOM_UNAVAILABLE: &str = "random_unavailable";
}
