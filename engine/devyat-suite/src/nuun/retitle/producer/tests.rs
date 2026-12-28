//! After `CoordinatedRetitleTests.swift`, with a manifest that the Mac wrote.

use super::*;
use std::cell::RefCell;
use std::fs::{self, File};
use tempfile::TempDir;

const MANIFEST: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../Tests/Fixtures/retitle/stalker-v3.json"
));
/// The fixture is a session of when the app was called Stalker: it keeps the name of its producer.
const NAME: &str = "26OCT28-100000_STALKER_03-48_MX-NUEVO[].stalker";
const MEDIA: [&str; 3] = ["screen.mov", "mic.wav", "events.ndjson"];

struct Fixture {
    library: PathBuf,
    source: PathBuf,
    producer: Producer,
    held: Vec<File>,
    request: RefCell<Value>,
    // The last one: the folder goes after who has its files open.
    _root: TempDir,
}

#[cfg(windows)]
fn raw(file: &File) -> usize {
    use std::os::windows::io::AsRawHandle;
    file.as_raw_handle() as usize
}

#[cfg(unix)]
fn raw(file: &File) -> usize {
    use std::os::fd::AsRawFd;
    file.as_raw_fd() as usize
}

impl Fixture {
    fn new() -> Self {
        Self::with(MANIFEST)
    }

    fn with(manifest: &[u8]) -> Self {
        let root = tempfile::tempdir().unwrap();
        // The temporary folder may have a short name or a link.
        let library = disk::canonical_bundle(&root.path().join("x"))
            .unwrap()
            .parent()
            .unwrap()
            .to_path_buf();
        let source = library.join("original.stalker");
        let catalog = library.join("catalog");
        fs::create_dir(&source).unwrap();
        fs::create_dir(&catalog).unwrap();
        fs::write(source.join(devyat_session::MANIFEST), manifest).unwrap();
        for name in MEDIA {
            fs::write(source.join(name), name.repeat(500)).unwrap();
        }
        let editor_lock = library.join("editor.lock");
        let held: Vec<File> = [editor_lock.clone(), catalog.join("writer.lock")]
            .iter()
            .map(|path| disk::lock(path).unwrap())
            .collect();
        let locks = format!("{},{}", raw(&held[0]), raw(&held[1]));
        let session = serde_json::from_slice::<Value>(manifest).unwrap()["sessionID"]
            .as_str()
            .unwrap()
            .to_lowercase();
        let request = json!({
            "schema": CAPABILITY,
            "operation_id": nu9ve_json::uid().unwrap(),
            "path": source.to_string_lossy(),
            "session_id": session,
            "expected_manifest_sha256": nu9ve_json::sha256_hex(manifest),
            "project": {"version": 1, "name": "nuevo", "country": "mx"},
            "catalog_id": catalog.to_string_lossy(),
        });
        Self {
            producer: Producer {
                state: library.join("producer"),
                pointer: library.join("library.json"),
                editor_lock,
                locks,
            },
            _root: root,
            library,
            source,
            held,
            request: RefCell::new(request),
        }
    }

    fn set(&self, key: &str, value: impl Into<Value>) {
        self.request.borrow_mut()[key] = value.into();
    }

    fn run_until(&self, action: &str, checkpoint: Checkpoint) -> Result<RetitleResult> {
        let data = nu9ve_json::canonical(&self.request.borrow());
        let answer = self.producer.operate(action, &data, checkpoint)?;
        Ok(serde_json::from_slice(&answer).unwrap())
    }

    fn run(&self, action: &str) -> Result<RetitleResult> {
        self.run_until(action, &mut |_| Ok(()))
    }

    /// The code of its error.
    fn refused(&self, action: &str) -> String {
        self.run(action).unwrap_err().code
    }

    fn cut_at(&self, step: &str) {
        let error = self
            .run_until("apply", &mut |now| {
                if now == step {
                    Err(Error::new("cut", "Se fue la luz."))
                } else {
                    Ok(())
                }
            })
            .unwrap_err();
        assert_eq!(error.code, "cut");
    }

    fn manifest(&self) -> PathBuf {
        self.source.join(devyat_session::MANIFEST)
    }

