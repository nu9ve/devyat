//! A real session: it records the main display and what sounds on this computer.
#![cfg(windows)]

use stalker_capture::recorder::{Recorder, RecorderEvent, RecorderOptions};
use stalker_capture::{decode, media_info, remux};
use stalker_session::{
    MANIFEST, RecordingPreset, ScreenAudioState, SessionManifest, SessionStatus, TrackKind, Uuid,
    layout,
};
use stalker_voice::{SampleFormat, WavWriter, WaveFormat};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn preset() -> RecordingPreset {
    let mut preset = RecordingPreset::new("Prueba").unwrap();
    preset.system_audio_enabled = true;
    // A machine for tests may have none, and then nothing would be recorded.
    preset.microphone_enabled = false;
    preset.shows_mouse_clicks = true;
    preset.input.cursor = true;
    preset
}

fn options(library: &Path, preset: RecordingPreset) -> RecorderOptions {
    RecorderOptions {
        preset,
        library: library.to_owned(),
        session_id: Uuid::random().unwrap(),
        project: None,
        app_version: "0.0.0".to_owned(),
        own_hotkeys: Vec::new(),
    }
}

#[test]
fn a_preset_that_cannot_record_leaves_no_folder() {
    let library = tempfile::tempdir().unwrap();
    let mut preset = preset();
    preset.frames_per_second = 0;
    let started = Recorder::start(options(library.path(), preset), Arc::new(|_| {}));
    assert!(started.is_err());
    assert_eq!(std::fs::read_dir(library.path()).unwrap().count(), 0);
}

#[test]
#[ignore = "graba la pantalla y el audio de este equipo durante tres segundos"]
fn three_seconds_of_this_computer_are_a_whole_session() {
    let library = tempfile::tempdir().unwrap();
    let events = Arc::new(Mutex::new(Vec::new()));
    let heard = Arc::clone(&events);
    let recorder = Recorder::start(
        options(library.path(), preset()),
        Arc::new(move |event| heard.lock().unwrap().push(event)),
    )
    .unwrap();
    assert_eq!(recorder.captures().first(), Some(&"screen"));
    assert!(recorder.screen().bounds.width > 0);
    assert!(recorder.take_levels().microphone_db.is_none());
    std::thread::sleep(Duration::from_secs(3));
    let done = recorder.stop(None).unwrap();
    // Asked again, it answers the same.
    assert_eq!(recorder.stop(None).unwrap(), done);
    drop(recorder);

    let events = events.lock().unwrap();
    let failed = |event: &RecorderEvent| matches!(event, RecorderEvent::Failed(_));
    assert!(!events.iter().any(failed), "{events:?}");
    assert_eq!(done.problem, None);
    let manifest =
        SessionManifest::from_json(&std::fs::read(done.folder.join(MANIFEST)).unwrap()).unwrap();
    manifest.validate().unwrap();
    assert_eq!(manifest, done.manifest);
    assert_eq!(manifest.status, SessionStatus::Completed);
    let seconds = manifest.duration.unwrap().seconds();
    assert!((2.9..4.5).contains(&seconds), "{seconds}");

    let screen = manifest.tracks_of(TrackKind::Screen).next().unwrap();
    assert!(screen.accepted_samples > 0);
    let movie = done.folder.join(&screen.relative_path);
    let length = media_info::describe(&movie).unwrap().duration_s.unwrap();
    assert!((length - seconds).abs() < 0.2, "{length} y {seconds}");
    let outputs = manifest.outputs.as_ref().unwrap();
    assert_eq!(outputs.events.as_deref(), Some(layout::EVENTS));
    assert!(done.folder.join(layout::HIGHLIGHTS).is_file());

    // With silence from start to end there is no sound to attach.
    let audio = manifest.screen_audio.as_ref().unwrap();
    if audio.state == ScreenAudioState::Embedded {
        let copy = library.path().join("respaldo.mp4");
        remux::remux(&movie, &copy).unwrap();
        let copied = media_info::describe(&copy).unwrap();
        assert_eq!(copied.streams.len(), 2);
    } else {
        assert_eq!(audio.state, ScreenAudioState::NoSamples);
    }
    a_movie_gets_the_sound_of_another_file(library.path(), &movie, length);
}

/// What closes a session whose movie lost part of its sound: second X of the file is second X of the movie.
fn a_movie_gets_the_sound_of_another_file(folder: &Path, movie: &Path, length: f64) {
    const RATE: usize = 48_000;
    let (sound, output) = (folder.join("system.wav"), folder.join("rehecho.mp4"));
    let format = WaveFormat {
        sample_rate: RATE as u32,
        channels: 2,
        sample: SampleFormat::Pcm16,
    };
    // Shorter than the movie, with a tenth of a second of noise at 1.5 s.
    let mut samples = vec![0.0_f32; 2 * RATE * 2];
    for (index, sample) in samples[3 * RATE..][..RATE / 5].iter_mut().enumerate() {
        *sample = if index / 2 % 48 < 24 { 0.5 } else { -0.5 };
    }
    let mut writer = WavWriter::create(&sound, format).unwrap();
    writer.write(&samples).unwrap();
    writer.finish().unwrap();
    remux::attach_sound(movie, &sound, &output).unwrap();

    let made = media_info::describe(&output).unwrap();
    assert_eq!(made.streams.len(), 2);
    assert!((made.duration_s.unwrap() - length).abs() < 0.1);
    let heard = decode::decode(&output, 0.0, length).unwrap().samples;
    let loud = |sample: &&f32| sample.abs() > 0.2;
    let first = heard.iter().position(|sample| loud(&sample)).unwrap() as f64;
    let start = first / 2.0 / RATE as f64;
    assert!((start - 1.5).abs() < 0.005, "{start}");
    assert!(remux::attach_sound(movie, &sound, &output).is_err());
}
