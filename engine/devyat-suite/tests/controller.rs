//! The controller's map, its factory maps and learning: the cases of DevyatActionsTests.swift, without a device.

use devyat_session::Uuid;
use devyat_suite::actions::{ActionContext, ActionState, NotesState, RecordingState};
use devyat_suite::controller::{
    Assigned, BASELINE_MS, LIMIT_MS, Learning, Step, Store, Target, add_to_recording_zones, assign,
    choose, device, find_mapping, lights_json, message_text, profile_for, profile_json, profiles,
    remove, sync_favorite_looks, text_argument,
};
use devyat_suite::midi::{
    Color, DeviceMap, Light, LightBoard, MapFile, Message, Motion, Profile, Rgb,
};
use devyat_suite::notes::NoteMode;
use devyat_suite::paths::{Paths, SuitePaths};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

const PORT: &str = "Launchpad Pro Standalone Port";
const PAD: [u8; 3] = [0x90, 0x51, 100];
const PAD_UP: [u8; 3] = [0x90, 0x51, 0];

fn profile(id: &str) -> Profile {
    profiles().into_iter().find(|p| p.id == id).unwrap()
}

fn launchpad() -> Profile {
    profile("novation-launchpad-pro")
}

fn presets(count: usize) -> Vec<Uuid> {
    (0..count).map(|_| Uuid::random().unwrap()).collect()
}

fn paths(root: &Path) -> Paths {
    Paths {
        qa_root: None,
        support: root.join("devyat"),
        default_library: root.join("Videos"),
        former_support: root.join("Stalker"),
        former_library: root.join("Videos").join("Stalker"),
        suite: SuitePaths {
            controllers: Some(root.join("controllers")),
            ..SuitePaths::default()
        },
    }
}

fn action_of<'a>(device: &'a DeviceMap, control: &str) -> Option<(&'a str, Option<&'a str>)> {
    let mut mappings = device.mappings.iter();
    let found = mappings.find(|mapping| mapping.control.as_deref() == Some(control))?;
    Some((&found.action, text_argument(found)))
}

#[test]
fn the_launchpad_factory_uses_the_edges_and_the_bottom_row() {
    let ids = presets(9);
    let scenes = ["pantalla".to_owned(), "camara".to_owned()];
    let device = device(Some(&launchpad()), PORT, &ids, &scenes);
    assert_eq!(device.matches, PORT);
    for (control, action, argument) in [
        ("left-8", "recording.toggle", None),
        ("left-2", "recording.marker", None),
        ("top-3", "preset.previous", None),
        ("top-4", "preset.next", None),
        ("right-1", "preset.select", Some(ids[0].as_str())),
        ("right-8", "preset.select", Some(ids[7].as_str())),
        ("top-8", "scene.window.toggle", None),
        ("left-7", "scene.pip.toggle", None),
        ("left-6", "scene.pip.corner.next", None),
        ("left-5", "notes.capture", Some("hold")),
        ("pad-1-2", "scene.select", Some("camara")),
    ] {
        assert_eq!(action_of(&device, control), Some((action, argument)));
    }
    assert_eq!(action_of(&device, "pad-1-3"), None);
    assert_eq!(device.zones[0].controls, ["left-8", "left-2", "left-5"]);

    // Every control of a factory map is one of its profile.
    for (id, port) in [
        ("novation-launchpad-pro", PORT),
        ("pioneer-ddj-sb", "DDJ-SB"),
    ] {
        let profile = profile(id);
        let map = devyat_suite::controller::device(Some(&profile), port, &ids, &scenes);
        assert!(!map.mappings.is_empty());
        for mapping in &map.mappings {
            assert!(profile.control(mapping.control.as_ref().unwrap()).is_some());
        }
    }
    // Without a profile, an empty map for the port.
    let other = devyat_suite::controller::device(None, "Otro", &ids, &scenes);
    assert_eq!((other.matches.as_str(), other.mappings.len()), ("Otro", 0));
}

