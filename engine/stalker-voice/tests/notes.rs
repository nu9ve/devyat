//! What a voice note keeps. The cases of VoiceNotesTests.swift and NoteRecorderTests.swift.

mod common;

use common::*;
use stalker_session::{Real, VoiceLevelMode, VoiceProcessing};
use stalker_voice::notes::*;
use stalker_voice::*;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

#[test]
fn the_microphone_is_judged_after_its_first_second_and_a_low_voice_only_later() {
    // Before 1.2 s nothing is said: a device may still be waking.
    assert_eq!(check(-120.0, 0.8), None);
    // Digital silence (unplugged, muted) past 1.2 s.
    assert_eq!(check(-120.0, 1.3), Some(MicProblemKind::Silent));
    assert_eq!(check(-95.0, 2.0), Some(MicProblemKind::Silent));
    // A real microphone in a quiet room (−70 dBFS of its own noise) is not silence…
    assert_eq!(check(-70.0, 2.0), None);
    // …but if nothing rose over −55 after 4 s, the voice is very low: said, never blocked.
    assert_eq!(check(-70.0, 4.5), Some(MicProblemKind::Quiet));
    assert_eq!(check(-40.0, 30.0), None);
}

#[test]
fn a_problem_says_which_microphone_it_is() {
    let problem = |kind, input: Option<&str>| MicProblem {
        kind,
        input: input.map(str::to_owned),
    };
    let silent = problem(MicProblemKind::Silent, Some("Komplete"));
    assert!(silent.blocks() && problem(MicProblemKind::NoDevice, None).blocks());
    assert_eq!(
        silent.message(),
        "Sin señal de «Komplete»: ¿está conectado y sin silenciar?"
    );
    assert_eq!(
        problem(MicProblemKind::Silent, None).message(),
        "Sin señal del micrófono: ¿está conectado y sin silenciar?"
    );
    let quiet = problem(MicProblemKind::Quiet, None);
    assert!(!quiet.blocks());
    assert_eq!(
        quiet.message(),
        "Se oye muy bajo: ¿es el micrófono que querías?"
    );
    assert_eq!(
        problem(MicProblemKind::MissingChosen, None).message(),
        "El micrófono del preset no está: se graba con el del sistema."
    );
}

#[test]
fn a_touch_by_mistake_silence_and_no_voice_without_text_are_not_kept() {
    assert_eq!(
        discard(0.0107, -30.0, true, "", true),
        Some(Discard::TooShort)
    );
    assert_eq!(
        discard(0.117, -30.0, true, "", true),
        Some(Discard::TooShort)
    );
    assert_eq!(
        discard(5.0, -120.0, false, "", true),
        Some(Discard::NoSignal)
    );
    assert_eq!(
        discard(5.0, -60.0, false, " ", true),
        Some(Discard::NoVoice)
    );
    // Something heard, or a voice in the audio, or no engine to hear it: kept.
    assert_eq!(discard(5.0, -60.0, false, "hola", true), None);
    assert_eq!(discard(5.0, -50.0, true, "", true), None);
    assert_eq!(discard(5.0, -60.0, false, "", false), None);
    assert_eq!(discard(0.8, -30.0, true, "sí", true), None);
}

/// 50 ms windows: `lead` of noise, `voice` of speech, `tail` of noise.
fn windows(lead: usize, voice: usize, tail: usize, noise: f32, speech: f32) -> Vec<f32> {
    [vec![noise; lead], vec![speech; voice], vec![noise; tail]].concat()
}

#[test]
fn the_silence_of_the_ends_is_cut_with_a_margin() {
    // 2 s of room, 3 s of voice, 1.5 s of room, at 48 kHz; then with digital zero around the voice.
    for noise in [-65.0, -120.0] {
        let plan = trim::plan(&windows(40, 60, 30, noise, -25.0), 48_000.0, 312_000);
        assert_eq!(plan, Some(86_400..249_600));
    }
}

