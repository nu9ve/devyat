//! What the interface shows, in one place and with a revision that grows (`docs/windows-engine-api.md` §5.1).

mod shared;
mod view;

pub use shared::Shared;
pub(crate) use view::display;
pub use view::view;

use crate::devices::SessionScreen;
use crate::error::code;
use crate::project;
use crate::summary::SessionSummary;
use devyat_capture::clock::Epoch;
use devyat_capture::geometry::PixelRect;
use devyat_scene::{CameraGuide, Source};
use devyat_session::{
    AudioSpace, LibrarySpace, PresetLibrary, RecordingPreset, SessionProject, SystemAudioScope,
    Uuid,
};
use devyat_suite::WallTime;
use devyat_suite::sounds::{SoundMoment, WhileRecording};
use serde_json::{Map, Value, json};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::time::Instant;

/// Events kept for an interface that comes late.
const MAX_EVENTS: usize = 32;
/// Problems of one session that are shown; the manifest has them all.
const MAX_ISSUES: usize = 50;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    Countdown,
    Preparing,
    Recording,
    Stopping,
}

impl Phase {
    pub fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Countdown => "countdown",
            Self::Preparing => "preparing",
            Self::Recording => "recording",
            Self::Stopping => "stopping",
        }
    }
}

/// The session that records, or the one about to. Back to its default when it ends, but for the attempt.
#[derive(Clone, Debug, Default)]
pub struct Recording {
    pub phase: Phase,
    /// Grows with each start, so what belongs to an earlier one is told apart.
    pub attempt: u64,
    pub countdown: i64,
    /// The id of the signal until the session has its own.
    pub pending_id: Option<Uuid>,
    /// The preset and the project it records with.
    pub preset: Option<RecordingPreset>,
    pub project: Option<SessionProject>,
    pub session_id: Option<Uuid>,
    pub session_path: Option<PathBuf>,
    pub epoch: Option<Epoch>,
    /// The time of day at the epoch.
    pub started: Option<WallTime>,
    pub elapsed_s: f64,
    pub screen: Option<SessionScreen>,
    pub captures: Vec<&'static str>,
    pub markers: u64,
    pub issues: Vec<String>,
    pub microphone_received: bool,
    pub system_audio_received: bool,
    /// The last guide written to this session.
    pub guide: Option<CameraGuide>,
    /// Where the click that stops it landed.
    pub trim: Option<PixelRect>,
    /// The capture cannot go on, and why.
    pub failure: Option<String>,
    /// With little space, until when a second press records anyway.
    pub confirming: Option<Instant>,
    /// Who asked to record when there was little space.
    pub asked_by: Option<Source>,
}

impl Recording {
    /// At rest, after this one.
    pub fn ended(&self) -> Self {
        Self {
            attempt: self.attempt,
            ..Self::default()
        }
    }

    pub fn is(&self, attempt: u64, phase: Phase) -> bool {
        self.attempt == attempt && self.phase == phase
    }

    /// Once each.
    pub fn add_issue(&mut self, issue: impl Into<String>) {
        let issue = issue.into();
        if self.issues.len() < MAX_ISSUES && !self.issues.contains(&issue) {
            self.issues.push(issue);
        }
    }

    /// Windows leaves one app out of the computer's sound, and then devyat's own would be recorded.
    fn hears_devyat(&self) -> bool {
        let is_open = matches!(
            self.phase,
            Phase::Preparing | Phase::Recording | Phase::Stopping
        );
        is_open
            && self.preset.as_ref().is_some_and(|preset| {
                preset.system_audio_enabled
                    && preset.system_audio_scope == SystemAudioScope::ExcludeApps
            })
    }
}

/// The last session, which the interface opens and renames.
#[derive(Clone, Debug, PartialEq)]
pub struct LastSession {
    pub path: PathBuf,
    pub is_completed: bool,
    pub project: Option<SessionProject>,
    /// nüün can rename it.
    pub can_retitle: bool,
    /// What it has, for the panel; `None` until it closes.
    pub summary: Option<SessionSummary>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct MonitorView {
    pub is_running: bool,
    pub is_listening: bool,
    pub notes: Vec<String>,
    pub is_testing: bool,
    pub test_result: Option<String>,
    pub suggested_gain_db: Option<f64>,
}

/// Something that happens once.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub seq: u64,
    pub kind: &'static str,
    pub fields: Map<String, Value>,
}