#[cfg(windows)]
#[test]
fn the_standalone_port_has_another_name_on_windows() {
    let ports = [
        "Launchpad Pro".to_owned(),
        "MIDIIN2 (Launchpad Pro)".to_owned(),
        "MIDIIN3 (Launchpad Pro)".to_owned(),
    ];
    let file = MapFile::from_json(r#"{"schemaVersion":1,"enabled":true}"#).unwrap();
    let port = choose(&profiles(), &file, &ports).unwrap();
    assert_eq!(port, "MIDIIN3 (Launchpad Pro)");
    let map = device(Some(&launchpad()), port, &[], &[]);
    assert!(map.matches_port(port));
}

#[test]
fn a_mapped_device_goes_before_one_with_a_profile() {
    let ports = ["DDJ-SB".to_owned(), "Teclado".to_owned()];
    let mut file = MapFile::from_json(r#"{"schemaVersion":1,"enabled":true}"#).unwrap();
    let known = profiles();
    assert_eq!(choose(&known, &file, &ports), Some("DDJ-SB"));
    file.devices.push(device(None, "Teclado", &[], &[]));
    assert_eq!(choose(&known, &file, &ports), Some("Teclado"));
    assert_eq!(choose(&known, &file, &[]), None);
    assert!(profile_for(&known, &file, "Teclado").is_none());
    let found = profile_for(&known, &file, "Pioneer DDJ-SB").unwrap();
    assert_eq!(found.id, "pioneer-ddj-sb");
}

#[test]
fn one_control_holds_one_action() {
    let mut map = device(Some(&launchpad()), PORT, &[], &[]);
    let control = Target::Control("left-8".into());
    let displaced = Assigned::displaced(&map, &control, "recording.marker", None);
    assert_eq!(displaced.unwrap().action, "recording.toggle");
    // The same action is not displaced.
    assert_eq!(
        Assigned::displaced(&map, &control, "recording.toggle", None),
        None
    );
    assign(&mut map, control.clone(), "a", None, Some(Color::Pink));
    assign(&mut map, control, "recording.marker", None, None);
    let mapping = map.mappings.last().unwrap();
    // It keeps the color of the control.
    assert_eq!(
        (mapping.action.as_str(), mapping.color),
        ("recording.marker", Some(Color::Pink))
    );
    assert!(find_mapping(&map, "recording.toggle", None).is_none());
    assert!(remove(&mut map, "recording.marker", None));
    assert!(!remove(&mut map, "recording.marker", None));

    assert_eq!(
        Target::Control("nada".into()).label(Some(&launchpad())),
        "nada · no disponible"
    );
}

#[test]
fn the_store_keeps_the_map_and_never_writes_over_a_damaged_one() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(&paths(root.path()));
    let (mut file, needs_saving) = store.load().unwrap();
    assert!(!file.enabled && file.devices.is_empty() && !needs_saving);
    assert!(!root.path().join("controllers").exists());

    file.enabled = true;
    file.devices
        .push(device(Some(&launchpad()), PORT, &presets(2), &[]));
    store.save(&file).unwrap();
    assert_eq!(store.load().unwrap(), (file, false));
    let path = root
        .path()
        .join("controllers")
        .join("_")
        .join("devyat.json");
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.starts_with("{\n  \"devices\" : [") && text.ends_with("}\n"));

    std::fs::write(&path, "{roto").unwrap();
    assert!(store.load().is_err());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "{roto");
}

#[test]
fn a_map_from_before_the_zones_gets_them_once() {
    let root = tempfile::tempdir().unwrap();
    let store = Store::new(&paths(root.path()));
    let support = root.path().join("devyat");
    std::fs::create_dir_all(&support).unwrap();
    let old = json!({"schemaVersion": 1, "enabled": true, "devices": [
        {"match": PORT, "profile": "novation-launchpad-pro", "mappings": []}]});
    std::fs::write(support.join("controllers.json"), old.to_string()).unwrap();

    // From devyat's own folder to the suite's, and with the factory zones.
    let (mut file, needs_saving) = store.load().unwrap();
    assert!(needs_saving);
    assert_eq!(file.devices[0].zones.len(), 1);
    // None is the person's choice, and stays.
    file.devices[0].zones.clear();
    store.save(&file).unwrap();
    assert_eq!(store.load().unwrap(), (file, false));
    // The old one was not touched.
    let kept = std::fs::read_to_string(support.join("controllers.json")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&kept).unwrap(), old);
}

#[test]
fn favorite_looks_follow_the_second_row() {
    let mut map = device(Some(&launchpad()), PORT, &[], &[]);
    let looks = |names: &[&str]| -> Vec<String> { names.iter().map(|n| (*n).into()).collect() };
    let taken = Target::Control("pad-2-2".into());
    assign(&mut map, taken, "recording.marker", None, None);
    assert!(sync_favorite_looks(&mut map, &looks(&["relax", "cine"])));
    let look = |id| Some(("lights.look.select", Some(id)));
    assert_eq!(action_of(&map, "pad-2-1"), look("relax"));
    assert_eq!(action_of(&map, "pad-2-2"), Some(("recording.marker", None)));
    assert_eq!(action_of(&map, "pad-2-3"), look("cine"));
    assert!(!sync_favorite_looks(&mut map, &looks(&["relax", "cine"])));
    assert!(sync_favorite_looks(&mut map, &looks(&["cine"])));
    assert_eq!(action_of(&map, "pad-2-1"), look("cine"));
    assert_eq!(action_of(&map, "pad-2-3"), None);
}

#[test]
fn a_control_for_notes_joins_the_recording_zone() {
    let mut map = device(Some(&launchpad()), PORT, &[], &[]);
    add_to_recording_zones(&mut map, "pad-3-3");
    add_to_recording_zones(&mut map, "pad-3-3");
    assert_eq!(
        map.zones[0].controls,
        ["left-8", "left-2", "left-5", "pad-3-3"]
    );
}

