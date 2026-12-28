//! The recorder and its file, shared by the hook, the clipboard, the app and the writer's threads.

use crate::{InputEvent, Recorder, encode_event, encode_header};
use stalker_session::{Error, Result, layout};
use std::fs::File;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// What `outputs.events` and `outputs.eventCount` of the manifest say, after [`EventLog::stop`].
#[derive(Clone, Debug, PartialEq)]
pub struct EventsSummary {
    pub relative_path: String,
    pub count: i64,
    /// The last write that failed. The lines before it are in the file.
    pub problem: Option<Error>,
}

/// A log being written. Adding an event only takes the recorder's lock, never the disk's.
#[derive(Debug)]
pub struct EventLog {
    recorder: Mutex<Recorder>,
    writer: Mutex<Option<Writer>>,
    path: PathBuf,
}

impl EventLog {
    /// Creates `events.ndjson` in the session's folder, with its header.
    pub fn create(session: &Path, recorder: Recorder) -> Result<Self> {
        let path = session.join(layout::EVENTS);
        let mut file = File::create(&path).map_err(|error| storage("crear", &error))?;
        file.write_all(&encode_header(recorder.header())?)
            .map_err(|error| storage("escribir", &error))?;
        Ok(Self {
            recorder: Mutex::new(recorder),
            writer: Mutex::new(Some(Writer {
                file,
                last: 0,
                count: 0,
                torn: false,
                problem: None,
            })),
            path,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Feeds the recorder. The closure holds its lock, so it must not wait for anything.
    pub fn with<R>(&self, feed: impl FnOnce(&mut Recorder) -> R) -> R {
        feed(&mut held(&self.recorder))
    }

    /// Writes what is old enough at `now` (µs since the epoch). Called about once per second, away from the
    /// hook's thread.
    pub fn flush(&self, now: i64) -> Result<()> {
        // The writer first: two batches must reach the file in the order they left the recorder.
        let mut writer = held(&self.writer);
        let Some(writer) = writer.as_mut() else {
            return Ok(());
        };
        let batch = self.with(|recorder| recorder.take(now));
        writer.write(batch)
    }

    /// Writes everything and closes the file, so the session's folder can be renamed. `trim` is the icon the
    /// person clicked to stop ([`Recorder::stop`]). `None` if it was already stopped.
    pub fn stop(&self, t: i64, trim: Option<[f64; 4]>) -> Option<EventsSummary> {
        let mut writer = held(&self.writer).take()?;
        let batch = self.with(|recorder| recorder.stop(t, trim));
        // The error stays in `problem`.
        let _ = writer.write(batch);
        if let Err(error) = writer.file.sync_all() {
            writer.problem = Some(storage("sincronizar", &error));
        }
        Some(EventsSummary {
            relative_path: layout::EVENTS.to_owned(),
            count: writer.count,
            problem: writer.problem,
        })
    }
}

#[derive(Debug)]
struct Writer {
    file: File,
    /// `t` of the last line.
    last: i64,
    count: i64,
    /// A write failed and may have left half a line.
    torn: bool,
    problem: Option<Error>,
}

impl Writer {
    fn write(&mut self, batch: Vec<InputEvent>) -> Result<()> {
        let mut bytes = Vec::new();
        let mut lines = 0;
        for mut event in batch {
            // A line later than the hold-back window (rare) is clamped, so the file stays in order.
            event.t = event.t.max(self.last);
            self.last = event.t;
            if let Ok(line) = encode_event(&event) {
                bytes.extend(line);
                lines += 1;
            }
        }
        if bytes.is_empty() {
            return Ok(());
        }
        if self.torn {
            // Only the torn line is lost; readers skip an empty one.
            bytes.insert(0, b'\n');
        }
        if let Err(error) = self.file.write_all(&bytes) {
            self.torn = true;
            let error = storage("escribir", &error);
            self.problem = Some(error.clone());
            return Err(error);
        }
        self.torn = false;
        self.count += lines;
        Ok(())
    }
}

/// A thread that panicked while holding the lock leaves whole values behind: they are still worth writing.
fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn storage(action: &str, error: &std::io::Error) -> Error {
    Error::new(
        stalker_session::code::STORAGE,
        format!("No se pudo {action} events.ndjson: {error}."),
    )
}
