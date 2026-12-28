//! The producer of the recording signal. The cases of RecordingSignalTests.swift that are the producer's; the
//! contract's examples are tested in the core.

mod common;

use common::{Sleeper, code, read_json};
use devyat_session::Uuid;
use devyat_suite::signal::{Processes, QPC_TIMESCALE, qpc_epoch};
use devyat_suite::{SignalPublisher, WallTime};
use nu9ve_recording::{Derived, Process, State, derive};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use tempfile::{TempDir, tempdir};

/// The core's example of a devyat that records, pid 5120.
const START_US: u64 = 1_795_600_000_123_456;
const NAME: &str = "devyat.json";

fn example() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../vendor/nu9ve-core/data/recording-examples-v1.json");
    let examples = read_json(&path);
    let records = examples["records"].as_array().unwrap();
    let recording = records.iter().find(|record| record["name"] == "recording");
    recording.unwrap()["text"]
        .as_str()
        .unwrap()
        .replace("\"stalker\"", "\"devyat\"")
}

fn folder() -> (TempDir, PathBuf) {
    let root = tempdir().unwrap();
    let folder = root.path().join("recording");
    (root, folder)
}

fn devyat_5120(pid: u32) -> Option<Process> {
    (pid == 5120).then_some(Process {
        own_user: true,
        start_us: START_US,
    })
}

fn publisher(folder: &Path, identity: (u32, u64), processes: Processes) -> SignalPublisher {
    let now = Box::new(|| WallTime::from_unix_ms(1_795_600_001_250));
    SignalPublisher::with(Some(folder.into()), "0.6.0", identity, processes, now)
}

fn derived(file: &Path, processes: &dyn Fn(u32) -> Option<Process>) -> Derived {
    let files = BTreeMap::from([(NAME.to_owned(), fs::read(file).unwrap())]);
    derive(&files, processes)
}

#[test]
fn the_producer_writes_every_state_once() {
    let (_root, folder) = folder();
    let file = folder.join(NAME);
    let mut signal = publisher(&folder, (5120, START_US), Box::new(devyat_5120));
    let check = |state: State, seq: u64| {
        let core = nu9ve_recording::parse(NAME, &fs::read(&file).unwrap()).unwrap();
        assert_eq!((core.state, core.seq), (state, seq));
        core
    };

    let session = Uuid::random().unwrap();
    signal
        .preparing(&session, &["microphone", "screen"])
        .unwrap();
    let preparing = check(State::Preparing, 1);
    assert_eq!(preparing.captures, ["screen", "microphone"]);
    let seen = derived(&file, &devyat_5120);
    assert!(seen.quiet && !seen.capturing);

    signal
        .recording(
            &session,
            qpc_epoch(123_456_789_000),
            WallTime::from_unix_ms(1_795_600_000_123),
            &["screen", "system_audio", "microphone"],
        )
        .unwrap();
    let recording = check(State::Recording, 2);
    assert_eq!(recording.session_id, Some(session.to_lowercase()));
    assert_eq!(recording.captures, ["screen", "system_audio", "microphone"]);
    assert!(recording.epoch_wall_clock.unwrap().ends_with(".123Z"));
    assert_eq!(
        read_json(&file)["epoch"],
        json!({"clock": "qpc", "value": 123_456_789_000_i64, "timescale": QPC_TIMESCALE})
    );
    assert!(derived(&file, &devyat_5120).capturing);

    signal.finalizing(WallTime::now()).unwrap();
    let finalizing = check(State::Finalizing, 3);
    assert_eq!(finalizing.epoch, recording.epoch);
    assert!(finalizing.ended_at.is_some());

    let names: Vec<_> = fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, [NAME]);

    // At rest there is no file, and the count goes on with the next session.
    signal.idle().unwrap();
    assert!(!file.exists());
    signal.idle().unwrap();
    signal.preparing(&session, &["screen"]).unwrap();
    check(State::Preparing, 4);
    signal.withdraw().unwrap();
    assert!(!file.exists());
}

/// The app and the console: whoever records has the file, and one at rest neither takes it nor removes it.
#[test]
fn two_devyats_share_the_file_by_turns() {
    let (_root, folder) = folder();
    let file = folder.join(NAME);
    let both = |pid: u32| {
        [5120, 6000].contains(&pid).then_some(Process {
            own_user: true,
            start_us: START_US,
        })
    };
    let owner = || {
        nu9ve_recording::parse(NAME, &fs::read(&file).unwrap())
            .unwrap()
            .pid
    };
    let session = Uuid::random().unwrap();
    let mut app = publisher(&folder, (5120, START_US), Box::new(both));
    let mut console = publisher(&folder, (6000, START_US), Box::new(both));
    app.preparing(&session, &["screen"]).unwrap();
    app.idle().unwrap();

    console.preparing(&session, &["screen"]).unwrap();
    app.idle().unwrap();
    app.withdraw().unwrap();
    assert_eq!(owner(), 6000);
    // Both at once: the second says so, and publishes as soon as the name is free.
    assert!(app.preparing(&session, &["screen"]).is_err());
    assert_eq!(owner(), 6000);
    console.idle().unwrap();
    let at = WallTime::from_unix_ms(1_795_600_000_123);
    app.recording(&session, qpc_epoch(1), at, &["screen"])
        .unwrap();
    assert!(!app.blocked());
    assert_eq!(owner(), 5120);
}

