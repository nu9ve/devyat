//! The recording signal Stalker publishes for the rest of the suite (nu9ve-recording-v1 §2.1 and §3), after
//! `RecordingSignalPublisher.swift`. It is written only when the state changes, never on a heartbeat.
//!
//! On Windows the epoch says `qpc`, the clock the session really uses, with 10 MHz ticks. A reader from before
//! nu9ve-recording-v1 took it takes such a file as invalid while it records.
//!
//! At rest there is no file, which §2.1 counts as `idle`: the app and a recording from the console share this
//! name, and the one that records must find it free.

use crate::{WallTime, files, json};
use nu9ve_recording::{CONTRACT, Epoch, MAX_BYTES, Process, Record, State};
use serde_json::{Value, json};
use stalker_session::{Error, Producer, Result, Uuid, code};
use std::path::{Path, PathBuf};

pub const APP: &str = "stalker";
const FILE: &str = "stalker.json";
/// Ticks of QPC in a second: always this on Windows 10 and later.
pub const QPC_TIMESCALE: i64 = 10_000_000;
/// The contract's order. Only the kind of source is said, never which one (§6).
const CAPTURES: [&str; 4] = ["screen", "system_audio", "microphone", "camera"];

/// This machine's processes, or a table of a test.
pub type Processes = Box<dyn Fn(u32) -> Option<Process> + Send>;

/// An epoch at `ticks` of `QueryPerformanceCounter`.
pub fn qpc_epoch(ticks: i64) -> Epoch {
    Epoch {
        clock: Producer::QPC.into(),
        value: ticks,
        timescale: QPC_TIMESCALE,
    }
}

/// Whether an app of the suite records or counts down to it (§4 `quiet`), after the files of `folder`.
pub fn is_suite_recording(folder: &Path) -> bool {
    nu9ve_recording::read_dir(folder).quiet
}

/// The producer. No failure may stop a recording: the signal is a courtesy to other apps, so the caller notes
/// the error and goes on.
pub struct SignalPublisher {
    file: Option<PathBuf>,
    app_version: String,
    pid: u32,
    start_us: u64,
    processes: Processes,
    now: Box<dyn Fn() -> WallTime + Send>,
    seq: u64,
    blocked: bool,
    last: Option<Record>,
}

impl SignalPublisher {
    /// `folder` is [`crate::paths::SuitePaths::recording`]; without one nothing is ever written.
    pub fn new(folder: Option<PathBuf>, app_version: &str) -> Self {
        let pid = std::process::id();
        let start_us = nu9ve_recording::process(pid).map_or(0, |process| process.start_us);
        Self::with(
            folder,
            app_version,
            (pid, start_us),
            Box::new(nu9ve_recording::process),
            Box::new(WallTime::now),
        )
    }

    /// With another identity (`pid` and its start), process table and clock.
    pub fn with(
        folder: Option<PathBuf>,
        app_version: &str,
        (pid, start_us): (u32, u64),
        processes: Processes,
        now: Box<dyn Fn() -> WallTime + Send>,
    ) -> Self {
        Self {
            file: folder.map(|folder| folder.join(FILE)),
            app_version: if app_version.is_empty() {
                "0"
            } else {
                app_version
            }
            .into(),
            pid,
            start_us,
            processes,
            now,
            seq: 0,
            blocked: false,
            last: None,
        }
    }

    /// Another live Stalker owns the file: this one does not publish while that lasts, or until its next session.
    pub fn blocked(&self) -> bool {
        self.blocked
    }

    /// What was last published.
    pub fn last(&self) -> Option<&Record> {
        self.last.as_ref()
    }

    /// The countdown, or the sources that are opening. `captures` as
    /// [`stalker_session::RecordingPreset::signal_captures`] gives them.
    pub fn preparing(&mut self, session: &Uuid, captures: &[&str]) -> Result<()> {
        let record = self.record(State::Preparing, Some(session), captures);
        self.write(record)
    }

    /// Call once the epoch is fixed and before the first sample is accepted.
    pub fn recording(
        &mut self,
        session: &Uuid,
        epoch: Epoch,
        wall_clock: WallTime,
        captures: &[&str],
    ) -> Result<()> {
        let mut record = self.record(State::Recording, Some(session), captures);
        record.epoch = Some(epoch);
        record.epoch_wall_clock = Some(wall_clock.to_string());
        self.write(record)
    }

