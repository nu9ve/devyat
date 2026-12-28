//! Levels, processor, analyzer, activity and the monitor. The cases of MediaWriterTests.swift.

mod common;

use common::*;
use stalker_session::*;
use stalker_voice::*;

fn processing(level: VoiceLevelMode, gain_db: f64) -> VoiceProcessing {
    VoiceProcessing {
        channel: Some(0),
        level,
        gain_db: Real(gain_db),
        ..VoiceProcessing::default()
    }
}

#[test]
fn the_limiter_never_goes_over_its_ceiling_and_the_gain_is_exact() {
    let ceiling = 10f32.powf(-1.0 / 20.0);
    let manual = processing(VoiceLevelMode::Manual, 12.0);
    let mut loud = tones(4800, 48_000, &[(440.0, 0.5)]);
    let mut limiter = VoiceProcessor::new(&manual, 48_000.0, manual.live_gain_db());
    limiter.process(&mut loud);
    assert!(highest(&loud) <= ceiling + 1e-6);
    assert!(limiter.limited_samples() > 0);

    let louder = processing(VoiceLevelMode::Manual, 20.0);
    let mut quiet = tones(4800, 48_000, &[(440.0, 0.01)]);
    VoiceProcessor::new(&louder, 48_000.0, 20.0).process(&mut quiet);
    assert!((dbfs(highest(&quiet)) + 20.0).abs() < 0.1);
    // The meter's formula is what the processor gives.
    assert!((metered_peak(0.01, &louder) - 0.1).abs() < 1e-5);
    assert!(metered_peak(0.9, &manual) <= ceiling + 1e-6);
    // Automatic level is shown without gain.
    let auto = processing(VoiceLevelMode::Auto, 20.0);
    assert!((metered_peak(0.1, &auto) - 0.1).abs() < 1e-6);
    let free = VoiceProcessing {
        limiter: false,
        ..manual
    };
    assert!(metered_peak(0.9, &free) > 3.0);
}

#[test]
fn an_input_is_picked_or_all_are_mixed() {
    let samples = [0.1, 0.9, 0.2, 0.8, 0.3, 0.7];
    assert_eq!(mono(&samples, 2, Some(0)), [0.1, 0.2, 0.3]);
    assert_eq!(mono(&samples, 2, Some(1)), [0.9, 0.8, 0.7]);
    assert_eq!(mono(&samples, 2, Some(5)), [0.9, 0.8, 0.7]);
    for sample in mono(&samples, 2, None) {
        assert!((sample - 0.5).abs() < 1e-6);
    }
    assert_eq!(mono(&samples, 1, Some(3)), samples);
    let buffer = tones(4800, 48_000, &SIX_INPUTS);
    assert!((highest(&mono(&buffer, 6, Some(0))) - 0.1).abs() < 0.01);
    assert!(peak(&buffer, 6, Some(1)) > 0.45);
    assert!(peak(&buffer, 6, Some(2)) == 0.0);
    assert!(peak(&buffer, 6, None) > 0.45);
    assert_eq!(peak(&[-3.0], 1, None), 1.0);
}

#[test]
fn the_speech_level_ignores_silence_and_suggests_the_gain() {
    let mut analyzer = VoiceLevelAnalyzer::new(48_000.0);
    analyzer.add(&[0.0; 48_000]);
    assert_eq!(analyzer.speech_db(), None);
    let peak = 10f64.powf(-30.0 / 20.0);
    analyzer.add(&tones(96_000, 48_000, &[(220.0, peak)]));
    let level = analyzer.speech_db();
    assert!((level.unwrap() + 30.0).abs() < 0.3);
    assert!((VoiceLevelAnalyzer::gain(level, -12.0) - 18.0).abs() < 0.3);
    assert_eq!(VoiceLevelAnalyzer::gain(None, -12.0), 0.0);
    assert_eq!(VoiceLevelAnalyzer::gain(Some(-90.0), -12.0), 36.0);
    assert_eq!(VoiceLevelAnalyzer::gain(Some(20.0), -12.0), -12.0);
}

#[test]
fn the_wave_is_rms_in_decibels() {
    assert_eq!(rms_db(&[]), -120.0);
    assert_eq!(rms_db(&[0.0, 0.0, 0.0]), -120.0);
    assert!(rms_db(&[1.0, -1.0, 1.0, -1.0]).abs() < 0.001);
    assert!((rms_db(&[0.1, -0.1]) + 20.0).abs() < 0.01);
    assert_eq!(decibels(0.0), SILENCE_DB);
}

/// Buffers of 100 ms from `start`, in tenths of a second, one per peak.
fn track(threshold_db: f64, start: i64, peaks: &[f32]) -> TrackManifest {
    let mut stats = AudioTrackStats::new(threshold_db);
    for (index, peak) in peaks.iter().enumerate() {
        let start = (start + index as i64) * SECOND / 10;
        let end = start + SECOND / 10;
        stats.add(Span { start, end }, *peak).unwrap();
    }
    described(&stats)
}

fn described(stats: &AudioTrackStats) -> TrackManifest {
    let preset = RecordingPreset::new("Test").unwrap();
    let mut manifest = SessionManifest::new(preset, &[], "test").unwrap();
    let mut track = manifest.tracks.remove(0);
    stats.describe(&mut track);
    track
}

fn seconds(spans: &[TimeGap]) -> Vec<(f64, f64)> {
    spans
        .iter()
        .map(|span| (span.start.seconds(), span.end.seconds()))
        .collect()
}

