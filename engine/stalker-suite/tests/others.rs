//! The notes that are not of this Stalker: Navi's and the ones of the person's other devices.

mod common;

use common::Sandbox;
use nu9ve_items::{ReplicaWriter, Writer};
use serde_json::{Map, Value, json};
use stalker_suite::notes::others::{OtherNote, others};
use std::path::Path;

const SPACE: &str = "01kc2v6m3r8q5t9w4x7y0z1a2b";
const PHONE: &str = "5b1f0c5e-2a34-4c1d-9f63-0d1a7f1e8a11";
const NOTE: &str = "9c0a2d3e-7f41-4b52-8a6d-1e2f3a4b5c6d";

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap()
}

fn items(sandbox: &Sandbox) -> &Path {
    sandbox.paths.suite.items.as_deref().unwrap()
}

/// What the receiver of Navi writes as soon as it has the audio.
fn said(audio: &Path) -> Value {
    json!({
        "privacy": "personal",
        "tags": ["source:mobile"],
        "source": {"trigger": "ui", "command": "notes.capture"},
        "body": {"input": "voice", "duration_s": 4.5, "mobile_id": NOTE, "captured_at": "2026-12-20T10:00:00Z"},
        "files": [{"role": "audio", "path": audio, "bytes": 3, "sha256": nu9ve_json::sha256_hex(b"voz")}],
    })
}

/// A version as another device wrote it.
fn version(app: &str, id: &str, rev: u64, more: Value) -> Value {
    let mut item = json!({
        "contract": "nu9ve-items/1", "app": app, "id": id, "kind": "note", "rev": rev, "seq": rev,
        "device_id": PHONE, "privacy": "personal", "deleted": false, "body": {"input": "typed"},
        "created_at": "2026-12-21T10:00:00.000Z", "updated_at": "2026-12-21T10:00:00.000Z",
    });
    item.as_object_mut().unwrap().extend(fields(more));
    item
}

fn bring(sandbox: &Sandbox, app: &str, lines: &[Value]) {
    let writer =
        json!({"key_thumbprint": "a".repeat(43), "name": "iPhone de prueba", "platform": "ios"});
    let applied = ReplicaWriter::open(items(sandbox), SPACE, PHONE, app)
        .unwrap()
        .apply(lines, &writer, &Map::new())
        .unwrap();
    assert_eq!((applied.written.len(), applied.invalid), (lines.len(), 0));
}

fn seen(sandbox: &Sandbox) -> Vec<OtherNote> {
    others(items(sandbox))
}

#[test]
fn a_note_said_to_navi_is_seen_before_its_text_and_goes_when_it_is_deleted() {
    let sandbox = Sandbox::new();
    assert_eq!(seen(&sandbox), []);
    let audio = sandbox.root.path().join("voz.m4a");
    std::fs::write(&audio, b"voz").unwrap();
    let navi = Writer::open(items(&sandbox), "navi").unwrap();
    // What Navi keeps for itself is not a note of the phone.
    navi.create(
        "note",
        fields(json!({"text": "interna", "privacy": "personal", "body": {"input": "typed"}})),
    )
    .unwrap();
    let id = navi.create("note", fields(said(&audio))).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let [other] = &seen(&sandbox)[..] else {
        panic!("{:?}", seen(&sandbox));
    };
    assert_eq!((other.app.as_str(), &other.device), ("navi", &None));
    assert_eq!(other.note.id, format!("navi/{id}"));
    assert_eq!(other.note.created.to_string(), "2026-12-20T10:00:00.000Z");
    assert_eq!((&other.note.text, &other.note.audio), (&None, &Some(audio)));

    navi.update(
        &id,
        fields(json!({"text": "Idea: el puente", "language": "es"})),
    )
    .unwrap();
    let [other] = &seen(&sandbox)[..] else {
        panic!("dos filas");
    };
    assert_eq!(other.note.text.as_deref(), Some("Idea: el puente"));

    // Nothing of Stalker's own sees it.
    assert_eq!(sandbox.notes.recent(10), []);
    assert_eq!(sandbox.notes.unfinished(), Vec::<String>::new());
    assert!(sandbox.notes.delete(&other.note.id).is_err());
    assert_eq!(seen(&sandbox).len(), 1);

    navi.delete(&id).unwrap();
    assert_eq!(seen(&sandbox), []);
}

