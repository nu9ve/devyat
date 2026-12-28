//! The manifest: the producer's fixture, and the cases of CoreTests.swift and MediaContractTests.swift.

mod common;

use common::{finished, manifest, screens};
use serde_json::{Value, json};
use stalker_session::*;

/// Written by Swift (Stalker 0.5) with synthetic values: not a real session.
const FIXTURE: &[u8] = include_bytes!("../../../Tests/Fixtures/retitle/stalker-v3.json");

fn rejected(manifest: &SessionManifest) {
    assert_eq!(
        manifest.validate().unwrap_err().code,
        code::INVALID_MANIFEST
    );
}

#[test]
fn the_v3_fixture_reads_and_writes_back() {
    let manifest = SessionManifest::from_json(FIXTURE).unwrap();
    manifest.validate().unwrap();
    assert_eq!(manifest.status, SessionStatus::Completed);
    assert_eq!(manifest.created_at.to_string(), "2026-10-28T17:00:00Z");
    assert_eq!(
        manifest.epoch,
        Some(MediaTime::new(9_000_000_000, 1_000_000))
    );
    assert_eq!(manifest.tracks.len(), 3);

    let written = manifest.to_json().unwrap();
    assert_eq!(SessionManifest::from_json(&written).unwrap(), manifest);
    // As Swift's Codable: a key added after 0.5 gets its default, and an unknown one is dropped.
    let mut expected: Value = serde_json::from_slice(FIXTURE).unwrap();
    expected["preset"]["backupAllInputs"] = json!(false);
    assert!(
        expected
            .as_object_mut()
            .unwrap()
            .remove("futureOptional")
            .is_some()
    );
    assert_eq!(serde_json::from_slice::<Value>(&written).unwrap(), expected);
}

#[test]
fn multicam_keeps_sync_separate_from_the_mix() {
    let mut preset = RecordingPreset::new("Multicam").unwrap();
    preset.microphone_purpose = MicrophonePurpose::SyncReference;
    let manifest = SessionManifest::new(preset, &screens(1), "test").unwrap();
    let track = |kind| manifest.tracks_of(kind).next().unwrap();
    let microphone = track(TrackKind::Microphone);
    assert!(microphone.use_for_sync && !microphone.include_in_mix);
    let system = track(TrackKind::SystemAudio);
    assert!(!system.use_for_sync && system.include_in_mix);
    manifest.validate().unwrap();
}

#[test]
fn sources_that_are_off_have_no_track() {
    let mut preset = RecordingPreset::new("Pantalla").unwrap();
    preset.microphone_enabled = false;
    preset.system_audio_enabled = false;
    let manifest = SessionManifest::new(preset, &screens(1), "test").unwrap();
    assert_eq!(manifest.tracks.len(), 1);
    let audio = manifest.screen_audio.as_ref().unwrap();
    assert_eq!(audio.state, ScreenAudioState::NotRequested);
    manifest.validate().unwrap();
}

#[test]
fn traversal_and_broken_timing_are_rejected() {
    let mut broken = manifest();
    broken.tracks[0].relative_path = "../../private.mov".into();
    rejected(&broken);

    let mut broken = manifest();
    broken.tracks[0].accepted_samples = 1;
    rejected(&broken); // samples without timestamps
    broken.tracks[0].first_pts = Some(MediaTime::new(10, 10));
    broken.tracks[0].last_end_pts = Some(MediaTime::new(5, 10));
    rejected(&broken);
    broken.tracks[0].last_end_pts = Some(MediaTime::new(15, 0));
    rejected(&broken);
    broken.tracks[0].last_end_pts = Some(MediaTime::new(15, 10));
    broken.validate().unwrap();
}

#[test]
fn each_rule_of_the_contract_is_checked() {
    type Change = fn(&mut SessionManifest);
    let gap = |start, end| {
        Some(vec![TimeGap {
            start: MediaTime::new(start, 1000),
            end: MediaTime::new(end, 1000),
        }])
    };
    let changes: [(&str, Change); 14] = [
        ("versión futura", |m| m.schema_version = 4),
        ("versión cero", |m| m.schema_version = 0),
        ("otro productor", |m| m.producer = "otro".into()),
        ("sin tamaño", |m| m.width = 1),
        ("sin pistas", |m| m.tracks.clear()),
        ("pantalla después", |m| m.tracks.swap(0, 1)),
        ("id repetido", |m| m.tracks[2].id = "systemAudio".into()),
        ("sin origen", |m| m.time_origin = None),
        ("stream distinto", |m| m.tracks[0].stream_index = 1),
        ("conteo negativo", |m| m.tracks[1].dropped_samples = -1),
        ("duración negativa", |m| {
            m.duration = Some(MediaTime::new(-1, 1))
        }),
        ("reloj sin escala", |m| m.epoch = Some(MediaTime::new(1, 0))),
        ("eventos fuera", |m| {
            m.outputs.as_mut().unwrap().events = Some("../events.ndjson".into());
        }),
        ("highlights fuera", |m| {
            m.outputs.as_mut().unwrap().highlights = Some("otro.json".into());
        }),
    ];
    for (name, change) in changes {
        let mut broken = manifest();
        change(&mut broken);
        assert!(broken.validate().is_err(), "{name}");
    }
    let mut gaps = manifest();
    gaps.tracks[1].gaps = gap(1000, 2000);
    gaps.validate().unwrap();
    gaps.tracks[1].activity = gap(2000, 2000);
    rejected(&gaps);
}

