//! Voice notes with a microphone that is not there: what is taken, what is kept and what is said.
#![cfg(windows)]

mod common;

use common::{Rig, eventually, lock};
use devyat_capture::audio::code::NO_MICROPHONE;
use devyat_capture::audio::note::{NoteTaken, NoteTaker};
use devyat_capture::audio::{AudioBuffer, AudioFormat, AudioSink};
use devyat_capture::clock;
use devyat_capture::recorder::NoteVoice;
use devyat_engine::notes::{Listening, Microphone, speech};
use devyat_session::{Error, Result, VoiceProcessing};
use devyat_suite::lights::AgentError;
use devyat_suite::speech::{Agent, Registry};
use devyat_suite::{Trash, VoiceNotes};
use devyat_voice::NoteCapture;
use devyat_voice::notes::{MicProblem, check};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};

const RATE: u32 = 48_000;

/// What the next notes hear, all of it as soon as they open.
struct Fake {
    seconds: Mutex<f64>,
    loudness: Mutex<f32>,
    error: Mutex<Option<Error>>,
    /// The inputs that were asked for.
    opened: Mutex<Vec<Option<String>>>,
}

struct Open {
    taken: NoteTaken,
    name: String,
}

impl Microphone for Fake {
    fn open(
        &self,
        folder: &Path,
        voice: VoiceProcessing,
        device_id: Option<&str>,
        mut on_voice: NoteVoice,
    ) -> Result<Box<dyn Listening>> {
        lock(&self.opened).push(device_id.map(str::to_owned));
        if let Some(error) = lock(&self.error).take() {
            return Err(error);
        }
        let (seconds, loudness) = (*lock(&self.seconds), *lock(&self.loudness));
        let mut taken = NoteTaken::default();
        if seconds > 0.0 {
            let mut capture = NoteCapture::create(folder, RATE, voice)?;
            let tone: Vec<f32> = (0..(seconds * f64::from(RATE)) as u32)
                .map(|frame| (frame as f32 * 0.06).sin() * loudness)
                .collect();
            on_voice(&capture.write(&tone, 1, RATE)?, RATE);
            taken.duration_s = capture.duration_s();
            taken.sample_rate = Some(RATE);
            taken.level_db = capture.level_db();
            taken.peak_db = capture.peak_db();
        }
        Ok(Box::new(Open {
            taken,
            name: device_id.unwrap_or("Sistema").to_owned(),
        }))
    }

    /// Two seconds more of the same note.
    fn take_over(
        &self,
        taker: Arc<NoteTaker>,
        device_id: Option<&str>,
    ) -> Result<Box<dyn Listening>> {
        lock(&self.opened).push(device_id.map(str::to_owned));
        if let Some(error) = lock(&self.error).take() {
            return Err(error);
        }
        let format = AudioFormat {
            sample_rate: RATE,
            channels: 1,
        };
        let tone: Vec<f32> = (0..RATE * 2)
            .map(|frame| (frame as f32 * 0.06).sin() * 0.25)
            .collect();
        taker.buffer(AudioBuffer {
            samples: &tone,
            format,
            ticks: clock::now(),
            is_discontinuous: false,
        });
        Ok(Box::new(TookOver(taker)))
    }
}

struct TookOver(Arc<NoteTaker>);

impl Listening for TookOver {
    fn input_name(&self) -> Option<String> {
        Some("Propio".to_owned())
    }

    fn problem(&self) -> Option<MicProblem> {
        None
    }

    fn finish(self: Box<Self>) -> NoteTaken {
        self.0.finish()
    }
}

impl Listening for Open {
    fn input_name(&self) -> Option<String> {
        Some(self.name.clone())
    }

    fn problem(&self) -> Option<MicProblem> {
        check(self.taken.peak_db, 60.0).map(|kind| MicProblem {
            kind,
            input: Some(self.name.clone()),
        })
    }

    fn finish(self: Box<Self>) -> NoteTaken {
        self.taken
    }
}

