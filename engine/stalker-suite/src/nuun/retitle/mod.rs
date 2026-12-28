//! The change of a finished session's project, which renames its folder. nüün coordinates it, because the archive
//! and Clipper know the session by its path: Stalker asks nüün ([`client`]), nüün takes its locks and calls Stalker
//! back ([`producer`]), and only then the folder and the manifest change.
//!
//! Every step is written to disk before it is taken, so a cut leaves a whole session and a record to go on from.
//! The formats are those of `RetitleClient.swift` and `CoordinatedRetitle.swift`
//! (nüün's `stalker-retitle-v1`).

mod base64;
mod client;
mod disk;
mod patch;
mod producer;

pub use client::RetitleClient;
pub use producer::respond;

use serde::{Deserialize, Serialize};
use stalker_session::SessionProject;

/// What Stalker says it can do, and `schema` of nüün's request.
pub const CAPABILITY: &str = "stalker-coordinated-retitle/1";
/// The method of nüün that starts it.
pub const METHOD: &str = "retitle_capture";
const RESULT_SCHEMA: &str = "stalker-retitle-result/1";
const APPLIED: &str = "applied";
const PENDING: &str = "pending";

/// The `code` of the errors of this module. nüün reads them too.
pub mod code {
    pub const UNSUPPORTED_VERSION: &str = "unsupported_version";
    pub const INVALID_REQUEST: &str = "invalid_request";
    pub const UNSAFE_PATH: &str = "unsafe_path";
    /// nüün did not hand over its locks.
    pub const AUTHORIZATION_REQUIRED: &str = "authorization_required";
    pub const PENDING: &str = "retitle_pending";
    pub const RECOVERY_REQUIRED: &str = "retitle_recovery_required";
    pub const OPERATION_CONFLICT: &str = "operation_conflict";
    pub const REVISION_MISMATCH: &str = "revision_mismatch";
    pub const NAME_COLLISION: &str = "name_collision";
    pub const COORDINATOR_UNKNOWN: &str = "coordinator_unknown";
    /// This nüün does not change projects.
    pub const NOT_SUPPORTED: &str = "retitle_not_supported";
}

/// What the producer answers, and what its journal keeps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RetitleResult {
    pub schema: String,
    pub operation_id: String,
    pub session_id: String,
    /// `not_found`, `pending` or `applied`.
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub project: Option<SessionProject>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub previous_manifest_sha256: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manifest_sha256: Option<String>,
}

/// Sessions for the tests of this folder and its neighbours.
#[cfg(test)]
pub(crate) mod testing {
    use super::*;
    use stalker_session::{
        MediaTime, Producer, Real, RecordingPreset, ScreenAudioAttachment, ScreenAudioState,
        ScreenGeometry, ScreenTarget, SessionManifest, Timestamp,
    };
    use std::path::{Path, PathBuf};

    pub fn project(name: &str, country: &str) -> SessionProject {
        SessionProject::new(name, country)
    }

    /// A complete session in `library`, of 227.6 s from 2026-10-28 at 17:00 UTC.
    pub fn finished(library: &Path, project: Option<SessionProject>) -> (PathBuf, SessionManifest) {
        let screen = ScreenTarget {
            label: "Prueba".to_owned(),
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
        let mut manifest = SessionManifest::for_capture(
            RecordingPreset::new("Prueba").unwrap(),
            &[screen],
            "display:prueba",
            &Producer::windows("0.5.0"),
        )
        .unwrap();
        manifest.created_at = Timestamp::parse("2026-10-28T17:00:00Z").unwrap();
        manifest.capture_time_zone = Some("America/Hermosillo".to_owned());
        manifest.duration = Some(MediaTime::new(2276, 10));
        manifest.project = project;
        manifest.screen_audio = Some(ScreenAudioAttachment::new(
            ScreenAudioState::NotRequested,
            None,
        ));
        manifest.tracks[0].accepted_samples = 90;
        manifest.tracks[0].first_pts = Some(MediaTime::ZERO);
        manifest.tracks[0].last_end_pts = Some(MediaTime::new(2276, 10));
        let folder = stalker_session::create(library, &manifest, -25_200).unwrap();
        std::fs::write(folder.join("screen.mp4"), [7; 2048]).unwrap();
        let done = stalker_session::complete(&folder, &manifest, -25_200).unwrap();
        (done.path, done.manifest)
    }
}
