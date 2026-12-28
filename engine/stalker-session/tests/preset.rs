//! What a preset may be, how much it takes, and the sessions of Windows. The cases of CoreTests.swift and
//! MediaContractTests.swift.

mod common;

use common::screens;
use stalker_session::*;
use tempfile::tempdir;

fn preset() -> RecordingPreset {
    RecordingPreset::new("Clean").unwrap()
}

fn canvas(x: f64, width: f64) -> Canvas {
    Canvas {
        id: Uuid::random().unwrap(),
        name: "vista".into(),
        x: Real(x),
        y: Real(0.0),
        width: Real(width),
        height: Real(0.5),
    }
}

fn rejected(result: Result<()>) {
    assert_eq!(result.unwrap_err().code, code::INVALID_PRESET);
}

#[test]
fn an_incomplete_window_is_a_draft_that_cannot_record() {
    let mut preset = preset();
    preset.capture_mode = CaptureMode::Window;
    preset.validate(false).unwrap();
    rejected(preset.validate(true));
    preset.window_application_bundle_id = Some("chrome.exe".into());
    preset.window_title = Some(String::new());
    rejected(preset.validate(true));
    preset.window_title = Some("Ventana".into());
    preset.validate(true).unwrap();

    preset.capture_mode = CaptureMode::Region;
    preset.region.width = Real(f64::NAN);
    rejected(preset.validate(true));
    preset.region.width = Real(640.0);
    preset.region.x = Real(-1.0);
    rejected(preset.validate(true));
}

#[test]
fn rules_guard_hardware_encoding_and_app_scopes() {
    let mut preset = preset();
    preset.maximum_dimension = 5120;
    rejected(preset.validate(true));
    preset.codec = VideoCodec::Hevc;
    preset.validate(true).unwrap();
    preset.system_audio_scope = SystemAudioScope::OnlyApps;
    rejected(preset.validate(true));
    preset.validate(false).unwrap();
    preset.system_audio_bundle_ids = vec!["com.apple.Safari".into()];
    preset.validate(true).unwrap();
    preset.canvases = vec![canvas(0.8, 0.5)];
    rejected(preset.validate(true));
    preset.canvases = vec![canvas(0.5, 0.5), canvas(0.0, 0.5)];
    preset.validate(true).unwrap();
    preset.canvases[1].id = preset.canvases[0].id.clone();
    rejected(preset.validate(true));
    preset.canvases.clear();

    preset.display_uuid = Some("A".into());
    preset.additional_display_uuids = vec!["A".into()];
    rejected(preset.validate(true));
    assert_eq!(preset.active_additional_displays(), ["A"]);
    preset.capture_mode = CaptureMode::Window;
    assert!(preset.active_additional_displays().is_empty());
    preset.validate(false).unwrap();
    preset.additional_display_uuids = vec!["B".into(), "B".into()];
    rejected(preset.validate(false));
    preset.additional_display_uuids.clear();

    preset.voice.gain_db = Real(60.0);
    rejected(preset.validate(false));
    preset.voice = VoiceProcessing {
        channel: Some(0),
        level: VoiceLevelMode::Auto,
        ..VoiceProcessing::default()
    };
    preset.validate(false).unwrap();
    preset.voice.channel = Some(64);
    rejected(preset.validate(false));
}

#[test]
fn numbers_out_of_range_are_rejected() {
    type Change = fn(&mut RecordingPreset);
    let changes: [(&str, Change); 7] = [
        ("sin nombre", |p| p.name = "  ".into()),
        ("nombre largo", |p| p.name = "a".repeat(101)),
        ("cuadros", |p| p.frames_per_second = 29),
        ("dimensión", |p| p.maximum_dimension = 639),
        ("bitrate", |p| p.video_bitrate_mbps = 121),
        ("cuenta regresiva", |p| p.countdown_seconds = 4),
        ("apps", |p| {
            p.input.excluded_bundle_ids = vec!["x".into(); 51];
        }),
    ];
    for (name, change) in changes {
        let mut broken = preset();
        change(&mut broken);
        assert!(broken.validate(false).is_err(), "{name}");
    }
}

#[test]
fn windows_excludes_the_sound_of_one_app() {
    let mut preset = preset();
    preset.system_audio_scope = SystemAudioScope::ExcludeApps;
    preset.can_record(Platform::Windows).unwrap();
    preset.system_audio_bundle_ids = vec!["spotify.exe".into()];
    preset.can_record(Platform::Windows).unwrap();
    preset.system_audio_bundle_ids.push("discord.exe".into());
    rejected(preset.can_record(Platform::Windows));
    preset.can_record(Platform::Mac).unwrap();
    preset.validate(true).unwrap();
}

#[test]
fn the_picture_keeps_its_shape_without_growing() {
    assert_eq!(
        video_dimensions(6016.0, 3384.0, 3840).unwrap(),
        (3840, 2160)
    );
    assert_eq!(video_dimensions(801.0, 601.0, 3840).unwrap(), (800, 600));
    rejected(video_dimensions(f64::INFINITY, 5.0, 3840).map(|_| ()));
}

