//! The suite's lights: the cases of StalkerLightsTests.swift, with an agent of the test's own.

use nu9ve_midi::{Color, Light, Rgb};
use serde_json::{Map, Value, json};
use stalker_suite::actions::{ActionContext, ActionState, Arguments, SELECT_LOOK, TOGGLE_LIGHTS};
use stalker_suite::actions::{LIGHTS_BRIGHTNESS, find};
use stalker_suite::lights::{
    Agent, AgentError, Client, Command, Event, HOLD, Inventory, LightState, LookArgument, OnAir,
    Registry, Sent, Snapshot, StepArgument, Transition, View, describe, library, nearest,
    next_brightness,
};
use std::sync::{Arc, Mutex};
use std::time::Duration;

fn inventory() -> Inventory {
    let all = json!(["on", "brightness", "color", "temperature"]);
    let value = json!({
        "contract": "nu9ve-lights/1", "revision": 7,
        "bridges": [{"id": "hue:bridge:1", "brand": "hue", "model": "BSB002", "name": "Puente", "state": "paired"}],
        "fixtures": [
            {"id": "hue:techo", "brand": "hue", "name": "Techo", "capabilities": all, "reachable": true,
             "state": {"on": true, "brightness": 80, "mirek": 366}, "preview": "#ffc58f"},
            {"id": "hue:lampara", "brand": "hue", "name": "Lámpara", "capabilities": all, "reachable": true,
             "state": {"on": false, "brightness": 20}, "preview": null},
            {"id": "kasa:8006A1", "brand": "kasa", "name": "Letrero", "capabilities": ["switch"],
             "reachable": false, "state": {}, "preview": null, "needs_klap": true}],
        "groups": [{"id": "hue:room:sala", "name": "Sala", "members": ["hue:techo", "hue:lampara"]}],
        "scenes": [], "holds": {}, "protocols": [{"name": "hue", "state": "ok"}],
    });
    Inventory::read(&value).unwrap()
}

fn view() -> View {
    let value = json!({
        "favorites": ["recording"], "own": ["entrevista"], "chosen": [], "suite": ["relax"], "missing": ["gone"],
        "looks": [{"id": "recording", "title": "Grabación", "layer": "suite", "color": "#ff2020"},
                  {"id": "entrevista", "title": "Entrevista", "layer": "app", "color": "#2040ff"},
                  {"id": "relax", "title": "Relax", "layer": "suite"}],
        "transitions": [{"id": "cut", "title": "Corte", "ms": 0}, {"id": "slow", "title": "Lenta", "ms": 3000}],
    });
    View::read(&value).unwrap()
}

fn snapshot(last_look: Option<&str>) -> Snapshot {
    Snapshot::new(inventory(), Some(view()), last_look.map(Into::into))
}

fn event(value: Value) -> Event {
    Event::read(&value).unwrap()
}

/// Answers each call with `answer` and keeps what was asked.
struct FakeAgent<F> {
    asked: Mutex<Vec<(String, Value)>>,
    answer: F,
}

impl<F: Fn(&str, &Value) -> Result<Value, AgentError>> FakeAgent<F> {
    fn new(answer: F) -> Self {
        Self {
            asked: Mutex::default(),
            answer,
        }
    }

    fn params(&self, method: &str) -> Vec<Value> {
        let asked = self.asked.lock().unwrap();
        let calls = asked.iter().filter(|(asked, _)| asked == method);
        calls.map(|(_, params)| params.clone()).collect()
    }
}

impl<F: Fn(&str, &Value) -> Result<Value, AgentError> + Send + Sync> Agent for FakeAgent<F> {
    fn is_available(&self) -> bool {
        true
    }

    fn call(&self, method: &str, params: Value, _: Duration) -> Result<Value, AgentError> {
        let answer = (self.answer)(method, &params);
        self.asked.lock().unwrap().push((method.into(), params));
        answer
    }
}

