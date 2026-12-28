//! What the engine learns while a session records, and the instant from which nothing else counts.

use super::{OnEvent, RecorderEvent};
use crate::{Error, Result};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Remembers the issues and the first failure, and passes them on.
pub(super) struct Reporter {
    state: Mutex<State>,
    on_event: OnEvent,
    has_microphone: AtomicBool,
    has_system: AtomicBool,
}

#[derive(Default)]
struct State {
    phase: Phase,
    issues: Vec<String>,
    failure: Option<Error>,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    /// `Recorder::start` has not returned: a failure is its answer, not an event.
    #[default]
    Starting,
    Running,
    /// The session is closing. What happens now goes to its manifest.
    Over,
}

impl Reporter {
    pub fn new(on_event: OnEvent) -> Self {
        Self {
            state: Mutex::default(),
            on_event,
            has_microphone: AtomicBool::new(false),
            has_system: AtomicBool::new(false),
        }
    }

    /// Something the person should know. Said once, and it stops nothing.
    pub fn issue(&self, message: String) {
        let tells = {
            let mut state = self.lock();
            if state.issues.contains(&message) {
                return;
            }
            state.issues.push(message.clone());
            state.phase != Phase::Over
        };
        if tells {
            (self.on_event)(RecorderEvent::Issue(message));
        }
    }

    /// The recording cannot go on. Only the first reason counts.
    pub fn fail(&self, error: Error) {
        let tells = {
            let mut state = self.lock();
            if state.failure.is_some() {
                return;
            }
            state.failure = Some(error.clone());
            state.phase == Phase::Running
        };
        if tells {
            (self.on_event)(RecorderEvent::Failed(error));
        }
    }

    /// From now on a failure is an event. One that already happened is the answer.
    pub fn began(&self) -> Result<()> {
        let mut state = self.lock();
        if let Some(error) = &state.failure {
            return Err(error.clone());
        }
        state.phase = Phase::Running;
        Ok(())
    }

    /// No more events.
    pub fn over(&self) {
        self.lock().phase = Phase::Over;
    }

    pub fn microphone_received(&self) {
        self.received(&self.has_microphone, RecorderEvent::MicrophoneReceived);
    }

    pub fn system_received(&self) {
        self.received(&self.has_system, RecorderEvent::SystemAudioReceived);
    }

    /// It runs with every buffer, so after the first one it only reads.
    fn received(&self, before: &AtomicBool, event: RecorderEvent) {
        if before.load(Ordering::Relaxed) || before.swap(true, Ordering::Relaxed) {
            return;
        }
        if self.lock().phase != Phase::Over {
            (self.on_event)(event);
        }
    }

    pub fn issues(&self) -> Vec<String> {
        self.lock().issues.clone()
    }

    pub fn failure(&self) -> Option<Error> {
        self.lock().failure.clone()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The end of the session, once it is known. The captures are still open for a moment after it, and what they
/// bring from then on is not part of the recording.
pub(super) struct Gate(AtomicI64);

const OPEN: i64 = i64::MAX;

impl Gate {
    pub fn new() -> Self {
        Self(AtomicI64::new(OPEN))
    }

    /// Fixes the end, in the ticks of [`crate::clock`]. The first one stays, and it is the answer.
    pub fn close(&self, end: i64) -> i64 {
        match self
            .0
            .compare_exchange(OPEN, end, Ordering::Relaxed, Ordering::Relaxed)
        {
            Ok(_) => end,
            Err(before) => before,
        }
    }

    pub fn end(&self) -> i64 {
        self.0.load(Ordering::Relaxed)
    }

    pub fn is_closed(&self) -> bool {
        self.end() != OPEN
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    fn heard() -> (Reporter, Arc<Mutex<Vec<String>>>) {
        let events = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&events);
        let reporter = Reporter::new(Arc::new(move |event| {
            list.lock().unwrap().push(match event {
                RecorderEvent::MicrophoneReceived => "micrófono".to_owned(),
                RecorderEvent::SystemAudioReceived => "computadora".to_owned(),
                RecorderEvent::Issue(message) => message,
                RecorderEvent::Failed(error) => format!("falló: {}", error.message),
            });
        }));
        (reporter, events)
    }

    #[test]
    fn each_thing_is_said_once_and_only_the_first_failure_counts() {
        let (reporter, events) = heard();
        reporter.began().unwrap();
        reporter.microphone_received();
        reporter.microphone_received();
        reporter.issue("a".to_owned());
        reporter.issue("a".to_owned());
        reporter.fail(Error::new("x", "uno"));
        reporter.fail(Error::new("x", "dos"));
        assert_eq!(*events.lock().unwrap(), ["micrófono", "a", "falló: uno"]);
        assert_eq!(reporter.failure().unwrap().message, "uno");
    }

    #[test]
    fn a_failure_while_starting_is_the_answer_of_the_start() {
        let (reporter, events) = heard();
        reporter.fail(Error::new("x", "uno"));
        assert_eq!(reporter.began().unwrap_err().message, "uno");
        assert!(events.lock().unwrap().is_empty());
    }

    #[test]
    fn what_happens_while_closing_is_kept_in_silence() {
        let (reporter, events) = heard();
        reporter.began().unwrap();
        reporter.over();
        reporter.system_received();
        reporter.issue("tarde".to_owned());
        reporter.fail(Error::new("x", "tarde"));
        assert!(events.lock().unwrap().is_empty());
        assert_eq!(reporter.issues(), ["tarde"]);
        assert!(reporter.failure().is_some());
    }

    #[test]
    fn the_first_end_stays() {
        let gate = Gate::new();
        assert!(!gate.is_closed());
        assert_eq!(gate.end(), i64::MAX);
        assert_eq!(gate.close(50), 50);
        assert_eq!(gate.close(90), 50);
        assert_eq!(gate.end(), 50);
    }
}
