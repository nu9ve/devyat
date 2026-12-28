//! When typed text may be kept, and why nothing is logged. No calls to Windows here.
//!
//! Text is never judged with what was known when its key went down: the news that the focus reached a password
//! field may come after the first letters. A key waits until the focus was checked again after it, and it is
//! kept only if the checks before and after it both found an ordinary field.

use stalker_events::GapReason;
use std::collections::VecDeque;

/// How long a key waits for a check. After it, its text is left out.
pub(super) const WAIT_LIMIT: i64 = 600_000;

/// What the control with the focus is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Plain,
    Password,
    /// It did not answer, or its app does not say what has the focus. Text is left out.
    Unknown,
}

/// The checks of the focus, and when it changed.
#[derive(Debug, Default)]
pub(super) struct FocusLog {
    checks: VecDeque<(i64, Verdict)>,
    changes: VecDeque<i64>,
}

impl FocusLog {
    pub fn changed(&mut self, t: i64) {
        self.changes.push_back(t);
    }

    pub fn checked(&mut self, asked: i64, verdict: Verdict) {
        self.checks.push_back((asked, verdict));
    }

    pub fn latest(&self) -> Option<(i64, Verdict)> {
        self.checks.back().copied()
    }

    /// The last change after `from` and up to `to`.
    pub fn change_between(&self, from: i64, to: i64) -> Option<i64> {
        self.changes
            .iter()
            .rev()
            .copied()
            .find(|change| *change > from && *change <= to)
    }

    /// What to do with text typed at `t`. `None` while it has to wait.
    pub fn judge(&self, t: i64, now: i64) -> Option<Verdict> {
        let before = self.checks.iter().rev().find(|(asked, _)| *asked <= t);
        let after = self.checks.iter().find(|(asked, _)| *asked > t);
        if before.is_some_and(|(_, verdict)| *verdict == Verdict::Password) {
            return Some(Verdict::Password);
        }
        let Some((until, after)) = after else {
            return (now - t >= WAIT_LIMIT).then_some(Verdict::Unknown);
        };
        let verdict = match (before, after) {
            (_, Verdict::Password) => Verdict::Password,
            (Some((from, Verdict::Plain)), Verdict::Plain) => {
                // With two changes in between it may have passed through a field that nobody looked at.
                let passed = self
                    .changes
                    .iter()
                    .filter(|change| **change > *from && **change <= *until)
                    .count();
                if passed > 1 {
                    Verdict::Unknown
                } else {
                    Verdict::Plain
                }
            }
            _ => Verdict::Unknown,
        };
        Some(verdict)
    }

    /// Forgets what no key from `t` on needs.
    pub fn forget_before(&mut self, t: i64) {
        while self.checks.get(1).is_some_and(|(asked, _)| *asked <= t) {
            self.checks.pop_front();
        }
        let kept = self.checks.front().map_or(t, |(asked, _)| (*asked).min(t));
        while self.changes.front().is_some_and(|change| *change <= kept) {
            self.changes.pop_front();
        }
    }
}

/// Why nothing may be logged now. The exclusions of the preset are apart: the recorder keeps them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cause {
    /// The focus is in a password field.
    Password,
    /// UAC, the lock screen or another desktop that is not the person's.
    Desktop,
    /// A window of Windows that asks for credentials.
    Credentials,
    /// An app with more privileges, whose input the hooks do not see.
    Elevated,
}

impl Cause {
    fn reason(self) -> GapReason {
        match self {
            Self::Password | Self::Desktop | Self::Credentials => GapReason::SecureInput,
            Self::Elevated => GapReason::ElevatedApp,
        }
    }
}

/// The causes present. Several can share one gap of the log.
#[derive(Debug, Default)]
pub(super) struct Causes(Vec<Cause>);

impl Causes {
    /// Adds or removes a cause. The answer is the gap to open (`true`) or to close, if that changes one.
    pub fn set(&mut self, cause: Cause, present: bool) -> Option<(GapReason, bool)> {
        let reason = cause.reason();
        let before = self.has_gap(reason);
        self.0.retain(|other| *other != cause);
        if present {
            self.0.push(cause);
        }
        (self.has_gap(reason) != before).then_some((reason, present))
    }

