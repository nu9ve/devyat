//! Work that takes its time and goes in the order it is asked for, off the threads of the pipe.

use crate::lock;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, SendError, Sender};

type Job = Box<dyn FnOnce() + Send>;

/// Its thread starts with the first job and ends with the worker, after the ones that were asked for.
pub(crate) struct Worker {
    name: &'static str,
    jobs: Mutex<Option<Sender<Job>>>,
}

impl Worker {
    pub const fn new(name: &'static str) -> Self {
        Self {
            name,
            jobs: Mutex::new(None),
        }
    }

    /// `false` when Windows gives no thread for it.
    pub fn run(&self, job: impl FnOnce() + Send + 'static) -> bool {
        let mut jobs = lock(&self.jobs);
        let mut job: Job = Box::new(job);
        if let Some(sender) = &*jobs {
            match sender.send(job) {
                Ok(()) => return true,
                // Its thread is gone.
                Err(SendError(refused)) => job = refused,
            }
        }
        let (sender, receiver) = mpsc::channel::<Job>();
        let thread = std::thread::Builder::new()
            .name(self.name.to_owned())
            .spawn(move || {
                for job in receiver {
                    // One that panics must not take with it those that wait behind.
                    let _ = catch_unwind(AssertUnwindSafe(job));
                }
            });
        let is_running = thread.is_ok() && sender.send(job).is_ok();
        *jobs = is_running.then_some(sender);
        is_running
    }

    /// Runs it and waits for what it gives. `None` when it could not run.
    pub fn ask<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
        let (reply, answer) = mpsc::sync_channel(1);
        let is_running = self.run(move || {
            // Whoever asked is waiting.
            let _ = reply.send(job());
        });
        is_running.then(|| answer.recv().ok()).flatten()
    }

    /// Answers when what was asked for before is done. `None` when nothing ever was.
    pub fn settled(&self) -> Option<Receiver<()>> {
        lock(&self.jobs).as_ref()?;
        let (reply, answer) = mpsc::sync_channel(1);
        let is_running = self.run(move || {
            let _ = reply.send(());
        });
        is_running.then_some(answer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn jobs_go_in_order_and_off_the_thread_that_asks() {
        let worker = Worker::new("prueba");
        let seen = Arc::new(Mutex::new(Vec::new()));
        for index in 0..20 {
            let seen = Arc::clone(&seen);
            assert!(worker.run(move || lock(&seen).push(index)));
        }
        let name = worker.ask(|| std::thread::current().name().map(str::to_owned));
        assert_eq!(name.flatten().as_deref(), Some("prueba"));
        assert_eq!(*lock(&seen), (0..20).collect::<Vec<_>>());
    }

    #[test]
    fn a_job_that_panics_does_not_stop_the_next_one() {
        let worker = Worker::new("prueba");
        assert_eq!(worker.ask(|| -> u8 { panic!("a propósito") }), None);
        assert_eq!(worker.ask(|| 7), Some(7));
    }
}