/// Every key of the contract is there, as `null` when the state has nothing to say.
#[test]
fn the_file_has_every_key_in_every_state() {
    let (_root, folder) = folder();
    let mut signal = publisher(&folder, (5120, START_US), Box::new(devyat_5120));
    signal
        .preparing(&Uuid::random().unwrap(), &["screen"])
        .unwrap();
    let written = read_json(&folder.join(NAME));
    let example: Value = serde_json::from_str(&example()).unwrap();
    let keys = |value: &Value| -> Vec<String> {
        let mut keys: Vec<_> = value.as_object().unwrap().keys().cloned().collect();
        keys.sort();
        keys
    };
    assert_eq!(keys(&written), keys(&example));
    assert_eq!(written["epoch"], Value::Null);
}

#[test]
fn another_live_devyat_is_never_overwritten_but_a_stale_one_is() {
    let (_root, folder) = folder();
    let file = folder.join(NAME);
    let other = example();
    fs::create_dir_all(&folder).unwrap();
    fs::write(&file, &other).unwrap();
    let session = Uuid::random().unwrap();

    let mut blocked = publisher(&folder, (6000, 1), Box::new(devyat_5120));
    assert_eq!(
        code(blocked.preparing(&session, &["screen"])),
        devyat_session::code::SESSION_BUSY
    );
    assert!(blocked.blocked());
    blocked.preparing(&session, &["screen"]).unwrap();
    blocked.withdraw().unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), other);

    let mut replacing = publisher(&folder, (6000, 1), Box::new(|_| None));
    replacing.preparing(&session, &["screen"]).unwrap();
    assert!(!replacing.blocked());
    assert_eq!(
        nu9ve_recording::parse(NAME, &fs::read(&file).unwrap())
            .unwrap()
            .pid,
        6000
    );
}

/// The file of another devyat on Windows also has the `qpc` clock.
#[test]
fn a_live_devyat_with_the_qpc_clock_also_blocks() {
    let (_root, folder) = folder();
    let session = Uuid::random().unwrap();
    let mut first = publisher(&folder, (5120, START_US), Box::new(devyat_5120));
    let at = WallTime::from_unix_ms(1_795_600_000_123);
    first
        .recording(&session, qpc_epoch(1), at, &["screen"])
        .unwrap();
    let mut second = publisher(&folder, (6000, 1), Box::new(devyat_5120));
    assert!(second.preparing(&session, &["screen"]).is_err());
    assert!(second.blocked());
}

#[test]
fn withdraw_leaves_a_file_that_is_no_longer_ours() {
    let (_root, folder) = folder();
    let mut signal = publisher(&folder, (6000, 1), Box::new(|_| None));
    signal
        .preparing(&Uuid::random().unwrap(), &["screen"])
        .unwrap();
    fs::write(folder.join(NAME), example()).unwrap();
    signal.withdraw().unwrap();
    assert!(folder.join(NAME).exists());
}

#[test]
fn dropping_the_producer_removes_its_file() {
    let (_root, folder) = folder();
    let mut signal = publisher(&folder, (6000, 1), Box::new(|_| None));
    signal
        .preparing(&Uuid::random().unwrap(), &["screen"])
        .unwrap();
    drop(signal);
    assert!(!folder.join(NAME).exists());
}

#[test]
fn without_a_folder_nothing_is_published() {
    let mut signal = SignalPublisher::new(None, "0.6.0");
    signal
        .preparing(&Uuid::random().unwrap(), &["screen"])
        .unwrap();
    assert!(signal.last().is_none() && !signal.blocked());
}

/// A real process that dies while it records stops counting for every consumer.
#[test]
fn a_killed_producer_stops_counting() {
    let (_root, folder) = folder();
    let mut child = Sleeper::start();
    let pid = child.pid();
    let start = nu9ve_recording::process(pid).unwrap().start_us;
    let mut signal = publisher(&folder, (pid, start), Box::new(nu9ve_recording::process));
    let session = Uuid::random().unwrap();
    signal
        .recording(&session, qpc_epoch(1), WallTime::now(), &["screen"])
        .unwrap();
    let file = folder.join(NAME);
    assert!(derived(&file, &nu9ve_recording::process).capturing);

    child.kill();
    assert_eq!(
        derived(&file, &nu9ve_recording::process),
        Derived::default()
    );
}