#[test]
fn canvases_stay_inside_a_screen() {
    let mut preset = RecordingPreset::new("Vistas").unwrap();
    preset.canvases = vec![Canvas {
        id: Uuid::random().unwrap(),
        name: "terminal".into(),
        x: Real(0.0),
        y: Real(0.0),
        width: Real(0.5),
        height: Real(1.0),
    }];
    let valid = SessionManifest::new(preset, &screens(2), "test").unwrap();
    valid.validate().unwrap();
    let canvas = |change: fn(&mut ManifestCanvas)| {
        let mut broken = valid.clone();
        change(&mut broken.canvases.as_mut().unwrap()[0]);
        broken
    };
    rejected(&canvas(|c| c.track_id = "microphone".into()));
    rejected(&canvas(|c| c.rect[2] = Real(1.1)));
    rejected(&canvas(|c| c.rect[0] = Real(f64::NAN)));
    rejected(&canvas(|c| c.rect.truncate(3)));
    canvas(|c| c.track_id = "screen-2".into())
        .validate()
        .unwrap();
}

#[test]
fn a_completed_session_has_a_final_screen_audio_state() {
    let mut manifest = manifest();
    manifest.status = SessionStatus::Completed;
    rejected(&manifest);
    manifest.screen_audio = None;
    rejected(&manifest);
    manifest.screen_audio = finished(None).screen_audio;
    manifest.validate().unwrap();
}

#[test]
fn layout_accepts_segments_and_rejects_everything_else() {
    let preset = RecordingPreset::new("Dos pantallas").unwrap();
    let mut manifest = SessionManifest::new(preset, &screens(2), "test").unwrap();
    let paths: Vec<_> = manifest.tracks.iter().map(|t| &t.relative_path).collect();
    assert_eq!(
        paths,
        [
            "screen.mov",
            "screen-2.mov",
            "sources/system.mov",
            "sources/mic.mov"
        ]
    );
    assert_eq!(
        manifest.file_origin(&manifest.tracks[2]),
        Some(MediaTime::ZERO)
    );
    let segment = manifest.add_segment(TrackKind::Microphone);
    assert_eq!(segment.id, "microphone-2");
    assert_eq!(segment.relative_path, "sources/mic-2.mov");
    assert!(segment.use_for_sync);
    manifest.validate().unwrap();
    for bad in [
        "sources/../screen.mov",
        "/tmp/mic.mov",
        "sources/mic-0.mov",
        "mic.mov",
        "sources/mic.wav",
        "sources\\mic.mov",
        "sources/mic-1000.mov",
        "sources/mic-.mov",
        "sources/mic-+1.mov",
        "C:/mic.mov",
    ] {
        let mut broken = manifest.clone();
        broken.tracks[3].relative_path = bad.into();
        rejected(&broken);
    }
    assert!(layout::is_valid(
        "sources/mic-999.mov",
        TrackKind::Microphone
    ));
    assert!(layout::is_valid("screen-99.mov", TrackKind::Screen));
    assert!(!layout::is_valid("screen-100.mov", TrackKind::Screen));
    let mut broken = manifest.clone();
    broken.outputs.as_mut().unwrap().voice = Some("../voice.wav".into());
    rejected(&broken);
}

