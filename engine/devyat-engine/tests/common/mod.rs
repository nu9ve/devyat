//! An engine without a screen, a microphone or the person's folders: the sessions are real ones, in a QA root of
//! its own.
#![allow(dead_code)]

use devyat_capture::audio::note::NoteTaker;
use devyat_capture::audio::{AudioBuffer, AudioFormat, AudioSink};
use devyat_capture::clock::{self, Epoch};
use devyat_capture::geometry::PixelRect;
use devyat_capture::recorder::{
    FinishedSession, NoteVoice, OnEvent, RecorderEvent, RecorderOptions,
};
use devyat_engine::app::{Engine, Options, Timing};
use devyat_engine::devices::{
    App, Capture, Decibels, Devices, Microphone, Monitor, Picture, Session, SessionScreen,
    Source as Choice, SourceLists,
};
use devyat_engine::dispatch::dispatch;
use devyat_engine::error::Answer;
use devyat_engine::state::{Phase, State};
use devyat_scene::{MidiMessage, SceneEvent, Source};
use devyat_session::{
    CaptureMode, Error, MediaTime, Producer, Real, RecordingPreset, Result, ScreenAudioAttachment,
    ScreenAudioState, ScreenGeometry, ScreenTarget, SessionManifest, SessionProject, SessionStatus,
    Uuid, VoiceProcessing,
};
use devyat_suite::Paths;
use devyat_suite::paths::QA_VARIABLE;
use devyat_voice::TestResult;
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tempfile::TempDir;

/// Much more than anything takes: only a failure waits for it.
pub const PATIENCE: Duration = Duration::from_secs(20);
pub const PLENTY: i64 = 1 << 42;

pub fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap()
}

/// Null when it is not there, or while it is replaced.
pub fn read_json(file: &Path) -> Value {
    std::fs::read(file).map_or(Value::Null, |bytes| serde_json::from_slice(&bytes).unwrap())
}

