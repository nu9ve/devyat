//! A whole session: its folder, its captures, their files and its manifest (`docs/windows-engine-api.md` §3.1).
//!
//! [`Recorder::start`] returns once everything records and [`Recorder::stop`] once everything is closed. Between
//! the two, only the screen can end a session: what goes wrong with the audio or the input is an issue, and the
//! rest goes on.

mod close;
mod ending;
mod feeds;
mod health;
mod local_time;
mod open;
mod power;
mod reporter;
mod session;

use crate::audio::code::NO_MICROPHONE;
use crate::audio::microphone::MicrophoneCapture;
use crate::audio::note::NoteTaker;
use crate::audio::source::SourceWriter;
use crate::audio::system::SystemCapture;
use crate::clicks::ClickWatch;
use crate::clock::Epoch;
use crate::geometry::PixelRect;
use crate::input::InputCapture;
use crate::screen::ScreenCapture;
use crate::{Error, Result};
use devyat_scene::{MidiMessage, SceneEvent};
use devyat_session::{
    RecordingPreset, SessionManifest, SessionProject, Timestamp, Uuid, VoiceProcessing,
};
use devyat_voice::decibels;
use health::Health;
use power::{Ahead, Awake, SuspendWatch};
use session::{Session, ended, lock};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What to record, and where.
#[derive(Clone, Debug)]
pub struct RecorderOptions {
    pub preset: RecordingPreset,
    /// The folder of the sessions. It is created if it does not exist.
    pub library: PathBuf,
    /// Of the session, chosen before it starts: the signal of the suite already says it while it opens.
    pub session_id: Uuid,
    pub project: Option<SessionProject>,
    pub app_version: String,
    /// devyat's own shortcuts, which stay out of the log.
    pub own_hotkeys: Vec<devyat_events::HotKey>,
}

/// What happens while it records. After [`Recorder::stop`] begins there are no more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RecorderEvent {
    /// The first sound of the microphone.
    MicrophoneReceived,
    /// The first sound of the computer.
    SystemAudioReceived,
    /// Something new that the person should know. It stops nothing.
    Issue(String),
    /// The recording cannot go on: call [`Recorder::stop`], which saves what there is.
    Failed(Error),
}

/// Called from the threads of the captures: it must not wait, and [`Recorder::stop`] cannot be called in it.
pub type OnEvent = Arc<dyn Fn(RecorderEvent) + Send + Sync>;

/// Gets each piece of the voice of a note, mono and before the gain, with its rate.
pub type NoteVoice = Box<dyn FnMut(&[f32], u32) + Send>;

/// Where the first track records from.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordedScreen {
    /// `None` for a window.
    pub display_id: Option<String>,
    /// In pixels of the desktop. For a window, where it was at the start.
    pub bounds: PixelRect,
    /// Pixels per point.
    pub scale: f64,
}

/// Peaks since the last look, in dBFS. `None` for a source that this session does not have.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RecorderLevels {
    pub microphone_db: Option<f64>,
    pub system_db: Option<f64>,
}

/// A session on the disk, with every file closed.
#[derive(Clone, Debug, PartialEq)]
pub struct FinishedSession {
    pub folder: PathBuf,
    pub manifest: SessionManifest,
    /// Why it is not whole, or what could not be made from it. The status of the manifest tells them apart.
    pub problem: Option<String>,
}

/// A session that records. Dropping it without [`Recorder::stop`] closes it the same way.
pub struct Recorder {
    session: Arc<Session>,
    parts: Mutex<Parts>,
    finished: Mutex<Option<Result<FinishedSession>>>,
    session_id: Uuid,
    created_at: Timestamp,
    screen: RecordedScreen,
    captures: Vec<&'static str>,
    voice: VoiceProcessing,
}

/// What runs. Dropping each one stops it.
#[derive(Default)]
struct Parts {
    screens: Vec<ScreenCapture>,
    system: Option<SystemCapture>,
    microphone: Option<MicrophoneCapture>,
    input: Option<InputCapture>,
    clicks: Option<ClickWatch>,
    health: Option<Health>,
    /// Kept only to be dropped.
    _suspend: Option<SuspendWatch>,
    awake: Option<Awake>,
    ahead: Option<Ahead>,
}

