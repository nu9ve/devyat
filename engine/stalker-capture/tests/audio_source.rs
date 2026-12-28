//! The files of an audio track, from buffers made by hand: no device is opened.
#![cfg(windows)]

use stalker_capture::audio::source::{SourceOptions, SourceReport, SourceWriter};
use stalker_capture::audio::{AudioBuffer, AudioEvent, AudioFormat, AudioSink};
use stalker_capture::clock::{Epoch, TICKS_PER_SECOND};
use stalker_capture::{Error, code};
use stalker_session::{Producer, RecordingPreset, SessionManifest, TrackKind};
use stalker_voice::WavReader;
use std::path::Path;
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

/// 10 ms.
const BLOCK: i64 = TICKS_PER_SECOND / 100;
const MONO: AudioFormat = AudioFormat {
    sample_rate: 48_000,
    channels: 1,
};
const SIX: AudioFormat = AudioFormat {
    sample_rate: 44_100,
    channels: 6,
};

struct Track {
    writer: SourceWriter,
    epoch: Epoch,
    folder: TempDir,
    issues: Arc<Mutex<Vec<String>>>,
}

fn preset() -> RecordingPreset {
    let mut preset = RecordingPreset::new("Prueba").unwrap();
    preset.microphone_enabled = true;
    preset.system_audio_enabled = true;
    preset
}

impl Track {
    fn new(kind: TrackKind, preset: &RecordingPreset) -> Self {
        let folder = tempfile::tempdir().unwrap();
        std::fs::create_dir(folder.path().join("sources")).unwrap();
        // Close to now, so that nobody misses the microphone.
        let epoch = Epoch::now();
        let issues = Arc::new(Mutex::new(Vec::new()));
        let told = Arc::clone(&issues);
        let writer = SourceWriter::create(
            SourceOptions::new(kind, folder.path(), epoch, preset),
            move |issue| told.lock().unwrap().push(issue),
        )
        .unwrap();
        Self {
            writer,
            epoch,
            folder,
            issues,
        }
    }

    /// Writes 10 ms with one value in each channel, `start` ticks after the epoch.
    fn write(&self, start: i64, format: AudioFormat, frame: &[f32]) {
        let frames = format.sample_rate as usize / 100;
        self.writer.write(AudioBuffer {
            samples: &frame.repeat(frames),
            format,
            ticks: self.epoch.ticks() + start,
            is_discontinuous: false,
        });
    }

    fn finish(&self, end: i64) -> SourceReport {
        self.writer.finish(self.epoch.ticks() + end)
    }

    fn read(&self, path: &str) -> (u16, Vec<f32>) {
        read(self.folder.path(), path)
    }

    fn issues(&self) -> Vec<String> {
        self.issues.lock().unwrap().clone()
    }
}

fn read(folder: &Path, path: &str) -> (u16, Vec<f32>) {
    let mut reader = WavReader::open(&folder.join(path)).unwrap();
    let mut samples = Vec::new();
    let frames = reader.frames() as usize;
    assert_eq!(reader.read(frames, &mut samples).unwrap(), frames);
    (reader.format().channels, samples)
}

fn is_near(sample: f32, expected: f32) -> bool {
    (sample - expected).abs() < 0.001
}

#[test]
fn sound_is_where_it_was_heard() {
    let track = Track::new(TrackKind::SystemAudio, &preset());
    let stereo = [0.5, -0.5];
    // From before the epoch: left out.
    track.write(-BLOCK, AudioFormat::SYSTEM, &stereo);
    for index in 5..10 {
        track.write(index * BLOCK, AudioFormat::SYSTEM, &stereo);
    }
    // Half a second without anything playing.
    track.write(60 * BLOCK, AudioFormat::SYSTEM, &stereo);
    let report = track.finish(100 * BLOCK);

    let [segment] = report.segments.as_slice() else {
        panic!("se esperaba un archivo: {report:?}");
    };
    assert_eq!(segment.path, "sources/system.wav");
    assert_eq!(segment.stats.accepted(), 6);
    assert_eq!(segment.stats.end(), Some(61 * BLOCK));
    assert_eq!((segment.kept, segment.dropped), (None, 0));
    assert_eq!(segment.issue, None);
    let (channels, samples) = track.read(&segment.path);
    assert_eq!((channels, samples.len()), (2, 61 * 480 * 2));
    let at = |block: usize| samples[block * 480 * 2 + 1];
    assert!(is_near(at(4), 0.0) && is_near(at(5), -0.5) && is_near(at(9), -0.5));
    assert!(is_near(at(30), 0.0) && is_near(at(60), -0.5));
    assert_eq!(track.issues(), Vec::<String>::new());
}