#[test]
fn a_short_silence_or_no_voice_is_left_alone() {
    let plan = |db: &[f32], frames| trim::plan(db, 48_000.0, frames);
    // The voice from the start and to the end: nothing to cut.
    assert_eq!(plan(&windows(0, 60, 0, -65.0, -25.0), 144_000), None);
    // Under the margin and a tenth: kept.
    assert_eq!(plan(&windows(5, 60, 5, -65.0, -25.0), 168_000), None);
    // Only room noise, or a constant hum: no voice, nothing cut, no activity.
    let mut room = vec![-60.0; 100];
    assert_eq!(plan(&room, 240_000), None);
    room.extend([-55.0, -57.0]);
    assert!(!trim::activity(&room));
    // A click (one window) in the room is not a voice.
    let mut click = vec![-65.0; 100];
    click[30] = -20.0;
    assert!(!trim::activity(&click));
    assert!(!trim::activity(&[]));
}

#[test]
fn a_quiet_voice_over_a_noisy_room_is_found() {
    let plan = trim::plan(&windows(30, 40, 30, -62.0, -48.0), 48_000.0, 240_000);
    assert_eq!(plan, Some(62_400..177_600));
}

fn processing(channel: Option<i64>, level: VoiceLevelMode, gain_db: f64) -> VoiceProcessing {
    VoiceProcessing {
        channel,
        level,
        gain_db: Real(gain_db),
        ..VoiceProcessing::default()
    }
}

#[test]
fn a_note_keeps_the_input_its_preset_chose() {
    let folder = tempdir().unwrap();
    let settings = processing(Some(0), VoiceLevelMode::Manual, 3.0);
    let mut capture = NoteCapture::create(folder.path(), 48_000, settings).unwrap();
    assert_eq!(capture.peak_db(), -120.0);
    let buffer = tones(4_800, 48_000, &[(440.0, 0.4), (0.0, 0.0)]);
    for _ in 0..10 {
        assert_eq!(capture.write(&buffer, 2, 48_000).unwrap().len(), 4_800);
    }
    assert_eq!(capture.duration_s(), 1.0);
    // A 0.4 sine: −11 dBFS RMS.
    assert!((capture.peak_db() + 10.97).abs() < 0.1);
    assert!((capture.level_db() - capture.peak_db()).abs() < 0.001);
    // Another rate ends what the note keeps.
    assert!(capture.write(&buffer, 2, 44_100).is_err());
    drop(capture);

    assert!(NoteAnalysis::has_capture(folder.path()));
    let analysis = NoteAnalysis::read(folder.path()).unwrap();
    assert_eq!((analysis.frames, analysis.gain_db), (48_000, 3.0));
    let (part, samples) = rendered(&analysis, folder.path());
    assert_eq!((part.duration_s, part.is_trimmed()), (1.0, false));
    assert_eq!(samples.len(), 48_000);
    assert!((dbfs(highest(&samples)) - (dbfs(0.4) + 3.0)).abs() < 0.05);
    NoteAnalysis::remove_capture(folder.path()).unwrap();
    assert!(!NoteAnalysis::has_capture(folder.path()));
    NoteAnalysis::remove_capture(folder.path()).unwrap();
}

#[test]
fn a_note_from_six_inputs_takes_the_chosen_one() {
    let folder = tempdir().unwrap();
    let settings = processing(Some(2), VoiceLevelMode::Manual, 0.0);
    let mut capture = NoteCapture::create(folder.path(), 48_000, settings).unwrap();
    let mut inputs = [(0.0, 0.0); 6];
    inputs[2] = (440.0, 0.4);
    let voice = capture
        .write(&tones(4_800, 48_000, &inputs), 6, 48_000)
        .unwrap();
    assert!((highest(&voice) - 0.4).abs() < 0.01, "input 3 has the tone");
}

/// The whole note at 48 kHz.
fn rendered(analysis: &NoteAnalysis, folder: &Path) -> (NotePart, Vec<f32>) {
    let mut samples = Vec::new();
    let part = analysis
        .render(folder, None, 48_000, |block| {
            samples.extend_from_slice(block);
            Ok(())
        })
        .unwrap();
    (part, samples)
}

fn write_capture(folder: &Path, sample_rate: u32, voice: VoiceProcessing, bytes: &[u8]) {
    drop(NoteCapture::create(folder, sample_rate, voice).unwrap());
    fs::write(folder.join(CAPTURE), bytes).unwrap();
}

fn raw(samples: &[f32]) -> Vec<u8> {
    samples
        .iter()
        .flat_map(|sample| sample.to_le_bytes())
        .collect()
}

