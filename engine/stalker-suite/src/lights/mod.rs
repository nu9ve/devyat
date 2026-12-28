//! The suite's lights in Stalker (nu9ve-lights-v1), after `StalkerLights.swift` and the Swift `Nu9veLights`. The
//! agent is the only owner of the bridges: Stalker asks it ([`Client`]), keeps what it says ([`Snapshot`]) and never
//! talks to a light. Without an agent that serves [`CAPABILITY`] there is no snapshot and no lights actions.

mod argument;
mod client;
mod color;
mod on_air;
mod snapshot;
mod wire;

pub mod library;

pub use argument::{Command, LookArgument, StepArgument, Transition, next_brightness};
pub use client::{Agent, CAPABILITY, Client, Registry, describe};
pub use color::nearest;
pub use nu9ve_json::Error as AgentError;
pub use nu9ve_lights::state::State as LightState;
pub use on_air::{HOLD, OnAir};
pub use snapshot::Snapshot;
pub use wire::{
    Bridge, Event, Events, Fixture, Group, Inventory, Look, Protocol, Sent, Skipped,
    TransitionInfo, View,
};

/// Stalker, in the calls that name the app.
pub const APP: &str = "stalker";

/// The `code` of the agent's errors that Stalker tells apart.
pub mod code {
    pub const ENGINE_UNAVAILABLE: &str = "engine_unavailable";
    pub const NOT_SUPPORTED: &str = "not_supported";
    pub const NOT_FOUND: &str = "not_found";
    /// The person has not pressed the bridge's button yet.
    pub const LINK_BUTTON: &str = "link_button";
    pub const INVALID_RESPONSE: &str = "invalid_response";
}