#[test]
fn activity_comes_from_the_peaks_of_each_buffer() {
    // 0.5 s of sound, 1 s of digital silence and 0.3 s of sound.
    let peaks: Vec<f32> = (0..18)
        .map(|index| if (5..15).contains(&index) { 0.0 } else { 0.36 })
        .collect();
    let track = track(SYSTEM_THRESHOLD_DB, 1, &peaks);
    assert_eq!(track.activity_threshold_db, Some(Real(-50.0)));
    assert_eq!(
        seconds(track.activity.as_ref().unwrap()),
        [(0.1, 0.6), (1.6, 1.9)]
    );
    assert_eq!(track.accepted_samples, 18);
    assert_eq!(track.gaps, None);
    assert_eq!(track.first_pts.unwrap().seconds(), 0.1);
    assert_eq!(track.last_end_pts.unwrap().seconds(), 1.9);
}

#[test]
fn short_silences_do_not_split_and_blips_do_not_count() {
    let mut tracker = ActivityTracker::new(MICROPHONE_THRESHOLD_DB);
    let at = |start: i64, length: i64| Span {
        start: start * SECOND / 1000,
        end: (start + length) * SECOND / 1000,
    };
    tracker.add(at(0, 100), 0.1);
    tracker.add(at(400, 100), 0.1); // exactly 300 ms later: the same span
    tracker.add(at(500, 100), 0.005); // −46 dBFS: under the voice's threshold
    tracker.add(at(1000, 40), 0.1); // a blip
    tracker.add(at(2000, 50), 0.1);
    assert_eq!(tracker.spans(), [at(0, 500), at(2000, 50)]);
    tracker.close();
    assert_eq!(tracker.spans(), [at(0, 500), at(2000, 50)]);
}

#[test]
fn gaps_are_in_session_time_and_the_order_is_kept() {
    let mut stats = AudioTrackStats::new(MICROPHONE_THRESHOLD_DB);
    let buffer = |tenths: i64| Span {
        start: tenths * SECOND / 10,
        end: (tenths + 1) * SECOND / 10,
    };
    assert_eq!(stats.end(), None);
    stats.add(buffer(0), 0.3).unwrap();
    stats.add(buffer(6), 0.3).unwrap();
    // 100 ms or less is jitter.
    stats.add(buffer(8), 0.3).unwrap();
    let error = stats.add(buffer(7), 0.3).unwrap_err();
    assert_eq!(error.code, stalker_voice::code::OUT_OF_ORDER);
    assert_eq!((stats.accepted(), stats.end()), (3, Some(9 * SECOND / 10)));
    let track = described(&stats);
    assert_eq!(seconds(track.gaps.as_ref().unwrap()), [(0.1, 0.6)]);
}

#[test]
fn the_monitor_measures_what_is_heard() {
    let mut monitor = MonitorMeter::new(processing(VoiceLevelMode::Manual, 20.0), true, true);
    let buffer = tones(4800, 48_000, &[(440.0, 0.01), (880.0, 0.5)]);
    let voice = monitor.microphone(&buffer, 2, 48_000);
    assert_eq!(voice.len(), 4800);
    monitor.system(&buffer, 2, 48_000);
    let levels = monitor.take_levels();
    assert!((dbfs(levels.microphone.unwrap()) + 20.0).abs() < 0.1);
    assert!((levels.system.unwrap() - 0.5).abs() < 0.01);
    assert_eq!(monitor.take_levels().microphone, Some(0.0));

    monitor.update(processing(VoiceLevelMode::Manual, 0.0));
    monitor.microphone(&buffer, 2, 48_000);
    let level = monitor.take_levels().microphone.unwrap();
    assert!((dbfs(level) + 40.0).abs() < 0.1);
    let mut off = MonitorMeter::new(VoiceProcessing::default(), true, false);
    assert_eq!(off.take_levels().system, None);
}

#[test]
fn the_test_suggests_a_gain_and_plays_the_processed_voice() {
    let quiet = 10f64.powf(-30.0 / 20.0);
    let buffer = tones(4800, 48_000, &[(440.0, quiet), (880.0, 0.5)]);
    for (level, applied) in [
        (VoiceLevelMode::Auto, 18.0),
        (VoiceLevelMode::Manual, 6.0),
        (VoiceLevelMode::Off, 0.0),
    ] {
        let mut monitor = MonitorMeter::new(processing(level, 6.0), true, true);
        assert_eq!(monitor.finish_test(), None);
        monitor.microphone(&buffer, 2, 48_000); // before the test: not in it
        monitor.start_test();
        for _ in 0..30 {
            monitor.microphone(&buffer, 2, 48_000);
            monitor.system(&buffer, 2, 48_000);
        }
        let take = monitor.finish_test().unwrap();
        let result = take.result;
        assert!((result.speech_db.unwrap() + 30.0).abs() < 0.5);
        assert!((result.suggested_gain_db.unwrap() - 18.0).abs() < 0.5);
        assert!((result.applied_gain_db - applied).abs() < 0.5);
        let heard = dbfs(result.microphone_peak.unwrap());
        assert!((heard - (applied - 30.0)).abs() < 0.6);
        assert!((result.system_peak.unwrap() - 0.5).abs() < 0.01);
        assert_eq!((take.voice.len(), take.voice_rate), (144_000, 48_000));
        assert_eq!((take.system.len(), take.system_channels), (288_000, 2));
    }
    // Too short to know how loud the voice is.
    let mut monitor = MonitorMeter::new(processing(VoiceLevelMode::Auto, 0.0), true, false);
    monitor.start_test();
    monitor.microphone(&buffer, 2, 48_000);
    let result = monitor.finish_test().unwrap().result;
    assert_eq!(
        (result.suggested_gain_db, result.applied_gain_db),
        (None, 0.0)
    );
    assert_eq!(result.system_peak, None);
}