    /// Writes another manifest and asks for it.
    fn rewrite(&self, change: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut value: Value = serde_json::from_slice(&fs::read(self.manifest()).unwrap()).unwrap();
        change(&mut value);
        let bytes = nu9ve_json::canonical(&value);
        fs::write(self.manifest(), &bytes).unwrap();
        self.set("expected_manifest_sha256", nu9ve_json::sha256_hex(&bytes));
        bytes
    }

    fn assert_media(&self, bundle: &Path) {
        for name in MEDIA {
            assert_eq!(
                fs::read_to_string(bundle.join(name)).unwrap(),
                name.repeat(500)
            );
        }
    }
}

#[test]
fn a_session_gets_its_project_and_its_name_and_nothing_else_changes() {
    let fixture = Fixture::new();
    assert_eq!(fixture.run("status").unwrap().status, "not_found");
    assert!(!fixture.producer.state.exists());

    let applied = fixture.run("apply").unwrap();
    assert_eq!(applied.status, APPLIED);
    let target = PathBuf::from(applied.path.clone().unwrap());
    assert_eq!(target, fixture.library.join(NAME));
    assert!(!fixture.source.exists());
    fixture.assert_media(&target);
    let mut expected: Value = serde_json::from_slice(MANIFEST).unwrap();
    expected["project"] = fixture.request.borrow()["project"].clone();
    let bytes = fs::read(target.join(devyat_session::MANIFEST)).unwrap();
    assert_eq!(serde_json::from_slice::<Value>(&bytes).unwrap(), expected);
    assert_eq!(
        applied.manifest_sha256,
        Some(nu9ve_json::sha256_hex(&bytes))
    );

    // The same again says the same, and changes nothing.
    assert_eq!(fixture.run("status").unwrap(), applied);
    assert_eq!(fixture.run("apply").unwrap(), applied);
    let pointer = LibraryPointer::read(&fixture.producer.pointer).unwrap();
    let recent = pointer.recent_session.unwrap();
    assert_eq!(PathBuf::from(recent.path), target);
    assert_eq!(
        (recent.project.as_str(), recent.country.as_str()),
        ("nuevo", "mx")
    );
    // The same id with another request is another thing.
    fixture.set("extra", true);
    assert_eq!(fixture.refused("status"), code::OPERATION_CONFLICT);
}

#[test]
fn a_change_that_was_cut_goes_on_only_when_it_is_asked() {
    for step in ["intent", "rename", "manifest", "registry", "applied"] {
        let fixture = Fixture::new();
        fixture.cut_at(step);
        let journal = fixture
            .producer
            .file(fixture.request.borrow()["operation_id"].as_str().unwrap());
        let before = fs::read(&journal).unwrap();
        let expected = if step == "applied" { APPLIED } else { PENDING };
        assert_eq!(fixture.run("status").unwrap().status, expected, "{step}");
        assert_eq!(fs::read(&journal).unwrap(), before);

        let applied = fixture.run("apply").unwrap();
        assert_eq!(applied.status, APPLIED, "{step}");
        fixture.assert_media(Path::new(&applied.path.unwrap()));
    }
    // Before it is written there is nothing to go on with.
    let fixture = Fixture::new();
    fixture.cut_at("before_intent");
    assert_eq!(fixture.run("status").unwrap().status, "not_found");
}

#[test]
fn without_the_locks_of_nuun_nothing_is_done() {
    let mut fixture = Fixture::new();
    let [editor, catalog] = [0, 1].map(|at| raw(&fixture.held[at]));
    for locks in [
        String::new(),
        editor.to_string(),
        format!("{editor},{editor}"),
        format!("{catalog},{editor}"),
        format!("{editor},{catalog},{catalog}"),
        "999999996,999999992".to_owned(),
    ] {
        fixture.producer.locks = locks.clone();
        assert_eq!(
            fixture.refused("apply"),
            code::AUTHORIZATION_REQUIRED,
            "{locks}"
        );
    }
    // The right file, but nobody holds it.
    fixture.producer.locks = format!("{editor},{catalog}");
    fixture.held[0].unlock().unwrap();
    assert_eq!(fixture.refused("apply"), code::AUTHORIZATION_REQUIRED);
    assert!(!fixture.producer.state.exists());
    assert_eq!(fs::read(fixture.manifest()).unwrap(), MANIFEST);
}

