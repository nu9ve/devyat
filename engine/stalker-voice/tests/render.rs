//! `mic.wav`. The cases of MediaWriterTests.swift.

mod common;

use common::*;
use stalker_session::layout::VOICE_WAV;
use stalker_session::*;
use stalker_voice::*;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn voice(channel: Option<i64>, level: VoiceLevelMode, gain_db: f64) -> VoiceProcessing {
    VoiceProcessing {
        channel,
        level,
        gain_db: Real(gain_db),
        ..VoiceProcessing::default()
    }
}

fn render(bundle: &Path, manifest: &SessionManifest) -> (VoiceRendering, WaveFormat, Vec<f32>) {
    let path = bundle.join(VOICE_WAV);
    let rendering = render_voice(bundle, manifest, &path).unwrap();
    let (format, samples) = read_all(&path);
    assert_eq!(format.sample, SampleFormat::Pcm16);
    // Only the manifest, the sources and the voice.
    assert_eq!(fs::read_dir(bundle).unwrap().count(), 3);
    (rendering, format, samples)
}

#[test]
fn the_voice_is_input_1_leveled_to_the_target() {
    let folder = tempdir().unwrap();
    let quiet = 10f64.powf(-30.0 / 20.0);
    let segment = Segment {
        start_s: 0.1,
        seconds: 2.0,
        sample_rate: 48_000,
        channels: &[(440.0, quiet), (880.0, 0.5)],
    };
    let settings = voice(Some(0), VoiceLevelMode::Auto, 0.0);
    let (bundle, manifest) = session(folder.path(), settings, 3.0, &[segment]);
    let (rendering, format, samples) = render(&bundle, &manifest);
    assert_eq!((rendering.channel, rendering.channels), (Some(0), 1));
    assert_eq!(rendering.level, VoiceLevelMode::Auto);
    assert!((rendering.measured_speech_db.unwrap().0 + 30.0).abs() < 0.5);
    assert!((rendering.applied_gain_db.0 - 18.0).abs() < 0.5);
    assert_eq!(rendering.target_db, Some(Real(-12.0)));
    assert_eq!(rendering.limiter_ceiling_db, Some(Real(-1.0)));
    assert_eq!((format.channels, format.sample_rate), (1, 48_000));
    assert_eq!(samples.len(), 3 * 48_000);
    assert!((dbfs(highest(&samples)) + 12.0).abs() < 0.6);
    // 2 s of 440 Hz; the 880 Hz of the other input is absent.
    assert_eq!(crossings(&samples), 880);
    assert_eq!(highest(&samples[..4_800]), 0.0);
    assert_eq!(highest(&samples[100_800..]), 0.0);
}

#[test]
fn a_fixed_gain_with_the_limiter_stays_under_the_ceiling() {
    let folder = tempdir().unwrap();
    let segment = Segment {
        start_s: 0.0,
        seconds: 0.5,
        sample_rate: 48_000,
        channels: &[(440.0, 0.5), (880.0, 0.5)],
    };
    let settings = voice(Some(0), VoiceLevelMode::Manual, 12.0);
    let (bundle, manifest) = session(folder.path(), settings, 1.0, &[segment]);
    let (rendering, _, samples) = render(&bundle, &manifest);
    assert!(rendering.limited_samples > 0);
    assert_eq!(rendering.target_db, None);
    let peak = dbfs(highest(&samples));
    assert!(peak <= -0.95 && peak > -1.5);
}

#[test]
fn six_inputs_are_rendered_as_the_preset_says() {
    for (settings, channels) in [
        (voice(Some(0), VoiceLevelMode::Manual, 6.0), 1),
        (VoiceProcessing::default(), 6),
    ] {
        let folder = tempdir().unwrap();
        let segment = Segment {
            start_s: 0.1,
            seconds: 0.5,
            sample_rate: 48_000,
            channels: &SIX_INPUTS,
        };
        let (bundle, manifest) = session(folder.path(), settings, 1.0, &[segment]);
        let (rendering, format, samples) = render(&bundle, &manifest);
        assert_eq!(rendering.channels, i64::from(format.channels));
        assert_eq!(usize::from(format.channels), channels);
        assert_eq!(samples.len(), 48_000 * channels);
        if channels == 1 {
            // Input 1 at −20 dBFS and 6 dB more.
            assert!((dbfs(highest(&samples)) + 14.0).abs() < 0.3);
        } else {
            // A plain copy, without gain or limiter.
            assert_eq!(rendering.applied_gain_db, Real(0.0));
            assert_eq!(rendering.limiter_ceiling_db, None);
            let first = highest(&mono(&samples, 6, Some(0)));
            let second = highest(&mono(&samples, 6, Some(1)));
            assert!((first - 0.1).abs() < 0.001 && (second - 0.5).abs() < 0.001);
        }
    }
}