/// The whole of it. `notes`, `scene`, `controller` and `lights` are the objects of §5.1 as they go out: the module
/// of each one replaces its own.
#[derive(Clone, Debug)]
pub struct State {
    pub recording: Recording,
    pub library: PresetLibrary,
    /// `presets.json` reads, so it may be written.
    pub is_available: bool,
    pub library_problem: Option<String>,
    /// There is something in `library` that the disk does not have.
    pub is_unsaved: bool,
    pub space: Option<LibrarySpace>,
    /// The sound the space was measured with.
    pub audio: AudioSpace,
    pub project_name: String,
    pub project_country: String,
    /// From nüün, most recent first.
    pub archive_projects: Vec<String>,
    pub last_session: Option<LastSession>,
    pub unfinished: Vec<PathBuf>,
    pub error: Option<String>,
    /// The `code` of [`Self::error`] when the person can fix it from the panel, with the message it goes with: another
    /// error leaves it behind.
    pub obstacle: Option<(&'static str, String)>,
    pub notice: Option<String>,
    pub monitor: MonitorView,
    pub notes: Value,
    /// When the note being taken began.
    pub note_started: Option<Instant>,
    pub scene: Value,
    pub controller: Value,
    pub lights: Value,
    pub settings: Map<String, Value>,
    /// An app of the suite records, this one included (`quiet` of nu9ve-recording-v1).
    pub is_suite_recording: bool,
    /// The person's folder, shown as `~`.
    pub home: Option<PathBuf>,
    /// The engine is leaving: nothing starts any more.
    pub is_closing: bool,
    events: VecDeque<Event>,
    last_seq: u64,
}

impl State {
    pub fn new(library: PresetLibrary, home: Option<PathBuf>) -> Self {
        Self {
            recording: Recording::default(),
            library,
            is_available: true,
            library_problem: None,
            is_unsaved: false,
            space: None,
            audio: AudioSpace::default(),
            project_name: String::new(),
            project_country: String::new(),
            archive_projects: Vec::new(),
            last_session: None,
            unfinished: Vec::new(),
            error: None,
            obstacle: None,
            notice: None,
            monitor: MonitorView::default(),
            notes: Value::Null,
            note_started: None,
            scene: Value::Null,
            controller: Value::Null,
            lights: Value::Null,
            settings: Map::new(),
            is_suite_recording: false,
            home,
            is_closing: false,
            events: VecDeque::new(),
            last_seq: 0,
        }
    }

    /// Someone on this computer records, or counts down to it: `sounds_while_recording` rules.
    fn wants_quiet(&self) -> bool {
        !self.is_idle() || self.is_suite_recording
    }

    /// An error for the panel, which also gets its `code` when it has the fix.
    pub fn fail(&mut self, code: &str, message: String) {
        self.obstacle = code::OBSTACLES
            .iter()
            .find(|obstacle| **obstacle == code)
            .map(|obstacle| (*obstacle, message.clone()));
        self.error = Some(message);
    }

    /// The code of the error that is shown, if it has a fix.
    pub fn shown_obstacle(&self) -> Option<&'static str> {
        let (code, message) = self.obstacle.as_ref()?;
        (self.error.as_ref() == Some(message)).then_some(*code)
    }

    pub fn is_idle(&self) -> bool {
        self.recording.phase == Phase::Idle
    }

    /// The preset that is chosen. A library always has it: it is checked when it is read and changed.
    pub fn preset(&self) -> Option<&RecordingPreset> {
        self.library.selected_preset()
    }

    /// The project typed for the next session, valid or not. `None` without a name.
    pub fn typed_project(&self) -> Option<SessionProject> {
        project::typed(&self.project_name, &self.project_country)
    }

    pub fn events(&self) -> impl Iterator<Item = &Event> {
        self.events.iter()
    }

    /// `fields` is an object.
    pub fn emit(&mut self, kind: &'static str, fields: Value) {
        let Value::Object(fields) = fields else {
            return;
        };
        self.last_seq += 1;
        if self.events.len() == MAX_EVENTS {
            self.events.pop_front();
        }
        self.events.push_back(Event {
            seq: self.last_seq,
            kind,
            fields,
        });
    }

    /// Asks the interface for a sound, and says whether it did.
    pub fn sound(&mut self, moment: SoundMoment) -> bool {
        let policy = self
            .settings
            .get("sounds_while_recording")
            .and_then(Value::as_str)
            .and_then(WhileRecording::from_name)
            .unwrap_or_default();
        let sounds = !self.recording.hears_devyat() && moment.plays(policy, self.wants_quiet());
        if sounds {
            self.emit("sound", json!({"cue": moment.cue()}));
        }
        sounds
    }

    /// The space again after a change of preset, without asking the disk.
    pub fn estimate_space(&mut self) {
        if let (Some(space), Some(preset)) = (self.space, self.library.selected_preset()) {
            self.space = Some(LibrarySpace::new(
                space.available_bytes,
                preset,
                &self.audio,
            ));
        }
    }
}
