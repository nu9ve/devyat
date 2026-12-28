//! The lights with an agent of the test's own: following it, sending what is asked for and the look on air.
#![cfg(windows)]

mod common;

use common::{Rig, eventually, lock};
use serde_json::{Value, json};
use stalker_engine::lights::{Pace, start};
use stalker_scene::{SceneEvent, Source};
use stalker_suite::lights::{Agent, AgentError};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

type Reply = Result<Value, AgentError>;

#[derive(Default)]
struct FakeAgent {
    is_there: AtomicBool,
    looks_for_it: AtomicUsize,
    asked: Mutex<Vec<(String, Value)>>,
    events: Mutex<Vec<Value>>,
    changed: Condvar,
    /// The errors of the next calls to a method, in order.
    failures: Mutex<Vec<(&'static str, &'static str)>>,
    library: Mutex<Value>,
}

impl FakeAgent {
    fn there() -> Arc<Self> {
        let agent = Self::default();
        agent.is_there.store(true, SeqCst);
        Arc::new(agent)
    }

    fn fail(&self, method: &'static str, code: &'static str) {
        lock(&self.failures).push((method, code));
    }

    fn params(&self, method: &str) -> Vec<Value> {
        lock(&self.asked)
            .iter()
            .filter(|(asked, _)| asked == method)
            .map(|(_, params)| params.clone())
            .collect()
    }

    fn say(&self, mut event: Value) {
        let mut events = lock(&self.events);
        event["seq"] = json!(8 + events.len());
        events.push(event);
        self.changed.notify_all();
    }

    fn next_events(&self, params: &Value, wait: Duration) -> Value {
        let after = params["after"].as_u64().unwrap();
        let is_new = |event: &&Value| event["seq"].as_u64().unwrap() > after;
        let (events, _) = self
            .changed
            .wait_timeout_while(lock(&self.events), wait, |events| {
                !events.iter().any(|event| is_new(&event))
            })
            .unwrap();
        let new: Vec<&Value> = events.iter().filter(is_new).collect();
        json!({"revision": 7 + events.len(), "events": new})
    }
}

impl Agent for FakeAgent {
    fn is_available(&self) -> bool {
        self.looks_for_it.fetch_add(1, SeqCst);
        self.is_there.load(SeqCst)
    }

    fn call(&self, method: &str, params: Value, _: Duration) -> Reply {
        lock(&self.asked).push((method.to_owned(), params.clone()));
        let failure = {
            let mut failures = lock(&self.failures);
            let at = failures.iter().position(|(failing, _)| *failing == method);
            at.map(|at| failures.remove(at).1)
        };
        if let Some(code) = failure {
            return Err(AgentError::new(code, ""));
        }
        Ok(match method {
            "lights" => json!({
                "revision": 7 + lock(&self.events).len(),
                "bridges": [{"id": "hue:bridge:1", "name": "Puente", "model": "BSB002", "state": "needs_pairing"}],
                "fixtures": [
                    {"id": "hue:techo", "name": "Techo", "model": "LCA001", "capabilities": ["on", "brightness"],
                     "reachable": true, "state": {"on": true, "brightness": 80}, "preview": "#ffc58f"},
                    {"id": "kasa:1", "name": "Letrero", "capabilities": ["switch"], "reachable": false, "state": {}}],
                "groups": [{"id": "hue:room:sala", "name": "Sala", "members": ["hue:techo"]}],
                "holds": {}, "protocols": [{"name": "hue"}],
            }),
            "lights_looks" => json!({
                "favorites": ["relax"], "own": ["entrevista"], "chosen": [], "suite": ["relax"], "missing": [],
                "looks": [{"id": "relax", "title": "Relax", "layer": "suite", "color": "#ffaa00"},
                          {"id": "entrevista", "title": "Entrevista", "layer": "app"}],
                "transitions": [],
            }),
            // Short, so nothing waits for it at the end.
            "lights_events" => self.next_events(&params, Duration::from_millis(50)),
            "lights_library" => json!({"document": *lock(&self.library), "problem": null}),
            "lights_library_write" => {
                *lock(&self.library) = params["document"].clone();
                json!({})
            }
            _ => json!({}),
        })
    }
}

fn quick() -> Pace {
    Pace {
        events: Duration::from_millis(50),
        retry: Duration::from_millis(20),
        pair_retry: Duration::from_millis(10),
        pair_limit: Duration::from_millis(100),
    }
}