impl Recorder {
    /// Starts everything the preset asks for and returns recording. After an error nothing runs; what was
    /// recorded before it, if anything, stays in an `interrupted` session, and otherwise there is no folder.
    ///
    /// The first time, Windows may ask the person whether devyat can record without a border.
    pub fn start(options: RecorderOptions, on_event: OnEvent) -> Result<Self> {
        open::open(options, on_event)
    }

    pub fn session_id(&self) -> Uuid {
        self.session_id.clone()
    }

    /// Where it records. [`Recorder::stop`] may give it another name.
    pub fn folder(&self) -> &Path {
        &self.session.folder
    }

    pub fn epoch(&self) -> Epoch {
        self.session.epoch
    }

    pub fn created_at(&self) -> Timestamp {
        self.created_at
    }

    pub fn screen(&self) -> RecordedScreen {
        self.screen.clone()
    }

    /// `screen`, `system_audio` and `microphone`, those it has.
    pub fn captures(&self) -> &[&'static str] {
        &self.captures
    }

    /// Everything said until now, in order.
    pub fn issues(&self) -> Vec<String> {
        self.session.reporter.issues()
    }

    pub fn take_levels(&self) -> RecorderLevels {
        let level = |source: &Option<Arc<SourceWriter>>| {
            source
                .as_ref()
                .map(|source| f64::from(decibels(source.take_peak())))
        };
        RecorderLevels {
            microphone_db: level(&self.session.microphone),
            system_db: level(&self.session.system),
        }
    }

    /// Adds a line to `scene.ndjson`.
    pub fn append_scene(&self, event: SceneEvent) -> Result<()> {
        self.session.append_scene(&event)
    }

    /// Adds a line to `midi.ndjson`. `ticks` is when it was played, on [`crate::clock`].
    pub fn record_midi(
        &self,
        message: MidiMessage,
        ticks: i64,
        device: &str,
        profile: Option<&str>,
    ) -> Result<()> {
        self.session.record_midi(message, ticks, device, profile)
    }

    /// Takes a voice note in `folder` with the microphone of the session, which goes on recording. Only the
    /// last note asked for hears it.
    pub fn start_note(&self, folder: &Path, on_voice: NoteVoice) -> Result<NoteTaker> {
        if self.session.gate.is_closed() {
            return Err(ended());
        }
        if self.session.microphone.is_none() {
            return Err(Error::new(
                NO_MICROPHONE,
                "Esta grabación no tiene micrófono.",
            ));
        }
        let note = NoteTaker::start(folder, self.voice, on_voice)?;
        self.session.note.set(note.feed());
        Ok(note)
    }

    /// Changes the project, which can be typed while it records: [`Recorder::stop`] names the folder with it. One
    /// that is not valid changes nothing.
    pub fn set_project(&self, project: Option<SessionProject>) -> Result<()> {
        if let Some(project) = &project {
            project.validate()?;
        }
        lock(&self.session.manifest).project = project;
        Ok(())
    }

    /// Fixes the end of the session, which [`Recorder::stop`] closes. What comes after is in none of its files, and
    /// the microphone still feeds a note, which has until then to open its own.
    pub fn seal(&self) {
        self.session.seal(crate::clock::now());
    }

    /// Ends the session now, or where it was sealed, and closes it. `trim` is the icon that the person clicked to
    /// stop, whose click is not part of the recording.
    ///
    /// It always saves what there is, and fails only when the folder itself is gone. Asked again, or from two
    /// places at once, it answers the same.
    pub fn stop(&self, trim: Option<PixelRect>) -> Result<FinishedSession> {
        lock(&self.finished)
            .get_or_insert_with(|| {
                let parts = std::mem::take(&mut *lock(&self.parts));
                close::close(&self.session, parts, trim)
            })
            .clone()
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let _ = self.stop(None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorder_is_shared_between_threads() {
        fn shared<T: Send + Sync>() {}
        shared::<Recorder>();
    }
}
