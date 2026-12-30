//! What a session in progress has open: its files, its manifest and its logs.

use super::feeds::NoteSlot;
use super::reporter::{Gate, Reporter};
use crate::audio::source::SourceWriter;
use crate::clock::{self, Epoch};
use crate::video::{ScreenWriter, WriterStats};
use crate::{Error, Result, code};
use devyat_scene::{MidiMessage, MidiSessionLog, SceneEvent, SceneEventLog};
use devyat_session::{SessionManifest, TrackManifest};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// The movie of one screen and the id of its track.
pub(super) struct Movie {
    pub track: String,
    pub writer: Arc<ScreenWriter>,
}

pub(super) struct Session {
    pub folder: PathBuf,
    pub epoch: Epoch,
    /// Without what the files hold: [`Session::manifest`] adds it each time.
    pub manifest: Mutex<SessionManifest>,
    /// In the order of the sources. The first one has the sound of the computer.
    pub movies: Vec<Movie>,
    pub system: Option<Arc<SourceWriter>>,
    pub microphone: Option<Arc<SourceWriter>>,
    pub note: Arc<NoteSlot>,
    pub logs: Mutex<Option<Logs>>,
    pub reporter: Arc<Reporter>,
    pub gate: Arc<Gate>,
}

/// What the app adds while it records. Each file starts with its first line.
pub(super) struct Logs {
    pub scene: SceneEventLog,
    pub midi: MidiSessionLog,
}

impl Session {
    pub fn sources(&self) -> impl Iterator<Item = &Arc<SourceWriter>> {
        self.system.iter().chain(&self.microphone)
    }

    /// The manifest with what each file holds now.
    pub fn manifest(&self) -> SessionManifest {
        let mut manifest = lock(&self.manifest).clone();
        for movie in &self.movies {
            apply(&mut manifest.tracks, &movie.track, &movie.writer.stats());
        }
        for source in self.sources() {
            source.report().apply(&mut manifest);
        }
        manifest
    }

    pub fn save(&self) -> Result<()> {
        devyat_session::save(&self.folder, &self.manifest())
    }

    /// Whether anything of the recording reached a file.
    pub fn has_media(&self) -> bool {
        self.movies
            .iter()
            .any(|movie| movie.writer.stats().accepted > 0)
            || self.sources().any(|source| source.has_received())
    }

    /// Nothing after `end` reaches a file. An end already fixed stays.
    pub fn seal(&self, end: i64) {
        let end = self.gate.close(end);
        for source in self.sources() {
            source.seal(end);
        }
        for movie in &self.movies {
            movie.writer.seal(end);
        }
    }

    /// The computer sleeps, or slept since `end`. The files are closed there: the clock goes on during the
    /// sleep, and without this they would fill with silence and a still picture.
    pub fn suspended(&self, end: i64) {
        self.seal(end);
        self.reporter.fail(Error::new(
            code::SUSPENDED,
            "El equipo se suspendió mientras grababa. Se conserva lo grabado hasta ese momento.",
        ));
    }

    pub fn append_scene(&self, event: &SceneEvent) -> Result<()> {
        match lock(&self.logs).as_mut() {
            Some(logs) => logs.scene.append(event),
            None => Err(ended()),
        }
    }

    pub fn record_midi(
        &self,
        message: MidiMessage,
        ticks: i64,
        device: &str,
        profile: Option<&str>,
    ) -> Result<()> {
        let t = self.epoch.micros(ticks);
        // Played before the recording began.
        if t < 0 {
            return Ok(());
        }
        match lock(&self.logs).as_mut() {
            Some(logs) => logs.midi.record(message, t, device, profile).map(|_| ()),
            None => Err(ended()),
        }
    }

    /// Closes the logs of the app. What goes wrong is one more issue: the lines before it are in the file.
    pub fn close_logs(&self) {
        let Some(mut logs) = lock(&self.logs).take() else {
            return;
        };
        let closed = [
            (SceneEventLog::FILE_NAME, logs.scene.close()),
            (MidiSessionLog::FILE_NAME, logs.midi.close()),
        ];
        for (name, result) in closed {
            if let Err(error) = result {
                self.reporter
                    .issue(format!("No se pudo cerrar {name}: {}", error.message));
            }
        }
    }

    /// The end of the session: the one already fixed, or now.
    pub fn end(&self) -> i64 {
        self.gate.close(clock::now())
    }
}

/// Writes the counters of a movie in its track.
pub(super) fn apply(tracks: &mut [TrackManifest], id: &str, stats: &WriterStats) {
    if let Some(track) = tracks.iter_mut().find(|track| track.id == id) {
        stats.apply(track);
    }
}

pub(super) fn ended() -> Error {
    Error::new(code::NOT_RECORDING, "La grabación ya terminó.")
}

pub(super) fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}