/// With the agent followed. The sender says that the registry changed.
fn follow(agent: &Arc<FakeAgent>) -> (Rig, Sender<()>) {
    let rig = Rig::new();
    let (change, changes) = mpsc::channel::<()>();
    let changed = Box::new(move || changes.recv().is_ok());
    let agent = Arc::clone(agent) as Arc<dyn Agent>;
    start(&rig.engine, agent, changed, quick());
    (rig, change)
}

fn ready(agent: &Arc<FakeAgent>) -> (Rig, Sender<()>) {
    let (rig, change) = follow(agent);
    rig.until("las luces", |state| {
        state.lights["revision"].as_u64().is_some_and(|n| n > 0)
    });
    (rig, change)
}

fn state(rig: &Rig) -> Value {
    rig.engine.view()["lights"].clone()
}

#[test]
fn without_an_agent_nothing_is_asked_again_until_the_registry_changes() {
    let agent = Arc::new(FakeAgent::default());
    let (rig, change) = follow(&agent);
    eventually("la primera mirada", || agent.looks_for_it.load(SeqCst) == 1);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(agent.looks_for_it.load(SeqCst), 1);
    assert_eq!(state(&rig)["available"], false);
    assert_eq!(state(&rig)["problem"], Value::Null);
    let view = rig.ask("lights_view", json!({}));
    assert_eq!(view["targets"], json!([]));
    let order = json!({"action": "lights.toggle", "argument": "hue:techo"});
    assert_eq!(rig.refused("lights_run", order), "engine_unavailable");

    agent.is_there.store(true, SeqCst);
    change.send(()).unwrap();
    rig.until("el agente", |state| state.lights["available"] == true);
}

#[test]
fn the_view_has_what_the_page_shows() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    let view = rig.ask("lights_view", json!({}));
    assert_eq!(view["bridges"][0]["state"], "needs_pairing");
    assert_eq!(view["local_network_refused"], false);
    assert_eq!(
        view["looks"][0],
        json!({"id": "relax", "title": "Relax", "color": "#ffaa00", "origin": "suite", "layer": "suite",
               "favorite": true, "active": false})
    );
    assert_eq!(view["looks"][1]["origin"], "app");
    assert_eq!(view["targets"][0]["detail"], "1 luz");
    assert_eq!(view["targets"][0]["on"], true);
    assert_eq!(view["targets"][1]["detail"], "LCA001");
    assert_eq!(view["targets"][2]["detail"], "sin alcance");

    let before = state(&rig)["revision"].clone();
    agent.say(json!({"type": "look", "look": "relax"}));
    rig.until("el look", |state| state.lights["revision"] != before);
    let view = rig.ask("lights_view", json!({}));
    assert_eq!(view["looks"][0]["active"], true);
    let catalog = rig.ask("actions_catalog", json!({}));
    let groups = catalog["groups"].as_array().unwrap();
    assert_eq!(groups.last().unwrap()["title"], "Luces");
}

#[test]
fn an_agent_that_goes_takes_the_lights_with_it() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    agent.is_there.store(false, SeqCst);
    agent.fail("lights_events", "engine_unavailable");
    rig.until("que se vaya", |state| state.lights["available"] == false);
    assert_eq!(state(&rig)["problem"], Value::Null);
    assert_eq!(rig.ask("lights_view", json!({}))["looks"], json!([]));
}

#[test]
fn a_command_is_sent_and_written_in_the_session() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    rig.record();
    rig.ask(
        "action_run",
        json!({"action": "select_look", "argument": "relax/slow", "source": "midi", "control": "pad-2-1"}),
    );
    rig.ask(
        "lights_run",
        json!({"action": "lights.toggle", "argument": "hue:room:sala"}),
    );
    eventually("las dos órdenes", || agent.params("lights_set").len() == 1);
    let look = &agent.params("lights_look_set")[0];
    assert_eq!(look["look"], "relax");
    assert_eq!(look["transition"], "slow");
    assert_eq!(agent.params("lights_set")[0]["state"], json!({"on": false}));
    let session = rig.fake.session();
    let lines: Vec<SceneEvent> = lock(&session.scene)
        .iter()
        .filter(|line| line.kind == "lights")
        .cloned()
        .collect();
    let first = SceneEvent::new(lines[0].t, "lights", Source::Midi)
        .with_control(Some("pad-2-1"))
        .with("look", "relax")
        .with("transition", "slow");
    let second = SceneEvent::new(lines[1].t, "lights", Source::Panel)
        .with("target", "hue:room:sala")
        .with("on", false);
    assert_eq!(lines, [first, second]);

    agent.fail("lights_set", "unreachable");
    rig.ask(
        "lights_run",
        json!({"action": "lights.brightness", "argument": "hue:techo@up"}),
    );
    rig.until("el problema", |state| {
        state.lights["problem"] == "el puente no contesta"
    });
    let gone = json!({"action": "select_look", "argument": "nada"});
    assert_eq!(rig.refused("lights_run", gone), "not_found");
    let other = json!({"action": "recording.toggle"});
    assert_eq!(rig.refused("lights_run", other), "invalid_params");
    rig.stop();
}