#[test]
fn a_capture_cut_by_a_crash_is_finished_with_what_reached_the_disk() {
    let folder = tempdir().unwrap();
    let mut bytes = raw(&tones(96_000 * 2, 96_000, &[(220.0, 0.05)]));
    bytes.extend([1, 2]); // half a sample: the write the crash cut
    let settings = processing(None, VoiceLevelMode::Auto, 0.0);
    write_capture(folder.path(), 96_000, settings, &bytes);
    let info: serde_json::Value =
        serde_json::from_slice(&fs::read(folder.path().join(CAPTURE_INFO)).unwrap()).unwrap();
    assert_eq!(info["sampleRate"], 96_000.0);
    assert_eq!(info["voice"]["level"], "auto");

    let analysis = NoteAnalysis::read(folder.path()).unwrap();
    // −26 dBFS to −12.
    assert!((analysis.gain_db - 14.0).abs() < 0.1);
    let (part, samples) = rendered(&analysis, folder.path());
    assert_eq!(part.duration_s, 2.0);
    // A 96 kHz device is converted to the 48 kHz of the note.
    assert_eq!(samples.len(), 96_000);
    assert!((dbfs(highest(&samples[2_000..94_000])) + 12.0).abs() < 0.1);
}

#[test]
fn an_empty_capture_is_an_error() {
    let folder = tempdir().unwrap();
    write_capture(folder.path(), 48_000, VoiceProcessing::default(), &[]);
    let analysis = NoteAnalysis::read(folder.path()).unwrap();
    let error = analysis
        .render(folder.path(), None, 48_000, |_| Ok(()))
        .unwrap_err();
    assert_eq!(error.code, code::NO_AUDIO);
}

/// A capture of `lead` s of noise, `voice` s of a tone (−23 dBFS RMS) and `tail` s of noise.
fn take(folder: &Path, seconds: [f64; 3], noise: f32) -> NoteAnalysis {
    let [lead, voice, tail] = seconds;
    let mut state = 0x9E37_79B9_u32;
    let samples: Vec<f32> = (0..(48_000.0 * (lead + voice + tail)) as usize)
        .map(|index| {
            let time = index as f64 / 48_000.0;
            if time >= lead && time < lead + voice {
                return ((std::f64::consts::TAU * 220.0 * time).sin() * 0.1) as f32;
            }
            // xorshift: the same noise every time.
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            (state as f32 / u32::MAX as f32 * 2.0 - 1.0) * noise
        })
        .collect();
    let settings = processing(None, VoiceLevelMode::Manual, 0.0);
    write_capture(folder, 48_000, settings, &raw(&samples));
    NoteAnalysis::read(folder).unwrap()
}

#[test]
fn the_silence_of_the_ends_is_cut_from_the_audio() {
    let folder = tempdir().unwrap();
    let analysis = take(folder.path(), [2.0, 3.0, 1.5], 0.0003);
    assert!(analysis.frames == 312_000 && analysis.activity());
    assert!(analysis.peak_db() > -25.0 && analysis.peak_db() < -21.0);
    let keep = analysis.trimmed().unwrap();
    assert_eq!(keep, 86_400..249_600);
    let mut frames = 0;
    let part = analysis
        .render(folder.path(), Some(keep), 48_000, |block| {
            frames += block.len();
            Ok(())
        })
        .unwrap();
    assert_eq!((part.offset_s, part.duration_s), (1.8, 3.4));
    assert!(part.is_trimmed());
    assert_eq!(frames, 163_200);
    // A cut that cannot be made is an error, and the capture is still there to save it whole.
    let error = analysis
        .render(folder.path(), Some(500_000..600_000), 48_000, |_| Ok(()))
        .unwrap_err();
    assert_eq!(error.code, code::NO_AUDIO);
    assert!(NoteAnalysis::has_capture(folder.path()));
}

#[test]
fn room_noise_has_no_voice_and_digital_silence_no_signal() {
    let (room, zero) = (tempdir().unwrap(), tempdir().unwrap());
    let noise = take(room.path(), [3.0, 0.0, 0.0], 0.0003);
    assert!(!noise.activity() && noise.trimmed().is_none());
    assert!(noise.peak_db() > SILENT_DB);
    let silent = take(zero.path(), [2.0, 0.0, 0.0], 0.0);
    let why = discard(
        silent.duration_s(),
        silent.peak_db(),
        silent.activity(),
        "",
        false,
    );
    assert_eq!(why, Some(Discard::NoSignal));
}
