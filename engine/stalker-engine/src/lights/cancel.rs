//! Work that waits and that someone may stop meanwhile.

use crate::lock;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::Duration;

#[derive(Clone, Default)]
pub(super) struct Cancel(Arc<(Mutex<bool>, Condvar)>);

impl Cancel {
    pub fn cancel(&self) {
        *lock(&self.0.0) = true;
        self.0.1.notify_all();
    }

    pub fn is_cancelled(&self) -> bool {
        *lock(&self.0.0)
    }

    /// `false` as soon as it is cancelled.
    pub fn sleep(&self, time: Duration) -> bool {
        let (is_cancelled, _) = self
            .0
            .1
            .wait_timeout_while(lock(&self.0.0), time, |is_cancelled| !*is_cancelled)
            .unwrap_or_else(PoisonError::into_inner);
        !*is_cancelled
    }

    pub fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}