fn rig() -> (Rig, Arc<Fake>) {
    let rig = Rig::new();
    let fake = Arc::new(Fake {
        seconds: Mutex::new(2.0),
        loudness: Mutex::new(0.25),
        error: Mutex::default(),
        opened: Mutex::default(),
    });
    rig.engine
        .use_note_microphone(Arc::clone(&fake) as Arc<dyn Microphone>);
    // Its tone is not a voice with pauses.
    rig.ask("settings_set", json!({"key": "notes_trim", "value": false}));
    (rig, fake)
}

fn notes(rig: &Rig) -> Value {
    rig.engine.view()["notes"].clone()
}

fn listed(rig: &Rig) -> Vec<Value> {
    rig.ask("notes_recent", json!({}))["notes"]
        .as_array()
        .unwrap()
        .clone()
}

/// The microphone is open.
fn until_open(rig: &Rig) {
    rig.until("el micrófono", |state| {
        !state.notes["input_name"].is_null()
    });
}

fn until_over(rig: &Rig) {
    rig.until("la nota", |state| state.notes["phase"] == "idle");
}

fn take(rig: &Rig) -> Value {
    rig.ask("note_toggle", json!({"trigger": "menu"}));
    until_open(rig);
    rig.ask("note_stop", json!({}));
    until_over(rig);
    notes(rig)
}

#[test]
fn one_touch_begins_a_note_and_another_saves_it() {
    let (rig, fake) = rig();
    rig.ask("note_toggle", json!({"trigger": "hotkey"}));
    assert_eq!(notes(&rig)["phase"], "capturing");
    until_open(&rig);
    let now = notes(&rig);
    assert_eq!(
        (&now["mode"], &now["trigger"], &now["flash"]),
        (&json!("toggle"), &json!("hotkey"), &json!("Nota…"))
    );
    assert!(now["id"].is_string() && now["started_ms_ago"].is_u64());
    let level = rig.ask("levels", json!({}))["note_db"].as_f64().unwrap();
    assert!((-16.0..-14.0).contains(&level), "{level}");
    // It is not in the list until it is saved.
    assert!(listed(&rig).is_empty());

    rig.ask("note_toggle", json!({"trigger": "hotkey"}));
    until_over(&rig);
    let after = notes(&rig);
    assert_eq!(after["flash"], "Nota guardada · 0:02");
    assert_eq!(after["discarded"], Value::Null);
    // It does not promise a text that nobody will write.
    assert_eq!(after["transcription"], "unavailable");
    assert!(
        after["status"]
            .as_str()
            .unwrap()
            .contains("sin transcripción")
    );
    assert_eq!(rig.ask("levels", json!({}))["note_db"], Value::Null);

    let all = listed(&rig);
    assert_eq!(all.len(), 1);
    let note = &all[0];
    assert_eq!(
        (&note["has_audio"], &note["text"]),
        (&json!(true), &Value::Null)
    );
    assert_eq!(note["session"], Value::Null);
    assert!((note["seconds"].as_f64().unwrap() - 2.0).abs() < 0.1);
    let path = PathBuf::from(note["path"].as_str().unwrap());
    assert!(path.ends_with("audio.m4a") && path.is_file());
    assert_eq!(*lock(&fake.opened), [None::<String>]);
    // The last word leaves by itself.
    rig.until("la última palabra", |state| state.notes["flash"].is_null());
}

#[test]
fn a_key_that_is_held_records_until_it_goes_up() {
    let (rig, _fake) = rig();
    rig.ask("note_hold_begin", json!({"trigger": "midi"}));
    rig.ask("note_hold_begin", json!({"trigger": "midi"}));
    assert_eq!(notes(&rig)["mode"], "hold");
    until_open(&rig);
    rig.ask("note_hold_end", json!({}));
    until_over(&rig);
    assert_eq!(listed(&rig).len(), 1);
    // Nothing to end.
    rig.ask("note_hold_end", json!({}));
    assert_eq!(
        rig.refused("note_toggle", json!({"trigger": "voz"})),
        "invalid_params"
    );
}

