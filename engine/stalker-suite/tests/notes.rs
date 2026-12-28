//! Voice notes. The cases of VoiceNotesTests.swift; the signal and the silence of a note are in `stalker-voice`.

mod common;

use common::{Sandbox, code, env, read_json, text};
use serde_json::{Map, Value, json};
use stalker_session::{Error, Result, Uuid, VoiceProcessing};
use stalker_suite::notes::{
    self, AUDIO, During, Finished, HotKeyNoteGesture, NoteDecision, NoteMode, NoteTake,
    SpeechLanguage, TRANSCRIPT, decide,
};
use stalker_suite::paths::QA_VARIABLE;
use stalker_suite::{Paths, Trash, VoiceNotes};
use stalker_voice::notes::Discard;
use stalker_voice::{NoteAnalysis, NoteCapture, NotePart};
use std::fs;
use std::path::Path;
use std::thread::sleep;
use std::time::Duration;

const TOGGLE: Option<&str> = Some("toggle");
const HOLD: Option<&str> = Some("hold");
const PRESS: Option<f64> = Some(1.0);
const RELEASE: Option<f64> = Some(0.0);

#[test]
fn toggle_starts_and_stops_on_presses_only() {
    let start = NoteDecision::Start(NoteMode::Toggle);
    assert_eq!(decide(TOGGLE, PRESS, false), start);
    // The release of the press that started it.
    assert_eq!(decide(TOGGLE, RELEASE, true), NoteDecision::Nothing);
    assert_eq!(decide(TOGGLE, PRESS, true), NoteDecision::Stop);
    // The menu, a shortcut or a plain press.
    assert_eq!(decide(None, None, false), start);
    assert_eq!(decide(None, None, true), NoteDecision::Stop);
}

#[test]
fn hold_records_while_held() {
    let start = NoteDecision::Start(NoteMode::Hold);
    assert_eq!(decide(HOLD, PRESS, false), start);
    assert_eq!(decide(HOLD, PRESS, true), NoteDecision::Nothing);
    assert_eq!(decide(HOLD, RELEASE, true), NoteDecision::Stop);
    assert_eq!(decide(HOLD, RELEASE, false), NoteDecision::Nothing);
    // An agent that sends no value: the hold behaves as a toggle.
    assert_eq!(decide(HOLD, None, false), start);
    assert_eq!(decide(HOLD, None, true), NoteDecision::Stop);
    assert_eq!(
        decide(Some("unknown"), None, false),
        NoteDecision::Start(NoteMode::Toggle)
    );
}

#[test]
fn a_tap_of_the_shortcut_toggles_and_a_hold_stops_on_release() {
    let start = NoteDecision::Start(NoteMode::Toggle);
    let mut key = HotKeyNoteGesture::default();
    // A tap starts, and its release leaves it running; the next tap stops it.
    assert_eq!(key.press(false, 10.0), start);
    assert_eq!(key.release(true, 10.1), NoteDecision::Nothing);
    assert_eq!(key.press(true, 20.0), NoteDecision::Stop);
    assert_eq!(key.release(false, 20.1), NoteDecision::Nothing);
    // Held past the threshold, the release stops it. The key repeats meanwhile.
    assert_eq!(key.press(false, 30.0), start);
    assert_eq!(key.press(true, 30.3), NoteDecision::Nothing);
    let late = 30.0 + HotKeyNoteGesture::HOLD_AFTER_S + 0.1;
    assert_eq!(key.release(true, late), NoteDecision::Stop);
}

#[test]
fn folders_follow_the_qa_root() {
    let sandbox = Sandbox::new();
    let root = sandbox.root.path();
    assert!(sandbox.notes.items_root().starts_with(root));
    assert_eq!(
        sandbox.notes.notes_folder(),
        sandbox.paths.default_library.join("Notes")
    );
    // A relative NU9VE_ITEMS_DIR gives no folder at all.
    let env = env(&[(QA_VARIABLE, text(root)), ("NU9VE_ITEMS_DIR", "rel")]);
    let paths = Paths::new(&env, None).unwrap();
    let trash = Trash::for_paths(&paths);
    let notes = VoiceNotes::new(paths.suite.items, paths.default_library, trash);
    assert_eq!(code(notes), notes::code::NO_ITEMS_FOLDER);
}