    pub fn has(&self, cause: Cause) -> bool {
        self.0.contains(&cause)
    }

    pub fn any(&self) -> bool {
        !self.0.is_empty()
    }

    fn has_gap(&self, reason: GapReason) -> bool {
        self.0.iter().any(|cause| cause.reason() == reason)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Verdict::{Password, Plain, Unknown};

    fn log(checks: &[(i64, Verdict)], changes: &[i64]) -> FocusLog {
        let mut log = FocusLog::default();
        checks
            .iter()
            .for_each(|(t, verdict)| log.checked(*t, *verdict));
        changes.iter().for_each(|t| log.changed(*t));
        log
    }

    #[test]
    fn text_waits_for_a_check_made_after_it() {
        let mut focus = log(&[(0, Plain)], &[]);
        assert_eq!(focus.judge(100, 200), None);
        focus.checked(150, Plain);
        assert_eq!(focus.judge(100, 200), Some(Plain));
        // The check has to start later than the key, not at the same time.
        assert_eq!(focus.judge(150, 200), None);
    }

    #[test]
    fn a_password_on_either_side_hides_the_text() {
        assert_eq!(log(&[(0, Password)], &[]).judge(10, 10), Some(Password));
        let entering = log(&[(0, Plain), (50, Password)], &[]);
        assert_eq!(entering.judge(10, 60), Some(Password));
        let leaving = log(&[(0, Password), (50, Plain)], &[30]);
        assert_eq!(leaving.judge(40, 60), Some(Password));
    }

    #[test]
    fn doubt_and_silence_leave_the_text_out() {
        assert_eq!(
            log(&[(0, Unknown), (50, Plain)], &[]).judge(10, 60),
            Some(Unknown)
        );
        assert_eq!(
            log(&[(0, Plain), (50, Unknown)], &[]).judge(10, 60),
            Some(Unknown)
        );
        // Nothing was known yet when it was typed.
        assert_eq!(log(&[(50, Plain)], &[]).judge(10, 60), Some(Unknown));
        let silent = log(&[(0, Plain)], &[]);
        assert_eq!(silent.judge(10, 10 + WAIT_LIMIT - 1), None);
        assert_eq!(silent.judge(10, 10 + WAIT_LIMIT), Some(Unknown));
    }

    #[test]
    fn a_field_nobody_looked_at_is_a_doubt() {
        let checks = [(0, Plain), (50, Plain)];
        assert_eq!(log(&checks, &[20]).judge(30, 60), Some(Plain));
        assert_eq!(log(&checks, &[20, 40]).judge(30, 60), Some(Unknown));
    }

    #[test]
    fn forgetting_keeps_the_check_before_the_oldest_key() {
        let mut focus = log(&[(0, Plain), (50, Password), (90, Plain)], &[45, 85]);
        focus.forget_before(60);
        assert_eq!(focus.judge(60, 100), Some(Password));
        assert_eq!(focus.change_between(50, 90), Some(85));
        assert_eq!(focus.change_between(0, 50), None);
        assert_eq!(focus.latest(), Some((90, Plain)));
    }

    #[test]
    fn causes_of_the_same_gap_open_and_close_it_once() {
        let mut causes = Causes::default();
        let secure = GapReason::SecureInput;
        assert_eq!(causes.set(Cause::Password, true), Some((secure, true)));
        assert_eq!(causes.set(Cause::Password, true), None);
        assert_eq!(causes.set(Cause::Desktop, true), None);
        assert_eq!(
            causes.set(Cause::Elevated, true),
            Some((GapReason::ElevatedApp, true))
        );
        assert_eq!(causes.set(Cause::Password, false), None);
        assert_eq!(causes.set(Cause::Desktop, false), Some((secure, false)));
        assert!(causes.any() && causes.has(Cause::Elevated));
        assert_eq!(causes.set(Cause::Credentials, false), None);
    }
}
