//! The files of one audio track. A device with another format starts a new one, as on the Mac.

use super::AudioFormat;
use crate::clock::Epoch;
use stalker_session::{
    Container, Error, RecordingPreset, Result, SessionManifest, TrackKind, layout,
};
use stalker_voice::{
    AudioTrackStats, MICROPHONE_THRESHOLD_DB, SYSTEM_THRESHOLD_DB, SampleFormat, Span, WavWriter,
    WaveFormat, frame_at, mono, peak,
};
use std::path::{Path, PathBuf};

/// Files that one track may have.
const MAXIMUM: usize = 20;

/// Where a track goes and what it keeps.
#[derive(Clone, Debug, PartialEq)]
pub struct SourceOptions {
    /// Microphone or computer's audio.
    pub kind: TrackKind,
    /// Folder of the session, with its `sources/`.
    pub bundle: PathBuf,
    /// The instant that is 0 in every file. What sounded before is left out.
    pub epoch: Epoch,
    /// How the samples are stored.
    pub sample: SampleFormat,
    /// It says which input of the microphone is the voice, and whether only that one is kept.
    pub preset: RecordingPreset,
}

impl SourceOptions {
    /// 16 bits, as on the Mac.
    pub fn new(kind: TrackKind, bundle: &Path, epoch: Epoch, preset: &RecordingPreset) -> Self {
        Self {
            kind,
            bundle: bundle.to_owned(),
            epoch,
            sample: SampleFormat::Pcm16,
            preset: preset.clone(),
        }
    }

    /// The input the levels are measured on. `None` measures all.
    pub(super) fn voice(&self) -> Option<usize> {
        let channel = self.preset.voice.channel?;
        (self.kind == TrackKind::Microphone).then(|| usize::try_from(channel).unwrap_or(0))
    }
}

/// What there is to say in the manifest about one file.
#[derive(Clone, Debug)]
pub struct SourceSegment {
    /// Inside the bundle, as `relativePath`.
    pub path: String,
    /// What the device delivered.
    pub format: AudioFormat,
    /// The only input that the file has, from 0. `None` when it has them all.
    pub kept: Option<u32>,
    pub stats: AudioTrackStats,
    /// Buffers that the disk did not take in time.
    pub dropped: i64,
    /// Why it stopped early.
    pub issue: Option<String>,
}

/// The files of a track, in order. Without sound there is none.
#[derive(Clone, Debug)]
pub struct SourceReport {
    pub kind: TrackKind,
    pub segments: Vec<SourceSegment>,
}

impl SourceReport {
    /// Writes everything in the tracks of its kind, adding those that the manifest does not have yet. It can be
    /// repeated while the session records.
    pub fn apply(&self, manifest: &mut SessionManifest) {
        let existing = manifest.tracks_of(self.kind).count();
        if existing == 0 {
            return;
        }
        for _ in existing..self.segments.len() {
            manifest.add_segment(self.kind);
        }
        let tracks = manifest
            .tracks
            .iter_mut()
            .filter(|track| track.kind == self.kind);
        for (track, segment) in tracks.zip(&self.segments) {
            let AudioFormat {
                sample_rate,
                channels,
            } = segment.format;
            segment.stats.describe(track);
            track.set_audio_format(f64::from(sample_rate), u32::from(channels), segment.kept);
            track.dropped_samples = segment.dropped;
            track.issue.clone_from(&segment.issue);
        }
    }
}

/// Writes the files. Every call may wait for the disk.
pub(super) struct Segments {
    options: SourceOptions,
    done: Vec<SourceSegment>,
    /// The file of the last segment.
    writer: Option<WavWriter>,
    /// The track was closed before its time.
    is_over: bool,
    /// Buffers lost before the first file.
    lost: i64,
}

impl Segments {
    pub fn new(options: SourceOptions) -> Self {
        Self {
            options,
            done: Vec::new(),
            writer: None,
            is_over: false,
            lost: 0,
        }
    }

    pub fn report(&self) -> SourceReport {
        SourceReport {
            kind: self.options.kind,
            segments: self.done.clone(),
        }
    }

    /// Writes a buffer that sounded at `ticks`. `tell` gets what the person should know.
    pub fn add(
        &mut self,
        samples: &[f32],
        format: AudioFormat,
        ticks: i64,
        tell: &mut dyn FnMut(String),
    ) {
        // The first buffers may be from before the epoch, and moving them later would be a lie.
        if self.is_over || samples.is_empty() || ticks < self.options.epoch.ticks() {
            return;
        }
        let is_new = self.done.last().is_none_or(|last| last.format != format);
        let written = if is_new {
            self.open(format, tell)
        } else {
            Ok(())
        }
        .and_then(|()| self.write(samples, format, ticks));
        if let Err(error) = written {
            self.degrade(error.message, tell);
        }
    }

