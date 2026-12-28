use crate::{
    Container, Error, MicrophonePurpose, Producer, Real, RecordingPreset, Result, Timestamp, Uuid,
    VoiceLevelMode, capture_names, code, json, layout, naming,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Exact rational time. Seconds shown to people must never become the timing authority.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MediaTime {
    pub value: i64,
    pub timescale: i32,
}

impl MediaTime {
    pub const ZERO: Self = Self::new(0, 1);

    pub const fn new(value: i64, timescale: i32) -> Self {
        Self { value, timescale }
    }

    pub fn is_valid(self) -> bool {
        self.timescale > 0
    }

    /// NaN when the time is not valid.
    pub fn seconds(self) -> f64 {
        if self.is_valid() {
            self.value as f64 / f64::from(self.timescale)
        } else {
            f64::NAN
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackKind {
    Screen,
    SystemAudio,
    Microphone,
}

impl TrackKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Screen => "screen",
            Self::SystemAudio => "systemAudio",
            Self::Microphone => "microphone",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SessionStatus {
    Preparing,
    Recording,
    Finalizing,
    Completed,
    Interrupted,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenAudioState {
    Pending,
    Embedded,
    NotRequested,
    NoSamples,
    NoOverlap,
    Failed,
}

/// `Live`: written with the picture during capture. `Remux`: rebuilt after stop from the system track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ScreenAudioMethod {
    Live,
    Remux,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScreenAudioAttachment {
    pub state: ScreenAudioState,
    #[serde(rename = "sourceTrackID")]
    pub source_track_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<ScreenAudioMethod>,
}

impl ScreenAudioAttachment {
    pub fn new(state: ScreenAudioState, method: Option<ScreenAudioMethod>) -> Self {
        Self {
            state,
            source_track_id: TrackKind::SystemAudio.as_str().to_owned(),
            method,
        }
    }
}

/// A span in session time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeGap {
    pub start: MediaTime,
    pub end: MediaTime,
}

impl TimeGap {
    fn is_valid(&self) -> bool {
        self.start.is_valid() && self.end.is_valid() && self.end.seconds() > self.start.seconds()
    }
}

/// Where the captured content was when recording started, in points from the main display's top left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScreenGeometry {
    #[serde(rename = "displayUUID", skip_serializing_if = "Option::is_none")]
    pub display_uuid: Option<String>,
    pub x: Real,
    pub y: Real,
    pub width: Real,
    pub height: Real,
    pub point_pixel_scale: Real,
}

/// A screen resolved by the capture just before the session is created. The first one is the primary.
#[derive(Clone, Debug, PartialEq)]
pub struct ScreenTarget {
    pub label: String,
    pub width: i64,
    pub height: i64,
    pub geometry: ScreenGeometry,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackManifest {
    pub id: String,
    pub kind: TrackKind,
    pub relative_path: String,
    pub stream_index: i64,
    pub use_for_sync: bool,
    pub include_in_mix: bool,
    /// First accepted sample in session time. Informational in v3, where every file starts at the epoch.
    #[serde(rename = "firstPTS", skip_serializing_if = "Option::is_none")]
    pub first_pts: Option<MediaTime>,
    #[serde(rename = "lastEndPTS", skip_serializing_if = "Option::is_none")]
    pub last_end_pts: Option<MediaTime>,
    pub accepted_samples: i64,
    pub dropped_samples: i64,
    /// A hint about the independent audio source; probing the file remains authoritative.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub audio_encoding: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sample_rate: Option<Real>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channels: Option<u32>,
    /// Device inputs the microphone's file holds, from 0, when it keeps fewer than were delivered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inputs: Option<Vec<i64>>,
    /// Inputs the device delivered, when `inputs` is a subset.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_channels: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub geometry: Option<ScreenGeometry>,
    /// Spans where an active track received nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gaps: Option<Vec<TimeGap>>,
    /// Why the track stopped early or degraded. The rest of the session is unaffected.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub issue: Option<String>,
    /// The first frame is held from the epoch, so the file does not open on nothing.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub first_frame_held: Option<bool>,
    /// Spans where an audio track was above `activity_threshold_db`, before the voice gain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub activity: Option<Vec<TimeGap>>,
    #[serde(
        rename = "activityThresholdDB",
        skip_serializing_if = "Option::is_none"
    )]
    pub activity_threshold_db: Option<Real>,
}

impl TrackManifest {
    /// The `index`-th track of its kind, from 1, with its contract id and path.
    fn new(container: Container, kind: TrackKind, index: usize) -> Self {
        Self {
            id: layout::track_id(kind, index),
            kind,
            relative_path: container.path(kind, index),
            stream_index: 0,
            use_for_sync: false,
            include_in_mix: true,
            first_pts: None,
            last_end_pts: None,
            accepted_samples: 0,
            dropped_samples: 0,
            audio_encoding: None,
            sample_rate: None,
            channels: None,
            inputs: None,
            device_channels: None,
            label: None,
            segment: None,
            width: None,
            height: None,
            geometry: None,
            gaps: None,
            issue: None,
            first_frame_held: None,
            activity: None,
            activity_threshold_db: None,
        }
    }

    fn audio(
        container: Container,
        kind: TrackKind,
        segment: usize,
        preset: &RecordingPreset,
    ) -> Self {
        let mut track = Self::new(container, kind, segment);
        track.segment = Some(segment as i64);
        if kind == TrackKind::Microphone {
            track.use_for_sync = true;
            track.include_in_mix = preset.microphone_purpose == MicrophonePurpose::Voice;
        }
        track
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ManifestCanvas {
    pub id: Uuid,
    pub name: String,
    #[serde(rename = "trackID")]
    pub track_id: String,
    /// `[x, y, width, height]`, normalized 0…1 from the picture's top left.
    pub rect: Vec<Real>,
}

/// What was done to produce the voice file, so importers know it is not the raw source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceRendering {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub channel: Option<i64>,
    pub channels: i64,
    pub level: VoiceLevelMode,
    #[serde(rename = "appliedGainDB")]
    pub applied_gain_db: Real,
    #[serde(rename = "targetDB", skip_serializing_if = "Option::is_none")]
    pub target_db: Option<Real>,
    #[serde(rename = "measuredSpeechDB", skip_serializing_if = "Option::is_none")]
    pub measured_speech_db: Option<Real>,
    #[serde(rename = "limiterCeilingDB", skip_serializing_if = "Option::is_none")]
    pub limiter_ceiling_db: Option<Real>,
    pub limited_samples: i64,
}

/// Files derived at stop. Each one can be made again from the sources.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionOutputs {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub voice_rendering: Option<VoiceRendering>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub events: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub event_count: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub highlights: Option<String>,
}

/// The project a person chose for the session, as typed. Consumers slug it themselves.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionProject {
    pub version: i64,
    pub name: String,
    pub country: String,
}

impl SessionProject {
    pub const CURRENT_VERSION: i64 = 1;

    pub fn new(name: &str, country: &str) -> Self {
        Self {
            version: Self::CURRENT_VERSION,
            name: name.trim().to_owned(),
            country: country.trim().to_owned(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let invalid = |message: &str| Err(Error::new(code::INVALID_PROJECT, message));
        if self.version < 1 {
            return invalid("Versión de proyecto inválida.");
        }
        // Later versions may carry other fields; only this one is checked.
        if self.version <= Self::CURRENT_VERSION
            && (naming::tag(&self.name).is_none() || naming::tag(&self.country).is_none())
        {
            return invalid(
                "El proyecto y el país deben tener letras o números (máx. 160 caracteres).",
            );
        }
        Ok(())
    }
}

/// `manifest.json`. Reading ignores keys it does not know, so writing a manifest back drops them: a
/// `completed` one is never written again by this crate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionManifest {
    pub schema_version: i64,
    pub producer: String,
    pub producer_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub screen_audio: Option<ScreenAudioAttachment>,
    #[serde(rename = "sessionID")]
    pub session_id: Uuid,
    pub created_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
    /// RFC 3339 with milliseconds, sampled next to the epoch. Display and grouping only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epoch_wall_clock: Option<String>,
    /// IANA name of the capture's zone.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture_time_zone: Option<String>,
    pub status: SessionStatus,
    pub preset: RecordingPreset,
    /// The clock `epoch` is read from.
    pub clock: String,
    /// [`SessionManifest::SESSION_ORIGIN`] in v3: t=0 of every file is the epoch. Absent in v1 and v2.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_origin: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub epoch: Option<MediaTime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<MediaTime>,
    pub tracks: Vec<TrackManifest>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub canvases: Option<Vec<ManifestCanvas>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outputs: Option<SessionOutputs>,
    pub warnings: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
    pub capture_source: String,
    pub width: i64,
    pub height: i64,
    /// Absent when the session was recorded without a project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<SessionProject>,
}

impl SessionManifest {
    pub const CURRENT_SCHEMA_VERSION: i64 = 3;
    pub const PRODUCER: &str = capture_names::PRODUCERS[0];
    pub const SESSION_ORIGIN: &str = "sessionEpoch";

    /// A session of the Mac about to record: [`Self::for_capture`] with [`Producer::MAC`].
    pub fn new(preset: RecordingPreset, screens: &[ScreenTarget], source: &str) -> Result<Self> {
        Self::for_capture(preset, screens, source, &Producer::MAC)
    }

    /// A session about to record, with a random id and the current time.
    pub fn for_capture(
        preset: RecordingPreset,
        screens: &[ScreenTarget],
        source: &str,
        producer: &Producer<'_>,
    ) -> Result<Self> {
        let container = producer.container;
        let mut tracks: Vec<_> = screens
            .iter()
            .enumerate()
            .map(|(index, screen)| {
                let mut track = TrackManifest::new(container, TrackKind::Screen, index + 1);
                track.label = Some(screen.label.clone());
                track.width = Some(screen.width);
                track.height = Some(screen.height);
                track.geometry = Some(screen.geometry.clone());
                track
            })
            .collect();
        if preset.system_audio_enabled {
            let kind = TrackKind::SystemAudio;
            tracks.push(TrackManifest::audio(container, kind, 1, &preset));
        }
        if preset.microphone_enabled {
            let kind = TrackKind::Microphone;
            tracks.push(TrackManifest::audio(container, kind, 1, &preset));
        }
        let canvases = preset
            .canvases
            .iter()
            .map(|canvas| ManifestCanvas {
                id: canvas.id.clone(),
                name: canvas.name.clone(),
                track_id: TrackKind::Screen.as_str().to_owned(),
                rect: vec![canvas.x, canvas.y, canvas.width, canvas.height],
            })
            .collect();
        let screen_audio = if preset.system_audio_enabled {
            ScreenAudioState::Pending
        } else {
            ScreenAudioState::NotRequested
        };
        Ok(Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            producer: Self::PRODUCER.to_owned(),
            producer_version: producer.version.to_owned(),
            screen_audio: Some(ScreenAudioAttachment::new(screen_audio, None)),
            session_id: Uuid::random()?,
            created_at: Timestamp::now(),
            ended_at: None,
            epoch_wall_clock: None,
            capture_time_zone: None,
            status: SessionStatus::Preparing,
            clock: producer.clock.to_owned(),
            time_origin: Some(Self::SESSION_ORIGIN.to_owned()),
            epoch: None,
            duration: None,
            tracks,
            canvases: Some(canvases),
            outputs: Some(SessionOutputs::default()),
            warnings: Vec::new(),
            failure: None,
            capture_source: source.to_owned(),
            width: screens.first().map_or(0, |screen| screen.width),
            height: screens.first().map_or(0, |screen| screen.height),
            project: None,
            preset,
        })
    }

    /// Reads a manifest of any version. It may still break the contract: see [`Self::validate`].
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        serde_json::from_slice(bytes).map_err(|error| {
            Error::new(
                code::INVALID_MANIFEST,
                format!("El manifest no se pudo leer: {error}."),
            )
        })
    }

    /// The bytes of `manifest.json`, in the form the Mac writes.
    pub fn to_json(&self) -> Result<Vec<u8>> {
        json::encode(self)
    }

    /// Whether every file starts at the session epoch (v3).
    pub fn uses_session_origin(&self) -> bool {
        self.schema_version >= 3
    }

    /// Session time of t=0 inside the track's file: `T_session = T_file + origin`.
    pub fn file_origin(&self, track: &TrackManifest) -> Option<MediaTime> {
        if self.uses_session_origin() {
            Some(MediaTime::ZERO)
        } else {
            track.first_pts
        }
    }

    pub fn tracks_of(&self, kind: TrackKind) -> impl Iterator<Item = &TrackManifest> {
        self.tracks.iter().filter(move |track| track.kind == kind)
    }

    /// Appends the next file of an audio track, after its format changed in the middle of the session.
    pub fn add_segment(&mut self, kind: TrackKind) -> &mut TrackManifest {
        let next = self.tracks_of(kind).count() + 1;
        let container = self.container().unwrap_or_default();
        self.tracks
            .push(TrackManifest::audio(container, kind, next, &self.preset));
        self.tracks.last_mut().expect("a track was just added")
    }

    /// The rules an importer relies on. Every manifest passes them before it is `completed`.
    pub fn validate(&self) -> Result<()> {
        let check = |valid: bool, message: &str| {
            if valid {
                Ok(())
            } else {
                Err(Error::new(code::INVALID_MANIFEST, message))
            }
        };
        check(
            (1..=Self::CURRENT_SCHEMA_VERSION).contains(&self.schema_version)
                && capture_names::is_producer(&self.producer)
                && self.width >= 2
                && self.height >= 2,
            "Manifest de sesión incompatible.",
        )?;
        let (mut ids, mut paths) = (HashSet::new(), HashSet::new());
        check(
            self.tracks
                .first()
                .is_some_and(|track| track.kind == TrackKind::Screen)
                && self
                    .tracks
                    .iter()
                    .all(|track| ids.insert(&track.id) && paths.insert(&track.relative_path)),
            "Tracks duplicados o pantalla ausente.",
        )?;
        if self.uses_session_origin() {
            check(
                self.time_origin.as_deref() == Some(Self::SESSION_ORIGIN)
                    && self.container().is_some(),
                "Ruta de track fuera del contrato v3.",
            )?;
        } else {
            let mut kinds = HashSet::new();
            check(
                self.tracks.iter().all(|track| {
                    kinds.insert(track.kind)
                        && track.relative_path == format!("{}.mov", track.kind.as_str())
                }),
                "Ruta o estadísticas de track inválidas.",
            )?;
        }
        for track in &self.tracks {
            check(
                track.stream_index == 0
                    && track.accepted_samples >= 0
                    && track.dropped_samples >= 0,
                "Ruta o estadísticas de track inválidas.",
            )?;
            match (track.first_pts, track.last_end_pts) {
                (Some(first), Some(end)) => check(
                    first.is_valid()
                        && end.is_valid()
                        && first.seconds() >= 0.0
                        && end.seconds() >= first.seconds(),
                    "Timestamps de track inválidos.",
                )?,
                _ => check(
                    track.accepted_samples == 0,
                    "Track con muestras sin timestamps.",
                )?,
            }
            check(
                [&track.gaps, &track.activity]
                    .into_iter()
                    .flatten()
                    .flatten()
                    .all(TimeGap::is_valid),
                "Hueco o actividad de track inválido.",
            )?;
        }
        check(
            self.duration
                .is_none_or(|time| time.is_valid() && time.value >= 0),
            "Duración inválida.",
        )?;
        check(
            self.epoch.is_none_or(MediaTime::is_valid),
            "Reloj inválido.",
        )?;
        check(
            self.schema_version < 2
                || self.status != SessionStatus::Completed
                || self
                    .screen_audio
                    .as_ref()
                    .is_some_and(|audio| audio.state != ScreenAudioState::Pending),
            "El respaldo con audio no tiene resultado de finalización.",
        )?;
        if let Some(outputs) = &self.outputs {
            let named = |name: &Option<String>, allowed: &[&str]| {
                name.as_deref().is_none_or(|name| allowed.contains(&name))
            };
            check(
                named(&outputs.voice, &[layout::VOICE_WAV, layout::VOICE_CAF])
                    && named(&outputs.events, &[layout::EVENTS])
                    && named(&outputs.highlights, &[layout::HIGHLIGHTS]),
                "Archivo derivado fuera del contrato.",
            )?;
        }
        if let Some(project) = &self.project {
            project.validate()?;
        }
        check(
            self.canvases.iter().flatten().all(|canvas| {
                canvas.rect.len() == 4
                    && canvas
                        .rect
                        .iter()
                        .all(|side| (0.0..=1.0 + 1e-6).contains(&side.0))
                    && self
                        .tracks_of(TrackKind::Screen)
                        .any(|track| track.id == canvas.track_id)
            }),
            "Vista inválida en el manifest.",
        )
    }
}
