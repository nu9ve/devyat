//! The state by long wait, and each method: what it changes, what it refuses and what stays on disk.
#![cfg(windows)]

mod common;

use common::{Fake, PATIENCE, Rig, eventually, lock, options, qa_paths, quick};
use devyat_engine::dispatch::{methods, respond};
use devyat_engine::scene;
use devyat_engine::state::Phase;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

#[test]
fn the_state_has_every_key_from_the_first_answer() {
    let rig = Rig::new();
    let state = rig.ask("state", json!({}));
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort_unstable();
        keys
    };
    let sorted = |text: &str| {
        let mut keys: Vec<_> = text.split_whitespace().map(str::to_owned).collect();
        keys.sort_unstable();
        keys
    };
    let contract = [
        (
            "",
            "revision recording library project last_session unfinished message monitor notes scene \
             controller lights settings events",
        ),
        (
            "recording",
            "phase countdown elapsed_s epoch_us session_id session_path markers issues \
             confirming_low_space confirming_source screen microphone_received system_audio_received \
             wants_quiet hears_devyat",
        ),
        (
            "library",
            "presets selected_preset_id output_directory output_display reveal_after_recording \
             available problem space",
        ),
        ("project", "name country preview last suggestions"),
        ("message", "error obstacle notice"),
        (
            "monitor",
            "running listening notes testing test_result suggested_gain_db",
        ),
        (
            "notes",
            "phase id mode trigger started_ms_ago live_text problem problem_kind inputs flash status \
             discarded input_name language language_origin language_is_own language_problems \
             transcription speech list_changes",
        ),
        (
            "scene",
            "id scenes window_open pip corner camera_on problems camera layer mirror can_edit",
        ),
        (
            "controller",
            "enabled mode port profile learning problem lights suite_linked has_page has_feedback \
             last_message can_learn sources",
        ),
        ("lights", "available on_air_look problem pairing revision"),
    ];
    for (part, expected) in contract {
        let value = if part.is_empty() {
            &state
        } else {
            &state[part]
        };
        assert_eq!(keys(value), sorted(expected), "{part}");
    }
    assert_eq!(state["library"]["output_display"], r"~\Videos\devyat");
    assert_eq!(state["library"]["presets"].as_array().unwrap().len(), 3);
}

#[test]
fn a_state_waits_for_the_next_change() {
    let rig = Rig::new();
    let now = rig.ask("state", json!({}))["revision"].clone();
    let same = rig.ask("state", json!({"since": now, "wait_ms": 20}));
    assert_eq!(same, json!({"revision": now, "unchanged": true}));

    std::thread::scope(|scope| {
        let waiting = scope.spawn(|| rig.ask("state", json!({"since": now, "wait_ms": 20_000})));
        std::thread::sleep(Duration::from_millis(30));
        rig.ask("project_set", json!({"name": "Mar", "country": ""}));
        let state = waiting.join().unwrap();
        assert_eq!(state["project"]["name"], "Mar");
        assert!(state["revision"].as_u64() > now.as_u64());
    });
    // The revision of another engine is not one to wait for.
    let started = Instant::now();
    let other = rig.ask("state", json!({"since": 1_000_000, "wait_ms": 20_000}));
    assert!(other["recording"].is_object());
    assert!(started.elapsed() < PATIENCE / 2);
}

#[test]
fn closing_releases_who_waits() {
    let rig = Rig::new();
    let now = rig.engine.shared.revision();
    let started = Instant::now();
    std::thread::scope(|scope| {
        let wait = json!({"since": now, "wait_ms": 20_000});
        let waiting = scope.spawn(|| rig.ask("state", wait));
        rig.engine.shared.release();
        assert_eq!(waiting.join().unwrap()["unchanged"], true);
    });
    assert!(started.elapsed() < PATIENCE / 2);
}

#[test]
fn only_the_last_32_events_are_kept() {
    let rig = Rig::new();
    rig.engine.shared.update(|state| {
        for index in 0..40 {
            state.emit("flash", json!({"index": index}));
        }
    });
    let events = rig.events("flash");
    assert_eq!(events.len(), 32);
    assert_eq!(events[0]["index"], 8);
    assert_eq!(
        (&events[0]["seq"], &events[31]["seq"]),
        (&json!(9), &json!(40))
    );
}

