//! The controller with the suite's agent: a fake one on a named pipe, and a device of the test's own.
#![cfg(windows)]

mod common;

use common::{Rig, lock, read_json};
use nu9ve_ipc::pipe::{Stream, StreamServer};
use nu9ve_surface::frame;
use serde_json::{Value, json};
use stalker_capture::clock;
use stalker_engine::controller::{Pace, start};
use stalker_engine::state::Phase;
use stalker_suite::midi::{MidiSystem, PortEvent, Sink};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LAUNCHPAD: &str = "Launchpad Pro Standalone Port";
const RIGHT_ARROW: [u8; 3] = [0xB0, 0x5E, 0x7F];
const PATIENCE: Duration = Duration::from_secs(5);

/// One device, which only one program can have open, as WinMM's.
#[derive(Default)]
struct Hardware {
    sink: Mutex<Option<Sink>>,
    is_open: AtomicBool,
    /// The agent has it.
    is_taken: AtomicBool,
    sent: Mutex<usize>,
}

struct FakeMidi(Arc<Hardware>);

impl MidiSystem for FakeMidi {
    fn sources(&self) -> Vec<String> {
        vec![LAUNCHPAD.to_owned()]
    }

    fn open(&mut self, _: &str) -> io::Result<()> {
        if self.0.is_taken.load(SeqCst) {
            return Err(io::Error::other("midiInOpen: MMRESULT 4"));
        }
        self.0.is_open.store(true, SeqCst);
        Ok(())
    }

    fn close(&mut self, _: &str) {
        self.0.is_open.store(false, SeqCst);
    }

    fn send(&mut self, _: &str, messages: &[Vec<u8>]) -> io::Result<()> {
        *lock(&self.0.sent) += messages.len();
        Ok(())
    }
}

impl Hardware {
    fn start(self: &Arc<Self>, rig: &Rig, is_hidden: bool) {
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
            *lock(&hardware.sink) = Some(sink);
            Ok(Box::new(FakeMidi(Arc::clone(&hardware))))
        };
        start(&rig.engine, Box::new(open), pace, is_hidden);
    }

    fn tap(&self, bytes: [u8; 3]) {
        let sink = lock(&self.sink).clone().expect("nadie escucha");
        for value in [bytes[2], 0] {
            sink(PortEvent::Message {
                name: LAUNCHPAD.to_owned(),
                bytes: [bytes[0], bytes[1], value],
                host_ns: clock::now() as u64 * 100,
            });
        }
    }
}

/// An agent that serves controllers in the folder of a rig.
struct Agent {
    _server: StreamServer,
    accepted: Receiver<Stream>,
    file: PathBuf,
}

struct Peer(Stream);

impl Agent {
    fn serve(rig: &Rig) -> Self {
        let file = rig.paths.suite.agent.clone().unwrap();
        let file = file.join("runtime").join("surface");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        let (sender, accepted) = channel();
        let server = StreamServer::start("nu9ve-surface", move |stream| {
            let _ = sender.send(stream);
        })
        .unwrap();
        let pid = std::process::id();
        let record = json!({
            "contract": "nu9ve-surface/1",
            "pipe": server.name(),
            "pid": pid,
            "process_start_us": nu9ve_ipc::process(pid).unwrap().start_us,
        });
        let staging = file.with_extension("tmp");
        std::fs::write(&staging, record.to_string()).unwrap();
        std::fs::rename(&staging, &file).unwrap();
        Self {
            _server: server,
            accepted,
            file,
        }
    }

    /// The next connection, with what it said first.
    fn accept(&self) -> (Peer, Value) {
        let mut stream = self.accepted.recv_timeout(PATIENCE).expect("nadie conectó");
        stream.set_read_timeout(Some(PATIENCE)).unwrap();
        let mut peer = Peer(stream);
        let hello = peer.read().expect("hello");
        (peer, hello)
    }

    fn greet(&self) -> (Peer, Value) {
        let (mut peer, hello) = self.accept();
        peer.say(
            json!({"type": "welcome", "contract": "nu9ve-surface/1", "agent": "0.21.0",
            "devices": [{"device": "lp-1", "profile": "novation-launchpad-pro", "port": LAUNCHPAD}],
            "effects": [], "fps": 30, "features": ["object_arguments"]}),
        );
        (peer, hello)
    }

    fn is_quiet(&self) -> bool {
        self.accepted
            .recv_timeout(Duration::from_millis(300))
            .is_err()
    }

    /// It goes away, as when it is updated.
    fn leave(self, peer: Peer) {
        std::fs::remove_file(&self.file).unwrap();
        drop(peer);
    }
}

impl Peer {
    fn read(&mut self) -> Option<Value> {
        let mut header = [0; 4];
        self.0.read_exact(&mut header).ok()?;
        let mut payload = vec![0; u32::from_be_bytes(header) as usize];
        self.0.read_exact(&mut payload).ok()?;
        serde_json::from_slice(&payload).ok()
    }

    fn say(&mut self, message: Value) {
        self.0.write_all(&frame::encode(&message).unwrap()).unwrap();
    }

