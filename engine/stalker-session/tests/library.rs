//! `presets.json` and `library.json`: the cases of CoreTests.swift and MediaContractTests.swift.

mod common;

use common::{debloat, finished};
use serde_json::{Value, json};
use stalker_session::*;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

/// An absolute folder that does not have to exist.
fn folder(name: &str) -> String {
    if cfg!(windows) {
        format!("C:\\Users\\x\\{name}")
    } else {
        format!("/Users/x/{name}")
    }
}

fn library() -> PresetLibrary {
    PresetLibrary::new(&folder("Movies"), Platform::Mac).unwrap()
}

fn store(root: &Path) -> PresetStore {
    PresetStore::new(root.join("presets.json"))
}

fn load(store: &PresetStore) -> Result<PresetLibrary> {
    store.load(&folder("unused"), &[], Platform::Mac)
}

#[test]
fn a_new_library_has_the_three_presets() {
    let library = library();
    library.validate().unwrap();
    let names: Vec<_> = library.presets.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Clean", "Multicam", "Tutorial"]);
    assert_eq!(library.selected_preset().unwrap().name, "Clean");
    assert!(!library.presets[0].input.is_enabled());
    assert_eq!(
        library.presets[1].microphone_purpose,
        MicrophonePurpose::SyncReference
    );
    let input = &library.presets[2].input;
    assert_eq!(input.keyboard, KeyboardCapture::Shortcuts);
    assert_eq!(input.clipboard, ClipboardCapture::Names);
    assert!(input.clicks && input.scroll && input.cursor);
    assert_eq!(
        input.excluded_bundle_ids,
        InputCaptureSettings::MAC_EXCLUSIONS
    );
    let windows = PresetLibrary::new(&folder("Videos"), Platform::Windows).unwrap();
    for preset in &windows.presets {
        assert_eq!(
            preset.input.excluded_bundle_ids,
            InputCaptureSettings::WINDOWS_EXCLUSIONS
        );
    }
}

#[test]
fn presets_survive_a_restart_with_their_device_and_region() {
    let root = tempdir().unwrap();
    let store = store(root.path());
    let mut library = library();
    let preset = &mut library.presets[1];
    preset.microphone_device_id = Some("persistent-device-uid".into());
    preset.capture_mode = CaptureMode::Region;
    preset.display_uuid = Some("persistent-display-uuid".into());
    preset.region = CaptureRegion {
        x: Real(25.0),
        y: Real(35.0),
        width: Real(900.0),
        height: Real(600.0),
    };
    preset.codec = VideoCodec::Hevc;
    library.selected_preset_id = preset.id.clone();
    store.save(&library).unwrap();
    let restored = load(&store).unwrap();
    assert_eq!(restored, library);
    assert_eq!(
        restored.selected_preset().unwrap().microphone_purpose,
        MicrophonePurpose::SyncReference
    );
}

#[test]
fn the_keys_are_those_of_swift() {
    let root = tempdir().unwrap();
    let store = store(root.path());
    let mut library = library();
    library.output_directory_is_custom = Some(true);
    library.archiver_script = Some(folder("nu9ve.py"));
    library.last_session_path = Some(folder("last.stalker"));
    library.moved_from_output = Some(folder("Downloads"));
    store.save(&library).unwrap();
    let stored: Value = serde_json::from_slice(&fs::read(store.path()).unwrap()).unwrap();
    let mut keys: Vec<_> = stored.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "archiverScript",
            "lastSessionPath",
            "outputDirectory",
            "outputDirectoryIsCustom",
            "presets",
            "revealAfterRecording",
            "schemaVersion",
            "selectedPresetID"
        ]
    );
}

#[test]
fn damaged_and_future_files_are_kept_and_block_until_a_reset() {
    let mut future = serde_json::to_value(library()).unwrap();
    future["schemaVersion"] = json!(999);
    for original in [
        b"{\"schemaVersion\": 999, corrupt".to_vec(),
        serde_json::to_vec(&future).unwrap(),
    ] {
        let root = tempdir().unwrap();
        let store = store(root.path());
        fs::write(store.path(), &original).unwrap();
        assert_eq!(load(&store).unwrap_err().code, code::INVALID_LIBRARY);
        assert_eq!(
            store.save(&library()).unwrap_err().code,
            code::INVALID_LIBRARY
        );
        assert_eq!(fs::read(store.path()).unwrap(), original);

        let library = library();
        let backup = store.reset(&library).unwrap().unwrap();
        assert_eq!(fs::read(&backup).unwrap(), original);
        let name = backup.file_name().unwrap().to_str().unwrap();
        assert!(name.starts_with("presets-unreadable-") && name.ends_with(".json"));
        assert_eq!(load(&store).unwrap(), library);
    }
    let root = tempdir().unwrap();
    assert_eq!(store(root.path()).reset(&library()).unwrap(), None);
}

#[test]
fn repeated_and_dangling_presets_are_rejected() {
    type Change = fn(&mut PresetLibrary);
    let changes: [(&str, Change); 7] = [
        ("id repetido", |l| l.presets[1].id = l.presets[0].id.clone()),
        ("selección ausente", |l| {
            l.selected_preset_id = Uuid::random().unwrap();
        }),
        ("sin presets", |l| l.presets.clear()),
        ("carpeta relativa", |l| l.output_directory = "Movies".into()),
        ("motor relativo", |l| {
            l.archiver_script = Some("nu9ve.py".into());
        }),
        ("preset inválido", |l| l.presets[2].name = " ".into()),
        ("proyecto inválido", |l| {
            l.last_project = Some(SessionProject::new("proyecto", " "));
        }),
    ];
    for (name, change) in changes {
        let mut broken = library();
        change(&mut broken);
        assert!(broken.validate().is_err(), "{name}");
    }
}