#[test]
fn a_note_with_nothing_in_it_is_not_kept() {
    let (rig, fake) = rig();
    *lock(&fake.seconds) = 0.3;
    let short = take(&rig);
    assert_eq!(short["discarded"], "too_short");
    assert_eq!(short["flash"], "Nada que guardar");
    assert_eq!(short["problem"], Value::Null);

    *lock(&fake.seconds) = 2.0;
    *lock(&fake.loudness) = 0.0;
    let silent = take(&rig);
    assert_eq!(silent["discarded"], "no_signal");
    assert_eq!(silent["problem_kind"], "silent");
    assert_eq!(silent["inputs"], json!([{"id": "mic", "name": "Prueba"}]));

    // The microphone never gave anything.
    *lock(&fake.seconds) = 0.0;
    assert_eq!(take(&rig)["flash"], "Nota vacía");
    assert!(listed(&rig).is_empty());

    rig.ask("note_dismiss_problem", json!({}));
    let after = notes(&rig);
    assert_eq!(
        (&after["problem"], &after["inputs"]),
        (&Value::Null, &Value::Null)
    );
}

#[test]
fn without_a_microphone_it_says_so() {
    let (rig, fake) = rig();
    *lock(&fake.error) = Some(Error::new(NO_MICROPHONE, "No hay ninguno."));
    rig.ask("note_toggle", json!({}));
    until_over(&rig);
    let after = notes(&rig);
    assert_eq!(after["problem_kind"], "no_device");
    assert_eq!(after["flash"], "Sin micrófono");
    assert_eq!(
        after["status"],
        "No se pudo abrir el micrófono: No hay ninguno."
    );
    assert!(listed(&rig).is_empty());
}

#[test]
fn another_input_replaces_the_note_and_stays_in_the_preset() {
    let (rig, fake) = rig();
    *lock(&fake.loudness) = 0.0;
    rig.ask("note_toggle", json!({"trigger": "hotkey"}));
    rig.until("el problema", |state| {
        state.notes["problem_kind"] == "silent"
    });
    let first = notes(&rig)["id"].clone();
    assert_eq!(
        rig.refused("note_use_input", json!({"id": "otro"})),
        "not_found"
    );

    *lock(&fake.loudness) = 0.25;
    rig.ask("note_use_input", json!({"id": "mic"}));
    rig.until("la otra nota", |state| {
        state.notes["input_name"] == "mic" && state.notes["id"] != first
    });
    let now = notes(&rig);
    assert_eq!(
        (&now["phase"], &now["trigger"]),
        (&json!("capturing"), &json!("hotkey"))
    );
    assert_eq!(now["problem"], Value::Null);
    rig.ask("note_stop", json!({}));
    until_over(&rig);
    assert_eq!(listed(&rig).len(), 1);
    assert_eq!(*lock(&fake.opened), [None, Some("mic".to_owned())]);
    assert_eq!(rig.selected()["microphoneDeviceID"], "mic");
}

#[test]
fn a_note_during_a_recording_knows_its_session() {
    let (rig, _fake) = rig();
    rig.record();
    rig.ask("note_toggle", json!({"trigger": "midi"}));
    until_open(&rig);
    assert_eq!(notes(&rig)["flash"], "Nota en la sesión…");
    rig.ask("note_stop", json!({}));
    until_over(&rig);
    let session = rig.engine.view()["recording"]["session_id"]
        .as_str()
        .unwrap()
        .to_lowercase();
    assert_eq!(listed(&rig)[0]["session"], session);
    rig.stop();
}

/// A recording with a note that has its microphone.
fn with_note_of_session() -> (Rig, Arc<Fake>) {
    let (rig, fake) = rig();
    rig.fake.lends_microphone.store(true, SeqCst);
    rig.record();
    rig.ask("note_toggle", json!({"trigger": "hotkey"}));
    eventually("la voz", || {
        !rig.ask("levels", json!({}))["note_db"].is_null()
    });
    assert_eq!(notes(&rig)["input_name"], Value::Null);
    assert_eq!(rig.refused("note_use_input", json!({"id": "mic"})), "busy");
    (rig, fake)
}

