//! The state machine of a recording: the rules of `AppModel.swift`, with a capture that is not one.
#![cfg(windows)]

mod common;

use common::{Fake, PATIENCE, Rig, eventually, lock, options, qa_paths, quick};
use devyat_capture::recorder::RecorderEvent;
use devyat_engine::app::{Engine, Timing};
use devyat_engine::devices::Session;
use devyat_engine::follower::Follower;
use devyat_engine::state::Phase;
use devyat_scene::Source;
use devyat_session::Error;
use serde_json::{Value, json};
use std::sync::atomic::Ordering::SeqCst;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Under two gigabytes.
const LITTLE: i64 = 1 << 30;

fn count_down(rig: &Rig) {
    rig.preset(|preset| preset["countdownSeconds"] = json!(3));
}

fn toggle(rig: &Rig) {
    rig.ask("recording_toggle", json!({"source": "keyboard"}));
}

#[test]
fn a_recording_goes_through_its_phases_and_is_saved() {
    let rig = Rig::new();
    count_down(&rig);
    rig.fake.starting.close();
    rig.ask("recording_start", json!({}));
    rig.until_phase(Phase::Preparing);
    let signal = rig.signal();
    assert_eq!(signal["state"], "preparing");
    assert_eq!(
        signal["captures"],
        json!(["screen", "system_audio", "microphone"])
    );

    rig.fake.starting.open();
    rig.until_phase(Phase::Recording);
    let session = rig.fake.session();
    session.say(RecorderEvent::MicrophoneReceived);
    session.say(RecorderEvent::Issue("Un aviso.".to_owned()));
    rig.until("el tiempo", |state| state.recording.elapsed_s > 0.0);
    let recording = rig.engine.view()["recording"].clone();
    assert_eq!(recording["session_id"], json!(session.session_id()));
    assert_eq!(recording["issues"], json!(["Un aviso."]));
    assert_eq!(recording["microphone_received"], true);
    assert_eq!(recording["system_audio_received"], false);
    assert_eq!(recording["screen"]["width"], 1920);
    assert!(recording["epoch_us"].as_i64().unwrap() > 1_700_000_000_000_000);
    let signal = rig.signal();
    assert_eq!(signal["state"], "recording");
    assert_eq!(signal["captures"], json!(["screen", "microphone"]));
    assert_eq!(signal["epoch"]["clock"], "qpc");
    let levels = rig.ask("levels", json!({}));
    assert_eq!(levels["microphone_db"], -20.0);
    assert_eq!(levels["monitor"]["microphone_db"], Value::Null);

    rig.fake.stopping.close();
    let trim = json!({"x": 1800, "y": 1040, "width": 24, "height": 24});
    rig.ask("recording_stop", json!({"trim": trim}));
    rig.until_phase(Phase::Stopping);
    // A second press joins the first one.
    rig.ask("recording_stop", json!({}));
    toggle(&rig);
    rig.fake.stopping.open();
    rig.until_ended();
    let trims = lock(&session.trims).clone();
    assert_eq!(trims.len(), 1);
    assert_eq!(trims[0].unwrap().x, 1800);

    let view = rig.engine.view();
    assert_eq!(view["message"]["error"], Value::Null);
    assert_eq!(view["last_session"]["completed"], true);
    assert_eq!(view["unfinished"], json!([]));
    assert_eq!(rig.signal(), Value::Null);
    assert_eq!(rig.cues(), ["recording_starts", "recording_saved"]);
    let saved = &rig.events("saved")[0];
    assert_eq!(saved["path"], view["last_session"]["path"]);
    assert_eq!(saved["failed"], false);
    assert_eq!(saved["reveal"], false);
    assert_eq!(saved["detail"], "1:05 · Pantalla");
    // It is on disk before the phase says it is over.
    assert_eq!(rig.saved_library()["lastSessionPath"], saved["path"]);
}

