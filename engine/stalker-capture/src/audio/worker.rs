//! The threads of sound: how they are woken, their priority and how they stop.

use crate::com::{self, failed};
use crate::{Error, Result, code};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, GetCurrentThread,
    SetEvent, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL, WaitForMultipleObjects,
};
use windows::core::{Owned, PCWSTR, w};

/// An event of Windows that goes back to rest when a wait sees it.
pub(super) struct Event(Owned<HANDLE>);

// SAFETY: the handle belongs to the process, not to a thread, and Windows takes calls on it from any of them.
unsafe impl Send for Event {}
// SAFETY: as above.
unsafe impl Sync for Event {}

impl Event {
    pub fn new() -> windows::core::Result<Self> {
        // SAFETY: a new handle without a name, which `Owned` closes once.
        unsafe {
            CreateEventW(None, false, false, PCWSTR::null()).map(|event| Self(Owned::new(event)))
        }
    }

    pub fn set(&self) {
        // SAFETY: a live event. It cannot fail with one.
        let _ = unsafe { SetEvent(*self.0) };
    }

    pub fn raw(&self) -> HANDLE {
        *self.0
    }
}

/// Waits for any of the events, up to 64, or for the time to pass. True when an event came.
pub(super) fn wait(events: &[HANDLE], milliseconds: u32) -> bool {
    // SAFETY: the callers keep their events alive while they wait.
    let result = unsafe { WaitForMultipleObjects(events, false, milliseconds) };
    (result.0.wrapping_sub(WAIT_OBJECT_0.0) as usize) < events.len()
}

/// How others talk to a thread of sound.
pub(super) struct Control {
    stopped: AtomicBool,
    changed: AtomicBool,
    pub wake: Event,
}

impl Control {
    fn new() -> windows::core::Result<Self> {
        Ok(Self {
            stopped: AtomicBool::new(false),
            changed: AtomicBool::new(false),
            wake: Event::new()?,
        })
    }

    pub fn is_stopped(&self) -> bool {
        self.stopped.load(Ordering::Acquire)
    }

    fn stop(&self) {
        self.stopped.store(true, Ordering::Release);
        self.wake.set();
    }

    /// The devices changed: the thread has to look again.
    pub fn change(&self) {
        self.changed.store(true, Ordering::Release);
        self.wake.set();
    }

    /// Whether they changed since the last time this was asked.
    pub fn take_change(&self) -> bool {
        self.changed.swap(false, Ordering::AcqRel)
    }
}

/// A thread that ends when this is dropped.
pub(super) struct Worker {
    control: Arc<Control>,
    thread: Option<JoinHandle<()>>,
}

impl Worker {
    /// Starts `body` with the priority of sound and COM ready. It must return soon after [`Control::is_stopped`].
    pub fn start(name: &str, body: impl FnOnce(&Arc<Control>) + Send + 'static) -> Result<Self> {
        com::join_apartment()?;
        let control = Arc::new(Control::new().map_err(|error| {
            failed(
                code::CAPTURE,
                "No se pudo preparar la captura de audio",
                &error,
            )
        })?);
        let shared = Arc::clone(&control);
        let thread = std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                let _priority = Priority::of_sound();
                body(&shared);
            })
            .map_err(|error| {
                Error::new(
                    code::CAPTURE,
                    format!("No se pudo iniciar el hilo del audio: {error}."),
                )
            })?;
        Ok(Self {
            control,
            thread: Some(thread),
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.control.stop();
        // A sink that drops its capture from inside a call cannot wait for itself.
        if let Some(thread) = self.thread.take()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

/// The scheduling class of sound (MMCSS), while this lives.
struct Priority(Option<HANDLE>);

impl Priority {
    fn of_sound() -> Self {
        let mut index = 0;
        // SAFETY: a constant name and an output that outlives the call.
        let task = unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut index) }.ok();
        if task.is_none() {
            // The service can be off. The usual priority still records, only with less room for a busy machine.
            // SAFETY: the pseudo handle of this thread is always valid.
            let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        }
        Self(task)
    }
}

impl Drop for Priority {
    fn drop(&mut self) {
        if let Some(task) = self.0 {
            // SAFETY: the task this thread was given, returned once and from the same thread.
            let _ = unsafe { AvRevertMmThreadCharacteristics(task) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn an_event_wakes_one_wait() {
        let event = Event::new().unwrap();
        assert!(!wait(&[event.raw()], 0));
        event.set();
        assert!(wait(&[event.raw()], 0));
        assert!(!wait(&[event.raw()], 0));
    }

    #[test]
    fn dropping_a_worker_waits_for_its_thread() {
        let (done, is_done) = channel();
        let worker = Worker::start("prueba", move |control| {
            while !control.is_stopped() {
                wait(&[control.wake.raw()], 10_000);
            }
            done.send(control.take_change()).unwrap();
        })
        .unwrap();
        worker.control.change();
        drop(worker);
        assert_eq!(is_done.recv_timeout(Duration::from_secs(5)), Ok(true));
    }
}