fn transcript(text: &str, duration: f64) -> Value {
    json!({
        "contract": "nu9ve-transcript/1", "duration": duration, "text": text,
        "words": [], "segments": [],
    })
}

#[test]
fn a_note_during_a_session_is_a_personal_item_with_its_audio_and_transcript() {
    let sandbox = Sandbox::new();
    let notes = &sandbox.notes;
    let session = "ded6fcd1-7019-42e1-835e-c25896147a7f";
    let during = During {
        session: Uuid::parse(session).unwrap(),
        t_us: 812_400_000,
    };
    let (id, folder) = notes.begin("midi", Some(&during)).unwrap();
    assert!(folder.is_dir() && folder == notes.folder(&id));
    // Without audio it is a note to finish.
    assert_eq!(notes.unfinished(), [id.as_str()]);

    let audio: Vec<u8> = (0..4096_u32).map(|at| (at % 251) as u8).collect();
    fs::write(folder.join(AUDIO), &audio).unwrap();
    notes.attach_audio(&id, 6.4).unwrap();
    assert!(notes.unfinished().is_empty());

    let mut heard = transcript("Claude, revisa la escena.", 6.4);
    for (key, value) in [
        ("language", json!("es-MX")),
        ("provider", json!("apple_speech")),
        ("model", json!("SpeechTranscriber")),
        ("revision", json!("26.5")),
        (
            "words",
            json!([{"start": 0.2, "end": 0.6, "word": "Claude,"}]),
        ),
    ] {
        heard[key] = value;
    }
    let item = notes.attach_transcript(&id, &heard).unwrap();

    // Every line passes the contract, and the versions go 1, 2, 3.
    let lines = sandbox.lines();
    for line in &lines {
        assert_eq!(nu9ve_items::value_problem(line), None, "{line}");
    }
    let revisions: Vec<_> = lines.iter().map(|line| line["rev"].as_u64()).collect();
    assert_eq!(revisions, [Some(1), Some(2), Some(3)]);

    for (key, wanted) in [
        ("kind", json!("note")),
        ("app", json!("stalker")),
        ("privacy", json!("personal")),
        (
            "source",
            json!({"trigger": "midi", "command": "notes.capture"}),
        ),
        ("text", json!("Claude, revisa la escena.")),
        ("language", json!("es-MX")),
        (
            "refs",
            json!([{
                "rel": "during",
                "target": {"app": "stalker", "kind": "session", "id": session},
                "t_us": 812_400_000,
            }]),
        ),
        (
            "body",
            json!({
                "input": "voice", "duration_s": 6.4,
                "transcript": {"model": "SpeechTranscriber", "revision": "26.5", "final": true},
            }),
        ),
    ] {
        assert_eq!(item[key], wanted, "{key}");
    }

    // Files: absolute paths in the library, with their hash and size.
    let written = fs::read(folder.join(TRANSCRIPT)).unwrap();
    assert_eq!(
        item["files"],
        json!([
            {
                "role": "audio", "path": text(&folder.join(AUDIO)), "bytes": 4096,
                "sha256": nu9ve_json::sha256_hex(&audio),
            },
            {
                "role": "transcript", "path": text(&folder.join(TRANSCRIPT)),
                "bytes": written.len(), "sha256": nu9ve_json::sha256_hex(&written),
            },
        ])
    );

    let listed = notes.recent(20).remove(0);
    assert_eq!(listed.id, id);
    assert_eq!(listed.text.as_deref(), Some("Claude, revisa la escena."));
    assert_eq!(listed.session.as_deref(), Some(session));
    assert_eq!(listed.audio, Some(folder.join(AUDIO)));
    assert!(listed.is_transcribed && !listed.is_typed);
    assert!((listed.duration_s - 6.4).abs() < 1e-9);
}