#[test]
fn a_countdown_that_is_cancelled_opens_nothing() {
    let timing = Timing {
        second: PATIENCE,
        ..quick()
    };
    let rig = Rig::with(timing);
    count_down(&rig);
    let cancels = [
        ("recording_cancel_countdown", json!({})),
        ("recording_stop", json!({})),
        ("recording_toggle", json!({"source": "menu"})),
    ];
    for (method, params) in cancels {
        rig.ask("recording_start", json!({}));
        rig.until("la cuenta", |state| state.recording.countdown == 3);
        assert_eq!(rig.signal()["state"], "preparing");
        rig.ask(method, params);
        assert_eq!(rig.engine.phase(), Phase::Idle, "{method}");
        assert_eq!(rig.signal(), Value::Null);
    }
    assert!(lock(&rig.fake.started).is_empty());
    let pair = ["recording_starts", "countdown_cancelled"];
    assert_eq!(rig.cues(), pair.repeat(3));
    // With nothing to cancel it is not an error.
    rig.ask("recording_cancel_countdown", json!({}));
}

#[test]
fn a_shortcut_does_what_the_phase_asks_for() {
    let rig = Rig::new();
    rig.fake.starting.close();
    toggle(&rig);
    // A press while the sources open is not kept for later.
    toggle(&rig);
    assert_eq!(rig.refused("recording_start", json!({})), "busy");
    rig.fake.starting.open();
    rig.until_phase(Phase::Recording);
    toggle(&rig);
    rig.until_ended();
    assert_eq!(lock(&rig.fake.started).len(), 1);
    assert_eq!(rig.engine.view()["message"]["error"], Value::Null);
}

#[test]
fn with_little_space_it_asks_first() {
    let rig = Rig::new();
    rig.fake.free_bytes.store(LITTLE, SeqCst);
    let failure = rig.call("recording_start", json!({})).unwrap_err();
    assert_eq!(failure.code, "low_space");
    assert_eq!(failure.details["available_bytes"], LITTLE);
    assert!(failure.details["estimated_minutes"].is_i64());
    assert_eq!(rig.engine.view()["library"]["space"]["is_low"], true);
    assert!(lock(&rig.fake.started).is_empty());

    rig.ask("recording_start", json!({"low_space_confirmed": true}));
    rig.until_phase(Phase::Recording);
    rig.stop();
}

#[test]
fn with_little_space_a_second_press_of_the_shortcut_records() {
    let rig = Rig::new();
    rig.fake.free_bytes.store(LITTLE, SeqCst);
    toggle(&rig);
    let view = rig.engine.view();
    assert_eq!(view["recording"]["phase"], "idle");
    assert_eq!(view["recording"]["confirming_low_space"], true);
    let notice = view["message"]["notice"].as_str().unwrap();
    assert!(notice.contains("Pulsa otra vez"), "{notice}");
    toggle(&rig);
    rig.until_phase(Phase::Recording);
    rig.stop();
}

#[test]
fn a_second_press_that_does_not_come_is_forgotten() {
    let timing = Timing {
        low_space: Duration::from_millis(30),
        ..quick()
    };
    let rig = Rig::with(timing);
    rig.fake.free_bytes.store(LITTLE, SeqCst);
    toggle(&rig);
    rig.until("el olvido", |state| state.recording.confirming.is_none());
    assert_eq!(rig.engine.view()["message"]["notice"], Value::Null);
}

#[test]
fn a_capture_that_does_not_start_leaves_it_at_rest() {
    let rig = Rig::new();
    *lock(&rig.fake.start_error) = Some(Error::new("no_display", "No hay pantalla."));
    rig.ask("recording_start", json!({}));
    rig.until("el error", |state| state.is_idle() && state.error.is_some());
    assert_eq!(rig.engine.view()["message"]["error"], "No hay pantalla.");
    eventually("la señal", || rig.signal().is_null());
    assert!(rig.events("saved").is_empty());
    // And it can start again.
    rig.record();
    rig.stop();
}

#[test]
fn what_would_stop_it_is_said_before_the_countdown() {
    let rig = Rig::new();
    let toggle = |code: &str| {
        rig.ask("recording_toggle", json!({"source": "panel"}));
        let message = rig.engine.view()["message"].clone();
        assert_eq!(message["obstacle"], code, "{message}");
        assert!(message["error"].is_string());
        assert_eq!(rig.refused("recording_start", json!({})), code);
    };
    rig.preset(|preset| preset["microphoneEnabled"] = json!(true));
    rig.fake.blocks_microphone.store(true, SeqCst);
    toggle("microphone_blocked");
    rig.fake.blocks_microphone.store(false, SeqCst);
    lock(&rig.fake.microphones).clear();
    toggle("no_microphone");
    *lock(&rig.fake.microphones) = vec!["mic"];
    rig.preset(|preset| preset["microphoneDeviceID"] = json!("otro"));
    toggle("microphone_missing");
    rig.preset(|preset| preset["captureMode"] = json!("window"));
    toggle("source_missing");
    // The change that may be the fix takes the message away.
    rig.preset(|preset| {
        preset["captureMode"] = json!("display");
        preset["microphoneEnabled"] = json!(false);
    });
    let message = rig.engine.view()["message"].clone();
    assert_eq!(message["error"], Value::Null);
    assert_eq!(message["obstacle"], Value::Null);
    assert!(rig.cues().is_empty());
    rig.fake.blocks_microphone.store(true, SeqCst);
    rig.record();
    rig.stop();
}