#[test]
fn a_note_goes_on_when_the_recording_that_lent_its_microphone_ends() {
    let (rig, fake) = with_note_of_session();
    let id = notes(&rig)["id"].clone();
    rig.ask("recording_stop", json!({}));
    rig.until("el final", devyat_engine::state::State::is_idle);
    let now = notes(&rig);
    assert_eq!(
        (&now["phase"], &now["id"], &now["input_name"]),
        (&json!("capturing"), &id, &json!("Propio"))
    );
    assert_eq!(*lock(&fake.opened), [None::<String>]);
    // The session has its end before the note opens its microphone.
    assert_eq!(lock(&rig.fake.sessions)[0].seals.load(SeqCst), 1);
    // Its microphone would hear it.
    assert!(!rig.cues().contains(&"recording_saved".to_owned()));
    // Another input begins again, and what was said would be lost.
    assert_eq!(rig.refused("note_use_input", json!({"id": "mic"})), "busy");

    rig.ask("note_stop", json!({}));
    until_over(&rig);
    let all = listed(&rig);
    assert_eq!((all.len(), &all[0]["has_audio"]), (1, &json!(true)));
    assert!(all[0]["session"].is_string());
    let seconds = all[0]["seconds"].as_f64().unwrap();
    assert!((3.4..3.7).contains(&seconds), "{seconds}");
    // The next one is like any other.
    rig.ask("note_use_input", json!({"id": "mic"}));
    until_open(&rig);
}

#[test]
fn without_a_microphone_of_its_own_the_note_ends_with_the_recording() {
    let (rig, fake) = with_note_of_session();
    *lock(&fake.error) = Some(Error::new(NO_MICROPHONE, "No hay ninguno."));
    rig.stop();
    rig.until_ended();
    until_over(&rig);
    let after = notes(&rig);
    assert_eq!(
        after["status"],
        "La nota terminó con la grabación: no se pudo abrir el micrófono (No hay ninguno)."
    );
    assert_eq!(after["flash"], "Nota guardada · 0:02");
    assert_eq!(listed(&rig)[0]["has_audio"], true);
}

#[test]
fn closing_ends_the_recording_and_its_note_together() {
    let (rig, fake) = with_note_of_session();
    let rig = rig.again();
    assert_eq!(listed(&rig).len(), 1);
    assert_eq!(listed(&rig)[0]["has_audio"], true);
    assert!(lock(&fake.opened).is_empty());
}

#[test]
fn closing_saves_the_note_that_is_being_taken() {
    let (rig, _fake) = rig();
    rig.ask("note_toggle", json!({}));
    until_open(&rig);
    let rig = rig.again();
    assert_eq!(listed(&rig).len(), 1);
    assert_eq!(listed(&rig)[0]["has_audio"], true);
    rig.engine.shut_down();
    assert_eq!(rig.refused("note_toggle", json!({})), "closing");
}

#[test]
fn a_note_that_a_crash_cut_is_finished_at_the_next_start() {
    let rig = Rig::new();
    let library = rig.engine.view()["library"]["output_directory"]
        .as_str()
        .unwrap()
        .to_owned();
    let store = VoiceNotes::new(
        rig.paths.suite.items.clone(),
        library.into(),
        Trash::for_paths(&rig.paths),
    )
    .unwrap();
    let (id, folder) = store.begin("menu", None).unwrap();
    let mut capture = NoteCapture::create(&folder, RATE, VoiceProcessing::default()).unwrap();
    let tone: Vec<f32> = (0..RATE * 2)
        .map(|frame| (frame as f32 * 0.06).sin() * 0.25)
        .collect();
    capture.write(&tone, 1, RATE).unwrap();
    drop(capture);

    let rig = rig.again();
    assert_eq!(
        notes(&rig)["status"],
        "Se recuperó una nota que quedó a medias."
    );
    let all = listed(&rig);
    assert_eq!(
        (&all[0]["id"], &all[0]["has_audio"]),
        (&json!(id), &json!(true))
    );
}

/// The agent of the suite, that hears every note at once.
#[derive(Default)]
struct Hears {
    has_model: AtomicBool,
    root: PathBuf,
    asked: Mutex<Vec<(String, Value)>>,
}

