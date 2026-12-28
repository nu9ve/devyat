//! The controller with a device of the test's own, and the actions with and without one.
#![cfg(windows)]

mod common;

use common::{Rig, eventually, lock, read_json};
use serde_json::{Value, json};
use stalker_capture::clock;
use stalker_engine::controller::{Pace, start};
use stalker_engine::state::Phase;
use stalker_scene::Source;
use stalker_suite::midi::{MidiSystem, PortEvent, Sink};
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LAUNCHPAD: &str = "Launchpad Pro Standalone Port";
const RECORD: [u8; 3] = [0xB0, 0x0A, 0x7F];
const CLICK: [u8; 3] = [0xB0, 0x46, 0x7F];
const RIGHT_ARROW: [u8; 3] = [0xB0, 0x5E, 0x7F];
const PAD: [u8; 3] = [0x90, 0x51, 100];

/// What is plugged, and what was done with it.
#[derive(Default)]
struct Hardware {
    sink: Mutex<Option<Sink>>,
    ports: Mutex<Vec<String>>,
    is_taken: AtomicBool,
    /// Its driver does not come back from closing.
    is_hung: AtomicBool,
    systems: AtomicUsize,
    open: Mutex<Option<String>>,
    sent: Mutex<Vec<Vec<u8>>>,
}

struct FakeMidi(Arc<Hardware>);

impl MidiSystem for FakeMidi {
    fn sources(&self) -> Vec<String> {
        lock(&self.0.ports).clone()
    }

    fn open(&mut self, name: &str) -> io::Result<()> {
        if self.0.is_taken.load(SeqCst) {
            return Err(io::Error::other("midiInOpen: MMRESULT 4"));
        }
        *lock(&self.0.open) = Some(name.to_owned());
        Ok(())
    }

    fn close(&mut self, _: &str) {
        if self.0.is_hung.load(SeqCst) {
            std::thread::sleep(Duration::from_secs(10));
        }
        *lock(&self.0.open) = None;
    }

    fn send(&mut self, name: &str, messages: &[Vec<u8>]) -> io::Result<()> {
        assert_eq!(lock(&self.0.open).as_deref(), Some(name));
        lock(&self.0.sent).extend_from_slice(messages);
        Ok(())
    }
}

impl Hardware {
    fn with(ports: &[&str]) -> Arc<Self> {
        let hardware = Self::default();
        *lock(&hardware.ports) = ports.iter().map(|&port| port.to_owned()).collect();
        Arc::new(hardware)
    }

    fn start(self: &Arc<Self>, rig: &Rig) {
        let hardware = Arc::clone(self);
        let pace = Pace {
            leave: Duration::ZERO,
            blink: Duration::from_millis(20),
            test: Duration::from_millis(50),
            redraw: Duration::from_millis(50),
            message: Duration::from_millis(5),
            grace: Duration::from_millis(200),
            loan: Duration::from_millis(400),
        };
        let open = move |sink: Sink| -> io::Result<Box<dyn MidiSystem>> {
            hardware.systems.fetch_add(1, SeqCst);
            *lock(&hardware.sink) = Some(sink);
            Ok(Box::new(FakeMidi(Arc::clone(&hardware))))
        };
        start(&rig.engine, Box::new(open), pace, false);
    }

    fn say(&self, event: PortEvent) {
        let sink = lock(&self.sink).clone().expect("nadie escucha");
        sink(event);
    }

    fn plug(&self, port: &str) {
        lock(&self.ports).push(port.to_owned());
        self.say(PortEvent::Connected {
            name: port.to_owned(),
        });
    }

    fn unplug(&self, port: &str) {
        lock(&self.ports).retain(|name| name != port);
        self.say(PortEvent::Disconnected {
            name: port.to_owned(),
        });
    }

    fn play(&self, bytes: [u8; 3]) {
        self.say(PortEvent::Message {
            name: LAUNCHPAD.to_owned(),
            bytes,
            host_ns: clock::now() as u64 * 100,
        });
    }

    /// Pressed and let go.
    fn tap(&self, bytes: [u8; 3]) {
        self.play(bytes);
        self.play([bytes[0], bytes[1], 0]);
    }

    /// The answer of the device to one of the two questions of its mode.
    fn answer(&self, question: u8, value: u8) {
        self.say(PortEvent::SysEx {
            name: LAUNCHPAD.to_owned(),
            bytes: vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x10, question, value, 0xF7],
            host_ns: 0,
        });
    }
}

fn map_file(rig: &Rig) -> PathBuf {
    let folder = rig.paths.suite.controllers.clone().unwrap();
    folder.join("_").join("stalker.json")
}