#[test]
fn bad_parameters_are_told_and_change_nothing() {
    let rig = Rig::new();
    let revision = rig.engine.shared.revision();
    let cases = [
        ("state", json!({"since": "ayer"})),
        ("state", json!({"wait_ms": -1})),
        ("recording_start", json!({"low_space_confirmed": "sí"})),
        ("recording_stop", json!({"trim": {"x": 1}})),
        ("recording_toggle", json!({"source": "recording"})),
        ("recording_toggle", json!({"source": 3})),
        ("marker_add", json!({"source": "teléfono"})),
        ("marker_add", json!({"source": "midi", "control": 4})),
        ("camera_guide_set", json!({})),
        ("camera_guide_set", json!({"guide": 5})),
        (
            "camera_guide_set",
            json!({"guide": {}, "settled_ms_ago": -4}),
        ),
        ("hotkeys_set", json!({"keys": [{"code": "9"}]})),
        ("sources", json!({"mode": "todo"})),
        ("sources", json!({})),
        ("preset_update", json!({"preset": {"name": "Sin nada"}})),
        ("preset_select", json!({"id": "uno"})),
        ("library_set_output", json!({"path": "relativa"})),
        ("library_set_output", json!({})),
        ("library_set_reveal", json!({"on": 1})),
        ("project_set", json!({"name": "Mar"})),
        ("settings_set", json!({"key": "overlay"})),
        ("message_dismiss", json!({"which": "todo"})),
        ("monitor_listen", json!({})),
    ];
    for (method, params) in cases {
        let failure = rig.call(method, params.clone()).unwrap_err();
        assert_eq!(failure.code, "invalid_params", "{method} {params}");
        assert!(!failure.message.is_empty());
    }
    let view = rig.engine.view();
    assert_eq!(view["recording"]["phase"], "idle");
    assert_eq!(view["project"]["name"], "");
    assert_eq!(view["message"]["error"], Value::Null);
    // `message_dismiss` looks at the state to refuse.
    assert!(rig.engine.shared.revision() <= revision + 1);
    assert_eq!(
        rig.refused("settings_set", json!({"key": "otro", "value": 1})),
        "unknown_setting"
    );
    let overlay = json!({"key": "overlay", "value": "mapa"});
    assert_eq!(rig.refused("settings_set", overlay), "invalid_setting");
    assert_eq!(rig.refused("no_such_method", json!({})), "unknown_method");
}

#[test]
fn without_a_stage_the_scene_says_so() {
    let rig = Rig::new();
    for method in scene::METHODS {
        assert!(methods().contains(method));
    }
    for method in ["scene_window", "scene_cameras", "scene_preview"] {
        let failure = rig.call(method, json!({"open": true})).unwrap_err();
        assert_eq!(failure.code, "not_available", "{method}");
        assert!(failure.message.contains("todavía no está"));
    }
}

#[test]
fn an_error_carries_its_details_in_the_envelope() {
    let rig = Rig::new();
    rig.fake.free_bytes.store(1 << 30, SeqCst);
    let request = br#"{"id": 4, "method": "recording_start"}"#;
    let answer: Value = serde_json::from_slice(&respond(&rig.engine, request)).unwrap();
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["error"]["code"], "low_space");
    assert_eq!(answer["error"]["available_bytes"], 1 << 30);
    let request = br#"{"id": 5, "method": "engine_info"}"#;
    let answer: Value = serde_json::from_slice(&respond(&rig.engine, request)).unwrap();
    assert_eq!(answer["data"]["protocol"], "devyat-engine/1");
}

#[test]
fn presets_are_chosen_copied_changed_and_removed() {
    let rig = Rig::new();
    let library = rig.engine.view()["library"].clone();
    let second = library["presets"][1]["id"].clone();
    rig.ask("preset_select", json!({"id": second}));
    rig.ask("preset_duplicate", json!({}));
    let copy = rig.selected();
    let name = library["presets"][1]["name"].as_str().unwrap();
    assert_eq!(copy["name"], format!("{name} copia"));
    assert_ne!(copy["id"], second);
    rig.preset(|preset| preset["framesPerSecond"] = json!(60));
    assert_eq!(rig.selected()["framesPerSecond"], 60);

    let mut unknown = copy.clone();
    unknown["id"] = json!("00000000-0000-4000-8000-000000000000");
    let unknown = json!({"preset": unknown});
    assert_eq!(rig.refused("preset_update", unknown), "not_found");
    let mut broken = copy;
    broken["framesPerSecond"] = json!(7);
    let broken = json!({"preset": broken});
    assert_eq!(rig.refused("preset_update", broken), "invalid_preset");

    for _ in 0..3 {
        rig.ask("preset_remove", json!({}));
    }
    assert_eq!(rig.refused("preset_remove", json!({})), "last_preset");
    // It is saved soon, and it is there again.
    let left = rig.selected()["id"].clone();
    eventually("el guardado", || {
        rig.saved_library()["selectedPresetID"] == left
    });
    let rig = rig.again();
    assert_eq!(rig.selected()["id"], left);
}