#[test]
fn a_note_of_another_device_says_where_it_is_from_and_has_no_audio_here() {
    let sandbox = Sandbox::new();
    let audio = sandbox.root.path().join("audio.m4a");
    std::fs::write(&audio, b"voz").unwrap();
    let file = json!([{"role": "audio", "path": audio, "bytes": 3, "sha256": nu9ve_json::sha256_hex(b"voz")}]);
    bring(
        &sandbox,
        "stalker",
        &[version(
            "stalker",
            NOTE,
            1,
            json!({"text": "Desde la Mac", "files": file}),
        )],
    );
    let [other] = &seen(&sandbox)[..] else {
        panic!("{:?}", seen(&sandbox));
    };
    assert_eq!(other.device.as_deref(), Some("iPhone de prueba"));
    // The path is of the other device, although here there is a file with that name.
    assert_eq!(other.note.audio, None);
    assert_eq!(other.note.text.as_deref(), Some("Desde la Mac"));
    // An app that Stalker does not show.
    bring(
        &sandbox,
        "nuun",
        &[version("nuun", NOTE, 1, json!({"text": "de nüün"}))],
    );
    assert_eq!(seen(&sandbox).len(), 1);
}

#[test]
fn a_note_of_the_phone_that_comes_twice_is_one_and_never_one_of_stalker() {
    let sandbox = Sandbox::new();
    let mobile = |text: &str| {
        json!({
            "text": text, "tags": ["source:mobile"], "source": {"trigger": "ui", "command": "notes.capture"},
            "body": {"input": "voice", "duration_s": 4.5},
        })
    };
    bring(
        &sandbox,
        "navi",
        &[version("navi", NOTE, 1, mobile("Por la nube"))],
    );
    let own = json!({"text": "Mía", "privacy": "personal", "source": {"trigger": "ui", "command": "notes.capture"}, "body": {"input": "typed"}});
    let own = Writer::open(items(&sandbox), "stalker")
        .unwrap()
        .create("note", fields(own))
        .unwrap();
    // The same id in the other app: the pair is what tells them apart.
    bring(
        &sandbox,
        "navi",
        &[version(
            "navi",
            own["id"].as_str().unwrap(),
            1,
            mobile("Otra"),
        )],
    );
    assert_eq!(seen(&sandbox).len(), 2);
    assert_eq!(sandbox.notes.recent(10).len(), 1);

    let audio = sandbox.root.path().join("voz.m4a");
    std::fs::write(&audio, b"voz").unwrap();
    let navi = Writer::open(items(&sandbox), "navi").unwrap();
    navi.create("note", fields(said(&audio))).unwrap();
    let all = seen(&sandbox);
    assert_eq!(all.len(), 2);
    // The one that can be heard.
    assert!(
        all.iter()
            .any(|other| other.note.audio.as_ref() == Some(&audio))
    );
}

/// A library in a server: `STALKER_TEST_SHARE` is a folder of one, `\\server\share\…`.
#[cfg(windows)]
#[test]
#[ignore = "needs a network folder"]
fn a_note_lives_in_a_library_of_the_network() {
    let share = std::env::var("STALKER_TEST_SHARE").unwrap();
    assert!(share.starts_with(r"\\"));
    let library = tempfile::tempdir_in(share).unwrap();
    let sandbox = Sandbox::new();
    let trash = stalker_suite::Trash::for_paths(&sandbox.paths);
    let notes = stalker_suite::VoiceNotes::new(
        sandbox.paths.suite.items.clone(),
        library.path().into(),
        trash,
    )
    .unwrap();
    let (id, folder) = notes.begin("menu", None).unwrap();
    std::fs::write(folder.join(stalker_suite::notes::AUDIO), b"voz").unwrap();
    notes.attach_audio(&id, 1.0).unwrap();
    let transcript = json!({
        "contract": "nu9ve-transcript/1", "duration": 1.0, "segments": [], "language": "es", "text": "Hola",
        "words": [{"word": "Hola", "start": 0.0, "end": 1.0}],
    });
    notes.attach_transcript(&id, &transcript).unwrap();
    let [note] = &notes.recent(10)[..] else {
        panic!("no está");
    };
    assert_eq!(note.text.as_deref(), Some("Hola"));
    let audio = note.audio.as_ref().unwrap();
    assert!(
        audio.starts_with(library.path()) && audio.is_file(),
        "{audio:?}"
    );
}