/// With the controls on and a Launchpad open.
fn with_launchpad() -> (Rig, Arc<Hardware>) {
    let rig = Rig::new();
    let hardware = Hardware::with(&[LAUNCHPAD]);
    hardware.start(&rig);
    rig.ask("controller_set_enabled", json!({"on": true}));
    assert_eq!(state(&rig)["port"], LAUNCHPAD);
    (rig, hardware)
}

fn state(rig: &Rig) -> Value {
    rig.engine.view()["controller"].clone()
}

fn row(rig: &Rig, action: &str, argument: Option<&str>) -> Value {
    let catalog = rig.ask("actions_catalog", json!({}));
    let groups = catalog["groups"].as_array().unwrap();
    groups
        .iter()
        .flat_map(|group| group["rows"].as_array().unwrap())
        .find(|row| row["action"] == action && row["argument"] == json!(argument))
        .unwrap_or_else(|| panic!("no está {action}"))
        .clone()
}

#[test]
fn it_opens_nothing_until_the_controls_go_on() {
    let rig = Rig::new();
    let hardware = Hardware::with(&["Otro", LAUNCHPAD]);
    hardware.start(&rig);
    assert_eq!(rig.ask("controller_ports", json!({}))["ports"], json!([]));
    rig.until("el arranque", |state| state.controller["mode"] == "off");
    assert_eq!(hardware.systems.load(SeqCst), 0);

    rig.ask("controller_set_enabled", json!({"on": true}));
    let state = state(&rig);
    assert_eq!(state["mode"], "direct");
    assert_eq!(state["port"], LAUNCHPAD);
    assert_eq!(state["profile"]["id"], "novation-launchpad-pro");
    assert_eq!(state["sources"], json!(["Otro", LAUNCHPAD]));
    assert_eq!(state["can_learn"], true);
    assert_eq!(state["has_feedback"], true);
    assert_eq!(state["lights"]["left-8"]["color"], "red");
    // Its factory map is saved, on.
    let file = read_json(&map_file(&rig));
    assert_eq!(file["enabled"], true);
    assert_eq!(file["devices"][0]["profile"], "novation-launchpad-pro");
    // First its mode, and then the questions about it.
    let sent = lock(&hardware.sent).clone();
    assert_eq!(
        sent[0],
        [0xF0, 0x00, 0x20, 0x29, 0x02, 0x10, 0x2C, 0x03, 0xF7]
    );
    assert!(sent.contains(&vec![0xF0, 0x00, 0x20, 0x29, 0x02, 0x10, 0x2D, 0xF7]));
}

#[test]
fn a_control_records_and_marks_with_its_name() {
    let (rig, hardware) = with_launchpad();
    hardware.tap(RECORD);
    rig.until_phase(Phase::Recording);
    rig.until("la luz de grabar", |state| {
        state.controller["lights"]["left-8"]["motion"] == "pulse"
    });
    hardware.tap(CLICK);
    rig.until("el marcador", |state| state.recording.markers == 1);
    let session = rig.fake.session();
    assert!(
        session
            .lines()
            .contains(&("marker".to_owned(), Source::Midi))
    );
    let marker = lock(&session.scene)
        .iter()
        .find(|line| line.kind == "marker")
        .cloned();
    assert_eq!(marker.unwrap().control.as_deref(), Some("left-2"));
    hardware.tap(RECORD);
    rig.until_ended();
}

#[test]
fn a_port_of_another_app_is_told_and_tried_again() {
    let rig = Rig::new();
    let hardware = Hardware::with(&[LAUNCHPAD]);
    hardware.is_taken.store(true, SeqCst);
    hardware.start(&rig);
    rig.ask("controller_set_enabled", json!({"on": true}));
    let before = state(&rig);
    assert_eq!(before["port"], Value::Null);
    assert_eq!(before["mode"], "direct");
    assert!(before["problem"].as_str().unwrap().contains("Otra app"));

    hardware.is_taken.store(false, SeqCst);
    hardware.plug("Otro");
    rig.until("el puerto", |state| state.controller["port"] == LAUNCHPAD);
    assert_eq!(state(&rig)["problem"], Value::Null);
}

#[test]
fn it_follows_what_is_plugged_and_the_port_the_person_chooses() {
    let (rig, hardware) = with_launchpad();
    hardware.unplug(LAUNCHPAD);
    rig.until("que se vaya", |state| state.controller["port"].is_null());
    assert_eq!(state(&rig)["lights"], json!({}));
    hardware.plug(LAUNCHPAD);
    rig.until("que vuelva", |state| state.controller["port"] == LAUNCHPAD);

    hardware.plug("Teclado");
    rig.until("el otro", |state| {
        state.controller["sources"].as_array().unwrap().len() == 2
    });
    rig.ask("controller_use", json!({"port": "Teclado"}));
    assert_eq!(state(&rig)["port"], "Teclado");
    assert_eq!(state(&rig)["profile"], Value::Null);
    assert_eq!(
        rig.refused("controller_use", json!({"port": "Nada"})),
        "not_found"
    );
}

