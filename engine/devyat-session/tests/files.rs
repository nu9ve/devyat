//! Sessions on disk: creating, completing and recovering them. The cases of MediaContractTests.swift and
//! CoreTests.swift, and those of Windows.

mod common;

use common::*;
use devyat_session::*;
use std::fs::{self, File};
use std::path::PathBuf;
use tempfile::tempdir;

fn error_code<T: std::fmt::Debug>(result: Result<T>) -> String {
    result.unwrap_err().code
}

#[test]
fn completing_gives_the_archive_name_and_keeps_every_byte() {
    let library = tempdir().unwrap();
    let manifest = finished(Some(debloat()));
    let original = bundle(library.path(), &manifest);
    assert_eq!(
        original.file_name().unwrap(),
        "devyat_2026-10-24_19-58-50.devyat"
    );

    let done = complete(&original, &manifest, HERMOSILLO).unwrap();

    assert_eq!(done.path, library.path().join(NAME));
    assert!(!original.exists());
    for (name, bytes) in MEDIA {
        assert_eq!(fs::read(done.path.join(name)).unwrap(), bytes);
    }
    let stored = stored(&done.path);
    assert_eq!(stored, done.manifest);
    assert_eq!(stored.status, SessionStatus::Completed);
    assert_eq!(stored.session_id, manifest.session_id);
    assert!(stored.warnings.is_empty());
    // No temporary is left behind.
    assert_eq!(
        names(&done.path),
        ["manifest.json", "mic.wav", "screen.mov", "sources"]
    );
    assert!(recovery::unfinished(library.path()).unwrap().is_empty());
}

#[test]
fn a_completed_bundle_is_never_written_again() {
    let library = tempdir().unwrap();
    let manifest = finished(Some(debloat()));
    let done = complete(&bundle(library.path(), &manifest), &manifest, HERMOSILLO).unwrap();
    let before = fs::read(done.path.join(MANIFEST)).unwrap();

    let mut edited = done.manifest.clone();
    edited.project = Some(SessionProject::new("otro", "US"));
    let again = complete(&done.path, &edited, 0);
    assert_eq!(error_code(again), code::SESSION_COMPLETED);
    // Neither does a late write of the recorder.
    assert_eq!(
        error_code(save(&done.path, &manifest)),
        code::SESSION_COMPLETED
    );
    assert_eq!(fs::read(done.path.join(MANIFEST)).unwrap(), before);
}

#[test]
fn only_complete_writes_completed() {
    let library = tempdir().unwrap();
    let mut manifest = finished(None);
    let bundle = bundle(library.path(), &manifest);
    manifest.status = SessionStatus::Completed;
    assert_eq!(
        error_code(save(&bundle, &manifest)),
        code::SESSION_COMPLETED
    );
    assert_eq!(stored(&bundle).status, SessionStatus::Finalizing);
}

#[test]
fn collisions_take_the_next_number_and_replace_nothing() {
    let library = tempdir().unwrap();
    let taken = library.path().join(NAME);
    fs::create_dir(&taken).unwrap();
    fs::write(taken.join("keep"), "ajeno").unwrap();
    let manifest = finished(Some(debloat()));
    let done = complete(&bundle(library.path(), &manifest), &manifest, HERMOSILLO).unwrap();
    assert_eq!(
        done.path.file_name().unwrap(),
        "26OCT24-195850_DEVYAT_03-48_MX-DEBLOATEANDO-MI-TELE-2[].devyat"
    );
    assert_eq!(names(&taken), ["keep"]);
}

#[test]
fn without_a_project_the_name_stays() {
    let library = tempdir().unwrap();
    let manifest = finished(None);
    let original = bundle(library.path(), &manifest);
    let done = complete(&original, &manifest, HERMOSILLO).unwrap();
    assert_eq!(done.path, original);
    assert!(stored(&original).project.is_none());
}

#[test]
fn a_failed_completion_leaves_the_session_as_it_was() {
    let library = tempdir().unwrap();
    let mut manifest = finished(Some(debloat()));
    manifest.screen_audio = Some(ScreenAudioAttachment::new(ScreenAudioState::Pending, None));
    let original = bundle(library.path(), &manifest);
    let before = fs::read(original.join(MANIFEST)).unwrap();
    let failed = complete(&original, &manifest, HERMOSILLO);
    assert_eq!(error_code(failed), code::INVALID_MANIFEST);
    assert_eq!(fs::read(original.join(MANIFEST)).unwrap(), before);
    assert_eq!(recovery::unfinished(library.path()).unwrap(), [original]);
}