#[test]
fn a_note_alone_has_no_refs_and_an_invalid_transcript_is_refused() {
    let sandbox = Sandbox::new();
    let (id, _) = sandbox.notes.begin("hotkey", None).unwrap();
    let first = sandbox.notes.recent(1).remove(0);
    assert!(first.session.is_none() && first.text.is_none() && !first.is_transcribed);
    assert!(sandbox.lines()[0].get("refs").is_none());
    let invalid = sandbox.notes.attach_transcript(&id, &transcript("", -1.0));
    assert_eq!(code(invalid), notes::code::INVALID_TRANSCRIPT);
    // An empty transcript is still one: the note says nothing was heard.
    let item = sandbox
        .notes
        .attach_transcript(&id, &transcript("", 1.0))
        .unwrap();
    assert!(item["text"].is_null());
    assert_eq!(item["body"]["transcript"]["final"], true);
}

#[test]
fn deleting_purges_the_text_and_sends_the_folder_to_the_trash() {
    let sandbox = Sandbox::new();
    let (id, folder) = sandbox.notes.begin("menu", None).unwrap();
    sandbox
        .notes
        .attach_transcript(&id, &transcript("secreto", 1.0))
        .unwrap();
    sandbox.notes.delete(&id).unwrap();
    assert!(sandbox.notes.recent(20).is_empty());
    assert!(!folder.exists());
    // Items §3.1: the earlier versions are purged.
    let lines = sandbox.lines();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["deleted"], true);
    assert!(!sandbox.log().contains("secreto"));
    // The folder can be taken back.
    let bin = sandbox.root.path().join("Papelera");
    let kept = fs::read_dir(bin).unwrap().next().unwrap().unwrap().path();
    assert!(kept.join(TRANSCRIPT).is_file());
    assert_eq!(code(sandbox.notes.delete(&id)), notes::code::NOT_FOUND);
}

#[test]
fn recent_is_newest_first_and_limited() {
    let sandbox = Sandbox::new();
    let ids: Vec<String> = (0..3)
        .map(|_| {
            sleep(Duration::from_millis(10));
            sandbox.notes.begin("menu", None).unwrap().0
        })
        .collect();
    let recent: Vec<_> = sandbox
        .notes
        .recent(2)
        .into_iter()
        .map(|note| note.id)
        .collect();
    assert_eq!(recent, [ids[2].as_str(), ids[1].as_str()]);
}

/// `seconds` of a tone, as the microphone gives it.
fn capture(folder: &Path, seconds: f64) {
    let mut capture = NoteCapture::create(folder, 48_000, VoiceProcessing::default()).unwrap();
    let samples: Vec<f32> = (0..(seconds * 48_000.0) as usize)
        .map(|at| (at as f32 * 0.05).sin() * 0.3)
        .collect();
    capture.write(&samples, 1, 48_000).unwrap();
}

/// Stands for the AAC encoder of the system.
fn encode(take: &NoteTake) -> Result<NotePart> {
    assert!(!take.output.exists());
    fs::write(&take.output, b"m4a").unwrap();
    take.analysis
        .render(take.folder, take.keep.clone(), 48_000, |_| Ok(()))
}

#[test]
fn a_finished_note_has_its_audio_and_no_capture() {
    let sandbox = Sandbox::new();
    let (id, folder) = sandbox.notes.begin("menu", None).unwrap();
    capture(&folder, 2.0);
    let finished = sandbox.notes.finish(&id, true, None, &mut encode).unwrap();
    assert!(matches!(finished, Finished::Kept(part) if part.duration_s > 1.0));
    assert!(folder.join(AUDIO).is_file() && !NoteAnalysis::has_capture(&folder));
    assert!(sandbox.notes.unfinished().is_empty());
    assert_eq!(sandbox.item(&id)["files"][0]["bytes"], 3);
}