#[test]
fn closing_does_not_lose_the_last_change() {
    let mut timing = quick();
    timing.save = PATIENCE;
    let rig = Rig::with(timing);
    rig.ask("project_set", json!({"name": "Mar", "country": "Chile"}));
    rig.ask("library_set_reveal", json!({"on": true}));
    let rig = rig.again();
    let view = rig.engine.view();
    assert_eq!(view["project"]["name"], "Mar");
    assert_eq!(view["library"]["reveal_after_recording"], true);
}

#[test]
fn another_folder_is_told_to_the_other_apps() {
    let rig = Rig::new();
    let folder = rig.root.path().join("Otra");
    let missing = json!({"path": folder});
    assert_eq!(
        rig.refused("library_set_output", missing.clone()),
        "folder_unavailable"
    );
    std::fs::create_dir(&folder).unwrap();
    rig.ask("library_set_output", missing);
    let view = rig.engine.view();
    assert_eq!(view["library"]["output_directory"], json!(folder));
    assert_eq!(view["library"]["output_display"], r"~\Otra");
    let pointer = std::fs::read(rig.paths.library_pointer()).unwrap();
    let pointer: Value = serde_json::from_slice(&pointer).unwrap();
    assert_eq!(pointer["path"], json!(folder));
    rig.record();
    rig.stop();
    assert_eq!(lock(&rig.fake.started)[0].library, folder);
}

#[test]
fn presets_that_do_not_read_are_kept_until_the_person_resets_them() {
    let root = tempfile::tempdir().unwrap();
    let paths = qa_paths(root.path());
    std::fs::create_dir_all(&paths.support).unwrap();
    std::fs::write(paths.presets(), "{roto").unwrap();
    let rig = Rig::at(root, quick());
    let view = rig.engine.view();
    assert_eq!(view["library"]["available"], false);
    assert!(view["library"]["problem"].is_string());
    assert_eq!(
        rig.refused("recording_start", json!({})),
        "presets_unreadable"
    );
    // Nothing is written over it.
    rig.ask("project_set", json!({"name": "Mar", "country": ""}));
    rig.engine.settle();
    assert_eq!(std::fs::read(rig.paths.presets()).unwrap(), b"{roto");

    rig.ask("library_reset_presets", json!({}));
    let view = rig.engine.view();
    assert_eq!(view["library"]["available"], true);
    assert_eq!(view["message"]["error"], Value::Null);
    assert!(rig.saved_library()["presets"].is_array());
    let copies = std::fs::read_dir(&rig.paths.support)
        .unwrap()
        .filter(|entry| std::fs::read(entry.as_ref().unwrap().path()).is_ok_and(|b| b == b"{roto"))
        .count();
    assert_eq!(copies, 1);
}

#[test]
fn settings_and_messages() {
    let rig = Rig::new();
    let set = |key: &str, value: Value| {
        rig.ask("settings_set", json!({"key": key, "value": value}));
        rig.engine.view()["settings"][key].clone()
    };
    assert_eq!(set("overlay", json!("clock")), "clock");
    assert_eq!(set("overlay", Value::Null), "camera");
    assert_eq!(set("on_air_look", json!("rojo")), "rojo");
    assert_eq!(rig.engine.view()["lights"]["on_air_look"], "rojo");

    // The QA notice.
    assert!(rig.engine.view()["message"]["notice"].is_string());
    rig.ask("message_dismiss", json!({"which": "notice"}));
    assert_eq!(rig.engine.view()["message"]["notice"], Value::Null);
    let rig = rig.again();
    assert_eq!(rig.engine.view()["settings"]["on_air_look"], "rojo");
}