/// An interruption between the rename and the last write: listed for recovery, and it can be finished.
#[test]
fn a_renamed_but_unfinished_bundle_can_be_completed() {
    let library = tempdir().unwrap();
    let manifest = finished(Some(debloat()));
    let renamed = library.path().join(NAME);
    fs::rename(bundle(library.path(), &manifest), &renamed).unwrap();
    assert_eq!(
        recovery::unfinished(library.path()).unwrap(),
        std::slice::from_ref(&renamed)
    );
    let done = complete(&renamed, &manifest, HERMOSILLO).unwrap();
    assert_eq!(done.path, renamed);
    assert!(done.manifest.warnings.is_empty());
}

#[test]
fn another_session_or_another_writer_stops_the_write() {
    let library = tempdir().unwrap();
    let manifest = finished(Some(debloat()));
    let original = bundle(library.path(), &manifest);
    let other = finished(Some(debloat()));
    assert_eq!(
        error_code(complete(&original, &other, HERMOSILLO)),
        code::SESSION_MISMATCH
    );
    assert_eq!(error_code(save(&original, &other)), code::SESSION_MISMATCH);

    // The lock of the Mac's writers: same folder, lowercase id.
    let path = library.path().join(format!(
        ".devyat-mutations/{}.lock",
        manifest.session_id.to_lowercase()
    ));
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let held = File::create(&path).unwrap();
    held.try_lock().unwrap();
    assert_eq!(
        error_code(complete(&original, &manifest, HERMOSILLO)),
        code::SESSION_BUSY
    );
    assert!(original.exists());
    drop(held);
    complete(&original, &manifest, HERMOSILLO).unwrap();
}

/// A damaged manifest is what an interruption may leave; the recorder's copy replaces it.
#[test]
fn a_damaged_manifest_does_not_stop_completion() {
    let library = tempdir().unwrap();
    let manifest = finished(None);
    let original = bundle(library.path(), &manifest);
    fs::write(original.join(MANIFEST), "{\"schemaVersion\": 3,").unwrap();
    assert_eq!(
        recovery::unfinished(library.path()).unwrap(),
        std::slice::from_ref(&original)
    );
    complete(&original, &manifest, HERMOSILLO).unwrap();
    assert_eq!(stored(&original).status, SessionStatus::Completed);
}

#[test]
fn sessions_of_the_same_second_get_their_own_folder() {
    let library = tempdir().unwrap();
    // The library is created when it is missing.
    let folder = library.path().join("Movies/devyat");
    let (first, second) = (finished(None), finished(None));
    create(&folder, &first, HERMOSILLO).unwrap();
    let path = create(&folder, &second, HERMOSILLO).unwrap();
    assert_eq!(
        names(&folder),
        [
            "devyat_2026-10-24_19-58-50.devyat",
            "devyat_2026-10-24_19-58-50_2.devyat"
        ]
    );
    assert_eq!(names(&path), ["manifest.json", "sources"]);
    assert_eq!(stored(&path).session_id, second.session_id);
}

#[test]
fn a_manifest_that_cannot_be_written_leaves_no_folder() {
    let library = tempdir().unwrap();
    let mut manifest = finished(None);
    manifest.preset.voice.gain_db = Real(f64::NAN);
    let created = create(library.path(), &manifest, 0);
    assert_eq!(error_code(created), code::INVALID_MANIFEST);
    assert!(names(library.path()).is_empty());
}

#[test]
fn unfinished_lists_interrupted_and_unreadable_sessions_only() {
    let library = tempdir().unwrap();
    let at = |name: &str| library.path().join(name);
    assert!(recovery::unfinished(&at("missing")).unwrap().is_empty());

    let interrupted = bundle(library.path(), &finished(None));
    // One of when the app was called Stalker.
    fs::create_dir(at("Stalker_2026.stalker")).unwrap();
    let before = fs::read(interrupted.join(MANIFEST)).unwrap();
    fs::create_dir(at("broken.devyat")).unwrap();
    fs::create_dir(at("folder")).unwrap();
    fs::write(at("file.devyat"), "").unwrap();
    // What Finder leaves after nüün releases a session.
    let residue = at("released.devyat");
    fs::create_dir_all(residue.join("sources")).unwrap();
    fs::write(residue.join(".DS_Store"), [0]).unwrap();
    assert_eq!(
        recovery::unfinished(library.path()).unwrap(),
        [
            interrupted.clone(),
            at("broken.devyat"),
            at("Stalker_2026.stalker")
        ]
    );
    // With media next to it, it is a damaged capture.
    fs::write(residue.join("sources/mic.mov"), [1]).unwrap();
    assert_eq!(
        recovery::unfinished(library.path()).unwrap(),
        [
            residue,
            interrupted.clone(),
            at("broken.devyat"),
            at("Stalker_2026.stalker")
        ]
    );
    assert_eq!(fs::read(interrupted.join(MANIFEST)).unwrap(), before);
}