#[test]
fn space_counts_every_screen_and_copy() {
    let mut preset = preset();
    let bytes = |preset: &RecordingPreset, channels, rate| {
        let audio = AudioSpace {
            microphone_channels: channels,
            microphone_sample_rate: rate,
            ..AudioSpace::default()
        };
        bytes_per_minute(preset, &audio)
    };
    let video = 180_000_000;
    let system = 23_040_000;
    assert_eq!(bytes(&preset, 2, 48_000.0), video + 4 * 11_520_000);
    assert_eq!(bytes(&preset, 6, 48_000.0), video + system + 69_120_000);
    preset.voice.channel = Some(0); // input 1 alone: mono backup and mono voice
    assert_eq!(bytes(&preset, 6, 48_000.0), video + system + 11_520_000);
    assert_eq!(bytes(&preset, 6, 96_000.0), video + system + 23_040_000);
    preset.backup_all_inputs = true;
    assert_eq!(bytes(&preset, 6, 48_000.0), video + system + 40_320_000);
    assert_eq!(bytes(&preset, 6, 96_000.0), video + system + 80_640_000);
    // Compressing at the end does not lower what the recording needs while it runs.
    preset.compress_audio_backups = true;
    assert_eq!(bytes(&preset, 6, 48_000.0), video + system + 40_320_000);
    preset.additional_display_uuids = vec!["B".into()];
    assert_eq!(bytes(&preset, 6, 48_000.0), 2 * video + system + 40_320_000);

    // Windows: AAC in the picture's file, and float32 in the sources.
    let windows = AudioSpace {
        container: Container::Windows,
        backup_sample_bytes: 4,
        ..AudioSpace::default()
    };
    let clean = RecordingPreset::new("Clean").unwrap();
    assert_eq!(
        bytes_per_minute(&clean, &windows),
        video + 1_440_000 + 2 * 23_040_000 + 11_520_000
    );
}

#[test]
fn low_space_is_30_minutes_or_2_gib() {
    let space = |available_bytes, estimated_minutes| LibrarySpace {
        available_bytes,
        estimated_minutes,
    };
    assert!(space(5_700_000_000, Some(25)).is_low());
    assert!(!space(50_000_000_000, Some(200)).is_low());
    assert!(space(2_000_000_000, None).is_low());
    let measured = LibrarySpace::new(5_700_000_000, &preset(), &AudioSpace::default());
    assert_eq!(measured.estimated_minutes, Some(25));

    let root = tempdir().unwrap();
    assert_eq!(
        volume_folder(&root.path().join("a/b")).as_deref(),
        Some(root.path())
    );
}

#[test]
fn a_session_of_windows_has_its_own_names() {
    let mut preset = RecordingPreset::for_platform("Clean", Platform::Windows).unwrap();
    preset.voice.channel = Some(1);
    let producer = Producer::windows("0.6.0");
    let mut manifest =
        SessionManifest::for_capture(preset, &screens(2), "display:x", &producer).unwrap();
    assert_eq!(manifest.clock, "qpc");
    assert_eq!(manifest.producer_version, "0.6.0");
    assert_eq!(manifest.container(), Some(Container::Windows));
    let segment = manifest.add_segment(TrackKind::Microphone);
    assert_eq!(segment.id, "microphone-2");
    let paths: Vec<_> = manifest.tracks.iter().map(|t| &t.relative_path).collect();
    assert_eq!(
        paths,
        [
            "screen.mp4",
            "screen-2.mp4",
            "sources/system.wav",
            "sources/mic.wav",
            "sources/mic-2.wav"
        ]
    );
    manifest.validate().unwrap();
    // One session never mixes the files of two systems.
    for bad in [
        "sources/mic.mov",
        "sources/mic.mp4",
        "mic.wav",
        "sources/mic-0.wav",
        "sources/mic.WAV",
    ] {
        let mut broken = manifest.clone();
        broken.tracks[3].relative_path = bad.into();
        assert!(broken.validate().is_err(), "{bad}");
    }
    assert!(layout::is_valid("screen-2.mp4", TrackKind::Screen));
    assert!(layout::is_valid(
        "sources/system-9.wav",
        TrackKind::SystemAudio
    ));
    assert!(!layout::is_valid("screen.wav", TrackKind::Screen));
}

#[test]
fn the_recorder_says_what_each_track_holds() {
    let mut preset = preset();
    assert_eq!(
        preset.signal_captures(),
        ["screen", "system_audio", "microphone"]
    );
    assert_eq!(preset.backup_input_of(6), None);
    preset.voice.channel = Some(1);
    assert_eq!(preset.backup_input_of(6), Some(1));
    assert_eq!(preset.backup_input_of(2), Some(1));
    assert_eq!(preset.backup_input_of(1), None);
    preset.voice.channel = Some(9);
    assert_eq!(preset.backup_input_of(6), Some(5));
    let kept = preset.backup_input_of(6);
    preset.backup_all_inputs = true;
    assert_eq!(preset.backup_input_of(6), None);

    let mut manifest = SessionManifest::new(preset, &screens(2), "test").unwrap();
    let microphone = manifest.tracks.last_mut().unwrap();
    microphone.set_audio_format(48_000.0, 6, kept);
    assert_eq!(microphone.channels, Some(1));
    assert_eq!(microphone.inputs, Some(vec![5]));
    assert_eq!(microphone.device_channels, Some(6));
    microphone.set_audio_format(48_000.0, 6, None);
    assert_eq!(microphone.channels, Some(6));
    assert!(microphone.inputs.is_none() && microphone.device_channels.is_none());
    microphone.accepted_samples = 5;

    manifest.tracks[0].dropped_samples = 1;
    let issue = "El micrófono cambió.".to_owned();
    manifest.add_capture_warnings(&[issue.clone(), issue.clone()]);
    assert_eq!(manifest.warnings.len(), 4);
    assert!(manifest.warnings[0].starts_with("screen-2.mov"));
    assert!(manifest.warnings[1].contains("audio de la computadora"));
    assert!(manifest.warnings[2].contains("droppedSamples"));
    assert_eq!(manifest.warnings[3], issue);
}
