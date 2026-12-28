//! The state among threads: who changes it wakes who waits for it.

use super::{State, view};
use crate::lock;
use serde_json::{Value, json};
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

/// The longest a `state` waits (§5.1).
const LONGEST_WAIT: Duration = Duration::from_secs(20);

/// What is given to [`Self::read`] and [`Self::update`] runs with the lock: it only looks at the state and changes
/// it. Files, devices and the pipe come before or after.
pub struct Shared {
    inner: Mutex<Inner>,
    changed: Condvar,
}

struct Inner {
    state: State,
    revision: u64,
    is_released: bool,
}

impl Shared {
    pub fn new(state: State) -> Self {
        Self {
            inner: Mutex::new(Inner {
                state,
                revision: 1,
                is_released: false,
            }),
            changed: Condvar::new(),
        }
    }

    pub fn revision(&self) -> u64 {
        lock(&self.inner).revision
    }

    pub fn read<T>(&self, look: impl FnOnce(&State) -> T) -> T {
        look(&lock(&self.inner).state)
    }

    pub fn update<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut inner = lock(&self.inner);
        let result = change(&mut inner.state);
        inner.revision += 1;
        self.changed.notify_all();
        result
    }

    /// Like [`Self::update`]. With `None` nothing changed: the change must not have touched the state.
    pub fn try_update<T>(&self, change: impl FnOnce(&mut State) -> Option<T>) -> Option<T> {
        let mut inner = lock(&self.inner);
        let result = change(&mut inner.state)?;
        inner.revision += 1;
        self.changed.notify_all();
        Some(result)
    }

    /// Waits while the condition holds, `limit` at most. Says whether it still does.
    pub fn wait_while(&self, limit: Duration, condition: impl Fn(&State) -> bool) -> bool {
        let inner = lock(&self.inner);
        let (_inner, waited) = self
            .changed
            .wait_timeout_while(inner, limit, |inner| condition(&inner.state))
            .unwrap_or_else(PoisonError::into_inner);
        waited.timed_out()
    }

    /// The answer of `state`. A revision this engine has not reached is another engine's: it is as good as none.
    pub fn since(&self, revision: u64, wait: Duration) -> Value {
        let inner = lock(&self.inner);
        let (inner, _) = self
            .changed
            .wait_timeout_while(inner, wait.min(LONGEST_WAIT), |inner| {
                inner.revision == revision && !inner.is_released
            })
            .unwrap_or_else(PoisonError::into_inner);
        let now = inner.revision;
        if now == revision {
            return json!({"revision": now, "unchanged": true});
        }
        let state = inner.state.clone();
        // The rest is work of this thread alone.
        drop(inner);
        view(&state, now)
    }

    /// Answers whoever waits, now and from now on: the engine is closing its pipe.
    pub fn release(&self) {
        lock(&self.inner).is_released = true;
        self.changed.notify_all();
    }
}