/// The JSON of `legacyV2ManifestStillDecodesAndKeepsItsPerFileOrigins`.
#[test]
fn a_v2_manifest_keeps_its_per_file_origins() {
    let json = r#"
    {"schemaVersion":2,"producer":"stalker","producerVersion":"0.2.0",
     "sessionID":"1557285f-25cf-4a76-a7f3-92bc7df05fe1",
     "createdAt":"2026-10-20T18:00:00Z","status":"completed","clock":"coremedia-host-clock",
     "screenAudio":{"state":"embedded","sourceTrackID":"systemAudio"},
     "preset":{"id":"8FA736CE-EACB-4728-A768-78536B17C3B0","name":"Clean","captureMode":"display",
       "region":{"x":0,"y":0,"width":1280,"height":720},
       "microphoneEnabled":true,"systemAudioEnabled":true,"codec":"h264","framesPerSecond":30,"maximumDimension":3840,
       "videoBitrateMbps":24,"showsCursor":true,"showsMouseClicks":false,"microphonePurpose":"voice"},
     "tracks":[
       {"id":"screen","kind":"screen","relativePath":"screen.mov","streamIndex":0,"useForSync":false,"includeInMix":true,
        "firstPTS":{"value":2,"timescale":10},"lastEndPTS":{"value":30,"timescale":10},"acceptedSamples":5,"droppedSamples":0},
       {"id":"systemAudio","kind":"systemAudio","relativePath":"systemAudio.mov","streamIndex":0,"useForSync":false,"includeInMix":true,
        "firstPTS":{"value":3,"timescale":10},"lastEndPTS":{"value":30,"timescale":10},"acceptedSamples":5,"droppedSamples":0,
        "sampleRate":48000,"channels":2}],
     "warnings":[],"captureSource":"display:x","width":1920,"height":1080}"#;
    let manifest = SessionManifest::from_json(json.as_bytes()).unwrap();
    manifest.validate().unwrap();
    assert!(!manifest.uses_session_origin() && manifest.time_origin.is_none());
    assert_eq!(
        manifest.file_origin(&manifest.tracks[1]),
        Some(MediaTime::new(3, 10))
    );
    assert_eq!(manifest.preset.input, InputCaptureSettings::default());
    assert!(manifest.preset.canvases.is_empty() && !manifest.preset.voice.is_active());
    // Swift writes UUIDs in uppercase; reading accepts both.
    assert_eq!(
        manifest.session_id.as_str(),
        "1557285F-25CF-4A76-A7F3-92BC7DF05FE1"
    );
    let mut segments = manifest.clone();
    segments.tracks[1].relative_path = "sources/system.mov".into();
    rejected(&segments);
}

#[test]
fn the_mouse_switch_of_0_3_0_becomes_three() {
    let read = |json: &str| serde_json::from_str::<InputCaptureSettings>(json).unwrap();
    let old = read(r#"{"keyboard":"shortcuts","mouse":true,"excludedBundleIDs":["x"]}"#);
    assert!(old.clicks && old.scroll && old.cursor);
    assert_eq!(old.clipboard, ClipboardCapture::Off);
    assert_eq!(old.excluded_bundle_ids, ["x"]);
    let mixed = read(r#"{"mouse":true,"cursor":false,"clipboard":null}"#);
    assert!(mixed.clicks && !mixed.cursor);
    assert!(!serde_json::to_string(&old).unwrap().contains("mouse"));
}

#[test]
fn the_project_is_optional_and_versioned() {
    let mut manifest = finished(Some(common::debloat()));
    let json = String::from_utf8(manifest.to_json().unwrap()).unwrap();
    assert!(json.contains("\"project\" : {") && json.contains("\"version\" : 1"));
    // A later version with other fields still reads and passes.
    let future = json.replace("\"version\" : 1", "\"version\" : 2, \"profile\" : \"e64\"");
    let future = SessionManifest::from_json(future.as_bytes()).unwrap();
    future.validate().unwrap();
    assert_eq!(future.project.unwrap().version, 2);

    for project in [
        SessionProject::new("proyecto", " "),
        SessionProject {
            version: 0,
            ..common::debloat()
        },
    ] {
        manifest.project = Some(project);
        assert_eq!(manifest.validate().unwrap_err().code, code::INVALID_PROJECT);
    }
    let json = String::from_utf8(finished(None).to_json().unwrap()).unwrap();
    assert!(!json.contains("\"project\"") && !json.contains("null"));
}

#[test]
fn damaged_json_is_an_error() {
    let full = String::from_utf8(manifest().to_json().unwrap()).unwrap();
    for bad in [
        String::new(),
        "{}".into(),
        full[..full.len() / 2].into(),
        full.replace("\"preparing\"", "\"otro\""),
        full.replace("\"warnings\"", "\"avisos\""),
        full.replace("\"width\" : 1280", "\"width\" : null"),
    ] {
        assert_ne!(bad, full);
        let error = SessionManifest::from_json(bad.as_bytes()).unwrap_err();
        assert_eq!(error.code, code::INVALID_MANIFEST);
    }
    let mut infinite = manifest();
    infinite.preset.region.x = Real(f64::INFINITY);
    assert_eq!(infinite.to_json().unwrap_err().code, code::INVALID_MANIFEST);
}
