//! The end of a session with made-up sources: neither a card nor a device is needed.

use super::*;
use crate::audio::source::{SourceOptions, SourceWriter};
use crate::audio::{AudioBuffer, AudioFormat};
use crate::clock::{Epoch, TICKS_PER_SECOND};
use crate::recorder::feeds::NoteSlot;
use crate::recorder::reporter::{Gate, Reporter};
use crate::recorder::session::Logs;
use stalker_scene::{MidiSessionLog, SceneEventLog};
use stalker_session::{
    MediaTime, Producer, Real, RecordingPreset, ScreenAudioState, ScreenGeometry, ScreenTarget,
    SessionProject, create,
};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

const HEADER: &str = r#"{"type":"header","schema":"stalker-events/1","timescale":1000000,"clock":"qpc","sessionID":"F75AA72E-E8BD-4D30-A41C-247AA7027249","keyboard":"shortcuts","mouse":false,"screens":[]}"#;

fn manifest() -> SessionManifest {
    let mut preset = RecordingPreset::new("Prueba").unwrap();
    preset.microphone_enabled = true;
    preset.system_audio_enabled = false;
    let screen = ScreenTarget {
        label: "Prueba".to_owned(),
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
    let producer = Producer::windows("0.1.0");
    SessionManifest::for_capture(preset, &[screen], "display:prueba", &producer).unwrap()
}

/// One second whose movie got 60 pictures.
fn with_pictures() -> SessionManifest {
    let time = |seconds| MediaTime {
        value: seconds * TICKS_PER_SECOND,
        timescale: 10_000_000,
    };
    let mut manifest = manifest();
    let track = &mut manifest.tracks[0];
    track.accepted_samples = 60;
    track.first_pts = Some(time(0));
    track.last_end_pts = Some(time(1));
    manifest.epoch = Some(time(5));
    manifest.duration = Some(time(1));
    manifest.status = SessionStatus::Finalizing;
    settle(&mut manifest, Ending::default());
    manifest
}

/// A session without a movie, whose microphone sounds from its epoch.
fn session(library: &TempDir) -> Session {
    let mut manifest = manifest();
    let folder = create(library.path(), &manifest, 0).unwrap();
    let epoch = Epoch::now();
    manifest.epoch = Some(epoch.media_time());
    manifest.status = SessionStatus::Recording;
    let options = SourceOptions::new(TrackKind::Microphone, &folder, epoch, &manifest.preset);
    let microphone = SourceWriter::create(options, |_| {}).unwrap();
    Session {
        epoch,
        manifest: Mutex::new(manifest),
        movies: Vec::new(),
        system: None,
        microphone: Some(Arc::new(microphone)),
        note: Arc::new(NoteSlot::default()),
        logs: Mutex::new(Some(Logs {
            scene: SceneEventLog::new(&folder),
            midi: MidiSessionLog::new(&folder),
        })),
        reporter: Arc::new(Reporter::new(Arc::new(|_| {}))),
        gate: Arc::new(Gate::new()),
        folder,
    }
}

/// A tone of `blocks` × 10 ms from the epoch.
fn speak(session: &Session, blocks: i64) {
    let samples: Vec<f32> = (0..480)
        .map(|frame| (frame as f32 / 480.0 * std::f32::consts::TAU * 5.0).sin() * 0.25)
        .collect();
    for block in 0..blocks {
        session.microphone.as_ref().unwrap().write(AudioBuffer {
            samples: &samples,
            format: AudioFormat {
                sample_rate: 48_000,
                channels: 1,
            },
            ticks: session.epoch.ticks() + block * TICKS_PER_SECOND / 100,
            is_discontinuous: false,
        });
    }
}

fn read(folder: &Path) -> SessionManifest {
    SessionManifest::from_json(&std::fs::read(folder.join(MANIFEST)).unwrap()).unwrap()
}

#[test]
fn an_interrupted_session_keeps_its_voice() {
    let library = tempfile::tempdir().unwrap();
    let session = session(&library);
    speak(&session, 50);
    // The end that a suspension would fix.
    session.suspended(session.epoch.ticks() + TICKS_PER_SECOND / 2);
    let done = close(&session, Parts::default(), None).unwrap();

    assert_eq!(done.folder, session.folder);
    assert_eq!(done.manifest.status, SessionStatus::Interrupted);
    assert!(done.problem.unwrap().starts_with("El equipo se suspendió"));
    assert_eq!(done.manifest.duration.unwrap().seconds(), 0.5);
    let outputs = done.manifest.outputs.as_ref().unwrap();
    assert_eq!(outputs.voice.as_deref(), Some(layout::VOICE_WAV));
    assert!(done.folder.join(layout::VOICE_WAV).is_file());
    let voice = done
        .manifest
        .tracks_of(TrackKind::Microphone)
        .next()
        .unwrap();
    // Buffers, as on the Mac.
    assert_eq!(voice.accepted_samples, 50);
    assert_eq!(read(&done.folder), done.manifest);
    done.manifest.validate().unwrap();
}

#[test]
fn the_project_can_change_until_it_stops() {
    let library = tempfile::tempdir().unwrap();
    let session = session(&library);
    speak(&session, 10);
    lock(&session.manifest).project = Some(SessionProject::new("Mar", "CL"));
    let done = close(&session, Parts::default(), None).unwrap();
    assert_eq!(
        done.manifest.project,
        Some(SessionProject::new("Mar", "CL"))
    );
    assert_eq!(read(&done.folder).project, done.manifest.project);
}

#[test]
fn a_whole_session_is_completed_under_the_name_of_its_project() {
    let library = tempfile::tempdir().unwrap();
    let mut manifest = with_pictures();
    manifest.project = Some(SessionProject::new("Prueba", "MX"));
    let folder = create(library.path(), &manifest, 0).unwrap();
    let done = finish(&folder, manifest, None, &[]).unwrap();
    assert_eq!(done.problem, None);
    assert_eq!(done.manifest.status, SessionStatus::Completed);
    assert_ne!(done.folder, folder);
    assert!(!folder.exists());
    assert_eq!(read(&done.folder), done.manifest);
    // A second close finds it by its id only while it is not completed.
    assert_eq!(located(&folder, &done.manifest), folder);
}

#[test]
fn a_folder_that_was_already_renamed_is_found() {
    let library = tempfile::tempdir().unwrap();
    let manifest = with_pictures();
    let folder = create(library.path(), &manifest, 0).unwrap();
    let renamed = library.path().join("otra.stalker");
    std::fs::rename(&folder, &renamed).unwrap();
    assert_eq!(located(&folder, &manifest), renamed);
    let done = finish(&folder, manifest, Some("Se cortó.".to_owned()), &[]).unwrap();
    assert_eq!(done.folder, renamed);
    assert_eq!(done.problem.as_deref(), Some("Se cortó."));
    std::fs::remove_dir_all(&renamed).unwrap();
    assert!(finish(&folder, with_pictures(), None, &[]).is_err());
}

#[test]
fn what_could_not_be_derived_is_a_warning_and_the_session_is_whole() {
    let library = tempfile::tempdir().unwrap();
    let mut manifest = with_pictures();
    let folder = create(library.path(), &manifest, 0).unwrap();
    std::fs::write(
        folder.join(layout::EVENTS),
        format!("{HEADER}\nesto no es una línea\n"),
    )
    .unwrap();
    manifest.outputs.as_mut().unwrap().events = Some(layout::EVENTS.to_owned());
    // Its file is not there.
    let microphone = &mut manifest.tracks[1];
    microphone.accepted_samples = 48_000;
    microphone.first_pts = manifest.epoch;
    microphone.last_end_pts = manifest.epoch;

    let problems = derive(&folder, &mut manifest);
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(problems[0].starts_with("No se generó el archivo de voz"));
    assert_eq!(
        problems[1],
        "events.ndjson tenía 1 líneas ilegibles; se ignoraron."
    );
    assert!(manifest.warnings.ends_with(&problems));
    let outputs = manifest.outputs.as_ref().unwrap();
    assert_eq!(outputs.voice, None);
    assert_eq!(outputs.highlights.as_deref(), Some(layout::HIGHLIGHTS));

    let done = finish(&folder, manifest, None, &problems).unwrap();
    assert_eq!(done.manifest.status, SessionStatus::Completed);
    assert_eq!(done.problem, Some(problems.join(" ")));
    let audio = done.manifest.screen_audio.unwrap();
    assert_eq!(audio.state, ScreenAudioState::NotRequested);
}

#[test]
fn only_the_disk_is_worth_another_try() {
    let mut tries = 0;
    let answer: Result<()> = patiently(|| {
        tries += 1;
        Err(Error::new("otro", "No."))
    });
    assert!(answer.is_err());
    assert_eq!(tries, 1);
    let mut tries = 0;
    let answer = patiently(|| {
        tries += 1;
        if tries < 3 {
            return Err(Error::new(stalker_session::code::STORAGE, "Ocupado."));
        }
        Ok(tries)
    });
    assert_eq!(answer.unwrap(), 3);
}