    /// Call when capture stops, before the files are closed. Keeps the session and the epoch of `recording`;
    /// from any other state it does nothing.
    pub fn finalizing(&mut self, ended_at: WallTime) -> Result<()> {
        let Some(last) = self.last.as_ref().filter(|r| r.state == State::Recording) else {
            return Ok(());
        };
        let mut record = last.clone();
        record.state = State::Finalizing;
        record.ended_at = Some(ended_at.to_string());
        self.write(record)
    }

    /// The session is written, well or not: the file goes, for whoever records next. If it cannot be removed, as
    /// while another app reads it, it says `idle`. Nothing to do when nothing was published.
    pub fn idle(&mut self) -> Result<()> {
        self.blocked = false;
        if self.is_at_rest() {
            return Ok(());
        }
        if self.withdraw().is_ok() {
            return Ok(());
        }
        let record = self.record(State::Idle, None, &[]);
        self.write(record)
    }

    /// Removes the file if it is still this process's. Also on an orderly exit, and when dropped.
    pub fn withdraw(&mut self) -> Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        if self.last.take().is_none() {
            return Ok(());
        }
        let current = files::read_capped(file, MAX_BYTES as u64)
            .ok()
            .flatten()
            .and_then(|bytes| nu9ve_recording::parse(FILE, &bytes));
        if current.is_some_and(|current| !self.is_mine(&current)) {
            return Ok(());
        }
        match std::fs::remove_file(file) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                Err(files::storage("quitar", file, &error))
            }
            _ => Ok(()),
        }
    }

    fn is_at_rest(&self) -> bool {
        self.last.as_ref().is_none_or(|r| r.state == State::Idle)
    }

    fn is_mine(&self, record: &Record) -> bool {
        record.pid == self.pid && record.process_start_us == self.start_us
    }

    fn record(&self, state: State, session: Option<&Uuid>, captures: &[&str]) -> Record {
        Record {
            app: APP.into(),
            app_version: self.app_version.clone(),
            pid: self.pid,
            process_start_us: self.start_us,
            seq: 0,
            state,
            session_id: session.map(Uuid::to_lowercase),
            epoch: None,
            epoch_wall_clock: None,
            captures: CAPTURES
                .iter()
                .filter(|name| captures.contains(name))
                .map(|&name| name.to_owned())
                .collect(),
            ended_at: None,
            written_at: String::new(),
        }
    }

    fn write(&mut self, mut record: Record) -> Result<()> {
        let Some(file) = &self.file else {
            return Ok(());
        };
        let folder = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder).map_err(|error| files::storage("crear", folder, &error))?;
        // Through a link the signal would land in someone else's folder.
        if !std::fs::symlink_metadata(folder).is_ok_and(|entry| entry.is_dir()) {
            return Err(Error::new(
                code::UNSAFE_PATH,
                "La carpeta de la señal de grabación es un enlace; no se publica.",
            ));
        }
        if self.is_at_rest() {
            let current = files::read_capped(file, MAX_BYTES as u64).unwrap_or_default();
            let owner = current.and_then(|bytes| nu9ve_recording::parse(FILE, &bytes));
            if owner.is_some_and(|owner| {
                !self.is_mine(&owner) && nu9ve_recording::is_live(&owner, &self.processes)
            }) {
                // Said once: the next states of the same session only look again.
                if std::mem::replace(&mut self.blocked, true) {
                    return Ok(());
                }
                return Err(Error::new(
                    code::SESSION_BUSY,
                    "Otro Stalker abierto publica la señal de grabación; éste no la publica.",
                ));
            }
            self.blocked = false;
        }
        self.seq += 1;
        record.seq = self.seq;
        record.written_at = (self.now)().to_string();
        files::replace(file, &json::line(&encoded(&record)))?;
        self.last = Some(record);
        Ok(())
    }
}

impl Drop for SignalPublisher {
    fn drop(&mut self) {
        // Nobody is left to tell; a stale file counts as nobody recording.
        let _ = self.withdraw();
    }
}

/// Every key of the contract, with `null` where the state has nothing to say.
fn encoded(record: &Record) -> Value {
    json!({
        "contract": CONTRACT,
        "app": record.app,
        "app_version": record.app_version,
        "pid": record.pid,
        "process_start_us": record.process_start_us,
        "seq": record.seq,
        "state": record.state.name(),
        "session_id": record.session_id,
        "epoch": record.epoch.as_ref().map(|epoch| json!({
            "clock": epoch.clock, "value": epoch.value, "timescale": epoch.timescale,
        })),
        "epoch_wall_clock": record.epoch_wall_clock,
        "captures": record.captures,
        "ended_at": record.ended_at,
        "written_at": record.written_at,
    })
}
