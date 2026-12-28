//! The derivation of highlights: the cases of CoreTests.swift, and Windows' shortcuts.

use stalker_events::InputEventKind::{App, Clipboard, Gap, Key, Mouse, Typing};
use stalker_events::*;
use stalker_session::{MediaTime, Real};
use std::fs;

fn key(t: i64, key: &str, code: i64, chars: Option<&str>, mods: &[&str]) -> InputEvent {
    let mut event = InputEvent::new(t, Key);
    event.phase = Some("down".into());
    event.key = Some(key.into());
    event.code = Some(code);
    event.chars = chars.map(Into::into);
    event.mods = Some(mods.iter().map(|name| (*name).to_owned()).collect());
    event.repeat = Some(false);
    event
}

fn click(t: i64, x: f64, y: f64) -> InputEvent {
    let mut event = InputEvent::new(t, Mouse);
    event.phase = Some("down".into());
    event.button = Some("left".into());
    event.pt = Some([Real(x), Real(y)]);
    event
}

fn app(t: i64, bundle: &str, name: Option<&str>) -> InputEvent {
    let mut event = InputEvent::new(t, App);
    event.bundle = Some(bundle.into());
    event.name = name.map(Into::into);
    event
}

fn mac(events: &[InputEvent], end: Option<i64>) -> InputHighlights {
    derive(events, end, &Rules::new(Platform::Mac))
}

#[test]
fn runs_never_cross_app_or_privacy_boundaries() {
    for boundary in [App, Gap] {
        let mut split = InputEvent::new(40, boundary);
        split.bundle = Some("new.app".into());
        split.until = Some(45);
        split.reason = Some("secureInput".into());
        let events = [
            key(0, "a", 0, Some("a"), &[]),
            key(10, "ArrowDown", 125, None, &[]),
            click(20, 10.0, 10.0),
            click(30, 10.0, 10.0),
            split,
            key(50, "b", 0, Some("b"), &[]),
            key(60, "ArrowDown", 125, None, &[]),
            click(70, 10.0, 10.0),
        ];
        let highlights = mac(&events, None);
        let texts: Vec<_> = highlights
            .typing_runs
            .iter()
            .map(|run| run.text.as_deref())
            .collect();
        assert_eq!(texts, [Some("a"), Some("b")]);
        assert!(highlights.key_sequences.is_empty());
        assert!(highlights.click_bursts.is_empty());
    }
}

#[test]
fn finds_commands_shortcuts_navigation_and_clicks() {
    let mut events = vec![app(0, "com.apple.Terminal", Some("Terminal"))];
    // "git statsu" ⌫⌫ "us" ⏎ → submitted command "git status"
    let mut t = 1_000_000;
    let mut add = |name: &str, code: i64, chars: Option<&str>| {
        events.push(key(t, name, code, chars, &[]));
        t += 100_000;
    };
    for character in "git statsu".chars() {
        let text = character.to_string();
        add(&text, 1, Some(&text));
    }
    add("Backspace", 51, None);
    add("Backspace", 51, None);
    add("u", 1, Some("u"));
    add("s", 1, Some("s"));
    add("Return", 36, None);
    events.push(key(5_000_000, "p", 35, Some("p"), &["shift", "cmd"]));
    let mut repeated = key(5_000_100, "p", 35, None, &["shift", "cmd"]);
    repeated.repeat = Some(true);
    events.push(repeated);
    let arrows = ["ArrowDown", "ArrowDown", "ArrowDown", "Return"];
    for (index, arrow) in arrows.into_iter().enumerate() {
        events.push(key(
            7_000_000 + index as i64 * 300_000,
            arrow,
            125,
            None,
            &[],
        ));
    }
    for index in 0..3 {
        let mut click = click(10_000_000 + index * 200_000, 100.0 + index as f64, 100.0);
        click.n = Some([Real(0.1), Real(0.1)]);
        click.track = Some("screen".into());
        events.push(click);
    }
    let mut command_click = click(12_000_000, 500.0, 500.0);
    command_click.mods = Some(vec!["cmd".into()]);
    events.push(command_click);
    let mut gap = InputEvent::new(13_000_000, Gap);
    gap.until = Some(14_000_000);
    gap.reason = Some("secureInput".into());
    events.push(gap);

    let highlights = mac(&events, Some(20_000_000));
    let run = &highlights.typing_runs[0];
    assert_eq!(run.text.as_deref(), Some("git status"));
    assert!(run.submitted);
    assert_eq!(run.app.as_deref(), Some("com.apple.Terminal"));
    assert_eq!(run.keystrokes, 14);
    assert_eq!(highlights.shortcuts.len(), 1);
    assert_eq!(highlights.shortcuts[0].combo, "⇧⌘P");
    assert_eq!(highlights.key_sequences[0].symbols, "↓ ↓ ↓ ⏎");
    assert_eq!(highlights.click_bursts[0].count, 3);
    assert_eq!(highlights.modified_clicks[0].combo, "⌘+clic");
    let terminal = AppRange {
        start: 0,
        end: 20_000_000,
        bundle: "com.apple.Terminal".into(),
        name: Some("Terminal".into()),
    };
    assert_eq!(highlights.apps, [terminal]);
    let secure = stalker_events::Gap {
        start: 13_000_000,
        end: 14_000_000,
        reason: "secureInput".into(),
    };
    assert_eq!(highlights.gaps, [secure]);
}