    /// Counts buffers that never got here.
    pub fn lose(&mut self, buffers: i64) {
        match self.done.last_mut() {
            Some(last) => last.dropped += buffers,
            None => self.lost += buffers,
        }
    }

    /// Closes the last file. `reason` is why, when the capture ended before the session.
    pub fn close(&mut self, reason: Option<String>, tell: &mut dyn FnMut(String)) {
        self.is_over = true;
        self.finish(tell);
        if let (Some(last), Some(reason)) = (self.done.last_mut(), reason) {
            last.issue.get_or_insert(reason);
        }
    }

    fn open(&mut self, format: AudioFormat, tell: &mut dyn FnMut(String)) -> Result<()> {
        let kind = self.options.kind;
        if self.done.len() >= MAXIMUM {
            return Err(Error::new(
                crate::code::CAPTURE,
                format!(
                    "Cambió demasiadas veces el formato {}; se cerró la pista.",
                    of(kind)
                ),
            ));
        }
        self.finish(tell);
        let path = Container::Windows.path(kind, self.done.len() + 1);
        if !self.done.is_empty() {
            tell(format!(
                "Cambió el formato {} (¿otro dispositivo?). Continúa en {path}.",
                of(kind)
            ));
        }
        let kept = if kind == TrackKind::Microphone {
            self.options
                .preset
                .backup_input_of(u32::from(format.channels))
        } else {
            None
        };
        let threshold = if kind == TrackKind::Microphone {
            MICROPHONE_THRESHOLD_DB
        } else {
            SYSTEM_THRESHOLD_DB
        };
        let file = self.options.bundle.join(&path);
        // Noted before it exists: a file that cannot be created is an issue of its track.
        self.done.push(SourceSegment {
            path,
            format,
            kept,
            stats: AudioTrackStats::new(threshold),
            dropped: std::mem::take(&mut self.lost),
            issue: None,
        });
        self.writer = Some(WavWriter::create(
            &file,
            WaveFormat {
                sample_rate: format.sample_rate,
                channels: kept.map_or(format.channels, |_| 1),
                sample: self.options.sample,
            },
        )?);
        Ok(())
    }

    fn write(&mut self, samples: &[f32], format: AudioFormat, ticks: i64) -> Result<()> {
        let (Some(writer), Some(segment)) = (&mut self.writer, self.done.last_mut()) else {
            return Ok(());
        };
        let start = self.options.epoch.session(ticks);
        let place = frame_at(start, format.sample_rate);
        let channels = usize::from(format.channels);
        match segment.kept {
            Some(input) => {
                writer.write_at(place, &mono(samples, channels, Some(input as usize)))?;
            }
            None => {
                writer.write_at(place, samples)?;
            }
        }
        let end = start + format.duration(format.frames(samples.len()));
        // The raw signal, whatever the preset does to the voice.
        let level = peak(samples, channels, self.options.voice());
        segment.stats.add(Span { start, end }, level)
    }

    /// Closes the file that is open, if any.
    fn finish(&mut self, tell: &mut dyn FnMut(String)) {
        let Some(writer) = self.writer.take() else {
            return;
        };
        let id = layout::track_id(self.options.kind, self.done.len());
        if let Err(error) = writer.finish()
            && let Some(last) = self.done.last_mut()
        {
            tell(format!("No se pudo cerrar {id}: {}", error.message));
            last.issue.get_or_insert(error.message);
        }
    }

    /// Closes the track; the rest of the session goes on.
    fn degrade(&mut self, reason: String, tell: &mut dyn FnMut(String)) {
        tell(closed(self.options.kind, &reason));
        self.close(Some(reason), tell);
    }
}

/// The notice of a track that closed before its time.
pub(super) fn closed(kind: TrackKind, reason: &str) -> String {
    format!(
        "Se cerró {}: {reason} La pantalla sigue grabando.",
        label(kind)
    )
}

pub(super) fn label(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Screen => "la pantalla",
        TrackKind::SystemAudio => "el audio de la computadora",
        TrackKind::Microphone => "el micrófono",
    }
}

fn of(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Screen => "de la pantalla",
        TrackKind::SystemAudio => "del audio de la computadora",
        TrackKind::Microphone => "del micrófono",
    }
}
