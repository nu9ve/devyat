//! `scene.ndjson` and `midi.ndjson`: the cases of StalkerActionsTests.swift, SceneStoreTests.swift and
//! MIDISessionLogTests.swift.

use serde_json::Value;
use stalker_scene::*;
use std::fs;
use std::path::Path;
use tempfile::tempdir;

fn lines(path: &Path) -> Vec<Value> {
    fs::read_to_string(path)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn markers_are_one_line_each_with_session_time() {
    let folder = tempdir().unwrap();
    let mut log = SceneEventLog::new(folder.path());
    assert!(!log.path().exists());
    let first = SceneEvent::new(12_500_000, "marker", Source::Midi).with_control(Some("left-2"));
    log.append(&first).unwrap();
    log.append(&SceneEvent::new(13_000_000, "marker", Source::Menu))
        .unwrap();
    log.close().unwrap();
    assert_eq!(
        fs::read_to_string(folder.path().join("scene.ndjson")).unwrap(),
        "{\"control\":\"left-2\",\"source\":\"midi\",\"t\":12500000,\"type\":\"marker\"}\n\
         {\"source\":\"menu\",\"t\":13000000,\"type\":\"marker\"}\n"
    );
    assert_eq!(log.count(), 2);
}

#[test]
fn a_closed_log_lets_the_folder_be_renamed_and_goes_on_if_asked() {
    let library = tempdir().unwrap();
    let (before, after) = (library.path().join("a"), library.path().join("b"));
    fs::create_dir(&before).unwrap();
    let mut log = SceneEventLog::new(&before);
    let marker = SceneEvent::new(1, "marker", Source::Panel);
    log.append(&marker).unwrap();
    log.close().unwrap();
    log.append(&marker).unwrap();
    log.close().unwrap();
    fs::rename(&before, &after).unwrap();
    assert_eq!(lines(&after.join("scene.ndjson")).len(), 2);
}

#[test]
fn scene_events_have_the_design_shape() {
    let fade = SceneOutcome::Scene {
        id: "pantalla-pip".into(),
        transition: SceneTransition::fade(250),
    };
    let event = SceneEvent::scene(&fade, 30_100_000, Source::Midi, Some("pad-1-2"));
    assert_eq!(
        String::from_utf8(event.line()).unwrap(),
        "{\"control\":\"pad-1-2\",\"ms\":250,\"scene\":\"pantalla-pip\",\"source\":\"midi\",\"t\":30100000,\
         \"transition\":\"fade\",\"type\":\"scene\"}\n"
    );
    let cut = SceneOutcome::Scene {
        id: "camara".into(),
        transition: SceneTransition::CUT,
    };
    let event = SceneEvent::scene(&cut, 1, Source::Menu, None);
    assert!(!event.fields.contains_key("ms"));
    let pip = SceneOutcome::Pip {
        visible: true,
        corner: SceneCorner::BottomRight,
    };
    let event = SceneEvent::scene(&pip, 1, Source::Keyboard, None);
    assert_eq!(
        String::from_utf8(event.line()).unwrap(),
        "{\"corner\":\"bottomRight\",\"source\":\"keyboard\",\"t\":1,\"type\":\"pip\",\"visible\":true}\n"
    );
}

#[test]
fn a_field_never_replaces_the_common_ones() {
    let event = SceneEvent::new(5, "marker", Source::Menu)
        .with("t", 9_i64)
        .with("type", "otro")
        .with("on", true);
    assert_eq!(
        String::from_utf8(event.line()).unwrap(),
        "{\"on\":true,\"source\":\"menu\",\"t\":5,\"type\":\"marker\"}\n"
    );
}

#[test]
fn nothing_played_no_file() {
    let session = tempdir().unwrap();
    let mut log = MidiSessionLog::new(session.path());
    log.close().unwrap();
    assert!(!log.path().exists());
}

/// Only if a device was used and only the changes.
#[test]
fn only_the_changes_of_a_played_device() {
    let session = tempdir().unwrap();
    let mut log = MidiSessionLog::new(session.path());
    let message = |kind, channel, number, value| MidiMessage {
        key: MidiKey {
            kind,
            channel,
            number,
        },
        value,
    };
    let launchpad = "novation-launchpad-pro";
    let mut play = |message, t| {
        log.record(message, t, "Launchpad Pro", Some(launchpad))
            .unwrap()
    };
    assert!(play(message(MidiKind::Note, 0, 0x51, 127), 1_000));
    assert!(play(message(MidiKind::Note, 0, 0x51, 0), 1_200));
    assert!(play(message(MidiKind::Cc, 1, 7, 64), 2_000));
    // The same value again is not a change.
    assert!(!play(message(MidiKind::Cc, 1, 7, 64), 2_010));
    let bend = message(MidiKind::PitchBend, 0, 0, 8192);
    assert!(log.record(bend, 3_000, "DDJ-SB", None).unwrap());
    log.close().unwrap();
    assert_eq!(
        fs::read_to_string(log.path()).unwrap(),
        "{\"device\":\"Launchpad Pro\",\"profile\":\"novation-launchpad-pro\",\"t\":1000}\n\
         {\"ch\":1,\"k\":\"note\",\"n\":81,\"t\":1000,\"v\":127}\n\
         {\"ch\":1,\"k\":\"note\",\"n\":81,\"t\":1200,\"v\":0}\n\
         {\"ch\":2,\"k\":\"cc\",\"n\":7,\"t\":2000,\"v\":64}\n\
         {\"device\":\"DDJ-SB\",\"profile\":null,\"t\":3000}\n\
         {\"ch\":1,\"k\":\"pb\",\"n\":0,\"t\":3000,\"v\":8192}\n"
    );
    assert_eq!(log.count(), 4);
}

/// The clock (0xF8) and channel pressure (0xD0) never become a message, so they never reach the file.
#[test]
fn clock_and_channel_pressure_are_not_messages() {
    assert_eq!(MidiKind::from_status(0xF8), None);
    assert_eq!(MidiKind::from_status(0xD0), None);
    assert_eq!(MidiMessage::parse(&[0xF8]), None);
    assert_eq!(MidiMessage::parse(&[0x90, 0x80, 1]), None);
    let off = MidiMessage::parse(&[0x81, 0x0B, 0x40]).unwrap();
    assert_eq!((off.key.kind, off.key.channel), (MidiKind::Note, 1));
    assert_eq!((off.key.number, off.value), (0x0B, 0));
    let bend = MidiMessage::parse(&[0xE0, 0x00, 0x40]).unwrap();
    assert_eq!((bend.key.kind, bend.value), (MidiKind::PitchBend, 8192));
}