/// For what is not in the state, which nobody announces.
pub fn eventually(what: &str, mut is_so: impl FnMut() -> bool) {
    let limit = Instant::now() + PATIENCE;
    while !is_so() {
        assert!(Instant::now() < limit, "no llegó: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// Stops who passes while it is closed.
#[derive(Default)]
pub struct Gate {
    is_closed: Mutex<bool>,
    changed: Condvar,
}

impl Gate {
    pub fn close(&self) {
        *lock(&self.is_closed) = true;
    }

    pub fn open(&self) {
        *lock(&self.is_closed) = false;
        self.changed.notify_all();
    }

    fn pass(&self) {
        let (_closed, waited) = self
            .changed
            .wait_timeout_while(lock(&self.is_closed), PATIENCE, |is_closed| *is_closed)
            .unwrap();
        assert!(!waited.timed_out(), "nadie abrió la puerta");
    }
}

/// What the machine does and what it was asked.
pub struct Fake {
    pub starting: Gate,
    pub stopping: Gate,
    /// The next start fails with it.
    pub start_error: Mutex<Option<Error>>,
    /// The capture says it failed before its start returns.
    pub breaks_at_once: AtomicBool,
    /// The next stop fails with it.
    pub stop_error: Mutex<Option<Error>>,
    /// What a session that closes could not make.
    pub problem: Mutex<Option<String>>,
    pub free_bytes: AtomicI64,
    pub blocks_microphone: AtomicBool,
    /// The ids of the inputs that are connected.
    pub microphones: Mutex<Vec<&'static str>>,
    /// The sessions have a microphone for the notes, which hear a second and a half of it.
    pub lends_microphone: AtomicBool,
    pub started: Mutex<Vec<RecorderOptions>>,
    pub sessions: Mutex<Vec<Arc<FakeSession>>>,
    pub previews: AtomicUsize,
    pub monitors: Mutex<Vec<Arc<FakeMonitor>>>,
}

#[derive(Clone)]
pub struct Machine(pub Arc<Fake>);

pub struct FakeSession {
    fake: Arc<Fake>,
    on_event: OnEvent,
    epoch: Epoch,
    manifest: SessionManifest,
    folder: PathBuf,
    failure: Mutex<Option<String>>,
    pub scene: Mutex<Vec<SceneEvent>>,
    pub trims: Mutex<Vec<Option<PixelRect>>>,
    pub seals: AtomicUsize,
    project: Mutex<Option<SessionProject>>,
}

impl FakeSession {
    pub fn say(&self, event: RecorderEvent) {
        if let RecorderEvent::Failed(error) = &event {
            *lock(&self.failure) = Some(error.message.clone());
        }
        (self.on_event)(event);
    }

    /// The kind and the source of each line of its scene.
    pub fn lines(&self) -> Vec<(String, Source)> {
        lock(&self.scene)
            .iter()
            .map(|event| (event.kind.clone(), event.source))
            .collect()
    }
}

impl Capture for Machine {
    fn start(&self, options: RecorderOptions, on_event: OnEvent) -> Result<Arc<dyn Session>> {
        lock(&self.0.started).push(options.clone());
        self.0.starting.pass();
        if let Some(error) = lock(&self.0.start_error).take() {
            return Err(error);
        }
        let screen = ScreenTarget {
            label: "Prueba".to_owned(),
            width: 1920,
            height: 1080,
            geometry: ScreenGeometry {
                display_uuid: None,
                x: Real(0.0),
                y: Real(0.0),
                width: Real(1920.0),
                height: Real(1080.0),
                point_pixel_scale: Real(1.0),
            },
        };
        let producer = Producer::windows(&options.app_version);
        let mut manifest = SessionManifest::for_capture(
            options.preset.clone(),
            &[screen],
            "display:prueba",
            &producer,
        )?;
        manifest.session_id = options.session_id.clone();
        manifest.project = options.project.clone();
        manifest.status = SessionStatus::Recording;
        let folder = devyat_session::create(&options.library, &manifest, 0)?;
        let session = Arc::new(FakeSession {
            fake: Arc::clone(&self.0),
            on_event,
            epoch: Epoch::now(),
            manifest,
            folder,
            failure: Mutex::default(),
            scene: Mutex::default(),
            trims: Mutex::default(),
            seals: AtomicUsize::default(),
            project: Mutex::new(options.project.clone()),
        });
        lock(&self.0.sessions).push(Arc::clone(&session));
        if self.0.breaks_at_once.load(SeqCst) {
            session.say(RecorderEvent::Failed(Error::new(
                "gone",
                "La pantalla se fue.",
            )));
        }
        Ok(session)
    }
}

impl Session for FakeSession {
    fn session_id(&self) -> Uuid {
        self.manifest.session_id.clone()
    }

    fn folder(&self) -> PathBuf {
        self.folder.clone()
    }

    fn epoch(&self) -> Epoch {
        self.epoch
    }

    fn screen(&self) -> SessionScreen {
        SessionScreen {
            display_id: json!("prueba"),
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
            scale: 1.0,
        }
    }

    fn captures(&self) -> Vec<&'static str> {
        vec!["screen", "microphone"]
    }

    fn issues(&self) -> Vec<String> {
        Vec::new()
    }

    fn take_levels(&self) -> Decibels {
        Decibels {
            microphone_db: Some(-20.0),
            system_db: None,
        }
    }

    fn append_scene(&self, event: SceneEvent) -> Result<()> {
        lock(&self.scene).push(event);
        Ok(())
    }

    fn record_midi(&self, _: MidiMessage, _: i64, _: &str, _: Option<&str>) -> Result<()> {
        Ok(())
    }

    fn start_note(&self, folder: &Path, on_voice: NoteVoice) -> Result<NoteTaker> {
        if !self.fake.lends_microphone.load(SeqCst) {
            return Err(Error::new("no_microphone", "Aquí no hay micrófono."));
        }
        let taker = NoteTaker::start(folder, VoiceProcessing::default(), on_voice)?;
        let format = AudioFormat {
            sample_rate: 48_000,
            channels: 1,
        };
        let tone: Vec<f32> = (0..4_800)
            .map(|frame| (frame as f32 * 0.06).sin() * 0.25)
            .collect();
        let length = format.duration(tone.len());
        let start = clock::now() - 20 * length;
        for block in 0..15 {
            taker.buffer(AudioBuffer {
                samples: &tone,
                format,
                ticks: start + block * length,
                is_discontinuous: false,
            });
        }
        Ok(taker)
    }

    fn set_project(&self, project: Option<SessionProject>) -> Result<()> {
        *lock(&self.project) = project;
        Ok(())
    }

    fn seal(&self) {
        self.seals.fetch_add(1, SeqCst);
    }

    fn stop(&self, trim: Option<PixelRect>) -> Result<FinishedSession> {
        lock(&self.trims).push(trim);
        self.fake.stopping.pass();
        if let Some(error) = lock(&self.fake.stop_error).take() {
            return Err(error);
        }
        let mut manifest = self.manifest.clone();
        manifest.project = lock(&self.project).clone();
        manifest.screen_audio = Some(ScreenAudioAttachment::new(
            ScreenAudioState::NotRequested,
            None,
        ));
        manifest.duration = Some(MediaTime::new(65, 1));
        manifest.tracks[0].accepted_samples = 90;
        manifest.tracks[0].first_pts = Some(MediaTime::ZERO);
        manifest.tracks[0].last_end_pts = Some(MediaTime::new(65, 1));
        let failure = lock(&self.failure).clone();
        if failure.is_some() {
            manifest.status = SessionStatus::Interrupted;
            manifest.failure.clone_from(&failure);
            devyat_session::save(&self.folder, &manifest)?;
            return Ok(FinishedSession {
                folder: self.folder.clone(),
                manifest,
                problem: failure,
            });
        }
        let problem = lock(&self.fake.problem).take();
        manifest.warnings.extend(problem.clone());
        let done = devyat_session::complete(&self.folder, &manifest, 0)?;
        Ok(FinishedSession {
            folder: done.path,
            manifest: done.manifest,
            problem,
        })
    }
}

impl Devices for Machine {
    fn sources(&self, mode: CaptureMode) -> Result<SourceLists> {
        let source = Choice {
            id: format!("{mode:?}"),
            label: "Prueba".to_owned(),
            ..Choice::default()
        };
        Ok(SourceLists {
            sources: vec![source.clone()],
            displays: vec![source],
            microphones: self.microphones()?,
            apps: vec![App {
                id: "chrome.exe".to_owned(),
                name: "Chrome".to_owned(),
            }],
        })
    }

    fn microphones(&self) -> Result<Vec<Microphone>> {
        let ids = lock(&self.0.microphones);
        Ok(ids
            .iter()
            .map(|id| Microphone {
                id: (*id).to_owned(),
                name: "Prueba".to_owned(),
                input_channels: 1,
                sample_rate: 48_000,
            })
            .collect())
    }

    fn is_microphone_blocked(&self) -> bool {
        self.0.blocks_microphone.load(SeqCst)
    }

    fn preview(&self, _: &RecordingPreset) -> Result<Picture> {
        self.0.previews.fetch_add(1, SeqCst);
        Ok(Picture {
            jpeg: vec![0xff, 0xd8],
            width: 64,
            height: 36,
            highlight: None,
        })
    }

    fn monitor(&self, _: &RecordingPreset) -> Arc<dyn Monitor> {
        let monitor = Arc::new(FakeMonitor::default());
        lock(&self.0.monitors).push(Arc::clone(&monitor));
        monitor
    }

    fn free_bytes(&self, _: &Path) -> Option<i64> {
        Some(self.0.free_bytes.load(SeqCst))
    }
}

#[derive(Default)]
pub struct FakeMonitor {
    pub testing: Gate,
    pub is_cut: AtomicBool,
    pub is_listening: AtomicBool,
    pub updates: AtomicUsize,
}

impl Monitor for FakeMonitor {
    fn take_notes(&self) -> Vec<String> {
        Vec::new()
    }

    fn update(&self, _: VoiceProcessing) {
        self.updates.fetch_add(1, SeqCst);
    }

    fn take_levels(&self) -> Decibels {
        Decibels {
            microphone_db: Some(-12.0),
            system_db: Some(-30.0),
        }
    }

    fn set_listening(&self, is_on: bool) {
        self.is_listening.store(is_on, SeqCst);
    }

    fn test(&self) -> Option<TestResult> {
        self.testing.pass();
        (!self.is_cut.load(SeqCst)).then(|| TestResult {
            microphone_peak: Some(0.5),
            suggested_gain_db: Some(6.0),
            speech_db: Some(-24.0),
            ..TestResult::default()
        })
    }

    fn cancel_test(&self) {
        self.is_cut.store(true, SeqCst);
        self.testing.open();
    }
}

/// An engine that is open in a QA root.
pub struct Rig {
    pub engine: Arc<Engine>,
    pub fake: Arc<Fake>,
    pub paths: Paths,
    // The last one: the folder goes after everyone who writes in it.
    pub root: TempDir,
}

pub fn quick() -> Timing {
    Timing {
        second: Duration::from_millis(20),
        start_sound: Duration::ZERO,
        save: Duration::from_millis(10),
        monitor: Duration::from_millis(5),
        low_space: PATIENCE,
    }
}

pub fn qa_paths(root: &Path) -> Paths {
    let folder = root.to_str().unwrap().to_owned();
    let env = move |key: &str| (key == QA_VARIABLE).then(|| folder.clone());
    Paths::new(&env, None).unwrap()
}

pub fn options(paths: &Paths, timing: Timing) -> Options {
    Options {
        paths: paths.clone(),
        home: paths.qa_root.clone(),
        app_version: "0.5.0".to_owned(),
        timing,
    }
}

impl Fake {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            starting: Gate::default(),
            stopping: Gate::default(),
            start_error: Mutex::default(),
            breaks_at_once: AtomicBool::new(false),
            stop_error: Mutex::default(),
            problem: Mutex::default(),
            free_bytes: AtomicI64::new(PLENTY),
            blocks_microphone: AtomicBool::new(false),
            microphones: Mutex::new(vec!["mic"]),
            lends_microphone: AtomicBool::new(false),
            started: Mutex::default(),
            sessions: Mutex::default(),
            previews: AtomicUsize::new(0),
            monitors: Mutex::default(),
        })
    }

    pub fn open(self: &Arc<Self>, options: Options) -> Result<Arc<Engine>> {
        let machine = Machine(Arc::clone(self));
        Engine::open(options, Box::new(machine.clone()), Box::new(machine))
    }

    pub fn session(&self) -> Arc<FakeSession> {
        Arc::clone(lock(&self.sessions).last().expect("no hubo sesión"))
    }
}

