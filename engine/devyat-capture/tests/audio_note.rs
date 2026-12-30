//! A voice note, from buffers made by hand to its `audio.m4a`.
#![cfg(windows)]

use devyat_capture::audio::devices::InputChoice;
use devyat_capture::audio::m4a::{NOTE_AUDIO, render_note};
use devyat_capture::audio::microphone::MicrophoneCapture;
use devyat_capture::audio::note::{NoteMicrophone, NoteTaken, NoteTaker};
use devyat_capture::audio::{AudioBuffer, AudioFormat, AudioSink};
use devyat_capture::clock::TICKS_PER_SECOND;
use devyat_session::{RecordingPreset, VoiceProcessing};
use devyat_voice::NoteAnalysis;
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const RATE: u32 = 44_100;

fn voice() -> VoiceProcessing {
    RecordingPreset::new("Prueba").unwrap().voice
}

/// A tone in buffers of 10 ms, from second 5 of the clock.
fn feed(taker: &NoteTaker, sample_rate: u32, seconds: u32) {
    let frames = sample_rate / 100;
    for block in 0..seconds * 100 {
        let samples: Vec<f32> = (0..frames)
            .map(|frame| {
                let time = (block * frames + frame) as f32 / sample_rate as f32;
                (time * 440.0 * std::f32::consts::TAU).sin() * 0.5
            })
            .collect();
        taker.buffer(AudioBuffer {
            samples: &samples,
            format: AudioFormat {
                sample_rate,
                channels: 1,
            },
            ticks: 5 * TICKS_PER_SECOND + i64::from(block) * TICKS_PER_SECOND / 100,
            is_discontinuous: false,
        });
    }
}

fn take(folder: &Path, body: impl FnOnce(&NoteTaker)) -> NoteTaken {
    let taker = NoteTaker::start(folder, voice(), |_, _| {}).unwrap();
    body(&taker);
    taker.finish()
}

#[test]
fn a_note_keeps_its_voice_and_hands_it_over() {
    let folder = tempfile::tempdir().unwrap();
    let (heard, is_heard) = channel();
    let taker = NoteTaker::start(folder.path(), voice(), move |voice, rate| {
        heard.send((voice.len(), rate)).unwrap();
    })
    .unwrap();
    assert_eq!(taker.taken(), NoteTaken::default());
    feed(&taker, RATE, 1);
    let taken = taker.finish();
    assert_eq!(taken.sample_rate, Some(RATE));
    assert_eq!(taken.first_ticks, Some(5 * TICKS_PER_SECOND));
    assert!((taken.duration_s - 1.0).abs() < 0.001);
    assert!(taken.peak_db > -12.0 && taken.peak_db < -6.0);
    assert_eq!(taken.failure, None);
    drop(taker);
    let pieces: Vec<_> = is_heard.iter().collect();
    assert_eq!(pieces, [(441, RATE); 100]);
    assert_eq!(NoteAnalysis::read(folder.path()).unwrap().frames, 44_100);
}

#[test]
fn a_note_has_one_rate() {
    let folder = tempfile::tempdir().unwrap();
    let taken = take(folder.path(), |taker| {
        feed(taker, RATE, 1);
        feed(taker, 48_000, 1);
    });
    assert_eq!(
        taken.failure.as_deref(),
        Some("El micrófono cambió de formato.")
    );
    // What came before stays.
    assert!((taken.duration_s - 1.0).abs() < 0.001);
}

#[test]
fn a_note_without_sound_leaves_no_capture() {
    let folder = tempfile::tempdir().unwrap();
    assert_eq!(take(folder.path(), |_| {}), NoteTaken::default());
    assert!(!NoteAnalysis::has_capture(folder.path()));
}

/// The same input three times: for a whole note, for the session that closes and for the note that outlives it. The
/// second note has to be, sample by sample, a piece of the first one.
#[test]
#[ignore = "usa el micrófono"]
fn a_note_that_outlives_its_session_loses_and_repeats_nothing() {
    let (whole_folder, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let start = |folder: &Path| {
        let heard = Arc::new(Mutex::new(Vec::<f32>::new()));
        let list = Arc::clone(&heard);
        let taker = NoteTaker::start(folder, voice(), move |voice, _| {
            list.lock().unwrap().extend_from_slice(voice);
        });
        (Arc::new(taker.unwrap()), heard)
    };
    let wait = |ms| std::thread::sleep(Duration::from_millis(ms));
    let (whole, all) = start(whole_folder.path());
    let whole_input = MicrophoneCapture::start(InputChoice::Default, whole.clone()).unwrap();
    wait(300);
    let (note, heard) = start(folder.path());
    let session = MicrophoneCapture::start(InputChoice::Default, note.clone()).unwrap();
    wait(1_500);
    let opening = std::time::Instant::now();
    let own = NoteMicrophone::take_over(note, None).unwrap();
    println!("{}: {:?}", own.input_name(), opening.elapsed());
    session.stop();
    wait(1_500);
    let taken = own.finish();
    wait(300);
    whole_input.stop();
    whole.finish();
    assert_eq!(taken.failure, None);
    let (all, heard) = (all.lock().unwrap(), heard.lock().unwrap());
    assert!(taken.duration_s > 2.9, "{}", taken.duration_s);
    assert!(heard.iter().any(|sample| *sample != 0.0), "no llega señal");
    let is_piece = all.windows(heard.len()).any(|piece| piece == &heard[..]);
    assert!(is_piece, "{} de {}", heard.len(), all.len());
}

#[test]
#[ignore = "usa los códecs de Media Foundation"]
fn a_capture_becomes_an_m4a() {
    let folder = tempfile::tempdir().unwrap();
    take(folder.path(), |taker| feed(taker, RATE, 3));
    let analysis = NoteAnalysis::read(folder.path()).unwrap();
    let part = render_note(folder.path(), &analysis, Some(0..2 * u64::from(RATE))).unwrap();
    assert!((part.duration_s - 2.0).abs() < 0.001);
    assert!(part.is_end_cut);
    let audio = std::fs::read(folder.path().join(NOTE_AUDIO)).unwrap();
    assert_eq!(&audio[4..8], b"ftyp");
    // About 12,000 bytes per second.
    assert!((12_000..60_000).contains(&audio.len()), "{}", audio.len());
    assert!(!NoteAnalysis::has_capture(folder.path()));
    assert!(!folder.path().join("audio.part.m4a").exists());
}
