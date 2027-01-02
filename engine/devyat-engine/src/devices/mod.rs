//! What the engine needs from the machine: the recorder, and the screens, microphones and disks it asks about.
//! [`windows`] is the real one, on `devyat-capture`; the tests bring their own.

mod windows;

pub use windows::Machine;

use devyat_capture::audio::note::NoteTaker;
use devyat_capture::clock::Epoch;
use devyat_capture::geometry::PixelRect;
use devyat_capture::recorder::{FinishedSession, NoteVoice, OnEvent, RecorderOptions};
use devyat_scene::{MidiMessage, SceneEvent};
use devyat_session::{CaptureMode, RecordingPreset, Result, SessionProject, Uuid, VoiceProcessing};
use devyat_voice::TestResult;
use serde::Serialize;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Starts sessions: [`devyat_capture::recorder::Recorder::start`].
pub trait Capture: Send + Sync {
    /// Returns once it records. `on_event` may be called before that, from any thread.
    fn start(&self, options: RecorderOptions, on_event: OnEvent) -> Result<Arc<dyn Session>>;
}

/// A session that records.
pub trait Session: Send + Sync {
    fn session_id(&self) -> Uuid;
    fn folder(&self) -> PathBuf;
    fn epoch(&self) -> Epoch;
    fn screen(&self) -> SessionScreen;
    /// What it really records, for the signal.
    fn captures(&self) -> Vec<&'static str>;
    fn issues(&self) -> Vec<String>;
    fn take_levels(&self) -> Decibels;
    fn append_scene(&self, event: SceneEvent) -> Result<()>;
    fn record_midi(
        &self,
        message: MidiMessage,
        ticks: i64,
        device: &str,
        profile: Option<&str>,
    ) -> Result<()>;
    /// A note that takes the session's microphone.
    fn start_note(&self, folder: &Path, on_voice: NoteVoice) -> Result<NoteTaker>;
    /// The project it closes with.
    fn set_project(&self, project: Option<SessionProject>) -> Result<()>;
    /// Its end is now, though its microphone still feeds a note until it closes.
    fn seal(&self);
    /// Closes the session, once. It takes the time that the files take.
    fn stop(&self, trim: Option<PixelRect>) -> Result<FinishedSession>;
}

/// A screen in pixels of the desktop: the one of the first track, or one that can be recorded.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SessionScreen {
    pub display_id: Value,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub scale: f64,
}

/// Peaks since the last call, in dBFS. `None` for a source that is not on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct Decibels {
    pub microphone_db: Option<f64>,
    pub system_db: Option<f64>,
}

/// The rest of the machine. Any of these may take a while: never with the state locked.
pub trait Devices: Send + Sync {
    fn sources(&self, mode: CaptureMode) -> Result<SourceLists>;
    fn microphones(&self) -> Result<Vec<Microphone>>;
    /// The person, or whoever manages the computer, turned it off for the apps.
    fn is_microphone_blocked(&self) -> bool;
    fn preview(&self, preset: &RecordingPreset) -> Result<Picture>;
    fn monitor(&self, preset: &RecordingPreset) -> Arc<dyn Monitor>;
    /// What this person can still write on the volume of a folder that exists.
    fn free_bytes(&self, folder: &Path) -> Option<i64>;
}

/// The meters of Configuración. Dropping it closes the devices.
pub trait Monitor: Send + Sync {
    /// What the person should know since the last call.
    fn take_notes(&self) -> Vec<String>;
    fn update(&self, voice: VoiceProcessing);
    fn take_levels(&self) -> Decibels;
    fn set_listening(&self, is_on: bool);
    /// Records a few seconds and plays them. `None` when [`Self::cancel_test`] cut it.
    fn test(&self) -> Option<TestResult>;
    fn cancel_test(&self);
}

/// The answer of `sources`.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct SourceLists {
    /// Of the mode asked for: windows, or displays.
    pub sources: Vec<Source>,
    pub displays: Vec<Source>,
    pub microphones: Vec<Microphone>,
    pub apps: Vec<App>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Source {
    pub id: String,
    pub label: String,
    pub display_id: Option<String>,
    pub app_id: Option<String>,
    pub window_title: Option<String>,
    /// Where a display is, so nobody else has to work out which one each `display_id` is.
    pub screen: Option<SessionScreen>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Microphone {
    pub id: String,
    pub name: String,
    /// 0 when Windows does not say, as the rate.
    pub input_channels: u32,
    pub sample_rate: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct App {
    pub id: String,
    pub name: String,
}

/// A JPEG of what a preset records.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// The region over the picture, `[x, y, width, height]` from 0 to 1.
    pub highlight: Option<[f64; 4]>,
}
