//! Tones and sessions made by hand: the values of the Swift tests, without real media.
#![allow(dead_code)]

use stalker_session::*;
use stalker_voice::*;
use std::f64::consts::TAU;
use std::path::{Path, PathBuf};

pub const SECOND: i64 = TICKS_PER_SECOND;

/// Six inputs, as a Komplete Audio 6: the voice in the first one and something louder in the second.
pub const SIX_INPUTS: [(f64, f64); 6] = [
    (440.0, 0.1),
    (880.0, 0.5),
    (0.0, 0.0),
    (0.0, 0.0),
    (0.0, 0.0),
    (0.0, 0.0),
];

pub fn dbfs(value: f32) -> f64 {
    20.0 * f64::from(value).log10()
}

pub fn highest(samples: &[f32]) -> f32 {
    samples
        .iter()
        .fold(0.0, |peak, sample| peak.max(sample.abs()))
}

/// `frames` interleaved frames with a (frequency, peak) per channel.
pub fn tones(frames: usize, sample_rate: u32, channels: &[(f64, f64)]) -> Vec<f32> {
    (0..frames)
        .flat_map(|frame| {
            let time = frame as f64 / f64::from(sample_rate);
            channels
                .iter()
                .map(move |(frequency, peak)| ((TAU * frequency * time).sin() * peak) as f32)
        })
        .collect()
}

pub fn wave(sample_rate: u32, channels: u16, sample: SampleFormat) -> WaveFormat {
    WaveFormat {
        sample_rate,
        channels,
        sample,
    }
}

pub fn read_all(path: &Path) -> (WaveFormat, Vec<f32>) {
    let mut reader = WavReader::open(path).unwrap();
    let mut samples = Vec::new();
    let frames = reader.frames() as usize;
    assert_eq!(reader.read(frames, &mut samples).unwrap(), frames);
    (reader.format(), samples)
}

/// Positive zero crossings of a mono signal: they tell one tone from another.
pub fn crossings(samples: &[f32]) -> usize {
    let mut previous = 0.0;
    let mut count = 0;
    for &sample in samples {
        if previous <= 0.0 && sample > 0.0 {
            count += 1;
        }
        previous = sample;
    }
    count
}

/// A microphone's file: from `start_s`, `seconds` of the tones in buffers of 100 ms.
pub struct Segment<'a> {
    pub start_s: f64,
    pub seconds: f64,
    pub sample_rate: u32,
    pub channels: &'a [(f64, f64)],
}

/// A session of Windows with only its microphone, as the recorder leaves it before the voice is made.
pub fn session(
    folder: &Path,
    voice: VoiceProcessing,
    duration_s: f64,
    segments: &[Segment<'_>],
) -> (PathBuf, SessionManifest) {
    let screen = ScreenTarget {
        label: "synthetic".into(),
        width: 64,
        height: 64,
        geometry: ScreenGeometry {
            display_uuid: None,
            x: Real(0.0),
            y: Real(0.0),
            width: Real(64.0),
            height: Real(64.0),
            point_pixel_scale: Real(1.0),
        },
    };
    let mut preset = RecordingPreset::for_platform("Test", Platform::Windows).unwrap();
    preset.system_audio_enabled = false;
    preset.voice = voice;
    let producer = Producer::windows("0.0.0");
    let mut manifest =
        SessionManifest::for_capture(preset, &[screen], "synthetic", &producer).unwrap();
    manifest.duration = Some(MediaTime::new(
        (duration_s * SECOND as f64).round() as i64,
        SECOND as i32,
    ));
    let bundle = create(folder, &manifest, 0).unwrap();
    for (index, segment) in segments.iter().enumerate() {
        if index > 0 {
            manifest.add_segment(TrackKind::Microphone);
        }
        let track = manifest.tracks.last_mut().unwrap();
        let format = wave(
            segment.sample_rate,
            segment.channels.len() as u16,
            SampleFormat::Float32,
        );
        let path = bundle.join(&track.relative_path);
        let mut file = WavWriter::create(&path, format).unwrap();
        let mut stats = AudioTrackStats::new(MICROPHONE_THRESHOLD_DB);
        let rate = f64::from(segment.sample_rate);
        let frames = (segment.seconds * rate).round() as usize;
        let samples = tones(frames, segment.sample_rate, segment.channels);
        let block = segment.sample_rate as usize / 10 * segment.channels.len();
        let mut start = (segment.start_s * SECOND as f64).round() as i64;
        for buffer in samples.chunks(block) {
            let at = frame_at(start, segment.sample_rate);
            file.write_at(at, buffer).unwrap();
            let end = start + SECOND / 10;
            let level = peak(buffer, segment.channels.len(), None);
            stats.add(Span { start, end }, level).unwrap();
            start = end;
        }
        file.finish().unwrap();
        stats.describe(track);
    }
    manifest.validate().unwrap();
    (bundle, manifest)
}