#[test]
fn another_microphone_in_the_middle_keeps_the_voice_continuous() {
    let folder = tempdir().unwrap();
    // A different device (44.1 kHz mono) appears after a 0.4 s gap.
    let segments = [
        Segment {
            start_s: 0.1,
            seconds: 0.5,
            sample_rate: 48_000,
            channels: &[(440.0, 0.36), (440.0, 0.36)],
        },
        Segment {
            start_s: 1.0,
            seconds: 0.5,
            sample_rate: 44_100,
            channels: &[(440.0, 0.36)],
        },
    ];
    let (bundle, manifest) = session(folder.path(), VoiceProcessing::default(), 2.0, &segments);
    let paths: Vec<_> = voice_sources(&manifest)
        .map(|track| track.relative_path.as_str())
        .collect();
    assert_eq!(paths, ["sources/mic.wav", "sources/mic-2.wav"]);
    let (_, format, samples) = render(&bundle, &manifest);
    assert_eq!((format.sample_rate, format.channels), (48_000, 2));
    assert_eq!(samples.len(), 2 * 48_000 * 2);
    let level = |at: f64| {
        let base = (at * 48_000.0) as usize * 2;
        highest(&samples[base..base + 2_000])
    };
    assert!(level(0.2) > 0.35 && level(1.2) > 0.35);
    assert!(level(0.8) == 0.0 && level(1.7) == 0.0);
    // The mono device is in both channels, with the same level, and starts at its instant.
    assert_eq!(mono(&samples, 2, Some(0)), mono(&samples, 2, Some(1)));
    assert!(highest(&samples[96_000 - 400..96_000 - 100]) < 0.001);
    assert!(highest(&samples[96_000..96_000 + 200]) > 0.3);
}

#[test]
fn segments_that_overlap_do_not_repeat_an_instant() {
    let folder = tempdir().unwrap();
    let segment = |start_s, sample_rate, channels| Segment {
        start_s,
        seconds: 0.5,
        sample_rate,
        channels,
    };
    let segments = [
        segment(0.0, 48_000, &[(440.0, 0.2)]),
        segment(0.3, 96_000, &[(440.0, 0.4)]),
        segment(1.9, 48_000, &[(440.0, 0.4)]),
    ];
    let (bundle, manifest) = session(folder.path(), VoiceProcessing::default(), 2.0, &segments);
    let (_, _, samples) = render(&bundle, &manifest);
    // Nothing after the end of the session.
    assert_eq!(samples.len(), 96_000);
    assert!(highest(&samples[..23_900]) < 0.21);
    assert!(highest(&samples[24_100..38_000]) > 0.39);
    assert!(highest(&samples[91_300..]) > 0.39);
}

#[test]
fn a_voice_that_cannot_be_made_leaves_nothing_behind() {
    let folder = tempdir().unwrap();
    let (bundle, manifest) = session(folder.path(), VoiceProcessing::default(), 1.0, &[]);
    let path = bundle.join(VOICE_WAV);
    let error = render_voice(&bundle, &manifest, &path).unwrap_err();
    assert_eq!(error.code, stalker_voice::code::NO_AUDIO);

    let folder = tempdir().unwrap();
    let segment = || Segment {
        start_s: 0.0,
        seconds: 0.2,
        sample_rate: 48_000,
        channels: &[(440.0, 0.2)],
    };
    let segments = [segment(), segment()];
    let (bundle, manifest) = session(folder.path(), VoiceProcessing::default(), 1.0, &segments);
    fs::write(bundle.join("sources/mic-2.wav"), b"RIFF").unwrap();
    let path = bundle.join(VOICE_WAV);
    fs::write(&path, b"the previous one").unwrap();
    render_voice(&bundle, &manifest, &path).unwrap_err();
    assert_eq!(fs::read(&path).unwrap(), b"the previous one");
    assert_eq!(fs::read_dir(&bundle).unwrap().count(), 3);
}
