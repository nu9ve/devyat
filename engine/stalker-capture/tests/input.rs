//! The input log from the outside. The one that installs hooks is left for a person to run.
#![cfg(windows)]

use stalker_capture::clock::{self, Epoch, TICKS_PER_SECOND};
use stalker_capture::geometry::PixelRect;
use stalker_capture::input::{InputCapture, InputOptions, input_screen};
use stalker_capture::sources::Sources;
use stalker_events::{InputEventKind, Platform, read};
use stalker_session::{InputCaptureSettings, Real, RecordingPreset, Uuid};
use std::path::Path;
use std::time::Duration;

const SESSION: &str = "F75AA72E-E8BD-4D30-A41C-247AA7027249";

fn options(session: &Path, settings: InputCaptureSettings) -> InputOptions<'_> {
    InputOptions {
        session,
        session_id: Uuid::parse(SESSION).unwrap(),
        settings,
        epoch: Epoch::now(),
        displays: Vec::new(),
        screens: Vec::new(),
        own_hotkeys: Vec::new(),
    }
}

#[test]
fn a_preset_that_asks_for_nothing_starts_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let settings = InputCaptureSettings::new(Platform::Windows);
    let capture = InputCapture::start(options(folder.path(), settings)).unwrap();
    assert!(capture.is_none());
    assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
}

#[test]
#[ignore = "instala los ganchos del mouse durante un segundo"]
fn the_cursor_is_logged_from_the_app_in_front_to_the_end() {
    let folder = tempfile::tempdir().unwrap();
    let sources = Sources::displays_only();
    let preset = RecordingPreset::new("Prueba").unwrap();
    let resolution = sources.resolve(&preset, false).unwrap();
    let mut settings = InputCaptureSettings::new(Platform::Windows);
    settings.cursor = true;
    let screen = input_screen("screen", &resolution.screens[0]);
    assert_eq!(screen.rect[..2], [Real(0.0), Real(0.0)]);
    let epoch = Epoch::now();
    let capture = InputCapture::start(InputOptions {
        epoch,
        displays: sources.displays,
        screens: vec![screen],
        ..options(folder.path(), settings)
    })
    .unwrap()
    .unwrap();
    capture
        .tracker()
        .moved("screen", PixelRect::new(0, 0, 800, 600));
    std::thread::sleep(Duration::from_secs(1));
    let end = epoch.ticks() + TICKS_PER_SECOND / 2;
    assert!(clock::now() > end);
    let summary = capture.stop(end, None);
    assert_eq!(summary.problem, None);
    let contents = read(&folder.path().join(&summary.relative_path)).unwrap();
    assert_eq!(contents.events.len() as i64, summary.count);
    assert!(contents.events.iter().all(|event| event.t <= 500_000));
    let has = |kind| contents.events.iter().any(|event| event.kind == kind);
    assert!(has(InputEventKind::Canvas));
    // With an app of the administrator in front there is a gap instead.
    assert!(has(InputEventKind::App) || has(InputEventKind::Gap));
}