#[test]
fn version_1_migrates_without_touching_the_file() {
    let root = tempdir().unwrap();
    let store = store(root.path());
    let id = Uuid::random().unwrap();
    let output = folder("Movies");
    let stored = json!({
        "schemaVersion": 1, "selectedPresetID": id.as_str(), "outputDirectory": output,
        "presets": [{
            "id": id.as_str(), "name": "Clean", "captureMode": "display",
            "region": {"x": 0, "y": 0, "width": 1280, "height": 720},
            "microphoneEnabled": true, "systemAudioEnabled": true, "codec": "h264", "framesPerSecond": 30,
            "maximumDimension": 3840, "videoBitrateMbps": 24, "showsCursor": true, "showsMouseClicks": true,
            "microphonePurpose": "voice"
        }]
    });
    let bytes = serde_json::to_vec(&stored).unwrap();
    fs::write(store.path(), &bytes).unwrap();
    let library = store
        .load(&output, &[folder("Downloads")], Platform::Mac)
        .unwrap();
    assert_eq!(library.schema_version, 2);
    assert_eq!(library.output_directory, output);
    assert_eq!(library.moved_from_output, None);
    let preset = &library.presets[0];
    assert!(preset.shows_mouse_clicks && !preset.compress_audio_backups);
    assert_eq!(preset.system_audio_scope, SystemAudioScope::All);
    assert_eq!(preset.input.keyboard, KeyboardCapture::Off);
    assert!(!library.reveal_after_recording);
    assert_eq!(fs::read(store.path()).unwrap(), bytes);
    // The next save writes version 2.
    store.save(&library).unwrap();
    assert_eq!(load(&store).unwrap(), library);
}

#[test]
fn the_default_folder_moves_unless_the_person_chose_it() {
    let root = tempdir().unwrap();
    let store = store(root.path());
    let (downloads, movies) = (folder("Downloads"), folder("Movies"));
    let legacy = [downloads.clone()];
    let mut library = PresetLibrary::new(&downloads, Platform::Mac).unwrap();
    store.save(&library).unwrap();
    let moved = store.load(&movies, &legacy, Platform::Mac).unwrap();
    assert_eq!(moved.output_directory, movies);
    assert_eq!(moved.moved_from_output.as_ref(), Some(&downloads));

    library.output_directory_is_custom = Some(true);
    store.save(&library).unwrap();
    let kept = store.load(&movies, &legacy, Platform::Mac).unwrap();
    assert_eq!(kept.output_directory, downloads);
    assert_eq!(kept.moved_from_output, None);

    library.last_project = Some(debloat());
    library.last_country = Some("MX".into());
    store.save(&library).unwrap();
    assert_eq!(load(&store).unwrap().last_project, Some(debloat()));
}

#[test]
fn the_project_draft_survives_a_restart() {
    let root = tempdir().unwrap();
    let store = store(root.path());
    let mut library = library();
    library.last_project = Some(debloat());
    library.draft_project_name = Some("escrito por mí".into());
    library.draft_project_country = Some("MX".into());
    library.presets[0].compress_audio_backups = true;
    store.save(&library).unwrap();
    let restored = load(&store).unwrap();
    assert_eq!(restored, library);
    assert!(restored.selected_preset().unwrap().compress_audio_backups);
    library.draft_project_name = None;
    store.save(&library).unwrap();
    assert_eq!(load(&store).unwrap().draft_project_name, None);
}

#[test]
fn the_pointer_remembers_earlier_folders() {
    let root = tempdir().unwrap();
    let file = root.path().join("library.json");
    let (movies, downloads, other) = (folder("Movies"), folder("Downloads"), folder("SSD"));
    let publish = |path: &str, extra: &[String], seconds| {
        let now = Timestamp::from_unix(seconds).unwrap();
        LibraryPointer::publish(&file, path, extra, None, now).unwrap()
    };
    publish(&movies, std::slice::from_ref(&downloads), 1);
    let moved = publish(&other, &[], 2);
    let same = publish(&other, &[], 3);
    assert_eq!(same, moved, "nothing changed, nothing is written");
    assert_eq!(LibraryPointer::read(&file), Some(same.clone()));
    assert_eq!(same.schema, "stalker-library/1");
    assert_eq!(same.path, other);
    assert_eq!(same.previous, [movies, downloads]);
}

#[test]
fn the_pointer_carries_the_recent_project() {
    let root = tempdir().unwrap();
    let file = root.path().join("library.json");
    let library = folder("Movies");
    let bundle = root.path().join("x.stalker");
    let recent = RecentSession::new(&finished(Some(debloat())), &bundle).unwrap();
    assert_eq!(recent.project, "debloateando mi tele");
    let now = Timestamp::now();
    LibraryPointer::publish(&file, &library, &[], Some(recent.clone()), now).unwrap();
    // Publishing the folder again keeps the recent session.
    let pointer = LibraryPointer::publish(&file, &library, &[], None, now).unwrap();
    assert_eq!(pointer.recent_session, Some(recent));
    assert_eq!(RecentSession::new(&finished(None), &bundle), None);
}