#[test]
fn a_session_in_use_or_that_changed_waits() {
    let fixture = Fixture::new();
    let id = Uuid::parse(fixture.request.borrow()["session_id"].as_str().unwrap()).unwrap();
    let held = disk::lock_session(&fixture.library, &id).unwrap();
    assert_eq!(fixture.refused("apply"), devyat_session::code::SESSION_BUSY);
    drop(held);

    fixture.set("expected_manifest_sha256", "a".repeat(64));
    assert_eq!(fixture.refused("apply"), code::REVISION_MISMATCH);

    for status in ["recording", "finalizing", "interrupted", "failed"] {
        let bytes = fixture.rewrite(|manifest| manifest["status"] = json!(status));
        assert!(fixture.run("apply").is_err(), "{status}");
        assert_eq!(fs::read(fixture.manifest()).unwrap(), bytes);
    }
    fixture.rewrite(|manifest| {
        manifest["status"] = json!("completed");
        manifest["schemaVersion"] = json!(4);
    });
    assert!(fixture.run("apply").is_err());
    assert_eq!(fixture.run("status").unwrap().status, "not_found");
}

#[test]
fn another_folder_is_never_overwritten() {
    let fixture = Fixture::new();
    let other = fixture.library.join(NAME);
    fs::create_dir(&other).unwrap();
    let applied = fixture.run("apply").unwrap();
    assert!(applied.path.unwrap().ends_with("NUEVO-2[].stalker"));
    assert_eq!(fs::read_dir(&other).unwrap().count(), 0);

    // One that appears once the name was chosen.
    let fixture = Fixture::new();
    let other = fixture.library.join(NAME);
    let error = fixture
        .run_until("apply", &mut |step| {
            if step == "intent" {
                fs::create_dir(&other).unwrap();
            }
            Ok(())
        })
        .unwrap_err();
    assert_eq!(error.code, code::NAME_COLLISION);
    assert_eq!(fixture.run("status").unwrap().status, PENDING);
    assert!(fixture.source.is_dir());
}

#[test]
fn a_change_after_it_was_applied_is_noticed() {
    let fixture = Fixture::new();
    let applied = fixture.run("apply").unwrap();
    let manifest = Path::new(&applied.path.unwrap()).join(devyat_session::MANIFEST);
    fs::write(manifest, "roto").unwrap();
    assert_eq!(fixture.refused("status"), code::REVISION_MISMATCH);
}

#[test]
fn a_pending_change_stops_the_others_and_adopts_no_other_manifest() {
    let fixture = Fixture::new();
    fixture.cut_at("intent");
    let operation = fixture.request.borrow()["operation_id"].clone();
    fixture.set("operation_id", nu9ve_json::uid().unwrap());
    assert_eq!(fixture.refused("apply"), code::PENDING);

    fixture.set("operation_id", operation);
    let mut manifest: Value = serde_json::from_slice(MANIFEST).unwrap();
    manifest["editorialChange"] = json!("de otra app");
    fs::write(fixture.manifest(), manifest.to_string()).unwrap();
    assert_eq!(fixture.refused("apply"), code::REVISION_MISMATCH);
    assert_eq!(fixture.run("status").unwrap().status, PENDING);
}

#[test]
fn a_request_that_is_not_exact_is_refused() {
    for (key, value, expected) in [
        ("schema", json!("otro/1"), code::UNSUPPORTED_VERSION),
        (
            "project",
            json!({"version": 2, "name": "x", "country": "mx"}),
            code::UNSUPPORTED_VERSION,
        ),
        (
            "project",
            json!({"version": 1, "name": "¡!", "country": "mx"}),
            code::INVALID_REQUEST,
        ),
        (
            "project",
            json!({"version": 1, "name": "x".repeat(121), "country": "mx"}),
            code::INVALID_REQUEST,
        ),
        ("operation_id", json!("no"), code::INVALID_REQUEST),
        ("session_id", json!(MANIFEST.len()), code::INVALID_REQUEST),
        (
            "expected_manifest_sha256",
            json!("A".repeat(64)),
            code::INVALID_REQUEST,
        ),
        ("path", json!("original.devyat"), code::UNSAFE_PATH),
        ("path", json!("C:\\Videos"), code::UNSAFE_PATH),
        ("catalog_id", json!("catalog"), code::UNSAFE_PATH),
    ] {
        let fixture = Fixture::new();
        fixture.set(key, value.clone());
        assert_eq!(fixture.refused("status"), expected, "{key}: {value}");
    }
    let fixture = Fixture::new();
    assert_eq!(fixture.refused("borrar"), code::INVALID_REQUEST);
    let id = fixture.request.borrow()["operation_id"]
        .as_str()
        .unwrap()
        .to_uppercase();
    fixture.set("operation_id", id);
    assert_eq!(fixture.refused("status"), code::INVALID_REQUEST);
}

