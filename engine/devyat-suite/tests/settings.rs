//! devyat's settings, sounds and notices. The sounds and notices are the cases of DevyatSoundsTests.swift and
//! SessionNoticeTests.swift that are devyat's; the rest is the core's, in the interface.

use devyat_scene::CameraGuide;
use devyat_suite::Settings;
use devyat_suite::notices::SessionNotice;
use devyat_suite::settings::{Flag, Overlay, code};
use devyat_suite::sounds::{SoundMoment, WhileRecording};
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn without_a_file_every_setting_has_its_default() {
    let root = tempdir().unwrap();
    let settings = Settings::open(root.path().join("settings.json"));
    assert_eq!(settings.problem(), None);
    assert_eq!(
        Value::Object(settings.values()),
        json!({
            "overlay": "camera",
            "camera_guide": CameraGuide::default(),
            "notes_bubble": true,
            "notes_blur": true,
            "notes_live_background": true,
            "notes_bubble_in_video": true,
            "notes_sweep_in_video": true,
            "notes_trim": true,
            "notes_topics": [],
            "agents_notes_text": false,
            "sounds_while_recording": "keep_playing",
            "on_air_look": null,
            "default_camera": null,
        })
    );
    // Reading writes nothing.
    assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
}

#[test]
fn a_change_keeps_the_rest_of_the_file() {
    let root = tempdir().unwrap();
    let file = root.path().join("devyat").join("settings.json");
    let mut settings = Settings::open(file.clone());
    settings.set("overlay", &json!("clock")).unwrap();
    // Another process, or a later devyat, writes its own.
    let other = json!({"overlay": "none", "future": {"a": 1}, "notes_trim": "quizá"});
    fs::write(&file, other.to_string()).unwrap();
    settings.set("agents_notes_text", &json!(true)).unwrap();
    assert!(settings.is_on(Flag::AgentsNotesText));
    assert_eq!(settings.overlay(), Overlay::None);
    // A value that cannot be counts as its default, and stays.
    assert!(settings.is_on(Flag::NotesTrim));
    let read = || -> Value { serde_json::from_slice(&fs::read(&file).unwrap()).unwrap() };
    assert_eq!(
        read(),
        json!({
            "overlay": "none", "future": {"a": 1}, "notes_trim": "quizá",
            "agents_notes_text": true,
        })
    );
    // `null` goes back to the default.
    settings.set("overlay", &Value::Null).unwrap();
    assert_eq!(settings.overlay(), Overlay::Camera);
    assert!(read().get("overlay").is_none());
    assert_eq!(Settings::open(file).values(), settings.values());
}

