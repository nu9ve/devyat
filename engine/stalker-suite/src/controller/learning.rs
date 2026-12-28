//! Learning a control: first the ones that move by themselves are found while nothing is touched, then the one the
//! person presses, and they confirm it. Times are milliseconds of the clock of the messages.

use super::map::{Assigned, Target};
use nu9ve_midi::{DeviceMap, Explorer, Message, Profile, Want};

/// How long nothing should be touched.
pub const BASELINE_MS: u64 = 1500;
/// How often [`Learning::poll`] is called.
pub const POLL_MS: u64 = 100;
/// How long it waits for a control before it gives up.
pub const LIMIT_MS: u64 = 15_000;
/// The silence that ends a gesture.
const QUIET_MS: u64 = 400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub target: Target,
    pub label: String,
    /// What the control does now, as its title, and will not do any more.
    pub displaces: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Baseline,
    Listening,
    /// Nothing the controller sends does anything until the person assigns it or cancels.
    Found(Found),
}

#[derive(Debug)]
pub struct Learning {
    pub action: String,
    pub argument: Option<String>,
    step: Step,
    started_ms: u64,
    explorer: Explorer,
}

impl Learning {
    pub fn new(action: &str, argument: Option<&str>, now_ms: u64) -> Self {
        let mut explorer = Explorer::new(QUIET_MS);
        explorer.start_baseline(now_ms, BASELINE_MS);
        Self {
            action: action.into(),
            argument: argument.map(Into::into),
            step: Step::Baseline,
            started_ms: now_ms,
            explorer,
        }
    }

    pub fn step(&self) -> &Step {
        &self.step
    }

    /// Whether it still waits for something: then it is polled.
    pub fn is_waiting(&self) -> bool {
        !matches!(self.step, Step::Found(_))
    }

    /// What is left of the wait; `None` once a control is found.
    pub fn left_ms(&self, now_ms: u64) -> Option<u64> {
        let end = self.started_ms + LIMIT_MS;
        self.is_waiting().then(|| end.saturating_sub(now_ms))
    }

    pub fn feed(&mut self, at_ms: u64, message: Message) {
        if self.is_waiting() {
            self.explorer.feed(at_ms, message);
        }
    }

    /// Moves on with the time. Returns whether the step changed. `title` names an action with its argument.
    pub fn poll(
        &mut self,
        now_ms: u64,
        profile: Option<&Profile>,
        device: Option<&DeviceMap>,
        title: impl Fn(Assigned) -> String,
    ) -> bool {
        match self.step {
            Step::Baseline => {
                if self.explorer.baseline_left_ms(now_ms).is_some() {
                    return false;
                }
                self.step = Step::Listening;
                true
            }
            Step::Listening => {
                // Every action of Stalker is a trigger.
                let Some(detected) = self.explorer.poll(now_ms, Some(Want::Button)) else {
                    return false;
                };
                let control = profile.and_then(|profile| {
                    let control = profile.control_by_key(detected.key)?;
                    Some(profile.primary(control))
                });
                let address = detected.key.label();
                let (target, label) = match control {
                    Some(control) => (
                        Target::Control(control.id.clone()),
                        format!("{} · {address}", control.label),
                    ),
                    None => (Target::Address(address_of(detected.key)), address),
                };
                let argument = self.argument.as_deref();
                let displaces = device
                    .and_then(|map| Assigned::displaced(map, &target, &self.action, argument))
                    .map(title);
                self.step = Step::Found(Found {
                    target,
                    label,
                    displaces,
                });
                true
            }
            Step::Found(_) => false,
        }
    }
}

/// A map counts the channels from 1.
fn address_of(key: nu9ve_midi::Key) -> nu9ve_midi::Address {
    nu9ve_midi::Address {
        kind: key.kind,
        channel: key.channel + 1,
        number: key.number,
    }
}