#[test]
fn a_touch_by_mistake_leaves_no_note() {
    let sandbox = Sandbox::new();
    let (id, folder) = sandbox.notes.begin("midi", None).unwrap();
    capture(&folder, 0.1);
    let finished = sandbox.notes.finish(&id, true, None, &mut encode).unwrap();
    assert_eq!(finished, Finished::Discarded(Discard::TooShort));
    assert!(sandbox.notes.recent(20).is_empty() && !folder.exists());
}

/// What a crash leaves is finished at the next start: an encoder that failed, an audio its item does not have,
/// and a note where nothing was recorded. The one being taken and the one of a drive that is away stay.
#[test]
fn notes_cut_by_a_crash_are_recovered() {
    let sandbox = Sandbox::new();
    let notes = &sandbox.notes;
    let begin = || notes.begin("menu", None).unwrap();
    let (captured, folder) = begin();
    capture(&folder, 2.0);
    let failed = notes.finish(&captured, true, None, &mut |_: &NoteTake| {
        Err(Error::new("encoder", "No hay AAC."))
    });
    assert_eq!(code(failed), "encoder");
    assert!(NoteAnalysis::has_capture(&folder));

    let (encoded, folder) = begin();
    fs::write(folder.join(AUDIO), b"m4a").unwrap();
    let (empty, _) = begin();
    let (current, _) = begin();
    let (away, folder) = begin();
    fs::remove_dir(&folder).unwrap();

    let recovery = notes.recover(&|id| id == current, true, &mut encode, &|_| Ok(3.5));
    let mut recovered = recovery.recovered.clone();
    recovered.sort();
    let mut wanted = vec![captured, encoded.clone()];
    wanted.sort();
    assert_eq!(recovered, wanted);
    assert!(recovery.failed.is_empty(), "{:?}", recovery.failed);
    assert_eq!(
        recovery.status(),
        Some("Se recuperaron notas que quedaron a medias.")
    );
    assert_eq!(sandbox.item(&encoded)["body"]["duration_s"], 3.5);
    let mut left = notes.unfinished();
    left.sort();
    let mut waiting = vec![current, away];
    waiting.sort();
    assert_eq!(left, waiting);
    assert!(notes.recent(20).iter().all(|note| note.id != empty));
}

#[test]
fn the_language_is_spanish_then_the_machines_then_stalkers() {
    use nu9ve_settings::Layer;
    let sandbox = Sandbox::new();
    let root = sandbox.paths.suite.settings.clone().unwrap();
    let setting = SpeechLanguage::new(Some(root.clone()));
    let resolved = || {
        let found = setting.resolve();
        assert!(found.problems.is_empty(), "{:?}", found.problems);
        (found.value, found.layer)
    };
    assert_eq!(resolved(), ("es".into(), Layer::Default));

    let changes = Map::from_iter([("speech.language".to_owned(), json!("en"))]);
    nu9ve_settings::write(&root, "machine.json", &changes).unwrap();
    assert_eq!(resolved(), ("en".into(), Layer::Machine));

    setting.set(Some("pt-BR")).unwrap();
    assert_eq!(resolved(), ("pt-BR".into(), Layer::App));
    let written = read_json(&root.join("apps").join("stalker.json"));
    assert_eq!(written["values"]["speech.language"], "pt-BR");

    // Back to what it inherits.
    setting.set(None).unwrap();
    assert_eq!(resolved(), ("en".into(), Layer::Machine));
}

#[test]
fn a_bad_language_is_shown_and_does_not_count() {
    let sandbox = Sandbox::new();
    let root = sandbox.paths.suite.settings.clone().unwrap();
    fs::create_dir_all(root.join("apps")).unwrap();
    fs::write(
        root.join("apps").join("stalker.json"),
        r#"{"contract":"nu9ve-settings/1","values":{"speech.language":"Español!"}}"#,
    )
    .unwrap();
    let setting = SpeechLanguage::new(Some(root));
    let resolved = setting.resolve();
    assert_eq!(resolved.value, "es");
    assert_eq!(
        resolved.problems,
        ["stalker.json · speech.language: bad_value"]
    );
    assert_eq!(
        code(setting.set(Some("no es una etiqueta"))),
        notes::code::INVALID_LANGUAGE
    );
}