    fn press(&mut self, action: &str, control: &str, via: &str) {
        self.say(
            json!({"type": "action", "action": action, "argument": null, "device": "lp-1",
            "control": control, "via": via, "host_ns": 1}),
        );
    }

    /// The first message like this one; what comes before is of no interest.
    fn until(&mut self, what: &str, is_it: impl Fn(&Value) -> bool) -> Value {
        let deadline = Instant::now() + PATIENCE;
        while Instant::now() < deadline {
            match self.read() {
                Some(message) if is_it(&message) => return message,
                Some(_) => {}
                None => break,
            }
        }
        panic!("no llegó: {what}")
    }
}

fn map_file(rig: &Rig) -> PathBuf {
    let folder = rig.paths.suite.controllers.clone().unwrap();
    folder.join("_").join("stalker.json")
}

fn write_map(rig: &Rig, is_on: bool) {
    let file = map_file(rig);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let map = json!({"schemaVersion": 1, "enabled": is_on, "devices": [{
        "match": "Launchpad Pro", "profile": "novation-launchpad-pro", "zones": [],
        "mappings": [{"control": "left-8", "action": "recording.toggle"},
            {"control": "top-4", "action": "preset.next"}]}]});
    std::fs::write(file, map.to_string()).unwrap();
}

fn write_suite_page(folder: &Path, app: &str) {
    std::fs::create_dir_all(folder).unwrap();
    let page = json!({"schemaVersion": 1, "suitePage": {"enabled": true, "devices": [{
        "match": "Launchpad Pro", "mappings": [{"control": "pad-1-8", "action": "suite.app.action",
            "argument": {"app": app, "action": "recording.toggle"}}]}]}});
    std::fs::write(folder.join("suite.json"), page.to_string()).unwrap();
}

fn state(rig: &Rig) -> Value {
    rig.engine.view()["controller"].clone()
}

/// With the controls on and the agent there.
fn with_agent() -> (Rig, Arc<Hardware>, Agent, Peer, Value) {
    let rig = Rig::new();
    write_map(&rig, true);
    let agent = Agent::serve(&rig);
    let hardware = Arc::<Hardware>::default();
    hardware.is_taken.store(true, SeqCst);
    hardware.start(&rig, false);
    let (peer, hello) = agent.greet();
    rig.until("el aparato del agente", |state| {
        state.controller["port"] == LAUNCHPAD
    });
    (rig, hardware, agent, peer, hello)
}

#[test]
fn the_agent_has_the_device_and_stalker_says_what_it_can_do() {
    let (rig, hardware, _agent, mut peer, hello) = with_agent();
    assert_eq!(hello["app"], "stalker");
    assert!(hello.get("hidden").is_none());
    let catalog = hello["catalog"].as_array().unwrap();
    let find = |id: &str| catalog.iter().find(|item| item["id"] == id).unwrap();
    assert_eq!(find("recording.toggle")["color"], "red");
    assert_eq!(find("notes.capture")["momentary"], true);
    let presets = find("preset.select")["arguments"].as_array().unwrap();
    assert_eq!(presets[0]["title"], rig.selected()["name"]);
    let now = state(&rig);
    assert_eq!(now["mode"], "agent");
    assert_eq!(now["profile"]["id"], "novation-launchpad-pro");
    assert_eq!(now["sources"], json!([LAUNCHPAD]));
    assert_eq!(now["lights"]["left-8"]["color"], "red");
    assert_eq!(now["can_learn"], true);
    assert_eq!(now["has_page"], false);
    assert!(!hardware.is_open.load(SeqCst));

    peer.say(json!({"type": "page", "device": "lp-1", "page": true, "pinned": false}));
    rig.until("la página", |state| state.controller["has_page"] == true);
    peer.press("recording.toggle", "left-8", "page");
    rig.until_phase(Phase::Recording);
    let states = peer.until("el botón que late", |message| {
        message["states"].as_array().is_some_and(|states| {
            states
                .iter()
                .any(|state| state["action"] == "recording.toggle" && state["state"] == "active")
        })
    });
    let state = states["states"].as_array().unwrap().iter();
    let mut state = state.filter(|state| state["action"] == "recording.toggle");
    assert_eq!(state.next().unwrap()["light"]["motion"], "pulse");
    peer.press("recording.toggle", "left-8", "page");
    rig.until_ended();
}

#[test]
fn it_opens_the_device_when_the_agent_goes_and_gives_it_back() {
    let (rig, hardware, agent, peer, _) = with_agent();
    agent.leave(peer);
    hardware.is_taken.store(false, SeqCst);
    rig.until("que espere", |state| state.controller["mode"] != "agent");
    rig.until("el modo directo", |state| {
        state.controller["mode"] == "direct" && state.controller["port"] == LAUNCHPAD
    });
    assert!(hardware.is_open.load(SeqCst));

    let agent = Agent::serve(&rig);
    let (_peer, _) = agent.greet();
    // By the time it says hello, the port is closed.
    assert!(!hardware.is_open.load(SeqCst));
    rig.until("el agente", |state| {
        state.controller["mode"] == "agent" && state.controller["port"] == LAUNCHPAD
    });
}