#[test]
fn turning_it_off_leaves_it_dark_and_closed() {
    let (rig, hardware) = with_launchpad();
    lock(&hardware.sent).clear();
    rig.ask("controller_set_enabled", json!({"on": false}));
    assert!(!lock(&hardware.sent).is_empty());
    assert_eq!(*lock(&hardware.open), None);
    let state = state(&rig);
    assert_eq!(state["mode"], "off");
    assert_eq!(state["port"], Value::Null);
    assert_eq!(read_json(&map_file(&rig))["enabled"], false);

    // Nothing more goes to it, whatever happens.
    lock(&hardware.sent).clear();
    rig.record();
    rig.stop();
    assert!(lock(&hardware.sent).is_empty());
}

#[test]
fn closing_the_engine_leaves_it_dark_and_the_map_on() {
    let (rig, hardware) = with_launchpad();
    lock(&hardware.sent).clear();
    rig.engine.shut_down();
    assert!(!lock(&hardware.sent).is_empty());
    assert_eq!(*lock(&hardware.open), None);
    assert_eq!(read_json(&map_file(&rig))["enabled"], true);
}

/// Windows gives a program little time to end, and the session is already saved.
#[test]
fn a_driver_that_hangs_barely_delays_the_end() {
    let (rig, hardware) = with_launchpad();
    hardware.is_hung.store(true, SeqCst);
    let start = Instant::now();
    rig.engine.shut_down();
    assert!(start.elapsed() < Duration::from_secs(3));
}

#[test]
fn it_learns_a_control_and_says_what_it_takes_away() {
    let (rig, hardware) = with_launchpad();
    let marker = json!({"action": "recording.marker", "argument": null});
    assert_eq!(
        rig.refused("controller_learn_confirm", json!({})),
        "not_found"
    );
    rig.ask("controller_learn", marker.clone());
    let learning = state(&rig)["learning"].clone();
    assert_eq!(learning["step"], "baseline");
    assert_eq!(learning["title"], "Marcador");
    rig.until("que escuche", |state| {
        state.controller["learning"]["step"] == "listening"
    });
    hardware.tap(RIGHT_ARROW);
    rig.until("el control", |state| {
        state.controller["learning"]["step"] == "found"
    });
    let learning = state(&rig)["learning"].clone();
    assert_eq!(learning["displaces"], "Preset siguiente");
    // Nothing runs until it is confirmed.
    let preset = rig.selected()["id"].clone();
    hardware.tap(RIGHT_ARROW);
    rig.ask("controller_learn_confirm", json!({}));
    assert_eq!(state(&rig)["learning"], Value::Null);
    assert_eq!(rig.selected()["id"], preset);
    assert_eq!(row(&rig, "preset.next", None)["mapping"], Value::Null);
    let mappings = rig.ask("controller_mappings", json!({}));
    let mappings = mappings["mappings"].as_array().unwrap();
    assert!(
        mappings.iter().any(
            |mapping| mapping["control"] == "top-4" && mapping["action"] == "recording.marker"
        )
    );

    rig.ask("controller_remove", marker);
    assert_eq!(row(&rig, "recording.marker", None)["mapping"], Value::Null);
    rig.ask("controller_restore_factory", json!({}));
    assert_eq!(row(&rig, "preset.next", None)["mapping"], "Top 4 · Right");
}

#[test]
fn learning_is_cancelled_by_the_person_or_with_the_device() {
    let (rig, hardware) = with_launchpad();
    let order = json!({"action": "preset.next"});
    rig.ask("controller_learn", order.clone());
    rig.ask("controller_learn_cancel", json!({}));
    assert_eq!(state(&rig)["learning"], Value::Null);
    rig.ask("controller_learn", order.clone());
    hardware.unplug(LAUNCHPAD);
    rig.until("que se cancele", |state| {
        state.controller["learning"].is_null()
    });
    assert_eq!(rig.refused("controller_learn", order), "not_found");
    assert_eq!(
        rig.refused("controller_learn", json!({"action": "nada"})),
        "not_found"
    );
}

#[test]
fn in_another_mode_its_controls_wait() {
    let (rig, hardware) = with_launchpad();
    hardware.answer(0x2F, 0);
    rig.until("el aviso", |state| state.controller["problem"].is_string());
    let preset = rig.selected()["id"].clone();
    hardware.tap(RIGHT_ARROW);
    // The other question goes well, and that is not enough.
    hardware.answer(0x2D, 1);
    rig.until("que se oiga", |state| {
        state.controller["last_message"].is_string()
    });
    assert!(state(&rig)["problem"].is_string());
    assert_eq!(rig.selected()["id"], preset);

    hardware.answer(0x2F, 3);
    rig.until("que vuelva", |state| state.controller["problem"].is_null());
    hardware.tap(RIGHT_ARROW);
    rig.until("el preset siguiente", |state| {
        json!(state.library.selected_preset_id) != preset
    });
}

