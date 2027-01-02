//! The engine: the state, what it records with, and the files it keeps.

use crate::devices::{Capture, Devices, Session};
use crate::error::{Answer, Failure, code};
use crate::follower::Follower;
use crate::signal::Signal;
use crate::state::{LastSession, Phase, Shared, State};
use crate::summary::SessionSummary;
use crate::timer::Timer;
use crate::worker::Worker;
use crate::{controller, library, lights, lock, monitor, notes, nuun, preview, scene};
use devyat_events::{HotKey, Modifiers};
use devyat_session::{Error, PresetStore, Result, SessionManifest, SessionStatus};
use devyat_suite::{Paths, Settings, SignalPublisher};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// The longest the end waits for the controller to go dark and the look on air to be released, together.
const LAST_WAIT: Duration = Duration::from_secs(1);

/// Where and for whom it runs.
#[derive(Clone, Debug)]
pub struct Options {
    pub paths: Paths,
    /// The person's folder, only to show paths shorter.
    pub home: Option<PathBuf>,
    /// devyat's version, for the manifests and the signal.
    pub app_version: String,
    pub timing: Timing,
}

/// How long things wait. The tests make it short.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// One step of the countdown, and how often a recording says how long it is.
    pub second: Duration,
    /// How long the sound of the start lasts: without a countdown the capture waits for it, so it is not recorded.
    pub start_sound: Duration,
    pub save: Duration,
    pub monitor: Duration,
    /// To press again and record with little space.
    pub low_space: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            second: Duration::from_secs(1),
            start_sound: Duration::from_millis(320),
            save: Duration::from_millis(350),
            monitor: Duration::from_millis(300),
            low_space: Duration::from_secs(4),
        }
    }
}

pub struct Engine {
    pub shared: Shared,
    pub(crate) paths: Paths,
    pub(crate) app_version: String,
    pub(crate) timing: Timing,
    pub(crate) capture: Box<dyn Capture>,
    pub(crate) devices: Box<dyn Devices>,
    pub(crate) store: PresetStore,
    /// Held while `presets.json` is written, so the last change is the one that stays.
    pub(crate) saving: Mutex<()>,
    pub(crate) settings: Mutex<Settings>,
    pub(crate) signal: Mutex<Signal>,
    /// The one that records. It is here before the phase says so, and goes when it starts to close.
    pub(crate) session: Mutex<Option<Arc<dyn Session>>>,
    pub(crate) own_hotkeys: Mutex<Vec<HotKey>>,
    pub(crate) monitor: monitor::Control,
    pub(crate) previews: preview::Previews,
    pub(crate) samples: Worker,
    pub(crate) notes: notes::Notes,
    pub(crate) nuun: nuun::Connection,
    pub(crate) lights: lights::Lights,
    pub(crate) controller: controller::Controller,
    pub(crate) scene: scene::Scenes,
    followers: Mutex<Vec<Arc<dyn Follower>>>,
    pub(crate) save_timer: Timer,
    pub(crate) monitor_timer: Timer,
    pub(crate) low_space_timer: Timer,
    pub(crate) quit: Quit,
}

impl Engine {
    /// Reads what there is on disk and changes nothing: [`Self::settle`] comes next.
    pub fn open(
        options: Options,
        capture: Box<dyn Capture>,
        devices: Box<dyn Devices>,
    ) -> Result<Arc<Self>> {
        let Options {
            paths,
            home,
            app_version,
            timing,
        } = options;
        let store = PresetStore::new(paths.presets());
        let settings = Settings::open(paths.settings());
        let mut state = library::initial_state(&store, &paths, home)?;
        state.settings = settings.values();
        if let Some(problem) = settings.problem() {
            state.error.get_or_insert_with(|| problem.message.clone());
        }
        state.last_session = state
            .library
            .last_session_path
            .as_deref()
            .and_then(|path| last_session(Path::new(path)));
        let voice_notes = notes::Notes::new(&paths);
        state.notes = voice_notes.at_rest();
        let scenes = scene::Scenes::new(&paths);
        state.scene = scenes.at_rest(settings.default_camera());
        state.controller = controller::at_rest();
        state.lights = lights::at_rest(&settings);
        let controls = controller::Controller::new(&paths);
        let signal = SignalPublisher::new(paths.suite.recording.clone(), &app_version);
        let engine = Arc::new(Self {
            shared: Shared::new(state),
            paths,
            app_version,
            timing,
            capture,
            devices,
            store,
            saving: Mutex::default(),
            settings: Mutex::new(settings),
            signal: Mutex::new(Signal::new(signal)),
            session: Mutex::default(),
            own_hotkeys: Mutex::new(default_hotkeys()),
            monitor: monitor::Control::default(),
            previews: preview::Previews::default(),
            samples: Worker::new("devyat-samples"),
            notes: voice_notes,
            nuun: nuun::Connection::default(),
            lights: lights::Lights::default(),
            controller: controls,
            scene: scenes,
            followers: Mutex::new(vec![Arc::new(notes::WithRecording) as Arc<dyn Follower>]),
            save_timer: Timer::default(),
            monitor_timer: Timer::default(),
            low_space_timer: Timer::default(),
            quit: Quit::default(),
        });
        type Due = fn(&Arc<Engine>);
        let timers: [(&Timer, &str, Due); 5] = [
            (&engine.save_timer, "devyat-save", |engine| engine.save()),
            (&engine.monitor_timer, "devyat-monitor", |engine| {
                engine.open_monitor();
            }),
            (&engine.low_space_timer, "devyat-low-space", |engine| {
                engine.forget_low_space();
            }),
            (&engine.notes.flash_timer, "devyat-flash", |engine| {
                engine.forget_flash();
            }),
            (&engine.scene.save_timer, "devyat-scene-save", |engine| {
                engine.save_scene();
            }),
        ];
        for (timer, name, run) in timers {
            let engine = Arc::downgrade(&engine);
            timer
                .start(name, move || {
                    if let Some(engine) = engine.upgrade() {
                        run(&engine);
                    }
                })
                .map_err(|error| {
                    Error::new(
                        code::INTERNAL,
                        format!("No se pudo iniciar el motor: {error}."),
                    )
                })?;
        }
        Ok(engine)
    }

