//! The engine on its pipe, from the endpoint file to the exit, with the client of the suite.
#![cfg(windows)]

mod common;

use common::{Fake, PATIENCE, options, qa_paths, quick, read_json};
use nu9ve_ipc::{Record, State, pipe, read_entry};
use serde_json::{Value, json};
use stalker_engine::server::Server;
use stalker_suite::Paths;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;
use tempfile::TempDir;

struct Served {
    fake: Arc<Fake>,
    paths: Paths,
    endpoint: PathBuf,
    record: Record,
    running: JoinHandle<()>,
    // The last one: the folder goes after everyone who writes in it.
    root: TempDir,
}

fn start(paths: &Paths, fake: &Arc<Fake>, endpoint: &std::path::Path) -> Result<Server, String> {
    Server::start(options(paths, quick()), endpoint, |options| {
        fake.open(options)
    })
    .map_err(|error| error.code)
}

impl Served {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let paths = qa_paths(root.path());
        let endpoint = root.path().join("app").join("endpoint.json");
        let fake = Fake::new();
        let server = start(&paths, &fake, &endpoint).unwrap();
        let running = std::thread::spawn(move || server.run());
        let engines = paths.suite.engines.clone().unwrap();
        let entry = read_entry(&engines, "stalker").unwrap().unwrap();
        let State::Live(record) = entry.state else {
            panic!("el motor no está en el registro");
        };
        Self {
            fake,
            paths,
            endpoint,
            record,
            running,
            root,
        }
    }

    fn ask(&self, method: &str, params: Value) -> Value {
        nu9ve_ipc::request(&self.record, method, Some(params), None, PATIENCE)
            .unwrap_or_else(|error| panic!("{method}: {error:?}"))
    }

    /// Follows the state as the interface does.
    fn until(&self, what: &str, is_so: impl Fn(&Value) -> bool) -> Value {
        let mut state = self.ask("state", json!({}));
        while !is_so(&state) {
            let since = state["revision"].clone();
            let next = self.ask("state", json!({"since": since, "wait_ms": 10_000}));
            assert_ne!(next["unchanged"], true, "no llegó: {what}\n{state:#}");
            state = next;
        }
        state
    }
}

#[test]
fn the_interface_records_through_the_pipe() {
    let served = Served::new();
    let endpoint = read_json(&served.endpoint);
    assert_eq!(endpoint["pid"], std::process::id());
    assert!(endpoint["process_start_us"].is_i64());
    let name = endpoint["pipe"].as_str().unwrap();
    assert!(name.starts_with(r"\\.\pipe\stalker-engine-"), "{name}");
    // The name of the file is the one of the registry.
    let request = br#"{"id": 1, "method": "engine_info"}"#;
    let answer = pipe::call(name, std::process::id(), request, PATIENCE).unwrap();
    let answer: Value = serde_json::from_slice(&answer).unwrap();
    assert_eq!(answer["ok"], true);

    served.ask("recording_start", json!({}));
    served.until("grabando", |state| {
        state["recording"]["phase"] == "recording"
    });
    served.ask("marker_add", json!({"source": "panel"}));
    served.ask("recording_stop", json!({}));
    let state = served.until("guardada", |state| {
        state["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|event| event["type"] == "saved")
    });
    assert_eq!(state["last_session"]["completed"], true);

    // Asked to leave, it saves what records and answers until then.
    served.ask("recording_start", json!({}));
    served.until("grabando", |state| {
        state["recording"]["phase"] == "recording"
    });
    served.ask("quit", json!({}));
    let Served {
        fake,
        paths,
        endpoint,
        running,
        root,
        ..
    } = served;
    running.join().unwrap();
    assert!(!endpoint.exists());
    let engines = paths.suite.engines.clone().unwrap();
    assert!(read_entry(&engines, "stalker").unwrap().is_none());
    let session = fake.session();
    let folder = stalker_engine::devices::Session::folder(&*session);
    assert_eq!(
        read_json(&folder.join("manifest.json"))["status"],
        "completed"
    );
    drop(root);
}

#[test]
fn a_long_wait_does_not_hold_the_others_nor_the_exit() {
    let served = Served::new();
    // The first look at the disks is still changing the state.
    let state = served.until("el espacio", |state| state["library"]["space"].is_object());
    let since = state["revision"].clone();
    let record = served.record.clone();
    let waiting = std::thread::spawn(move || {
        let params = json!({"since": since, "wait_ms": 20_000});
        nu9ve_ipc::request(&record, "state", Some(params), None, PATIENCE * 2)
    });
    served.ask("project_set", json!({"name": "Mar", "country": ""}));
    let state = waiting.join().unwrap().unwrap();
    assert_eq!(state["project"]["name"], "Mar");
    let error = nu9ve_ipc::request(&served.record, "marker_add", None, None, PATIENCE);
    assert_eq!(error.unwrap_err().code, "not_recording");
    served.ask("quit", json!({}));
    served.running.join().unwrap();
}

#[test]
fn there_is_only_one_engine() {
    let served = Served::new();
    let other = served.root.path().join("app").join("otro.json");
    let refused = start(&served.paths, &Fake::new(), &other);
    assert_eq!(refused.err().as_deref(), Some("engine_running"));
    assert!(!other.exists());
    // The one that runs is untouched.
    assert!(served.ask("state", json!({}))["revision"].is_u64());
    served.ask("quit", json!({}));
    served.running.join().unwrap();
    // And another one can start after it.
    let server = start(&served.paths, &Fake::new(), &served.endpoint).unwrap();
    server.engine().quit().ask();
    server.run();
}