#[test]
fn a_test_lights_everything_for_a_moment() {
    let (rig, hardware) = with_launchpad();
    lock(&hardware.sent).clear();
    rig.ask("controller_test_lights", json!({}));
    let during = lock(&hardware.sent).len();
    assert!(during > 0);
    eventually("lo de antes", || lock(&hardware.sent).len() > during);
}

#[test]
fn a_map_that_does_not_read_is_not_written() {
    let rig = Rig::new();
    let file = map_file(&rig);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "{roto").unwrap();
    let hardware = Hardware::with(&[LAUNCHPAD]);
    hardware.start(&rig);
    rig.ask("controller_set_enabled", json!({"on": true}));
    let problem = state(&rig)["problem"].clone();
    assert!(problem.as_str().unwrap().contains("se conserva"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{roto");
}

#[test]
fn an_unknown_controller_has_no_actions_until_it_learns_one() {
    let rig = Rig::new();
    let hardware = Hardware::with(&["Teclado"]);
    hardware.start(&rig);
    rig.ask("controller_set_enabled", json!({"on": true}));
    // Without a profile or a map it is not opened by itself.
    assert_eq!(state(&rig)["port"], Value::Null);
    rig.ask("controller_use", json!({"port": "Teclado"}));
    assert_eq!(state(&rig)["port"], "Teclado");
    hardware.say(PortEvent::Message {
        name: "Teclado".to_owned(),
        bytes: PAD,
        host_ns: clock::now() as u64 * 100,
    });
    rig.until("el mensaje", |state| {
        state.controller["last_message"] == "CH 1 · NOTE 0x51 · 100"
    });
}

#[test]
fn the_catalog_says_what_each_action_is_doing() {
    let rig = Rig::new();
    let catalog = rig.ask("actions_catalog", json!({}));
    let titles: Vec<&str> = catalog["groups"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["title"].as_str().unwrap())
        .collect();
    // Without an agent there are no lights.
    assert_eq!(titles, ["Grabación", "Presets", "Escena", "Notas"]);
    let marker = row(&rig, "recording.marker", None);
    assert_eq!(marker["state"], "off");
    assert_eq!(marker["state_title"], "No disponible");
    assert_eq!(marker["mapping"], Value::Null);
    assert_eq!(row(&rig, "recording.toggle", None)["keys"], "Ctrl+Mayús+9");
    let preset = rig.selected();
    let chosen = row(&rig, "preset.select", preset["id"].as_str());
    assert_eq!(chosen["state"], "active");
    let title = format!("Elegir preset: {}", preset["name"].as_str().unwrap());
    assert_eq!(chosen["title"], title);
    rig.record();
    assert_eq!(row(&rig, "recording.toggle", None)["state"], "active");
    assert_eq!(row(&rig, "recording.marker", None)["state"], "available");
    rig.stop();
}

#[test]
fn an_action_runs_without_a_controller() {
    let rig = Rig::new();
    let presets = rig.engine.view()["library"]["presets"].clone();
    let last = presets.as_array().unwrap().len() - 1;
    let run = |action: &str| rig.ask("action_run", json!({"action": action, "source": "panel"}));
    run("preset.previous");
    assert_eq!(rig.selected()["id"], presets[last]["id"]);
    run("preset.next");
    assert_eq!(rig.selected()["id"], presets[0]["id"]);
    rig.ask(
        "action_run",
        json!({"action": "preset.select", "argument": presets[1]["id"], "source": "menu"}),
    );
    assert_eq!(rig.selected()["id"], presets[1]["id"]);
    // The release of what is not momentary is nothing.
    rig.ask(
        "action_run",
        json!({"action": "recording.toggle", "value": 0}),
    );
    assert_eq!(rig.engine.phase(), Phase::Idle);
    run("recording.toggle");
    rig.until_phase(Phase::Recording);
    run("recording.toggle");
    rig.until_ended();

    let refused = |params: Value| rig.refused("action_run", params);
    assert_eq!(refused(json!({"action": "nada"})), "not_found");
    assert_eq!(
        refused(json!({"action": "preset.select"})),
        "invalid_params"
    );
    assert_eq!(
        refused(json!({"action": "recording.marker"})),
        "not_recording"
    );
    assert_eq!(
        refused(json!({"action": "recording.marker", "source": "recording"})),
        "invalid_params"
    );
    assert_eq!(
        refused(json!({"action": "select_look", "argument": "relax"})),
        "engine_unavailable"
    );
}