    /// The first look at the disks: it tells other apps where the library is, and finds what a crash left. Last, nüün
    /// is asked for its projects. A drive that is slow or away only delays this.
    pub fn settle(&self) {
        self.save();
        self.publish_library(None);
        self.refresh_recovery();
        self.measure_space();
        self.recover_notes();
        self.refresh_projects();
        self.notes.speech.wake();
    }

    /// Adds who follows the recordings.
    pub fn follow(&self, follower: Arc<dyn Follower>) {
        lock(&self.followers).push(follower);
    }

    pub(crate) fn followers(&self) -> Vec<Arc<dyn Follower>> {
        lock(&self.followers).clone()
    }

    /// The answer of what is only an order: the revision that has its first effect, or a later one.
    pub(crate) fn done(&self) -> Answer {
        Ok(json!({"revision": self.shared.revision()}))
    }

    /// Refuses a change that a recording would not see.
    pub(crate) fn require_idle(&self, what: &str) -> Answer<()> {
        if self.shared.read(State::is_idle) {
            return Ok(());
        }
        Err(Failure::new(
            code::BUSY,
            format!("{what} cuando termine la grabación."),
        ))
    }

    /// Something that went wrong and stops nothing.
    pub(crate) fn tell(&self, problem: &str) {
        self.shared
            .update(|state| state.error = Some(problem.to_owned()));
    }

    pub fn quit(&self) -> &Quit {
        &self.quit
    }

    pub fn phase(&self) -> Phase {
        self.shared.read(|state| state.recording.phase)
    }

    /// The whole state, as `state` answers it.
    pub fn view(&self) -> Value {
        self.shared.since(0, Duration::ZERO)
    }

    /// Saves what there is and leaves everything closed. The pipe still answers meanwhile, so the interface sees
    /// how it ends. It returns once the session is on disk, however long that takes.
    pub fn shut_down(self: &Arc<Self>) {
        self.shared.update(|state| state.is_closing = true);
        self.notes.speech.end();
        self.cancel_countdown();
        // One that is opening sees that the engine closes as soon as it records.
        self.request_stop(None);
        self.stop_monitor();
        self.finish_note();
        while self
            .shared
            .wait_while(Duration::from_secs(3600), |state| !state.is_idle())
        {}
        self.save_timer.cancel();
        self.save();
        // The file is a courtesy to other apps, and they check that its process lives.
        let _ = lock(&self.signal).withdraw();
        // Both at once: Windows may be shutting down, and nothing of the person's depends on them.
        let farewells = [controller::stop(self), lights::stop(self)];
        let deadline = Instant::now() + LAST_WAIT;
        for farewell in farewells.into_iter().flatten() {
            let _ = farewell.recv_timeout(deadline.saturating_duration_since(Instant::now()));
        }
        scene::stop(self);
    }
}

/// Ctrl+Shift+9 and Ctrl+Shift+8, the global ones of `DevyatShortcuts.cs`, until the interface says others with
/// `hotkeys_set`.
fn default_hotkeys() -> Vec<HotKey> {
    let mods = Modifiers {
        ctrl: true,
        shift: true,
        ..Modifiers::NONE
    };
    [0x39, 0x38].map(|code| HotKey { code, mods }).to_vec()
}

/// `None` when its manifest is not there or cannot be used.
fn last_session(path: &Path) -> Option<LastSession> {
    let bytes = std::fs::read(path.join(devyat_session::MANIFEST)).ok()?;
    let manifest = SessionManifest::from_json(&bytes).ok()?;
    manifest.validate().ok()?;
    Some(LastSession {
        path: path.to_path_buf(),
        is_completed: manifest.status == SessionStatus::Completed,
        summary: Some(SessionSummary::new(&manifest, 0)),
        project: manifest.project,
        can_retitle: false,
    })
}

/// Someone asked the process to end: the interface, its end, the console or Windows.
#[derive(Clone, Default)]
pub struct Quit(Arc<QuitState>);

#[derive(Default)]
struct QuitState {
    stage: Mutex<Stage>,
    changed: Condvar,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd)]
enum Stage {
    #[default]
    Running,
    Asked,
    Finished,
}

impl Quit {
    pub fn ask(&self) {
        self.advance(Stage::Asked);
    }

    /// Everything is saved.
    pub fn finish(&self) {
        self.advance(Stage::Finished);
    }

    pub fn wait_asked(&self) {
        self.wait(Stage::Asked);
    }

    pub fn wait_finished(&self) {
        self.wait(Stage::Finished);
    }

    pub fn is_asked(&self) -> bool {
        *lock(&self.0.stage) >= Stage::Asked
    }

    fn advance(&self, to: Stage) {
        let mut stage = lock(&self.0.stage);
        if *stage < to {
            *stage = to;
            self.0.changed.notify_all();
        }
    }

    fn wait(&self, until: Stage) {
        let _stage = self
            .0
            .changed
            .wait_while(lock(&self.0.stage), |stage| *stage < until)
            .unwrap_or_else(PoisonError::into_inner);
    }
}