#[test]
fn the_look_on_air_is_held_while_it_records() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    rig.record();
    rig.stop();
    // None is chosen.
    assert!(agent.params("lights_look_set").is_empty());
    assert!(agent.params("lights_look_release").is_empty());

    rig.ask(
        "settings_set",
        json!({"key": "on_air_look", "value": "relax"}),
    );
    rig.record();
    eventually("el look", || agent.params("lights_look_set").len() == 1);
    let put = &agent.params("lights_look_set")[0];
    assert_eq!(put["hold"], "stalker-recording");
    assert!(agent.params("lights_look_release").is_empty());
    rig.stop();
    eventually("que se suelte", || {
        agent.params("lights_look_release").len() == 1
    });
    let release = &agent.params("lights_look_release")[0];
    assert_eq!(release["hold"], "stalker-recording");
    assert_eq!(release["transition"], "slow");
}

#[test]
fn closing_while_it_records_releases_the_look() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    rig.ask(
        "settings_set",
        json!({"key": "on_air_look", "value": "relax"}),
    );
    rig.record();
    eventually("el look", || agent.params("lights_look_set").len() == 1);
    rig.engine.shut_down();
    assert_eq!(agent.params("lights_look_release").len(), 1);
}

#[test]
fn a_bridge_is_paired_when_its_button_is_pressed() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    let bridge = json!({"bridge": "hue:bridge:1"});
    agent.fail("lights_pair", "link_button");
    rig.ask("lights_pair", bridge.clone());
    rig.until("el puente", |state| state.lights["pairing"].is_null());
    assert_eq!(state(&rig)["problem"], Value::Null);
    assert_eq!(agent.params("lights_pair").len(), 2);

    agent.fail("lights_pair", "unreachable");
    rig.ask("lights_pair", bridge.clone());
    rig.until("el error", |state| {
        state.lights["problem"] == "No se pudo emparejar: el puente no contesta"
    });

    for _ in 0..200 {
        agent.fail("lights_pair", "link_button");
    }
    rig.ask("lights_pair", bridge.clone());
    assert_eq!(state(&rig)["pairing"]["bridge"], "hue:bridge:1");
    rig.until("que se canse", |state| {
        state.lights["problem"] == "No se pulsó el botón a tiempo. Vuelve a intentar."
    });
    rig.ask("lights_pair", bridge);
    rig.ask("lights_pair_cancel", json!({}));
    assert_eq!(state(&rig)["pairing"], Value::Null);
}

#[test]
fn looks_are_saved_chosen_and_removed_through_the_agent() {
    let agent = FakeAgent::there();
    let (rig, _change) = ready(&agent);
    rig.ask(
        "lights_look_save",
        json!({"title": "  Mesa de noche ", "suite": false}),
    );
    let written = agent.params("lights_library_write");
    assert_eq!(written[0]["layer"], "app");
    assert_eq!(written[0]["app"], "stalker");
    let look = written[0]["document"]["looks"][0].clone();
    assert_eq!(look["id"], "mesa-de-noche");
    assert_eq!(look["title"], "Mesa de noche");
    // Only what is within reach.
    assert_eq!(look["states"].as_array().unwrap().len(), 1);

    rig.ask("lights_look_favorite", json!({"id": "relax"}));
    let library = rig.ask("lights_library_read", json!({"layer": "app"}));
    let favorites = &library["library"]["selection"]["favorites"];
    assert_eq!(*favorites, json!(["relax"]));

    // From the layer it is in.
    rig.ask("lights_look_remove", json!({"id": "relax"}));
    let written = agent.params("lights_library_write");
    assert_eq!(written.last().unwrap()["layer"], "suite");

    agent.fail("lights_library", "unreachable");
    let count = written.len();
    let failure = rig
        .call("lights_look_favorite", json!({"id": "relax"}))
        .unwrap_err();
    assert_eq!(
        failure.message,
        "No se pudo guardar el look: el puente no contesta"
    );
    // A layer that was not read is not written over.
    assert_eq!(agent.params("lights_library_write").len(), count);
    let empty = json!({"title": "  "});
    assert_eq!(rig.refused("lights_look_save", empty), "invalid_params");
}