impl Agent for Hears {
    fn call(&self, method: &str, params: Value) -> std::result::Result<Value, AgentError> {
        lock(&self.asked).push((method.to_owned(), params));
        let state = if self.has_model.load(SeqCst) {
            "installed"
        } else {
            "missing"
        };
        match method {
            "model_local_state" => Ok(json!({"models": [{
                "id": "turbo", "task": "asr", "title": "Whisper", "default": true, "supported": true,
                "state": state, "download_bytes": 574, "progress_id": null,
            }]})),
            "model_install" => {
                self.has_model.store(true, SeqCst);
                Ok(json!({"progress_id": "devyat-modelo-turbo", "model": "turbo"}))
            }
            "action_progress" => Ok(json!({"state": "complete"})),
            "transcribe_result" => {
                let document = nu9ve_json::canonical(&json!({
                    "contract": "nu9ve-transcript/1", "duration": 2.0, "segments": [], "language": "es",
                    "text": "Tarea: cambiar la toma",
                    "words": [{"word": "Tarea: cambiar la toma", "start": 0.0, "end": 1.0}],
                }));
                let path = self.root.join("resultado.json");
                std::fs::write(&path, &document).unwrap();
                Ok(json!({
                    "path": path.to_string_lossy(), "bytes": document.len(),
                    "sha256": nu9ve_json::sha256_hex(&document),
                }))
            }
            _ => panic!("{method}"),
        }
    }
}

#[test]
fn a_note_gets_its_text_once_there_is_a_model_and_not_before() {
    let (rig, _fake) = rig();
    let voice = tempfile::tempdir().unwrap();
    let agent = Arc::new(Hears {
        root: voice.path().to_owned(),
        ..Hears::default()
    });
    speech::start(&rig.engine, agent.clone());
    rig.until("el modelo que falta", |state| {
        state.notes["speech"]["state"] == "missing"
    });
    let shown = notes(&rig);
    assert_eq!(shown["transcription"], "unavailable");
    assert_eq!(shown["speech"]["models"][0]["download_bytes"], 574);
    take(&rig);
    let note = &listed(&rig)[0];
    assert_eq!(
        (&note["text"], &note["transcribed"]),
        (&Value::Null, &json!(false))
    );
    // Nothing is downloaded until the person asks.
    let was_asked = |method: &str| lock(&agent.asked).iter().any(|(each, _)| each == method);
    assert!(!was_asked("model_install") && !was_asked("transcribe_result"));
    assert_eq!(
        rig.refused("speech_install", json!({"model": "otro"})),
        "not_found"
    );

    rig.ask("speech_install", json!({"model": "turbo"}));
    eventually("el texto de la que esperaba", || {
        listed(&rig)[0]["text"] == "Tarea: cambiar la toma"
    });
    // It is sorted after its text is kept.
    eventually("su clasificación", || listed(&rig)[0]["topic"] == "tarea");
    assert_eq!(listed(&rig)[0]["transcribed"], true);
    rig.until("su aviso", |state| {
        state.notes["status"] == "«Tarea: cambiar la toma»"
    });
    assert_eq!(notes(&rig)["transcription"], "after_saving");
}

/// By hand, with an agent of QA that has a model to install: `DEVYAT_TEST_ENGINES` is its folder of engines.
#[test]
#[ignore = "needs a running agent of the suite"]
fn the_real_agent_installs_its_model_and_hears_a_note() {
    let engines = PathBuf::from(std::env::var_os("DEVYAT_TEST_ENGINES").unwrap());
    let (rig, _fake) = rig();
    speech::start(&rig.engine, Arc::new(Registry { engines }));
    rig.until("el modelo que falta", |state| {
        state.notes["speech"]["state"] == "missing"
    });
    take(&rig);
    let model = notes(&rig)["speech"]["models"][0].clone();
    println!("{model}");
    assert_eq!(listed(&rig)[0]["transcribed"], false);
    rig.ask("speech_install", json!({"model": model["id"]}));
    rig.until("el modelo", |state| {
        state.notes["speech"]["state"] == "ready"
    });
    eventually("el texto", || listed(&rig)[0]["transcribed"] == true);
    println!("{}", listed(&rig)[0]);
}