#[test]
fn who_chose_the_whole_note_in_the_video_keeps_it_in_its_two_parts() {
    let root = tempdir().unwrap();
    let file = root.path().join("settings.json");
    fs::write(&file, r#"{"notes_in_video": false}"#).unwrap();
    let mut settings = Settings::open(file);
    let both = |settings: &Settings| {
        [Flag::NotesBubbleInVideo, Flag::NotesSweepInVideo].map(|flag| settings.is_on(flag))
    };
    assert_eq!(both(&settings), [false, false]);
    settings.set("notes_bubble_in_video", &json!(true)).unwrap();
    assert_eq!(both(&settings), [true, false]);
}

#[test]
fn a_damaged_file_is_never_replaced() {
    let root = tempdir().unwrap();
    let file = root.path().join("settings.json");
    for damaged in ["{\"overlay\":", "[]", ""] {
        fs::write(&file, damaged).unwrap();
        let mut settings = Settings::open(file.clone());
        assert_eq!(settings.problem().unwrap().code, code::INVALID_FILE);
        assert_eq!(settings.overlay(), Overlay::Camera);
        let refused = settings.set("overlay", &json!("none")).unwrap_err();
        assert_eq!(refused.code, code::INVALID_FILE);
        assert_eq!(fs::read_to_string(&file).unwrap(), damaged);
    }
    // Once it is fixed, it saves again.
    fs::write(&file, "{}").unwrap();
    let mut settings = Settings::open(file);
    settings.set("overlay", &json!("none")).unwrap();
}

#[test]
fn a_value_that_cannot_be_is_refused() {
    let root = tempdir().unwrap();
    let file = root.path().join("settings.json");
    let mut settings = Settings::open(file.clone());
    for (key, value) in [
        ("overlay", json!("reloj")),
        ("notes_bubble", json!("yes")),
        ("camera_guide", json!("pip")),
        ("sounds_while_recording", json!(true)),
        ("notes_topics", json!("cliente")),
        ("notes_topics", json!(["cliente", " = nada"])),
        ("on_air_look", json!("")),
        ("default_camera", json!(3)),
    ] {
        let refused = settings.set(key, &value).unwrap_err();
        assert_eq!(refused.code, code::INVALID_SETTING, "{key}");
    }
    let unknown = settings.set("theme", &json!("dark")).unwrap_err();
    assert_eq!(unknown.code, code::UNKNOWN_SETTING);
    assert!(!file.exists());

    for (key, value) in [
        (
            "notes_topics",
            json!([" orden y caos ", "", "app:kyu = cu"]),
        ),
        ("sounds_while_recording", json!("quiet")),
        ("on_air_look", json!("relax/slow")),
        ("camera_guide", json!({"corner": "bottom_left"})),
    ] {
        settings.set(key, &value).unwrap();
    }
    assert_eq!(settings.notes_topics(), ["orden y caos", "app:kyu = cu"]);
    assert_eq!(settings.sounds_while_recording(), WhileRecording::QuietAll);
    // What an earlier version kept is written with its name of today.
    assert_eq!(settings.values()["sounds_while_recording"], "quiet_all");
    assert_eq!(settings.on_air_look(), Some("relax/slow"));
    assert!(settings.camera_guide().corner.is_left());
}

#[test]
fn each_moment_reports_its_signal() {
    let signals = SoundMoment::ALL.map(|moment| (moment.cue(), moment.signal()));
    assert_eq!(
        signals,
        [
            ("recording_starts", "toggleOn"),
            ("countdown_cancelled", "toggleOff"),
            ("recording_saved", "jobSucceeded"),
            ("recording_failed", "jobFailed"),
            ("marker", "select"),
        ]
    );
    assert_eq!(SoundMoment::saved(false), SoundMoment::RecordingSaved);
    assert_eq!(SoundMoment::saved(true), SoundMoment::RecordingFailed);
}

#[test]
fn the_saved_session_sounds_even_while_the_signal_still_says_quiet() {
    for moment in SoundMoment::ALL {
        let is_end = matches!(
            moment,
            SoundMoment::RecordingSaved | SoundMoment::RecordingFailed
        );
        for quiet in [WhileRecording::QuietInterface, WhileRecording::QuietAll] {
            assert_eq!(moment.plays(quiet, true), is_end);
            assert!(moment.plays(quiet, false));
            assert_eq!(WhileRecording::from_name(quiet.name()), Some(quiet));
        }
        assert!(moment.plays(WhileRecording::KeepPlaying, true));
    }
}

#[cfg(windows)]
#[test]
fn a_notice_names_the_folder() {
    let folder = Path::new(r"C:\Users\x\Videos\devyat\2026-12-08 Demo");
    let notice = SessionNotice::new(folder, false, "12:03 · screen.mp4 + mic.wav");
    assert_eq!(
        notice,
        SessionNotice {
            id: r"session:C:\Users\x\Videos\devyat\2026-12-08 Demo".into(),
            title: "Grabación guardada",
            body: "2026-12-08 Demo\n12:03 · screen.mp4 + mic.wav".into(),
        }
    );
    assert_eq!(devyat_suite::notices::KIND, "session.saved");
}

#[test]
fn the_text_of_a_failure_is_cleaned_and_bounded() {
    let detail = format!(
        "Falló \u{202E}al escribir C:\\Users\\x\\Videos\\devyat\\s\\screen.mp4\n\t{}",
        "x".repeat(400)
    );
    let notice = SessionNotice::new(Path::new("/tmp/s"), true, &detail);
    assert_eq!(notice.title, "Sesión guardada con problemas");
    assert_eq!(notice.body.chars().count(), 240);
    assert!(notice.body.starts_with("s\nFalló al escribir screen.mp4 x"));
    assert!(notice.body.ends_with('…'));
}

#[test]
fn a_click_opens_only_a_folder_that_exists() {
    let root = tempdir().unwrap();
    let folder = root.path();
    let id = SessionNotice::new(folder, false, "").id;
    assert_eq!(SessionNotice::folder(&id).as_deref(), Some(folder));
    let missing = folder.join("missing");
    for id in [
        "session:relative/path".into(),
        format!("other:{}", folder.display()),
        format!("session:{}", missing.display()),
    ] {
        assert_eq!(SessionNotice::folder(&id), None, "{id}");
    }
}