#[test]
fn a_microphone_that_goes_during_the_countdown_has_its_fix_too() {
    let rig = Rig::new();
    *lock(&rig.fake.start_error) = Some(Error::new("no_microphone", "No hay micrófono."));
    rig.ask("recording_start", json!({}));
    rig.until("el error", |state| state.is_idle() && state.error.is_some());
    assert_eq!(rig.engine.view()["message"]["obstacle"], "no_microphone");
}

#[test]
fn a_capture_that_fails_is_closed_and_told() {
    let rig = Rig::new();
    rig.record();
    let failure = Error::new("gone", "La ventana se cerró.");
    rig.fake.session().say(RecorderEvent::Failed(failure));
    rig.until_ended();
    let view = rig.engine.view();
    assert_eq!(view["message"]["error"], "La ventana se cerró.");
    assert_eq!(view["last_session"]["completed"], false);
    assert_eq!(view["unfinished"], json!([view["last_session"]["path"]]));
    let saved = &rig.events("saved")[0];
    assert_eq!(saved["failed"], true);
    assert_eq!(saved["detail"], "La ventana se cerró.");
    assert_eq!(rig.cues(), ["recording_starts", "recording_failed"]);
}

#[test]
fn a_capture_that_fails_while_it_opens_is_not_lost() {
    let rig = Rig::new();
    rig.fake.breaks_at_once.store(true, SeqCst);
    rig.ask("recording_start", json!({}));
    rig.until_ended();
    assert_eq!(rig.engine.view()["message"]["error"], "La pantalla se fue.");
    assert_eq!(rig.events("saved")[0]["failed"], true);
}

#[test]
fn a_session_that_does_not_close_says_what_is_left() {
    let rig = Rig::new();
    rig.record();
    *lock(&rig.fake.stop_error) = Some(Error::new("storage", "El disco se fue."));
    rig.stop();
    let view = rig.engine.view();
    let error = view["message"]["error"].as_str().unwrap();
    assert!(error.contains("archivos parciales") && error.ends_with("El disco se fue."));
    assert_eq!(view["unfinished"].as_array().unwrap().len(), 1);
    assert!(rig.events("saved").is_empty());
    assert_eq!(rig.cues(), ["recording_starts", "recording_failed"]);
}

#[test]
fn what_a_whole_session_could_not_make_is_a_warning() {
    let rig = Rig::new();
    rig.record();
    *lock(&rig.fake.problem) = Some("No se generó el archivo de voz.".to_owned());
    rig.stop();
    let view = rig.engine.view();
    assert_eq!(view["message"]["error"], Value::Null);
    assert_eq!(
        view["last_session"]["summary"]["warnings"],
        json!(["No se generó el archivo de voz."])
    );
    assert_eq!(rig.events("saved")[0]["failed"], false);
}

#[test]
fn markers_and_the_guide_go_in_the_session() {
    let rig = Rig::new();
    let marker = json!({"source": "panel"});
    assert_eq!(rig.refused("marker_add", marker.clone()), "not_recording");
    rig.record();
    rig.ask("marker_add", marker);
    rig.ask("marker_add", json!({"source": "midi", "control": "pad-1"}));
    let guide = rig.engine.view()["settings"]["camera_guide"].clone();
    rig.ask("camera_guide_set", json!({"guide": guide}));
    // The same one again says nothing.
    rig.ask(
        "camera_guide_set",
        json!({"guide": guide, "settled_ms_ago": 300}),
    );
    let mut moved = guide.clone();
    moved["corner"] = json!("bottom_left");
    rig.ask(
        "camera_guide_set",
        json!({"guide": moved, "settled_ms_ago": 300}),
    );
    let session = rig.fake.session();
    let expected = [
        ("marker", Source::Panel),
        ("marker", Source::Midi),
        ("pip_layout", Source::Recording),
        ("pip_layout", Source::Overlay),
    ];
    assert_eq!(
        session.lines(),
        expected.map(|(kind, source)| (kind.to_owned(), source))
    );
    assert_eq!(rig.engine.view()["recording"]["markers"], 2);
    assert_eq!(rig.engine.view()["settings"]["camera_guide"], moved);
    rig.stop();
    let view = rig.engine.view();
    let files = view["last_session"]["summary"]["files"].as_array().unwrap();
    let markers = files.iter().find(|file| file["kind"] == "scene").unwrap();
    assert_eq!(markers["title"], "2 marcadores");
    // What was saved is not a notice: the summary has it.
    assert_eq!(view["message"]["notice"], Value::Null);
}