#[test]
fn a_control_is_learned_after_a_quiet_moment() {
    let profile = launchpad();
    let scenes = ["pantalla".to_owned()];
    let map = device(Some(&profile), PORT, &[], &scenes);
    let title = |assigned: Assigned| format!("«{}»", assigned.action);
    let press = Message::parse(&PAD).unwrap();
    let release = Message::parse(&PAD_UP).unwrap();
    let mut learning = Learning::new("recording.marker", None, 1000);
    let poll = |learning: &mut Learning, now| learning.poll(now, Some(&profile), Some(&map), title);

    assert!(!poll(&mut learning, 1100));
    assert_eq!(learning.left_ms(1100), Some(LIMIT_MS - 100));
    let listening = 1000 + BASELINE_MS;
    assert!(poll(&mut learning, listening));
    assert_eq!(learning.step(), &Step::Listening);
    learning.feed(listening + 10, press);
    learning.feed(listening + 60, release);
    assert!(poll(&mut learning, listening + 600));
    let Step::Found(found) = learning.step() else {
        panic!("{learning:?}")
    };
    assert_eq!(found.target, Target::Control("pad-1-1".into()));
    assert_eq!(found.label, "Pad 1·1 · CH 1 · NOTE 0x51");
    assert_eq!(found.displaces.as_deref(), Some("«scene.select»"));
    // It waits for the person as long as they need.
    assert_eq!(learning.left_ms(listening + 90_000), None);

    // Without a profile, its address.
    let mut learning = Learning::new("recording.marker", None, 0);
    learning.poll(BASELINE_MS, None, None, title);
    learning.feed(BASELINE_MS + 10, press);
    learning.feed(BASELINE_MS + 60, release);
    learning.poll(BASELINE_MS + 600, None, None, title);
    let Step::Found(found) = learning.step() else {
        panic!("{learning:?}")
    };
    assert_eq!(found.target.label(None), "CH 1 · NOTE 0x51");
    assert_eq!(found.displaces, None);
}

#[test]
fn what_the_interface_sees() {
    let shown = profile_json(&launchpad());
    assert_eq!(shown["layout"], json!([10, 10]));
    let controls = shown["controls"].as_array().unwrap();
    let pad = controls.iter().find(|c| c["id"] == "pad-1-1").unwrap();
    assert_eq!(pad["kind"], "note");
    assert!(pad["grid"].is_array());

    let flash = Light::new(Some(Color::Orange), false, Motion::Flash);
    let lights = BTreeMap::from([("a".to_owned(), flash), ("b".to_owned(), Light::OFF)]);
    assert_eq!(
        lights_json(&lights),
        json!({"a": {"color": "orange", "motion": "blink", "dim": false},
               "b": {"color": null, "motion": "solid", "dim": false}})
    );
    let message = Message::parse(&PAD).unwrap();
    assert_eq!(
        message_text(&message, Some(&launchpad())),
        "Pad 1·1 · CH 1 · NOTE 0x51 · 100"
    );
    assert_eq!(message_text(&message, None), "CH 1 · NOTE 0x51 · 100");
}

#[test]
fn what_runs_breathes_and_what_waits_flashes() {
    let id = Uuid::random().unwrap();
    let mut context = ActionContext {
        can_record: true,
        presets: vec![id.clone()],
        selected_preset: Some(id.clone()),
        ..ActionContext::default()
    };
    let toggle = |context: &ActionContext| context.light("recording.toggle", None, None);
    let red = |dim, motion| Light::new(Some(Color::Red), dim, motion);
    assert_eq!(toggle(&context), red(true, Motion::Solid));
    context.recording = RecordingState::Recording;
    assert_eq!(toggle(&context), red(false, Motion::Pulse));
    context.recording = RecordingState::Stopping;
    assert_eq!(
        toggle(&context),
        Light::for_state(ActionState::Warning, Color::Red)
    );
    // A chosen preset is simply lit, in the color the person gave it.
    assert_eq!(
        context.light("preset.select", Some(id.as_str()), Some(Color::Pink)),
        Light::solid(Color::Pink)
    );
    context.notes = NotesState::Capturing(NoteMode::Hold);
    assert_eq!(
        context.light("notes.capture", Some("hold"), None).motion,
        Motion::Pulse
    );
}

/// The Launchpad draws the exact color of a look, on its scale of 63.
#[test]
fn the_launchpad_gets_the_exact_color() {
    let light = Light::solid(Color::Blue).with_rgb(Rgb::parse("#2040ff"));
    let mut board = LightBoard::new(launchpad()).with_batches(true);
    let sent = board.update(&BTreeMap::from([("pad-2-1".to_owned(), light)]));
    let sysex = sent.iter().find(|message| message[0] == 0xf0).unwrap();
    assert_eq!(sysex[..7], [0xf0, 0x00, 0x20, 0x29, 0x02, 0x10, 0x0b]);
    assert_eq!(sysex[sysex.len() - 4..], [0x08, 0x10, 0x3f, 0xf7]);
}