#[test]
fn recovery_stays_inside_the_session_and_writes_outside() {
    let library = tempdir().unwrap();
    let original = bundle(library.path(), &finished(None));
    fs::write(library.path().join("private.mov"), "").unwrap();
    let screen = recovery::contained(&original, "screen.mov").unwrap();
    assert_eq!(fs::read(screen).unwrap(), b"video");
    for bad in ["../private.mov", "sources/../../private.mov", "."] {
        assert_eq!(
            error_code(recovery::contained(&original, bad)),
            code::UNSAFE_PATH,
            "{bad}"
        );
    }
    assert_eq!(
        error_code(recovery::contained(&original, "screen-2.mov")),
        code::STORAGE
    );

    let output = library.path().join("voz.wav");
    assert_eq!(recovery::new_output(&output).unwrap(), output);
    for bad in [
        original.join("voz.wav"),
        original.join("sources/voz.wav"),
        library.path().join("private.mov"),
    ] {
        assert_eq!(error_code(recovery::new_output(&bad)), code::UNSAFE_PATH);
    }
}

/// Over the 255 units a file system takes in a name: the session is still completed, under its first name.
#[test]
fn a_name_too_long_keeps_the_folder_with_a_warning() {
    let library = tempdir().unwrap();
    let project = SessionProject::new(&"p".repeat(160), &"c".repeat(160));
    let manifest = finished(Some(project));
    let original = bundle(library.path(), &manifest);
    let done = complete(&original, &manifest, HERMOSILLO).unwrap();
    assert_eq!(done.path, original);
    assert_eq!(stored(&original).status, SessionStatus::Completed);
    assert_eq!(done.manifest.warnings.len(), 1);
}

/// Windows refuses to rename a folder with an open file: the session is still completed, under its first name.
#[cfg(windows)]
#[test]
fn an_open_file_keeps_the_name_with_a_warning() {
    let library = tempdir().unwrap();
    let manifest = finished(Some(debloat()));
    let original = bundle(library.path(), &manifest);
    let open = File::open(original.join("screen.mov")).unwrap();
    let done = complete(&original, &manifest, HERMOSILLO).unwrap();
    drop(open);
    assert_eq!(done.path, original);
    let stored = stored(&original);
    assert_eq!(stored.status, SessionStatus::Completed);
    assert_eq!(stored.warnings.len(), 1);
    assert!(stored.warnings[0].starts_with("No se pudo renombrar la carpeta"));
}

#[cfg(windows)]
#[test]
fn a_missing_drive_is_an_error() {
    let missing = (b'D'..=b'Z')
        .rev()
        .map(|letter| PathBuf::from(format!("{}:\\", char::from(letter))))
        .find(|root| !root.exists())
        .expect("a free drive letter");
    let created = create(&missing.join("devyat"), &finished(None), 0);
    assert_eq!(error_code(created), code::STORAGE);
}

/// `offlineExternalLibraryNeverCreatesAFolderOnTheSystemDisk`.
#[cfg(target_os = "macos")]
#[test]
fn an_offline_volume_never_becomes_a_folder() {
    let id = Uuid::random().unwrap();
    let volume = PathBuf::from(format!("/Volumes/Devyat-offline-{id}"));
    let created = create(&volume.join("Library"), &finished(None), 0);
    assert_eq!(error_code(created), code::VOLUME_UNAVAILABLE);
    assert!(!volume.exists());
}

/// Links that look like a session are not sessions of this library. Needs a privilege on Windows.
#[cfg(unix)]
#[test]
fn links_are_neither_sessions_nor_sources() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let library = tempdir().unwrap();
    let manifest = finished(None);
    let original = bundle(library.path(), &manifest);
    symlink(&original, library.path().join("link.devyat")).unwrap();
    assert_eq!(
        recovery::unfinished(library.path()).unwrap(),
        std::slice::from_ref(&original)
    );
    let outside = library.path().join("private.mov");
    fs::write(&outside, "").unwrap();
    symlink(&outside, original.join("sources/system.mov")).unwrap();
    assert_eq!(
        error_code(recovery::contained(&original, "sources/system.mov")),
        code::UNSAFE_PATH
    );
    let mode = fs::metadata(original.join(MANIFEST)).unwrap().permissions();
    assert_eq!(mode.mode() & 0o777, 0o600);
}

#[test]
fn a_file_that_somebody_reads_is_still_replaced() {
    let folder = tempdir().unwrap();
    let path = folder.path().join("devyat.json");
    fs::write(&path, "antes").unwrap();
    let reader = File::open(&path).unwrap();
    let reading = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(60));
        drop(reader);
    });
    nu9ve_fs::atomic_write_with(&path, "después".as_bytes(), nu9ve_fs::SyncMode::Plain).unwrap();
    reading.join().unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "después");
}