#[test]
fn arguments_name_the_look_the_transition_and_the_step() {
    let transition = |argument: &str| LookArgument::parse(argument).unwrap().transition;
    assert_eq!(transition("relax"), None);
    assert_eq!(transition("relax/slow"), Some(Transition::id("slow")));
    assert_eq!(
        transition("relax/1200"),
        Some(Transition::Milliseconds(1200))
    );
    assert_eq!(LookArgument::parse(""), None);
    for up in [true, false] {
        let step = StepArgument::parse(&StepArgument::text("hue:room:sala", up)).unwrap();
        assert_eq!((step.target.as_str(), step.is_up), ("hue:room:sala", up));
    }
    assert_eq!(StepArgument::parse("hue:room:sala"), None);
    assert_eq!(StepArgument::parse("@up"), None);
    for (current, is_up, next) in [
        (Some(40.0), true, 50.0),
        (Some(50.0), true, 75.0),
        (Some(100.0), true, 100.0),
        (Some(40.0), false, 25.0),
        (Some(25.0), false, 1.0),
        (None, true, 25.0),
    ] {
        assert_eq!(next_brightness(current, is_up), next);
    }
}

#[test]
fn colors_for_a_pad() {
    for (hex, color) in [
        ("#ff2020", Some(Color::Red)),
        ("#2040ff", Some(Color::Blue)),
        // A warm white has chroma enough to be orange.
        ("#ffc58f", Some(Color::Orange)),
        ("#fff4e8", Some(Color::White)),
        ("#20ff40", Some(Color::Green)),
        ("#000000", None),
        ("rojo", None),
    ] {
        assert_eq!(nearest(hex), color, "{hex}");
    }
}

#[test]
fn events_update_the_snapshot() {
    let mut s = snapshot(Some("relax"));
    // The agent's expectation after a send: it shows at once, and the look still holds.
    let color = json!({"on": true, "xy": [0.675, 0.322]});
    s.apply(&[event(
        json!({"seq": 8, "type": "state", "fixture": "hue:lampara", "state": color, "expected": true}),
    )]);
    assert!(s.is_on("hue:lampara"));
    assert_eq!(s.inventory.revision, 8);
    assert!(s.preview("hue:lampara").is_some());
    assert_eq!(s.last_look.as_deref(), Some("relax"));
    let lamp = s.inventory.fixture("hue:lampara").unwrap();
    assert_eq!(lamp.state.on, Some(false));
    assert_eq!(lamp.expected, Some(LightState::read(&color)));
    // The read confirms it: nothing of it is pending, and it is not the agent's expectation.
    s.apply(&[event(
        json!({"seq": 9, "type": "state", "fixture": "hue:lampara", "state": color}),
    )]);
    let lamp = s.inventory.fixture("hue:lampara").unwrap();
    assert_eq!((lamp.state.on, &lamp.expected), (Some(true), &None));
    assert_eq!(s.last_look, None);

    s.apply(&[
        event(json!({"seq": 10, "type": "look", "look": "entrevista", "hold": HOLD})),
        event(
            json!({"seq": 11, "type": "bridge", "bridge": "hue:bridge:1", "bridge_state": "unreachable"}),
        ),
    ]);
    assert_eq!(s.last_look.as_deref(), Some("entrevista"));
    assert!(s.holds(HOLD));
    assert_eq!(s.inventory.bridges[0].state, "unreachable");
    s.apply(&[event(json!({"seq": 12, "type": "released", "hold": HOLD}))]);
    assert_eq!(s.last_look, None);
    assert!(!s.holds(HOLD));
}

#[test]
fn reads_win_over_what_was_expected() {
    let mut s = snapshot(None);
    s.apply(&[event(
        json!({"seq": 8, "type": "state", "fixture": "hue:lampara", "expected": true,
               "state": {"on": true, "brightness": 60}}),
    )]);
    assert_eq!(s.brightness("hue:lampara"), Some(60.0));
    // The device did not turn on.
    s.apply(&[event(
        json!({"seq": 9, "type": "state", "fixture": "hue:lampara", "state": {"on": false}}),
    )]);
    assert!(!s.is_on("hue:lampara"));
    // What could not be sent is no longer expected, for every fixture of its target.
    s.apply(&[
        event(
            json!({"seq": 10, "type": "state", "fixture": "hue:techo", "state": {"mirek": 200}, "expected": true}),
        ),
        event(json!({"seq": 11, "type": "failed", "target": "hue:room:sala", "code": "rejected"})),
    ]);
    assert!(s.inventory.fixtures.iter().all(|f| f.expected.is_none()));
    assert_eq!(s.preview("hue:techo").as_deref(), Some("#ffc58f"));
}

