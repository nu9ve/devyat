//! Synthetic sessions: the values of the Swift tests, with bytes that are not real media.
#![allow(dead_code)]

use stalker_session::*;
use std::fs;
use std::path::{Path, PathBuf};

/// America/Hermosillo, all year.
pub const HERMOSILLO: i32 = -7 * 3600;
pub const NAME: &str = "26OCT24-195850_STALKER_03-48_MX-DEBLOATEANDO-MI-TELE[].stalker";

pub fn screens(count: usize) -> Vec<ScreenTarget> {
    let screen = ScreenTarget {
        label: "test".into(),
        width: 1920,
        height: 1080,
        geometry: ScreenGeometry {
            display_uuid: None,
            x: Real(0.0),
            y: Real(0.0),
            width: Real(1920.0),
            height: Real(1080.0),
            point_pixel_scale: Real(1.0),
        },
    };
    vec![screen; count]
}

pub fn manifest() -> SessionManifest {
    let preset = RecordingPreset::new("Clean").unwrap();
    SessionManifest::new(preset, &screens(1), "test").unwrap()
}

pub fn debloat() -> SessionProject {
    SessionProject::new("debloateando mi tele", "MX")
}

/// `finishedManifest` of MediaContractTests.swift: 227.6182675 s, about to be completed.
pub fn finished(project: Option<SessionProject>) -> SessionManifest {
    let mut manifest = manifest();
    manifest.created_at = Timestamp::parse("2026-10-25T02:58:50Z").unwrap();
    manifest.duration = Some(MediaTime::new(227_618_267_500, 1_000_000_000));
    manifest.screen_audio = Some(ScreenAudioAttachment::new(
        ScreenAudioState::Embedded,
        Some(ScreenAudioMethod::Live),
    ));
    manifest.status = SessionStatus::Finalizing;
    manifest.project = project;
    manifest
}

pub const MEDIA: [(&str, &[u8]); 3] = [
    ("screen.mov", b"video"),
    ("mic.wav", b"voice"),
    ("sources/mic.mov", b"raw"),
];

/// A bundle as the writer leaves it before `completed`.
pub fn bundle(library: &Path, manifest: &SessionManifest) -> PathBuf {
    let mut recording = manifest.clone();
    recording.status = SessionStatus::Preparing;
    let bundle = create(library, &recording, HERMOSILLO).unwrap();
    for (name, bytes) in MEDIA {
        fs::write(bundle.join(name), bytes).unwrap();
    }
    save(&bundle, manifest).unwrap();
    bundle
}

pub fn stored(bundle: &Path) -> SessionManifest {
    SessionManifest::from_json(&fs::read(bundle.join(MANIFEST)).unwrap()).unwrap()
}

pub fn names(folder: &Path) -> Vec<String> {
    let mut names: Vec<_> = fs::read_dir(folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}