#[test]
fn the_shortcuts_level_keeps_the_rhythm_without_content() {
    let events: Vec<_> = (0..4)
        .map(|index| InputEvent::new(index * 150_000, Typing))
        .collect();
    let highlights = mac(&events, None);
    let run = &highlights.typing_runs[0];
    assert_eq!(
        (run.keystrokes, &run.text, run.submitted),
        (4, &None, false)
    );
}

#[test]
fn a_triple_copy_is_one_item_and_every_paste_is_linked_to_what_was_copied() {
    let clip = |t, op: &str, id, files: &[&str]| {
        let mut event = InputEvent::new(t, Clipboard);
        event.op = Some(op.into());
        event.clip = Some(id);
        let kind = if files.is_empty() { "text" } else { "files" };
        event.kinds = Some(vec![kind.into()]);
        let file = |name: &&str| ClipboardFile {
            name: (*name).into(),
            ext: name.rsplit_once('.').map(|(_, ext)| ext.into()),
            dir: None,
        };
        event.files = Some(files.iter().map(file).collect());
        event
    };
    let events = [
        app(0, "com.apple.finder", None),
        clip(1_000_000, "copy", 1, &["demo.mov"]),
        clip(1_300_000, "copy", 1, &["demo.mov"]),
        clip(1_600_000, "copy", 1, &["demo.mov"]),
        clip(5_000_000, "paste", 1, &[]),
        clip(9_000_000, "paste", 1, &[]),
        clip(12_000_000, "change", 2, &[]),
        clip(15_000_000, "paste", 7, &[]),
    ];
    let items = mac(&events, None).clipboard;
    assert_eq!(items.len(), 3);
    assert_eq!(items[0].repeats, 3);
    assert_eq!(items[0].files.as_ref().unwrap()[0].name, "demo.mov");
    let pastes: Vec<_> = items[0].pastes.iter().map(|paste| paste.t).collect();
    assert_eq!(pastes, [5_000_000, 9_000_000]);
    assert_eq!(items[0].app.as_deref(), Some("com.apple.finder"));
    assert_eq!(items[1].op, "change");
    assert!(items[1].pastes.is_empty());
    assert_eq!((items[2].op.as_str(), items[2].clip), ("existing", 7));
    assert_eq!(items[2].pastes.len(), 1);
}

#[test]
fn windows_shortcuts_use_its_keys_and_leave_alt_gr_as_text() {
    let events = [
        key(0, "p", 0x50, None, &["ctrl", "shift"]),
        key(10, "Tab", 0x09, None, &["opt"]),
        key(20, "e", 0x45, None, &["cmd"]),
        key(30, "Insert", 0x2D, None, &["shift"]),
        // AltGr+E types; VK 0x24 is Home, though 36 is the Mac's Return.
        key(40, "e", 0x45, Some("€"), &["opt"]),
        key(50, "Home", 0x24, None, &[]),
        key(60, "End", 0x23, None, &[]),
        // Alt+0241 on the numeric pad types ñ.
        key(900_000, "0", 0x60, None, &["opt"]),
    ];
    let highlights = derive(&events, None, &Rules::new(Platform::Windows));
    let combos: Vec<_> = highlights
        .shortcuts
        .iter()
        .map(|shortcut| shortcut.combo.as_str())
        .collect();
    assert_eq!(combos, ["⌃⇧P", "⌥⇥", "⌘E", "⇧Insert"]);
    assert_eq!(highlights.typing_runs[0].text.as_deref(), Some("€"));
    assert_eq!(highlights.key_sequences[0].symbols, "↖ ↘");
}

#[test]
fn the_file_is_derived_with_the_rules_of_the_log_that_wrote_it() {
    let folder = tempfile::tempdir().unwrap();
    let (log, output) = (
        folder.path().join("events.ndjson"),
        folder.path().join("highlights.json"),
    );
    let header = r#"{"type":"header","schema":"stalker-events/1","timescale":1000000,"clock":"qpc","sessionID":"F75AA72E-E8BD-4D30-A41C-247AA7027249","keyboard":"shortcuts","mouse":false,"screens":[]}"#;
    let mut bytes = format!("{header}\n").into_bytes();
    for event in [
        app(0, "code.exe", None),
        key(10, "Tab", 0x09, None, &["opt"]),
    ] {
        bytes.extend(encode_event(&event).unwrap());
    }
    bytes.extend(b"{\"t\":");
    fs::write(&log, bytes).unwrap();

    let derived = write_highlights(&log, &output, Some(MediaTime::new(25_000_000, 10_000_000)));
    let expected = Derived {
        events: 2,
        skipped_lines: 1,
    };
    assert_eq!(derived.unwrap(), expected);
    let text = fs::read_to_string(&output).unwrap();
    assert!(text.starts_with("{\n  \"apps\" : [\n    {\n      \"bundle\" : \"code.exe\","));
    let highlights: InputHighlights = serde_json::from_str(&text).unwrap();
    assert_eq!(highlights.apps[0].end, 2_500_000);
    assert_eq!(highlights.shortcuts[0].combo, "⌥⇥");
}
