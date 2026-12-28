//! The checks of a session in progress: the space left, the manifest on the disk, and a computer that slept.

use super::power::time_asleep;
use super::session::Session;
use crate::clock::{self, TICKS_PER_SECOND};
use crate::{Error, Result, code};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::core::HSTRING;

/// The least there must be on the disk to start, and to go on.
pub(super) const TO_START: u64 = 1_073_741_824;
const TO_GO_ON: u64 = 209_715_200;

const BEAT: Duration = Duration::from_secs(1);
const DISK: i64 = 2 * TICKS_PER_SECOND;
const MANIFEST: i64 = 5 * TICKS_PER_SECOND;
/// Failures in a row before the manifest is given up. An antivirus may hold it for a moment.
const MANIFEST_TRIES: u32 = 3;
/// More sleep than this between two looks is real: the two clocks differ by some milliseconds.
const ASLEEP: i64 = 2 * TICKS_PER_SECOND;

/// The thread of the checks. Dropping it ends it.
pub(super) struct Health {
    stop: Arc<Stop>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Default)]
struct Stop {
    is_asked: Mutex<bool>,
    wake: Condvar,
}

impl Stop {
    /// True when the end was asked before `time` passed.
    fn wait(&self, time: Duration) -> bool {
        let asked = self.is_asked.lock().unwrap_or_else(PoisonError::into_inner);
        *self
            .wake
            .wait_timeout_while(asked, time, |asked| !*asked)
            .unwrap_or_else(PoisonError::into_inner)
            .0
    }
}

impl Health {
    pub fn start(session: Arc<Session>) -> Result<Self> {
        let stop = Arc::new(Stop::default());
        let asked = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("stalker-health".to_owned())
            .spawn(move || watch(&session, &asked))
            .map_err(|error| {
                Error::new(
                    code::CAPTURE,
                    format!("No se pudo vigilar la grabación: {error}."),
                )
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Health {
    fn drop(&mut self) {
        *self
            .stop
            .is_asked
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = true;
        self.stop.wake.notify_all();
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

fn watch(session: &Session, stop: &Stop) {
    let mut last = clock::now();
    let (mut next_disk, mut next_manifest) = (last + DISK, last + MANIFEST);
    let mut asleep = time_asleep();
    let mut refused = 0;
    while !stop.wait(BEAT) {
        let slept = time_asleep();
        if slept - asleep > ASLEEP {
            // Windows did not warn. Nothing was recorded after the last look, except silence.
            session.suspended(last);
        }
        asleep = slept;
        last = clock::now();
        if last >= next_disk {
            next_disk = last + DISK;
            if let Err(error) = require_space(&session.folder, TO_GO_ON) {
                session.reporter.fail(error);
            }
        }
        if last >= next_manifest {
            next_manifest = last + MANIFEST;
            refused = match session.save() {
                Ok(()) => 0,
                Err(_) if refused + 1 < MANIFEST_TRIES => refused + 1,
                Err(error) => {
                    session.reporter.fail(Error::new(
                        &error.code,
                        format!(
                            "No se pudo guardar el avance: la grabación se detiene. {}",
                            error.message
                        ),
                    ));
                    refused
                }
            };
        }
    }
}

/// Fails when there are fewer than `least` bytes for this person where `folder` is or will be. A disk that does
/// not say does not stop anything: writing to it will.
pub(super) fn require_space(folder: &Path, least: u64) -> Result<()> {
    match free_bytes(folder) {
        Some(free) if free < least => Err(Error::new(
            stalker_session::code::STORAGE,
            format!(
                "Espacio insuficiente en el destino. Se necesita al menos {} MiB libres.",
                least / 1_048_576
            ),
        )),
        _ => Ok(()),
    }
}

fn free_bytes(folder: &Path) -> Option<u64> {
    // The library may not exist yet.
    let folder = folder.ancestors().find(|folder| folder.is_dir())?;
    let mut free = 0;
    // SAFETY: the path and the output outlive the call.
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(folder), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_disk_says_how_much_is_needed() {
        let folder = tempfile::tempdir().unwrap();
        // The library that will be created there counts as its disk.
        let library = folder.path().join("nueva").join("biblioteca");
        assert!(require_space(&library, 1).is_ok());
        let error = require_space(&library, u64::MAX).unwrap_err();
        assert_eq!(error.code, stalker_session::code::STORAGE);
        assert!(error.message.starts_with("Espacio insuficiente"));
    }

    #[test]
    fn the_end_of_the_checks_does_not_wait_for_the_next_one() {
        let stop = Stop::default();
        assert!(!stop.wait(Duration::from_millis(1)));
        *stop.is_asked.lock().unwrap() = true;
        assert!(stop.wait(Duration::from_secs(60)));
    }
}