#[test]
fn a_note_of_a_recording_waits_for_its_end() {
    let (rig, _fake) = rig();
    let voice = tempfile::tempdir().unwrap();
    let agent = Arc::new(Hears {
        root: voice.path().to_owned(),
        has_model: true.into(),
        ..Hears::default()
    });
    speech::start(&rig.engine, agent);
    rig.until("el modelo", |state| {
        state.notes["transcription"] == "after_saving"
    });
    rig.record();
    take(&rig);
    assert_eq!(
        notes(&rig)["status"],
        "Nota guardada. Su texto llega cuando termine la grabación."
    );
    assert_eq!(listed(&rig)[0]["text"], Value::Null);
    rig.stop();
    rig.until_ended();
    eventually("su texto", || listed(&rig)[0]["text"].is_string());
}

#[test]
fn notes_are_deleted_sorted_and_heard_in_a_language() {
    let (rig, _fake) = rig();
    take(&rig);
    let note = listed(&rig).remove(0);
    let folder = PathBuf::from(note["bundle"].as_str().unwrap());
    rig.ask("note_delete", json!({"id": note["id"]}));
    assert!(listed(&rig).is_empty() && !folder.exists());
    assert_eq!(
        rig.refused("note_delete", json!({"id": note["id"]})),
        "not_found"
    );

    rig.ask(
        "note_create",
        json!({"text": "Tarea: la marca del cliente"}),
    );
    assert_eq!(rig.ask("notes_classify", json!({}))["classified"], 1);
    assert_eq!(rig.ask("notes_classify", json!({}))["classified"], 0);
    assert_eq!(notes(&rig)["status"], "Ninguna nota cambió de etiquetas.");
    let topics = json!({"key": "notes_topics", "value": ["Cliente = la marca"]});
    rig.ask("settings_set", topics);
    assert_eq!(rig.ask("notes_classify", json!({}))["classified"], 1);
    assert_eq!(listed(&rig)[0]["topic_title"], "Cliente");

    rig.ask("notes_language_set", json!({"value": "en"}));
    assert_eq!(notes(&rig)["language"], "en");
    assert_eq!(notes(&rig)["language_is_own"], true);
    assert_eq!(
        rig.refused("notes_language_set", json!({"value": "inglés"})),
        "invalid_language"
    );
    rig.ask("notes_language_set", json!({"value": null}));
    assert_eq!(notes(&rig)["language"], "es");
    assert_eq!(notes(&rig)["language_is_own"], false);
    assert_eq!(notes(&rig)["language_origin"], "de la suite");
    assert!(rig.ask("notes_vocabulary", json!({}))["apps"].is_array());
}

#[test]
fn what_an_assistant_wrote_can_be_undone_once() {
    let (rig, _fake) = rig();
    assert_eq!(notes(&rig)["list_changes"], 0);
    rig.ask(
        "mcp_call",
        json!({"tool": "note_create", "arguments": {"text": "Hola"}, "agent": "Claude",
               "grant": "edit"}),
    );
    // The interface is told, though the list is not in the state.
    assert_eq!(notes(&rig)["list_changes"], 1);
    let changes = |rig: &Rig| rig.ask("agent_changes_recent", json!({}))["changes"].clone();
    let change = changes(&rig)[0].clone();
    assert_eq!(
        (&change["client"], &change["tool"]),
        (&json!("Claude"), &json!("note_create"))
    );
    assert_eq!(
        (&change["can_undo"], &change["undone"]),
        (&json!(true), &json!(false))
    );

    rig.ask("agent_change_undo", json!({"id": change["id"]}));
    assert!(listed(&rig).is_empty());
    let after = changes(&rig);
    assert_eq!(after[0]["client"], "Tú, desde devyat");
    assert_eq!(
        (&after[1]["undone"], &after[1]["can_undo"]),
        (&json!(true), &json!(false))
    );
    assert_eq!(
        rig.refused("agent_change_undo", json!({"id": change["id"]})),
        "already_undone"
    );
}