#[test]
fn another_format_goes_to_another_file() {
    let preset = preset();
    let track = Track::new(TrackKind::Microphone, &preset);
    track.write(0, MONO, &[0.25]);
    track.write(BLOCK, MONO, &[0.25]);
    track.write(50 * BLOCK, SIX, &[0.0, 0.0, 0.5, 0.0, 0.0, 0.0]);
    let report = track.finish(51 * BLOCK);

    let paths: Vec<_> = report.segments.iter().map(|one| &one.path).collect();
    assert_eq!(paths, ["sources/mic.wav", "sources/mic-2.wav"]);
    assert_eq!(track.read("sources/mic.wav").1.len(), 960);
    // The second one also counts from the epoch.
    let (channels, samples) = track.read("sources/mic-2.wav");
    assert_eq!((channels, samples.len()), (6, 51 * 441 * 6));
    assert!(is_near(samples[50 * 441 * 6 + 2], 0.5));
    assert_eq!(
        track.issues(),
        ["Cambió el formato del micrófono (¿otro dispositivo?). Continúa en sources/mic-2.wav."]
    );

    let mut manifest =
        SessionManifest::for_capture(preset, &[], "prueba", &Producer::windows("0.1.0")).unwrap();
    // Twice, as while a session records.
    report.apply(&mut manifest);
    report.apply(&mut manifest);
    let tracks: Vec<_> = manifest.tracks_of(TrackKind::Microphone).collect();
    assert_eq!(tracks.len(), 2);
    assert_eq!(tracks[1].relative_path, "sources/mic-2.wav");
    assert_eq!(tracks[1].channels, Some(6));
    assert_eq!(tracks[1].accepted_samples, 1);
    assert_eq!(manifest.tracks_of(TrackKind::SystemAudio).count(), 1);
}

#[test]
fn a_track_without_sound_has_no_file() {
    let track = Track::new(TrackKind::Microphone, &preset());
    assert!(!track.writer.has_received());
    let report = track.finish(BLOCK);
    assert!(report.segments.is_empty());
    assert!(!track.folder.path().join("sources/mic.wav").exists());
}

#[test]
fn what_sounds_after_the_end_is_cut() {
    let track = Track::new(TrackKind::Microphone, &preset());
    track.write(0, MONO, &[0.5]);
    track.writer.seal(track.epoch.ticks() + BLOCK * 3 / 2);
    track.write(BLOCK, MONO, &[0.5]);
    track.write(2 * BLOCK, MONO, &[0.5]);
    let report = track.finish(BLOCK * 3 / 2);
    assert_eq!(report.segments[0].stats.end(), Some(BLOCK * 3 / 2));
    assert_eq!(track.read("sources/mic.wav").1.len(), 720);
    assert!(track.writer.has_received());
    assert!(is_near(track.writer.take_peak(), 0.5));
    assert!(is_near(track.writer.take_peak(), 0.0));
}

#[test]
fn a_file_in_the_way_closes_only_its_track() {
    let track = Track::new(TrackKind::Microphone, &preset());
    let taken = track.folder.path().join("sources/mic.wav");
    std::fs::write(&taken, b"otro").unwrap();
    track.write(0, MONO, &[0.5]);
    track.write(BLOCK, MONO, &[0.5]);
    let report = track.finish(2 * BLOCK);
    assert!(report.segments[0].issue.is_some());
    assert_eq!(report.segments[0].stats.accepted(), 0);
    let issues = track.issues();
    assert_eq!(issues.len(), 1, "{issues:?}");
    assert!(issues[0].starts_with("Se cerró el micrófono: "));
    assert_eq!(std::fs::read(&taken).unwrap(), b"otro");
}

#[test]
fn the_end_of_a_capture_is_told() {
    let track = Track::new(TrackKind::SystemAudio, &preset());
    track.write(0, AudioFormat::SYSTEM, &[0.5, 0.5]);
    track.writer.event(AudioEvent::Notice("Un aviso.".into()));
    track.writer.ended(Error::new(code::CAPTURE, "Se acabó."));
    let report = track.finish(BLOCK);
    assert_eq!(report.segments[0].issue.as_deref(), Some("Se acabó."));
    assert_eq!(
        track.issues(),
        [
            "Un aviso.",
            "Se cerró el audio de la computadora: Se acabó. La pantalla sigue grabando."
        ]
    );
}
