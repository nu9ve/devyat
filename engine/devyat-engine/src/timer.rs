//! Something to do a while from now, once: each new date replaces the one before.

use crate::lock;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Once started it has a thread of its own, so what it does may take its time. Dropping it forgets what was
/// pending.
#[derive(Default)]
pub(crate) struct Timer {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    plan: Mutex<Plan>,
    changed: Condvar,
}

#[derive(Default)]
struct Plan {
    due: Option<Instant>,
    is_over: bool,
}

impl Timer {
    /// What to do each time it is due.
    pub fn start(&self, name: &str, run: impl Fn() + Send + 'static) -> std::io::Result<()> {
        let shared = Arc::clone(&self.shared);
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(move || {
                while shared.wait() {
                    run();
                }
            })
            .map(|_| ())
    }

    pub fn after(&self, delay: Duration) {
        lock(&self.shared.plan).due = Some(Instant::now() + delay);
        self.shared.changed.notify_all();
    }

    pub fn cancel(&self) {
        lock(&self.shared.plan).due = None;
    }
}

impl Drop for Timer {
    fn drop(&mut self) {
        lock(&self.shared.plan).is_over = true;
        self.shared.changed.notify_all();
    }
}

impl Shared {
    /// Returns when it is time, or `false` once the timer is gone.
    fn wait(&self) -> bool {
        let mut plan = lock(&self.plan);
        loop {
            if plan.is_over {
                return false;
            }
            let (now, due) = (Instant::now(), plan.due);
            plan = match due {
                Some(due) if due <= now => {
                    plan.due = None;
                    return true;
                }
                Some(due) => {
                    self.changed
                        .wait_timeout(plan, due - now)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0
                }
                None => self
                    .changed
                    .wait(plan)
                    .unwrap_or_else(PoisonError::into_inner),
            };
        }
    }
}