#[test]
fn what_can_be_recorded_and_its_picture() {
    let rig = Rig::new();
    let sources = rig.ask("sources", json!({"mode": "window"}));
    assert_eq!(sources["sources"][0]["id"], "Window");
    assert_eq!(sources["microphones"][0]["sample_rate"], 48_000);
    assert_eq!(
        sources["apps"][0],
        json!({"id": "chrome.exe", "name": "Chrome"})
    );
    let picture = rig.ask("preview", json!({}));
    let expected = json!({"jpeg_base64": "/9g=", "width": 64, "height": 36, "highlight": null});
    assert_eq!(picture, expected);
    assert_eq!(rig.fake.previews.load(SeqCst), 1);
}

#[test]
fn the_meters_give_way_to_a_recording_and_come_back() {
    let rig = Rig::new();
    let on = json!({"on": true});
    assert_eq!(rig.refused("monitor_listen", on.clone()), "not_running");
    assert_eq!(rig.refused("audio_test", json!({})), "not_running");
    rig.ask("monitor_start", json!({}));
    rig.until("los medidores", |state| state.monitor.is_running);
    rig.ask("monitor_listen", on);
    let levels = rig.ask("levels", json!({}));
    assert_eq!(
        levels["monitor"],
        json!({"microphone_db": -12.0, "system_db": -30.0})
    );
    assert_eq!(levels["microphone_db"], Value::Null);

    // Another gain does not open the devices again.
    rig.preset(|preset| {
        let gain = preset["voice"]["gainDB"].as_f64().unwrap_or(0.0);
        preset["voice"]["gainDB"] = json!(gain + 3.0);
    });
    let first = Arc::clone(&lock(&rig.fake.monitors)[0]);
    assert!(first.is_listening.load(SeqCst));
    assert_eq!(first.updates.load(SeqCst), 1);
    assert_eq!(lock(&rig.fake.monitors).len(), 1);

    rig.record();
    assert_eq!(rig.engine.view()["monitor"]["running"], false);
    rig.stop();
    rig.until("los medidores", |state| state.monitor.is_running);
    rig.ask("monitor_stop", json!({}));
    assert_eq!(rig.engine.view()["monitor"]["running"], false);
}

#[test]
fn a_sound_test_ends_or_is_cut_by_a_recording() {
    let rig = Rig::new();
    rig.ask("monitor_start", json!({}));
    rig.until("los medidores", |state| state.monitor.is_running);
    let monitor = Arc::clone(&lock(&rig.fake.monitors)[0]);
    monitor.testing.close();
    rig.ask("audio_test", json!({}));
    assert_eq!(rig.engine.view()["monitor"]["testing"], true);
    assert_eq!(rig.refused("audio_test", json!({})), "busy");
    monitor.testing.open();
    rig.until("el resultado", |state| !state.monitor.is_testing);
    let view = rig.engine.view();
    assert_eq!(view["monitor"]["suggested_gain_db"], 6.0);
    let result = view["monitor"]["test_result"].as_str().unwrap();
    assert!(result.contains("hacen falta +6 dB"), "{result}");

    monitor.testing.close();
    rig.ask("audio_test", json!({}));
    rig.record();
    assert_eq!(rig.engine.phase(), Phase::Recording);
    let view = rig.engine.view();
    assert_eq!(view["monitor"]["testing"], false);
    assert_eq!(view["monitor"]["test_result"], Value::Null);
    rig.stop();
}

#[test]
fn a_slow_question_does_not_hold_the_state() {
    let rig = Rig::new();
    rig.fake.stopping.close();
    rig.record();
    rig.ask("recording_stop", json!({}));
    // The files are still closing.
    let started = Instant::now();
    assert_eq!(
        rig.ask("state", json!({}))["recording"]["phase"],
        "stopping"
    );
    rig.ask("levels", json!({}));
    assert!(started.elapsed() < PATIENCE / 2);
    rig.fake.stopping.open();
    rig.until_ended();
}

#[test]
fn opening_changes_nothing_on_disk() {
    let root = tempfile::tempdir().unwrap();
    let paths = qa_paths(root.path());
    let engine = Fake::new().open(options(&paths, quick())).unwrap();
    assert_eq!(engine.phase(), Phase::Idle);
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn assistants_reach_the_notes_through_the_same_pipe() {
    let rig = Rig::new();
    assert!(methods().contains(&"mcp_tools"));
    assert!(
        rig.ask("mcp_tools", json!({}))
            .to_string()
            .contains("note_list")
    );
    assert!(!rig.ask("note_list", json!({})).is_null());
}