#[test]
fn a_manifest_that_is_a_link_is_not_followed() {
    let fixture = Fixture::new();
    let outside = fixture.library.join("fuera.json");
    fs::rename(fixture.manifest(), &outside).unwrap();
    #[cfg(windows)]
    let linked = std::os::windows::fs::symlink_file(&outside, fixture.manifest());
    #[cfg(unix)]
    let linked = std::os::unix::fs::symlink(&outside, fixture.manifest());
    // Windows asks for a permission that this machine may not give.
    if linked.is_err() {
        fs::hard_link(&outside, fixture.manifest()).unwrap();
    }
    assert_eq!(fixture.refused("apply"), code::UNSAFE_PATH);
}

#[test]
fn a_later_session_stays_in_the_pointer_with_what_is_not_known() {
    let fixture = Fixture::new();
    let mut pointer = json!({
        "schema": LibraryPointer::SCHEMA, "path": "C:\\Videos", "previous": [], "futuro": 7,
        "updatedAt": "2026-10-28T18:00:00Z",
        "recentSession": {"sessionID": "otra", "createdAt": "2026-10-29T17:00:00Z", "path": "x",
                          "project": "p", "country": "mx"},
    });
    fs::write(&fixture.producer.pointer, pointer.to_string()).unwrap();
    fixture.run("apply").unwrap();
    let read = || -> Value {
        serde_json::from_slice(&fs::read(&fixture.producer.pointer).unwrap()).unwrap()
    };
    assert_eq!(read(), pointer);

    let fixture = Fixture::new();
    pointer["recentSession"]["createdAt"] = json!("2026-10-27T17:00:00Z");
    fs::write(&fixture.producer.pointer, pointer.to_string()).unwrap();
    let applied = fixture.run("apply").unwrap();
    let after: Value =
        serde_json::from_slice(&fs::read(&fixture.producer.pointer).unwrap()).unwrap();
    assert_eq!(after["futuro"], 7);
    assert_eq!(after["path"], "C:\\Videos");
    assert_eq!(after["recentSession"]["path"], json!(applied.path));
    assert_eq!(after["recentSession"]["createdAt"], "2026-10-28T17:00:00Z");
}

#[test]
fn the_program_answers_what_it_can_do_and_keeps_a_fixture_inside() {
    let root = tempfile::tempdir().unwrap();
    let root_text = root.path().to_string_lossy().into_owned();
    let qa = |key: &str| (key == crate::paths::QA_VARIABLE).then(|| root_text.clone());
    let paths = Paths::new(&qa, None).unwrap();
    let answer = respond("capabilities", b"", &paths, &qa).unwrap();
    assert_eq!(
        String::from_utf8(answer).unwrap(),
        r#"{"capabilities":["stalker-coordinated-retitle/1"],"schema":"stalker-capabilities/1"}"#
    );

    let fixture = Fixture::new();
    let data = nu9ve_json::canonical(&fixture.request.borrow());
    let inside = |folder: String| move |key: &str| (key == FIXTURE_ROOT).then(|| folder.clone());
    let library = fixture.library.to_string_lossy().into_owned();
    let answer = respond("status", &data, &paths, &inside(library)).unwrap();
    let answer: RetitleResult = serde_json::from_slice(&answer).unwrap();
    assert_eq!(answer.status, "not_found");
    // Another folder, or one that is not temporary.
    let temporary = std::env::temp_dir().to_string_lossy().into_owned();
    for folder in [root_text.clone(), temporary] {
        let error = respond("status", &data, &paths, &inside(folder)).unwrap_err();
        assert_eq!(error.code, code::UNSAFE_PATH);
    }
}
