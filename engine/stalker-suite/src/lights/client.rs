//! The app side of nu9ve-lights-v1 §8: Stalker's calls to the agent's `suite` engine. It is found by the registry
//! on every call, checked alive and with [`CAPABILITY`]. Every call blocks: never from the pipe's threads.

use super::on_air::{HOLD, OnAir};
use super::{
    APP, AgentError, Command, Events, Inventory, LookArgument, Sent, Transition, View, code,
};
use nu9ve_ipc::{
    BUSY_RETRY_DELAYS, DEFAULT_TIMEOUT, Record, State, read_entry, request_retrying_busy,
};
use serde_json::{Map, Value, json};
use std::path::PathBuf;
use std::time::Duration;

pub const CAPABILITY: &str = "lights_v1";
/// The agent's engine in the registry.
const SUITE: &str = "suite";

type Result<T> = std::result::Result<T, AgentError>;

/// One call to the agent. A trait so the tests have one of their own.
pub trait Agent: Send + Sync {
    /// The agent is there, alive, and serves lights.
    fn is_available(&self) -> bool;
    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value>;
}

/// The document of a layer, if it has a file, and what is wrong in it.
pub type Layer = (Option<Map<String, Value>>, Option<String>);

/// The agent of this machine, by the folder of the registry.
#[derive(Clone, Debug)]
pub struct Registry {
    pub engines: PathBuf,
}

impl Registry {
    fn record(&self) -> Option<Record> {
        match read_entry(&self.engines, SUITE).ok()??.state {
            State::Live(record) => Some(record),
            _ => None,
        }
    }
}

impl Agent for Registry {
    fn is_available(&self) -> bool {
        self.record()
            .is_some_and(|record| record.has_capability(CAPABILITY))
    }

    fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let record = self.record().ok_or_else(|| {
            AgentError::new(code::ENGINE_UNAVAILABLE, "El agente no está corriendo.")
        })?;
        if !record.has_capability(CAPABILITY) {
            return Err(AgentError::new(
                code::NOT_SUPPORTED,
                "Este agente no sirve luces (lights_v1).",
            ));
        }
        request_retrying_busy(
            &record,
            method,
            Some(params),
            None,
            timeout,
            &BUSY_RETRY_DELAYS,
        )
    }
}

/// What Stalker asks. It runs without a person's profile, so no call names one.
pub struct Client<'a>(pub &'a dyn Agent);

impl Client<'_> {
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.0.call(method, params, DEFAULT_TIMEOUT)
    }

    pub fn inventory(&self) -> Result<Inventory> {
        let answer = self.call("lights", json!({}))?;
        Inventory::read(&answer).ok_or_else(|| unreadable("lights"))
    }

    pub fn looks(&self) -> Result<View> {
        let answer = self.call("lights_looks", json!({"app": APP}))?;
        View::read(&answer).ok_or_else(|| unreadable("lights_looks"))
    }

    /// The events after `after`. The agent waits up to `wait` for one, so nothing runs while the lights do not
    /// change.
    pub fn events(&self, after: u64, wait: Duration) -> Result<Events> {
        let params = json!({"after": after, "wait_ms": wait.as_millis() as u64});
        let answer = self
            .0
            .call("lights_events", params, DEFAULT_TIMEOUT + wait)?;
        Events::read(&answer).ok_or_else(|| unreadable("lights_events"))
    }

    pub fn run(&self, command: &Command) -> Result<Sent> {
        match command {
            Command::Look(LookArgument { look, transition }) => {
                self.put(look, transition.as_ref(), None)
            }
            Command::Set { target, state } => {
                let params = json!({"target": target, "state": state.to_json(), "app": APP,
                    "transition": "fast"});
                self.call("lights_set", params)
                    .map(|answer| Sent::read(&answer))
            }
        }
    }

    fn put(&self, look: &str, transition: Option<&Transition>, hold: Option<&str>) -> Result<Sent> {
        let mut params = json!({"app": APP, "look": look});
        if let Some(transition) = transition {
            params["transition"] = transition.to_json();
        }
        if let Some(hold) = hold {
            params["hold"] = json!(hold);
        }
        self.call("lights_look_set", params)
            .map(|answer| Sent::read(&answer))
    }

    /// The look with its own transition, or its release with «Lenta». One the agent no longer has (it restarted, or
    /// someone released it) is not a problem.
    pub fn on_air(&self, step: &OnAir) -> Result<Sent> {
        match step {
            OnAir::Put(look) => self.put(look, None, Some(HOLD)),
            OnAir::Release => {
                let params = json!({"hold": HOLD, "transition": "slow"});
                match self.call("lights_look_release", params) {
                    Err(error) if error.code != code::NOT_FOUND => Err(error),
                    _ => Ok(Sent::default()),
                }
            }
        }
    }

    /// [`code::LINK_BUTTON`] means that the person has not pressed the bridge's button yet.
    pub fn pair(&self, bridge: &str) -> Result<()> {
        self.call("lights_pair", json!({"bridge": bridge}))
            .map(drop)
    }

    /// A layer (`suite` or `app`) as it is in its file, if it has one, and what the agent finds wrong in it.
    pub fn library(&self, layer: &str) -> Result<Layer> {
        let mut answer = self.call("lights_library", layer_params(layer))?;
        let problem = answer["problem"].as_str().map(str::to_owned);
        let document = match answer.get_mut("document").map(Value::take) {
            Some(Value::Object(document)) => Some(document),
            _ => None,
        };
        Ok((document, problem))
    }

    /// Writes a whole layer through the agent, its only writer.
    pub fn write_library(&self, layer: &str, document: Map<String, Value>) -> Result<()> {
        let mut params = layer_params(layer);
        params["document"] = Value::Object(document);
        self.call("lights_library_write", params).map(drop)
    }
}

fn layer_params(layer: &str) -> Value {
    if layer == "suite" {
        json!({"layer": layer})
    } else {
        json!({"layer": layer, "app": APP})
    }
}

fn unreadable(method: &str) -> AgentError {
    AgentError::new(
        code::INVALID_RESPONSE,
        format!("{method}: el agente respondió otra cosa."),
    )
}

/// An error of the agent, as it reads inside a sentence.
pub fn describe(error: &AgentError) -> &str {
    match error.code.as_str() {
        code::ENGINE_UNAVAILABLE => "el agente no está corriendo",
        code::NOT_SUPPORTED => "este agente no sirve luces (hace falta el 0.4.0)",
        "unreachable" => "el puente no contesta",
        "needs_pairing" => "falta emparejar el puente",
        "pin_mismatch" => "el puente presentó otro certificado; empareja de nuevo",
        "unsupported" => "ese aparato no se puede controlar todavía (Kasa con KLAP)",
        "rejected" => "el aparato no aceptó el cambio",
        code if error.message.is_empty() => code,
        _ => &error.message,
    }
}
