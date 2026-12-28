//! From the name of a method to who answers it.

use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::params::Params;
use crate::{
    controller, library, lights, mcp, monitor, notes, nuun, preview, recording, samples, scene,
};
use nu9ve_engine::{EngineInfo, Request, RpcError};
use serde_json::{Map, Value};
use stalker_suite::installed::PROTOCOL;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

type Handle = fn(&Arc<Engine>, &str, &Params) -> Answer;

/// A part of §5 with its methods. To add one: its module, and its line here.
const AREAS: &[(&[&str], Handle)] = &[
    (METHODS, handle),
    (recording::METHODS, recording::handle),
    (library::METHODS, library::handle),
    (preview::METHODS, preview::handle),
    (monitor::METHODS, monitor::handle),
    (mcp::METHODS, mcp::handle),
    (notes::METHODS, notes::handle),
    (samples::METHODS, samples::handle),
    (scene::METHODS, scene::handle),
    (controller::METHODS, controller::handle),
    (lights::METHODS, lights::handle),
    (nuun::METHODS, nuun::handle),
];

const METHODS: &[&str] = &["state", "quit"];

fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "state" => {
            let since = params.count("since", 0)?;
            let wait = params.count("wait_ms", 0)?;
            Ok(engine.shared.since(since, Duration::from_millis(wait)))
        }
        "quit" => {
            engine.quit().ask();
            engine.done()
        }
        _ => Err(unknown(method)),
    }
}

/// Every method, with those that are not here yet: they are of the contract, and say so.
pub fn methods() -> &'static [&'static str] {
    static ALL: OnceLock<Vec<&'static str>> = OnceLock::new();
    ALL.get_or_init(|| {
        AREAS
            .iter()
            .flat_map(|(methods, _)| methods.iter().copied())
            .collect()
    })
}

pub fn unknown(method: &str) -> Failure {
    Failure::new(
        code::UNKNOWN_METHOD,
        format!("El motor de Stalker no conoce {method}."),
    )
}

/// Runs a method. `state` may wait up to 20 s; the rest answer when they can, on this thread.
pub fn dispatch(
    engine: &Arc<Engine>,
    method: &str,
    params: &Map<String, Value>,
    key: Option<&str>,
) -> Answer {
    let (_, handle) = AREAS
        .iter()
        .find(|(methods, _)| methods.contains(&method))
        .ok_or_else(|| unknown(method))?;
    handle(engine, method, &Params::new(params, key))
}

/// Answers a frame of the pipe with its envelope.
pub fn respond(engine: &Arc<Engine>, request: &[u8]) -> Vec<u8> {
    let info = EngineInfo {
        protocol: PROTOCOL,
        version: env!("CARGO_PKG_VERSION"),
        capabilities: &[stalker_suite::mcp::CAPABILITY],
        ported: &[],
        native: methods(),
        extra: Map::new(),
    };
    let mut details = Map::new();
    let answer = nu9ve_engine::respond(request, info, |request: Request<'_>| {
        let key = request.idempotency_key.as_deref();
        dispatch(engine, request.method, request.params, key)
            .map(Into::into)
            .map_err(|failure| {
                details = failure.details;
                RpcError::new(&failure.code, failure.message)
            })
    });
    if details.is_empty() {
        answer
    } else {
        with_details(answer, details)
    }
}

/// The error of the core has no more than a code and a message; the contract admits more fields (§3).
fn with_details(answer: Vec<u8>, details: Map<String, Value>) -> Vec<u8> {
    let Ok(mut envelope) = serde_json::from_slice::<Value>(&answer) else {
        return answer;
    };
    if let Some(error) = envelope.get_mut("error").and_then(Value::as_object_mut) {
        error.extend(details);
    }
    serde_json::to_vec(&envelope).unwrap_or(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::HashSet;

    #[test]
    fn no_method_is_twice_and_the_handshake_is_the_cores() {
        let all: HashSet<_> = methods().iter().collect();
        assert_eq!(all.len(), methods().len());
        assert!(!all.contains(&"engine_info"));
    }

    #[test]
    fn the_details_go_in_the_error() {
        let answer = br#"{"id":7,"ok":false,"error":{"code":"low_space","message":"Poco"}}"#;
        let mut details = Map::new();
        details.insert("available_bytes".into(), json!(5));
        let answer: Value =
            serde_json::from_slice(&with_details(answer.to_vec(), details)).unwrap();
        assert_eq!(
            answer,
            json!({"id": 7, "ok": false,
                   "error": {"code": "low_space", "message": "Poco", "available_bytes": 5}})
        );
    }
}