#[test]
fn what_the_agent_left_alone_is_told_as_it_is() {
    let s = snapshot(None);
    let sent = Sent::read(&json!({"skipped": [
        {"target": "kasa:8006A1", "reason": "unsupported", "message": "Este Kasa usa KLAP: sólo lectura"},
        {"target": "hue:gone", "reason": "not_found"}]}));
    assert_eq!(
        s.problem(&sent).as_deref(),
        Some("Sin cambio en Letrero (Este Kasa usa KLAP: sólo lectura), hue:gone (no existe)")
    );
    let away = Sent::read(&json!({"unreachable": ["Techo"]}));
    assert_eq!(
        s.problem(&away).as_deref(),
        Some("Sin alcance ahora (se manda al volver): Techo")
    );
    assert_eq!(s.problem(&Sent::default()), None);
    let fixture = |id| s.inventory.fixture(id).unwrap();
    assert_eq!(
        Snapshot::read_only(fixture("kasa:8006A1")),
        Some("Kasa con KLAP: sólo lectura")
    );
    assert_eq!(Snapshot::read_only(fixture("hue:techo")), None);
}

#[test]
fn actions_follow_the_lights() {
    let mut context = ActionContext {
        can_record: true,
        ..ActionContext::default()
    };
    let look = |context: &ActionContext, id| context.state("lights.look.select", Some(id));
    assert_eq!(look(&context, "relax"), ActionState::Off);
    assert!(context.arguments(&SELECT_LOOK).is_empty());

    context.lights = Some(Arc::new(snapshot(Some("recording"))));
    let arguments =
        |action| -> Vec<String> { context.arguments(action).into_iter().flatten().collect() };
    assert_eq!(
        arguments(&SELECT_LOOK),
        ["recording", "entrevista", "relax"]
    );
    assert_eq!(
        arguments(&TOGGLE_LIGHTS),
        ["hue:room:sala", "hue:techo", "hue:lampara", "kasa:8006A1"]
    );
    assert_eq!(
        arguments(&LIGHTS_BRIGHTNESS)[..2],
        ["hue:room:sala@up", "hue:room:sala@down"]
    );
    assert_eq!(look(&context, "recording"), ActionState::Active);
    assert_eq!(look(&context, "relax/slow"), ActionState::Available);
    assert_eq!(look(&context, "gone"), ActionState::Off);
    let toggle = |id| context.state("lights.toggle", Some(id));
    assert_eq!(toggle("hue:room:sala"), ActionState::Active);
    assert_eq!(toggle("hue:lampara"), ActionState::Available);
    assert_eq!(toggle("kasa:8006A1"), ActionState::Off);
    let step = context.state("lights.brightness", Some("hue:techo@up"));
    assert_eq!(step, ActionState::Available);

    // The look's color, or what the light shows now, exact and with its closest name.
    let exact = |light: Light, hex| light.with_rgb(Rgb::parse(hex));
    let light = |action: &str, argument| context.light(action, Some(argument), None);
    assert_eq!(
        light("lights.look.select", "entrevista"),
        exact(
            Light::for_state(ActionState::Available, Color::Blue),
            "#2040ff"
        )
    );
    assert_eq!(
        light("lights.look.select", "recording"),
        exact(Light::solid(Color::Red), "#ff2020")
    );
    assert_eq!(
        light("lights.toggle", "hue:techo"),
        exact(Light::solid(Color::Orange), "#ffc58f")
    );
    assert_eq!(light("lights.toggle", "kasa:8006A1"), Light::OFF);

    let lights = context.lights.as_deref();
    let title = |id: &str, argument| {
        Arguments::default().title(find(id).unwrap().argument.unwrap(), argument, lights)
    };
    assert_eq!(title("lights.look.select", "relax/slow"), "Relax · Lenta");
    assert_eq!(title("lights.look.select", "relax/250"), "Relax · 250 ms");
    assert_eq!(title("lights.brightness", "hue:room:sala@down"), "Sala −");
}

#[test]
fn a_command_for_each_action() {
    let s = snapshot(None);
    let command = |id: &str, argument| s.command(find(id).unwrap(), argument);
    let set = |target: &str, on, brightness| {
        Some(Command::Set {
            target: target.into(),
            state: LightState {
                on: Some(on),
                brightness,
                ..LightState::default()
            },
        })
    };
    assert_eq!(
        command("lights.look.select", "relax/slow"),
        Some(Command::Look(LookArgument::parse("relax/slow").unwrap()))
    );
    assert_eq!(command("lights.look.select", "gone"), None);
    assert_eq!(
        command("lights.toggle", "hue:room:sala"),
        set("hue:room:sala", false, None)
    );
    assert_eq!(
        command("lights.toggle", "hue:lampara"),
        set("hue:lampara", true, None)
    );
    assert_eq!(
        command("lights.brightness", "hue:techo@up"),
        set("hue:techo", true, Some(100.0))
    );
    assert_eq!(
        command("lights.brightness", "hue:techo@down"),
        set("hue:techo", true, Some(75.0))
    );
    assert_eq!(command("lights.toggle", "hue:nada"), None);
}