impl Rig {
    pub fn new() -> Self {
        Self::with(quick())
    }

    pub fn with(timing: Timing) -> Self {
        let root = tempfile::tempdir().unwrap();
        Self::at(root, timing)
    }

    /// Over the files that another one left.
    pub fn at(root: TempDir, timing: Timing) -> Self {
        let paths = qa_paths(root.path());
        let fake = Fake::new();
        let engine = fake.open(options(&paths, timing)).unwrap();
        engine.settle();
        Self {
            engine,
            fake,
            paths,
            root,
        }
    }

    /// Closes the engine and opens another one in the same folder.
    pub fn again(self) -> Self {
        self.engine.shut_down();
        let Self { engine, root, .. } = self;
        drop(engine);
        Self::at(root, quick())
    }

    pub fn call(&self, method: &str, params: Value) -> Answer {
        let params: Map<String, Value> = params.as_object().unwrap().clone();
        dispatch(&self.engine, method, &params, None)
    }

    /// Calls it, and it has to go well.
    pub fn ask(&self, method: &str, params: Value) -> Value {
        self.call(method, params)
            .unwrap_or_else(|failure| panic!("{method}: {failure:?}"))
    }

    /// The code of its error.
    pub fn refused(&self, method: &str, params: Value) -> String {
        match self.call(method, params) {
            Ok(answer) => panic!("{method} respondió {answer}"),
            Err(failure) => {
                assert!(!failure.message.is_empty());
                failure.code
            }
        }
    }