#[test]
fn the_first_time_it_finds_the_device_and_then_asks_for_the_agent() {
    let rig = Rig::new();
    let agent = Agent::serve(&rig);
    let hardware = Arc::<Hardware>::default();
    hardware.start(&rig, false);
    assert!(agent.is_quiet());
    rig.ask("controller_set_enabled", json!({"on": true}));
    let (_peer, _) = agent.greet();
    assert!(!hardware.is_open.load(SeqCst));
    assert_eq!(
        read_json(&map_file(&rig))["devices"][0]["profile"],
        "novation-launchpad-pro"
    );
    rig.until("el agente", |state| state.controller["mode"] == "agent");
}

#[test]
fn it_borrows_the_device_to_learn_and_gives_it_back() {
    let (rig, hardware, agent, mut peer, _) = with_agent();
    let marker = json!({"action": "recording.marker", "argument": null});
    let lender = {
        let hardware = Arc::clone(&hardware);
        std::thread::spawn(move || {
            peer.until("el adiós", |message| message["type"] == "bye");
            hardware.is_taken.store(false, SeqCst);
        })
    };
    rig.ask("controller_learn", marker);
    lender.join().unwrap();
    assert!(hardware.is_open.load(SeqCst));
    rig.until("que escuche", |state| {
        state.controller["learning"]["step"] == "listening"
    });
    hardware.tap(RIGHT_ARROW);
    rig.until("el control", |state| {
        state.controller["learning"]["step"] == "found"
    });
    let confirm = std::thread::spawn(move || {
        let peer = agent.greet();
        (agent, peer)
    });
    rig.ask("controller_learn_confirm", json!({}));
    let (_agent, _peer) = confirm.join().unwrap();
    assert!(!hardware.is_open.load(SeqCst));
    // Stalker only listened.
    assert_eq!(*lock(&hardware.sent), 0);
    let file = read_json(&map_file(&rig));
    let mappings = file["devices"][0]["mappings"].as_array().unwrap();
    assert!(
        mappings.iter().any(
            |mapping| mapping["control"] == "top-4" && mapping["action"] == "recording.marker"
        )
    );
    rig.until("el agente", |state| state.controller["mode"] == "agent");
}

#[test]
fn a_device_the_agent_keeps_for_another_app_is_not_learned() {
    let (rig, _hardware, agent, _first, _) = with_agent();
    // It asks for the agent again as soon as it gives up.
    let again = std::thread::spawn(move || {
        let peer = agent.greet();
        (agent, peer)
    });
    assert_eq!(
        rig.refused("controller_learn", json!({"action": "preset.next"})),
        "busy"
    );
    assert_eq!(state(&rig)["learning"], Value::Null);
    let _again = again.join().unwrap();
    rig.until("el agente", |state| {
        state.controller["mode"] == "agent" && state.controller["port"] == LAUNCHPAD
    });
}

#[test]
fn turning_it_off_puts_every_light_out_before_it_says_goodbye() {
    let (rig, _hardware, _agent, mut peer, _) = with_agent();
    rig.ask("controller_set_enabled", json!({"on": false}));
    let off = peer.until("las luces apagadas", |message| message["type"] == "states");
    let states = off["states"].as_array().unwrap();
    assert!(states.iter().all(|state| state["state"] == "off"));
    peer.until("el adiós", |message| message["type"] == "bye");
    let state = state(&rig);
    assert_eq!(state["mode"], "off");
    assert_eq!(state["port"], Value::Null);
}

#[test]
fn with_the_controls_off_the_page_of_the_suite_still_records() {
    let rig = Rig::new();
    let controllers = rig.paths.suite.controllers.clone().unwrap();
    let agent = Agent::serve(&rig);
    let hardware = Arc::<Hardware>::default();
    hardware.start(&rig, true);
    assert!(agent.is_quiet());
    // Its page is written while Stalker is open.
    write_suite_page(&controllers, "stalker");
    let (mut peer, hello) = agent.greet();
    assert_eq!(hello["hidden"], true);
    rig.until("el enlace", |state| {
        state.controller["suite_linked"] == true
    });
    assert_eq!(state(&rig)["mode"], "off");
    assert_eq!(state(&rig)["port"], Value::Null);
    peer.press("recording.toggle", "pad-1-8", "suite");
    rig.until_phase(Phase::Recording);
    peer.press("recording.toggle", "pad-1-8", "suite");
    rig.until_ended();

    // The person opens a window: it is not hidden any more.
    rig.ask("controller_focus", json!({}));
    peer.until("el foco", |message| message["type"] == "focus");
    write_suite_page(&controllers, "otra");
    peer.until("el adiós", |message| message["type"] == "bye");
    rig.until("sin enlace", |state| {
        state.controller["suite_linked"] == false
    });
    assert!(!hardware.is_open.load(SeqCst));
}

#[test]
fn closing_the_engine_says_goodbye_to_the_agent() {
    let (rig, _hardware, _agent, mut peer, _) = with_agent();
    rig.engine.shut_down();
    peer.until("el adiós", |message| message["type"] == "bye");
    assert_eq!(read_json(&map_file(&rig))["enabled"], true);
}