#[test]
fn on_air_follows_the_recording() {
    let look = Some("en-el-aire");
    let put = Some(OnAir::Put("en-el-aire".into()));
    for (is_recording, look, is_holding, step) in [
        (true, look, false, put),
        // Once.
        (true, look, true, None),
        (true, None, false, None),
        (false, look, true, Some(OnAir::Release)),
        // A hold left behind.
        (false, None, true, Some(OnAir::Release)),
        (false, look, false, None),
    ] {
        assert_eq!(OnAir::step(is_recording, look, is_holding), step);
    }
}

#[test]
fn the_calls_are_the_contracts() {
    let agent = FakeAgent::new(|method, _| match method {
        "lights_look_release" => Err(AgentError::new("not_found", "no está activa")),
        _ => Ok(json!({"transition_ms": 300, "queued": [], "unreachable": [], "skipped": []})),
    });
    let client = Client(&agent);
    client.on_air(&OnAir::Put("en-el-aire".into())).unwrap();
    // One the agent no longer has is not a problem.
    client.on_air(&OnAir::Release).unwrap();
    client
        .run(&Command::Look(LookArgument::parse("relax/slow").unwrap()))
        .unwrap();
    let state = LightState {
        on: Some(false),
        ..LightState::default()
    };
    client
        .run(&Command::Set {
            target: "hue:room:sala".into(),
            state,
        })
        .unwrap();
    client.write_library("app", library::empty("app")).unwrap();
    assert_eq!(
        agent.params("lights_look_set"),
        [
            json!({"app": "stalker", "look": "en-el-aire", "hold": HOLD}),
            json!({"app": "stalker", "look": "relax", "transition": "slow"}),
        ]
    );
    assert_eq!(
        agent.params("lights_look_release"),
        [json!({"hold": HOLD, "transition": "slow"})]
    );
    assert_eq!(
        agent.params("lights_set"),
        [
            json!({"target": "hue:room:sala", "state": {"on": false}, "app": "stalker", "transition": "fast"})
        ]
    );
    let written = &agent.params("lights_library_write")[0];
    assert_eq!(written["layer"], "app");
    assert_eq!(written["app"], "stalker");
    assert_eq!(written["document"]["contract"], "nu9ve-lights/1");
}

#[test]
fn without_an_agent_there_are_no_lights() {
    let folder = tempfile::tempdir().unwrap();
    let registry = Registry {
        engines: folder.path().join("engines"),
    };
    assert!(!registry.is_available());
    let error = Client(&registry).inventory().unwrap_err();
    assert_eq!(error.code, "engine_unavailable");
    assert_eq!(describe(&error), "el agente no está corriendo");
}

#[test]
fn new_looks_and_favorites() {
    assert_eq!(library::id("Entrevista cálida", &[]), "entrevista-calida");
    assert_eq!(library::id("Relax", &["relax"]), "relax-2");
    assert_eq!(library::id("¡¡!!", &[]), "look");
    assert_eq!(library::title("  Ahora\n"), Some("Ahora".into()));
    assert_eq!(library::title(" \t "), None);

    let look = library::look("ahora", "Ahora", &inventory()).unwrap();
    // Only what is within reach, and off is only off.
    assert_eq!(
        look["states"],
        json!([{"target": "hue:techo", "state": {"on": true, "brightness": 80, "mirek": 366}},
               {"target": "hue:lampara", "state": {"on": false}}])
    );
    assert_eq!(look["color"], "#ffc58f");
    assert_eq!(library::look("a", "A", &Inventory::default()), None);

    let mut document: Map<String, Value> = library::empty("app");
    library::add(&mut document, look.clone());
    library::add(&mut document, look);
    assert_eq!(document["looks"].as_array().unwrap().len(), 1);
    library::toggle_favorite(&mut document, "ahora");
    assert_eq!(document["selection"]["favorites"], json!(["ahora"]));
    assert!(library::remove(&mut document, "ahora"));
    assert!(!library::remove(&mut document, "ahora"));
    assert_eq!(document["looks"], json!([]));
    assert_eq!(document["selection"]["favorites"], json!([]));
    assert_eq!(document["app"], "stalker");
}