#[test]
fn sounds_that_would_be_recorded_wait_for_the_end() {
    let rig = Rig::new();
    let marker = json!({"source": "panel"});
    rig.record();
    rig.ask("marker_add", marker.clone());
    rig.stop();
    assert_eq!(
        rig.cues(),
        ["recording_starts", "marker", "recording_saved"]
    );

    let rig = Rig::new();
    rig.ask(
        "settings_set",
        json!({"key": "sounds_while_recording", "value": "quiet_interface"}),
    );
    rig.record();
    rig.ask("marker_add", marker.clone());
    rig.stop();
    assert_eq!(rig.cues(), ["recording_starts", "recording_saved"]);

    // Windows leaves one app out, and it is not devyat.
    let rig = Rig::new();
    rig.preset(|preset| {
        preset["systemAudioScope"] = json!("excludeApps");
        preset["systemAudioBundleIDs"] = json!(["spotify.exe"]);
    });
    rig.record();
    rig.ask("marker_add", marker);
    rig.stop();
    assert_eq!(rig.cues(), ["recording_starts", "recording_saved"]);
}

#[test]
fn the_project_is_the_sessions_and_the_next_one_starts_without() {
    let rig = Rig::new();
    let incomplete = json!({"name": "Café", "country": ""});
    rig.ask("project_set", incomplete);
    assert_eq!(rig.refused("recording_start", json!({})), "invalid_project");
    rig.ask("project_set", json!({"name": "Café", "country": "Perú"}));
    rig.record();
    rig.stop();
    let options = lock(&rig.fake.started)[0].clone();
    assert_eq!(options.project.unwrap().name, "Café");
    let view = rig.engine.view();
    let project = json!({"name": "Café", "country": "Perú"});
    assert_eq!(view["last_session"]["project"], project);
    assert_eq!(view["project"]["name"], "");
    assert_eq!(view["project"]["country"], "Perú");
    assert_eq!(view["project"]["last"], project);
    assert_eq!(view["project"]["suggestions"], json!(["Café"]));
    let pointer = std::fs::read(rig.paths.library_pointer()).unwrap();
    assert!(String::from_utf8(pointer).unwrap().contains("Café"));
}

#[test]
fn a_project_typed_while_it_records_is_its_own() {
    let rig = Rig::new();
    rig.record();
    rig.ask("project_set", json!({"name": "Mar", "country": "Chile"}));
    rig.stop();
    let view = rig.engine.view();
    let project = json!({"name": "Mar", "country": "Chile"});
    assert_eq!(view["last_session"]["project"], project);
    assert_eq!(view["project"]["name"], "");
    assert_eq!(view["project"]["last"], project);
}

#[test]
fn a_project_without_country_when_it_stops_is_left_out_and_said() {
    let rig = Rig::new();
    rig.record();
    rig.ask("project_set", json!({"name": "Mar", "country": ""}));
    rig.stop();
    let view = rig.engine.view();
    assert_eq!(view["last_session"]["project"], Value::Null);
    let notice = view["message"]["notice"].as_str().unwrap();
    assert!(notice.contains("sin proyecto"), "{notice}");
}

#[test]
fn the_session_keeps_the_id_that_the_signal_gave_while_it_opened() {
    let rig = Rig::new();
    rig.fake.starting.close();
    rig.ask("recording_start", json!({}));
    rig.until_phase(Phase::Preparing);
    let mut announced = Value::Null;
    eventually("la señal", || {
        announced = rig.signal();
        announced["state"] == "preparing"
    });
    rig.fake.starting.open();
    rig.until_phase(Phase::Recording);
    let session = rig.engine.view()["recording"]["session_id"].clone();
    assert!(
        session
            .as_str()
            .unwrap()
            .eq_ignore_ascii_case(announced["session_id"].as_str().unwrap())
    );
    rig.stop();
}

