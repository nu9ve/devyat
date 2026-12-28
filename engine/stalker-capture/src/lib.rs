//! La captura de Stalker en Windows: qué se puede grabar, la imagen y su archivo.
//!
//! - [`clock`]: the session clock (QPC in units of 100 ns) and the epoch every source counts from.
//! - [`sources`]: displays and windows, and the sources a preset resolves to. [`apps`] names the apps.
//! - [`screen`]: one Windows.Graphics.Capture per source, on its own thread.
//! - [`video`]: the fragmented MP4 of one screen, encoded by hardware on its own thread.
//! - [`preview`]: a JPEG of what a preset would record.
//! - [`audio`]: the microphone, what the computer plays (all of it, or some apps), and the monitor of Configuración.
//! - [`input`]: keyboard, mouse, app in front and clipboard, into `events.ndjson`.
//! - [`recorder`]: all of the above as one session, from its folder to its `completed` manifest.
//! - [`decode`], [`media_info`] and [`remux`]: files of sound and video, read or copied.
//! - [`console`]: Ctrl+C, for recording without an interface.
//!
//! Nothing here runs between captures: every thread belongs to a capture, a writer or the [`recorder`] that has
//! them, and ends with it.
#![cfg(windows)]

mod aac;
pub mod apps;
pub mod audio;
mod clicks;
pub mod clock;
mod com;
pub mod console;
mod convert;
pub mod d3d;
pub mod decode;
mod desktop;
mod displays;
mod encoder;
pub mod geometry;
pub mod input;
pub mod media_info;
mod media_reader;
mod media_types;
mod pace;
mod paint;
pub mod preview;
pub mod recorder;
pub mod remux;
pub mod screen;
pub mod sources;
mod timeline;
pub mod video;
mod writer_thread;

pub use stalker_session::{Error, Result};

/// The `code` of the [`Error`]s this crate adds to those of `stalker-session`.
pub mod code {
    /// The preset asks for something its source cannot give, such as a region outside the display.
    pub const INVALID_CONFIGURATION: &str = "invalid_configuration";
    /// A source is missing or ambiguous, or the capture could not start.
    pub const CAPTURE: &str = "capture";
    /// The window that was being recorded closed, or its display was disconnected.
    pub const SOURCE_CLOSED: &str = "source_closed";
    /// The graphics card was reset, updated or removed. The device and all it made are useless.
    pub const DEVICE_LOST: &str = "device_lost";
    /// There is no hardware encoder for the codec and size.
    pub const NO_ENCODER: &str = "no_encoder";
    /// The movie stopped accepting pictures or sound, or could not be closed.
    pub const WRITER: &str = "writer";
    /// A file of sound or video could not be read, or copied to another.
    pub const MEDIA: &str = "media";
    /// The recording already ended.
    pub const NOT_RECORDING: &str = "not_recording";
    /// The computer was put to sleep while it recorded.
    pub const SUSPENDED: &str = "suspended";
}