    pub fn until(&self, what: &str, is_so: impl Fn(&State) -> bool) {
        let is_late = self
            .engine
            .shared
            .wait_while(PATIENCE, |state| !is_so(state));
        assert!(!is_late, "no llegó: {what}\n{:#}", self.engine.view());
    }

    pub fn until_phase(&self, phase: Phase) {
        self.until(phase.name(), |state| state.recording.phase == phase);
    }

    /// Changes the chosen preset.
    pub fn preset(&self, change: impl FnOnce(&mut Value)) {
        let mut preset = self.selected();
        change(&mut preset);
        self.ask("preset_update", json!({"preset": preset}));
    }

    pub fn selected(&self) -> Value {
        let library = &self.engine.view()["library"];
        library["presets"]
            .as_array()
            .unwrap()
            .iter()
            .find(|preset| preset["id"] == library["selected_preset_id"])
            .unwrap()
            .clone()
    }

    pub fn record(&self) {
        self.ask("recording_start", json!({}));
        self.until_phase(Phase::Recording);
    }

    /// Stops, and waits for its last event: the sound of the end.
    pub fn stop(&self) {
        self.ask("recording_stop", json!({}));
        self.until_ended();
    }

    pub fn until_ended(&self) {
        self.until("el final", |state| {
            state.is_idle()
                && state.events().any(|event| {
                    let cue = event.fields.get("cue").and_then(Value::as_str);
                    matches!(cue, Some("recording_saved" | "recording_failed"))
                })
        });
    }

    /// The cues that were asked for, in order.
    pub fn cues(&self) -> Vec<String> {
        self.events("sound")
            .iter()
            .map(|event| event["cue"].as_str().unwrap().to_owned())
            .collect()
    }

    pub fn events(&self, kind: &str) -> Vec<Value> {
        self.engine.view()["events"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|event| event["type"] == kind)
            .cloned()
            .collect()
    }

    /// The signal of the suite; null when there is none.
    pub fn signal(&self) -> Value {
        let folder = self.paths.suite.recording.as_ref().unwrap();
        read_json(&folder.join("devyat.json"))
    }

    pub fn saved_library(&self) -> Value {
        read_json(&self.paths.presets())
    }
}
