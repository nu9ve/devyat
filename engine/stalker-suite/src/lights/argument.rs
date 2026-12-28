//! The arguments of the lights actions, and what each one asks of the agent. Look ids and transitions never have
//! `/`, and a target's id never has `@` (contract §1), so both separators are unambiguous.

use super::LightState;
use serde_json::{Value, json};

const STEP: f64 = 25.0;
const MAX_TRANSITION_MS: u32 = 600_000;

/// By id (`cut`, `fast`, `slow` or one of the library) or in milliseconds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Transition {
    Id(String),
    Milliseconds(u32),
}

impl Transition {
    pub fn id(id: &str) -> Self {
        Self::Id(id.into())
    }

    pub(super) fn to_json(&self) -> Value {
        match self {
            Self::Id(id) => json!(id),
            Self::Milliseconds(ms) => json!(ms),
        }
    }
}

/// `relax`, `relax/slow` or `relax/1200`: without a transition, the look's own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LookArgument {
    pub look: String,
    pub transition: Option<Transition>,
}

impl LookArgument {
    pub fn parse(argument: &str) -> Option<Self> {
        let (look, transition) = argument.split_once('/').unwrap_or((argument, ""));
        if look.is_empty() {
            return None;
        }
        let transition = match transition.parse::<u32>() {
            _ if transition.is_empty() => None,
            Ok(ms) if ms <= MAX_TRANSITION_MS => Some(Transition::Milliseconds(ms)),
            _ => Some(Transition::id(transition)),
        };
        Some(Self {
            look: look.into(),
            transition,
        })
    }
}

/// `hue:room:sala@up` or `@down`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepArgument {
    pub target: String,
    pub is_up: bool,
}

impl StepArgument {
    pub fn parse(argument: &str) -> Option<Self> {
        let (target, direction) = argument.rsplit_once('@')?;
        let is_up = match direction {
            "up" => true,
            "down" => false,
            _ => return None,
        };
        (!target.is_empty()).then(|| Self {
            target: target.into(),
            is_up,
        })
    }

    pub fn text(target: &str, is_up: bool) -> String {
        format!("{target}@{}", if is_up { "up" } else { "down" })
    }
}

/// Fixed steps of 25 %, to the next one or the previous. Down from the lowest stays at 1 %: turning off is
/// `lights.toggle`.
pub fn next_brightness(current: Option<f64>, is_up: bool) -> f64 {
    match (current, is_up) {
        (None, true) => STEP,
        (None, false) => 1.0,
        (Some(current), true) => (((current / STEP + 0.001).floor() + 1.0) * STEP).min(100.0),
        (Some(current), false) => (((current / STEP - 0.001).ceil() - 1.0) * STEP).max(1.0),
    }
}

/// What a lights action sends to the agent.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Look(LookArgument),
    Set { target: String, state: LightState },
}