#[test]
fn what_a_recording_would_not_see_waits() {
    let rig = Rig::new();
    rig.record();
    let output = json!({"path": rig.root.path()});
    assert_eq!(rig.refused("library_set_output", output), "busy");
    assert_eq!(rig.refused("preset_duplicate", json!({})), "busy");
    assert_eq!(rig.refused("preset_remove", json!({})), "busy");
    assert_eq!(rig.refused("preview", json!({})), "busy");
    // Its own session does not look like one that was cut.
    rig.ask("recovery_refresh", json!({}));
    assert_eq!(rig.engine.view()["unfinished"], json!([]));
    rig.stop();
}

#[test]
fn closing_saves_what_there_is() {
    let rig = Rig::new();
    rig.record();
    rig.engine.shut_down();
    assert_eq!(rig.engine.phase(), Phase::Idle);
    assert_eq!(rig.engine.view()["last_session"]["completed"], true);
    assert_eq!(rig.signal(), Value::Null);
    assert_eq!(rig.refused("recording_start", json!({})), "closing");
}

#[test]
fn closing_while_it_opens_saves_too() {
    let rig = Rig::new();
    rig.fake.starting.close();
    rig.ask("recording_start", json!({}));
    rig.until_phase(Phase::Preparing);
    let engine = Arc::clone(&rig.engine);
    let closing = std::thread::spawn(move || engine.shut_down());
    rig.until("el cierre", |state| state.is_closing);
    rig.fake.starting.open();
    closing.join().unwrap();
    assert_eq!(rig.engine.view()["last_session"]["completed"], true);
}

#[test]
fn a_signal_that_cannot_be_written_does_not_stop_it() {
    let root = tempfile::tempdir().unwrap();
    let paths = qa_paths(root.path());
    // A file where the folder goes.
    let folder = paths.suite.recording.clone().unwrap();
    std::fs::create_dir_all(folder.parent().unwrap()).unwrap();
    std::fs::write(&folder, "").unwrap();
    let rig = Rig::at(root, quick());
    rig.record();
    let issues = rig.engine.view()["recording"]["issues"].clone();
    assert!(
        issues[0]
            .as_str()
            .unwrap()
            .starts_with("Señal de grabación"),
        "{issues}"
    );
    rig.stop();
    assert_eq!(rig.events("saved")[0]["failed"], false);
}

#[test]
fn what_a_crash_left_is_found_at_the_start() {
    let root = tempfile::tempdir().unwrap();
    let paths = qa_paths(root.path());
    let left = paths.default_library.join("2026.recording.devyat");
    std::fs::create_dir_all(&left).unwrap();
    let fake = Fake::new();
    let engine = fake.open(options(&paths, quick())).unwrap();
    // The first answer does not wait for the disks.
    assert_eq!(engine.view()["unfinished"], json!([]));
    engine.settle();
    assert_eq!(engine.view()["unfinished"], json!([left]));
}

#[derive(Default)]
struct Diary(Mutex<Vec<&'static str>>);

impl Follower for Diary {
    fn started(&self, engine: &Arc<Engine>, _: &Arc<dyn Session>) {
        // Someone may have stopped it already; the end is told after this returns.
        assert!(matches!(engine.phase(), Phase::Recording | Phase::Stopping));
        lock(&self.0).push("started");
    }

    fn ending(&self, _: &Arc<Engine>, _: &Arc<dyn Session>) {
        lock(&self.0).push("ending");
    }

    fn ended(&self, engine: &Arc<Engine>) {
        assert_eq!(engine.phase(), Phase::Idle);
        lock(&self.0).push("ended");
    }
}

#[test]
fn who_follows_a_recording_hears_its_three_moments() {
    let rig = Rig::new();
    let diary = Arc::new(Diary::default());
    rig.engine.follow(Arc::clone(&diary) as Arc<dyn Follower>);
    rig.record();
    rig.stop();
    eventually("el final", || lock(&diary.0).len() == 3);
    assert_eq!(*lock(&diary.0), ["started", "ending", "ended"]);
}
