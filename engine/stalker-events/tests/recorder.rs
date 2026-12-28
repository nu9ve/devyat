//! The recorder with a synthetic clock: levels, gaps, order, the clipboard's gestures and the trimmed click.
//! `InputEventRecorder.swift` has no tests of its own; these state its rules.

use stalker_events::*;
use stalker_session::{ClipboardCapture, InputCaptureSettings, KeyboardCapture, Real, Uuid};
use std::fs;

const SECOND: i64 = 1_000_000;
const SESSION: &str = "F75AA72E-E8BD-4D30-A41C-247AA7027249";

fn settings() -> InputCaptureSettings {
    InputCaptureSettings {
        keyboard: KeyboardCapture::All,
        clicks: true,
        scroll: true,
        cursor: true,
        clipboard: ClipboardCapture::Preview,
        excluded_bundle_ids: vec!["KeePass.exe".into()],
    }
}

fn recorder(change: impl FnOnce(&mut InputCaptureSettings)) -> Recorder {
    let mut settings = settings();
    change(&mut settings);
    Recorder::new(RecorderConfig {
        platform: Platform::Windows,
        session_id: Uuid::parse(SESSION).unwrap(),
        settings,
        keyboard_layout: None,
        screens: vec![InputScreen::new("screen", [0.0, 0.0, 1000.0, 500.0], 1.0)],
        own_hotkeys: vec![HotKey {
            code: 0x39,
            mods: mods(&["ctrl", "shift"]),
        }],
    })
}

fn mods(names: &[&str]) -> Modifiers {
    Modifiers::from_names(names)
}

fn press<'a>(code: i64, chars: &'a str, held: &[&str]) -> KeyInput<'a> {
    KeyInput {
        code,
        mods: mods(held),
        chars: Some(chars),
        ..KeyInput::default()
    }
}

fn at(x: f64, y: f64) -> Pointer {
    Pointer {
        x,
        y,
        on_own_window: false,
    }
}

fn text(content: &str) -> Snapshot {
    Snapshot {
        types: vec!["CF_UNICODETEXT".into()],
        text: Some(content.into()),
        files: Vec::new(),
    }
}

/// `type` of each line, with the `op` of the clipboard's.
fn kinds(events: &[InputEvent]) -> Vec<String> {
    events
        .iter()
        .map(|event| {
            let line = serde_json::to_value(event).unwrap();
            let kind = line["type"].as_str().unwrap().to_owned();
            event
                .op
                .as_ref()
                .map_or(kind.clone(), |op| format!("{kind} {op}"))
        })
        .collect()
}

#[test]
fn keys_have_the_contracts_names_and_only_text_has_characters() {
    let mut recorder = recorder(|_| {});
    recorder.key_down(10, &press(0x4B, "k", &[]));
    recorder.key_down(20, &press(0x4B, "\u{b}", &["ctrl"]));
    recorder.key_down(30, &press(0x0D, "\r", &[]));
    recorder.key_down(40, &press(0x20, " ", &[]));
    let enter = KeyInput {
        extended: true,
        ..press(0x0D, "\r", &[])
    };
    recorder.key_up(50, &enter);
    recorder.key_down(60, &press(0xE2, "<", &[]));
    let euro = KeyInput {
        mods: windows::modifiers(true, |vk| vk == 0xA2 || vk == 0xA5),
        ..press(0x45, "€", &[])
    };
    recorder.key_down(70, &euro);
    let events = recorder.stop(SECOND, None);
    let read: Vec<_> = events
        .iter()
        .map(|event| (event.key.as_deref().unwrap(), event.chars.as_deref()))
        .collect();
    assert_eq!(
        read,
        [
            ("k", Some("k")),
            ("k", None),
            ("Return", None),
            ("Space", Some(" ")),
            ("Enter", None),
            ("key226", Some("<")),
            ("e", Some("€")),
        ]
    );
    let line = String::from_utf8(encode_event(&events[1]).unwrap()).unwrap();
    assert_eq!(
        line,
        "{\"t\":20,\"type\":\"key\",\"phase\":\"down\",\"code\":75,\"key\":\"k\",\"mods\":[\"ctrl\"],\"repeat\":false}\n"
    );
    assert_eq!(events[6].mods.as_deref(), Some(&["opt".to_owned()][..]));
}

#[test]
fn the_shortcuts_level_never_says_which_text_key_it_was() {
    let mut recorder = recorder(|settings| settings.keyboard = KeyboardCapture::Shortcuts);
    assert!(!recorder.wants_text());
    recorder.key_down(10, &press(0x4B, "k", &["shift"]));
    recorder.key_up(20, &press(0x4B, "", &[]));
    let at_sign = KeyInput {
        mods: windows::modifiers(true, |vk| vk == 0xA2 || vk == 0xA5),
        ..press(0x32, "@", &[])
    };
    recorder.key_down(30, &at_sign);
    recorder.key_down(40, &press(0x60, "", &["opt"]));
    recorder.key_down(50, &press(0x4B, "", &["ctrl"]));
    recorder.key_down(60, &press(0x46, "", &["opt"]));
    recorder.key_down(70, &press(0x25, "", &[]));
    let events = recorder.stop(SECOND, None);
    assert_eq!(
        kinds(&events),
        ["typing", "typing", "typing", "key", "key", "key"]
    );
    for typing in &events[..3] {
        assert_eq!(*typing, InputEvent::new(typing.t, InputEventKind::Typing));
    }
}

#[test]
fn modifiers_are_snapshots_anchored_to_the_pointer() {
    let mut recorder = recorder(|settings| settings.keyboard = KeyboardCapture::Shortcuts);
    let hold = |code, held: &[&str]| KeyInput {
        pointer: Some([400.0, 300.0]),
        ..press(code, "", held)
    };
    recorder.key_down(10, &hold(0xA2, &["ctrl"]));
    recorder.key_down(20, &hold(0xA2, &["ctrl"]));
    recorder.key_down(30, &hold(0xA4, &["ctrl", "opt"]));
    recorder.key_up(40, &hold(0xA2, &["opt"]));
    let events = recorder.stop(SECOND, None);
    assert_eq!(kinds(&events), ["mods", "mods", "mods"]);
    let line = String::from_utf8(encode_event(&events[1]).unwrap()).unwrap();
    assert_eq!(
        line,
        "{\"t\":30,\"type\":\"mods\",\"phase\":\"down\",\"code\":164,\"key\":\"opt\",\"mods\":[\"ctrl\",\"opt\"],\"pt\":[400,300],\"n\":[0.4,0.6],\"track\":\"screen\"}\n"
    );
    assert_eq!(events[2].phase.as_deref(), Some("up"));
}

#[test]
fn stalkers_shortcut_and_windows_are_left_out() {
    let mut recorder = recorder(|_| {});
    recorder.key_down(10, &press(0x39, "", &["ctrl", "shift"]));
    recorder.key_down(20, &press(0x39, "", &["ctrl"]));
    let own = Pointer {
        on_own_window: true,
        ..at(5.0, 5.0)
    };
    recorder.mouse_down(30, MouseButton::Left, 1, Modifiers::NONE, own);
    recorder.scrolled(40, 0.0, 48.0, own);
    recorder.mouse_moved(50, own, true);
    recorder.mouse_moved(60, own, false);
    let events = recorder.stop(SECOND, None);
    assert_eq!(kinds(&events), ["key", "move"]);
    assert_eq!(events[0].t, 20);
}

#[test]
fn moves_are_capped_and_scroll_is_added_up() {
    let mut recorder = recorder(|_| {});
    recorder.mouse_moved(0, at(10.0, 10.0), false);
    recorder.mouse_moved(10_000, at(50.0, 10.0), false);
    recorder.mouse_moved(20_000, at(10.5, 10.5), false);
    recorder.mouse_moved(30_000, at(12.04, 10.0), true);
    recorder.scrolled(40_000, 0.0, 48.0, at(1.0, 1.0));
    recorder.scrolled(60_000, 0.0, 48.0, at(1.0, 1.0));
    recorder.scrolled(95_000, -48.0, 0.0, at(1.0, 1.0));
    recorder.scrolled(100_000, 0.0, 1.0, at(2000.0, 1.0));
    recorder.mouse_down(
        110_000,
        MouseButton::Right,
        2,
        mods(&["ctrl"]),
        at(500.0, 250.0),
    );
    let events = recorder.stop(SECOND, None);
    assert_eq!(
        kinds(&events),
        ["move", "move", "scroll", "scroll", "mouse"]
    );
    assert_eq!(events[1].drag, Some(true));
    assert_eq!(events[1].pt, Some([Real(12.0), Real(10.0)]));
    let (dx, dy) = (events[2].dx, events[2].dy);
    assert_eq!((dx, dy), (Some(Real(-48.0)), Some(Real(96.0))));
    // Outside every recorded screen there is a place but no track.
    assert_eq!((events[3].n, &events[3].track), (None, &None));
    assert_eq!(events[4].n, Some([Real(0.5), Real(0.5)]));
    assert_eq!(events[4].clicks, Some(2));
}

#[test]
fn an_excluded_app_and_a_password_field_leave_a_gap_and_nothing_else() {
    let mut recorder = recorder(|_| {});
    recorder.app_activated(0, Some("code.exe"), None, Some("Code"), Some(7));
    recorder.app_activated(SECOND, Some("keepass.exe"), None, None, None);
    assert!(!recorder.wants_text() && !recorder.wants_clipboard());
    recorder.key_down(SECOND + 1, &press(0x4B, "k", &[]));
    recorder.clipboard_changed(SECOND + 2, &text("secreto"));
    recorder.app_activated(2 * SECOND, Some("chrome.exe"), None, None, None);
    recorder.gap_begin(3 * SECOND, GapReason::SecureInput);
    recorder.key_down(3 * SECOND + 1, &press(0x4B, "k", &[]));
    // An activation inside a password field shows up when it ends.
    recorder.app_activated(3 * SECOND + 2, Some("code.exe"), None, None, None);
    recorder.gap_end(4 * SECOND, GapReason::SecureInput);
    recorder.tap_disabled(5 * SECOND);
    recorder.gap_begin(6 * SECOND, GapReason::ElevatedApp);
    let events = recorder.stop(7 * SECOND, None);
    let read: Vec<_> = events
        .iter()
        .map(|event| {
            let what = event.bundle.as_deref().or(event.reason.as_deref());
            (event.t / SECOND, what.unwrap(), event.until)
        })
        .collect();
    assert_eq!(
        read,
        [
            (0, "code.exe", None),
            (1, "excludedApp", Some(2 * SECOND)),
            (2, "chrome.exe", None),
            (3, "secureInput", Some(4 * SECOND)),
            (4, "code.exe", None),
            (5, "tapDisabled", Some(5 * SECOND)),
            (6, "elevatedApp", Some(7 * SECOND)),
        ]
    );
}

/// The lines carry the AppUserModelID of a packaged app; the exclusions know its executable.
#[test]
fn a_packaged_app_is_excluded_by_its_executable() {
    let mut recorder = recorder(|_| {});
    let (id, executable) = (Some("KeePass_1a2b!App"), Some("keepass.exe"));
    recorder.app_activated(0, id, executable, None, None);
    assert!(!recorder.wants_text());
    recorder.app_activated(SECOND, None, executable, None, None);
    assert!(!recorder.wants_text());
    recorder.app_activated(2 * SECOND, None, None, None, None);
    assert!(recorder.wants_text());
    assert_eq!(kinds(&recorder.stop(3 * SECOND, None)), ["gap"]);
}

#[test]
fn a_copy_has_the_time_of_its_key_and_a_change_without_one_is_approximate() {
    let mut recorder = recorder(|settings| settings.keyboard = KeyboardCapture::Off);
    let (copy, paste) = (press(0x43, "", &["ctrl"]), press(0x56, "", &["ctrl"]));
    // Pasted before anything was copied: it was there before recording.
    assert_eq!(recorder.key_down(10, &paste), Some(ClipboardOp::Paste));
    recorder.clipboard_pasted(10, &text("antes"));
    assert_eq!(recorder.key_down(SECOND, &copy), Some(ClipboardOp::Copy));
    recorder.clipboard_changed(SECOND + 90_000, &text("uno"));
    // The same copy announced twice.
    recorder.clipboard_changed(SECOND + 120_000, &text("uno"));
    let held = KeyInput {
        repeat: true,
        ..paste
    };
    assert_eq!(recorder.key_down(2 * SECOND, &held), None);
    recorder.key_down(2 * SECOND, &paste);
    recorder.clipboard_pasted(2 * SECOND, &text("uno"));
    // Nothing was selected: the change much later is another one.
    recorder.key_down(3 * SECOND, &copy);
    recorder.clipboard_changed(6 * SECOND, &text("dos"));
    let events = recorder.stop(7 * SECOND, None);
    let read: Vec<_> = events
        .iter()
        .map(|event| {
            (
                event.t,
                event.op.as_deref().unwrap(),
                event.clip,
                event.approx,
            )
        })
        .collect();
    assert_eq!(
        read,
        [
            (10, "paste", Some(1), None),
            (SECOND, "copy", Some(2), None),
            (2 * SECOND, "paste", Some(2), None),
            (6 * SECOND, "change", Some(3), Some(true)),
        ]
    );
}

#[test]
fn lines_leave_in_order_and_never_past_an_open_gap() {
    let mut recorder = recorder(|_| {});
    recorder.key_down(2 * SECOND, &press(0x4B, "k", &[]));
    recorder.key_down(SECOND, &press(0x4A, "j", &[]));
    assert!(recorder.take(2 * SECOND).is_empty());
    let times = |events: Vec<InputEvent>| events.iter().map(|event| event.t).collect::<Vec<_>>();
    assert_eq!(times(recorder.take(3 * SECOND)), [SECOND]);
    recorder.gap_begin(4 * SECOND, GapReason::SecureInput);
    recorder.update_screen(5 * SECOND, "screen", [10.0, 0.0, 1000.0, 500.0]);
    assert_eq!(times(recorder.take(9 * SECOND)), [2 * SECOND]);
    recorder.gap_end(9 * SECOND, GapReason::SecureInput);
    let last = recorder.stop(10 * SECOND, None);
    assert_eq!(kinds(&last), ["gap", "canvas"]);
    assert_eq!(last[0].t, 4 * SECOND);
    assert!(recorder.stop(11 * SECOND, None).is_empty());
}

#[test]
fn the_click_that_stops_is_trimmed() {
    let icon = Some([900.0, 480.0, 24.0, 24.0]);
    let mut recorder = recorder(|_| {});
    recorder.mouse_down(
        SECOND,
        MouseButton::Left,
        1,
        Modifiers::NONE,
        at(905.0, 490.0),
    );
    recorder.mouse_moved(4 * SECOND, at(100.0, 100.0), false);
    recorder.mouse_moved(5 * SECOND, at(895.0, 475.0), false);
    recorder.mouse_down(
        5 * SECOND + 1,
        MouseButton::Left,
        1,
        Modifiers::NONE,
        at(905.0, 490.0),
    );
    // Windows brings the taskbar to the front between the press and the release.
    recorder.app_activated(5 * SECOND + 2, Some("explorer.exe"), None, None, None);
    recorder.mouse_up(
        5 * SECOND + 3,
        MouseButton::Left,
        1,
        Modifiers::NONE,
        at(905.0, 490.0),
    );
    let events = recorder.stop(6 * SECOND, icon);
    assert_eq!(kinds(&events), ["mouse", "move", "app"]);
}

#[test]
fn the_file_has_its_header_ordered_lines_and_their_count() {
    let session = tempfile::tempdir().unwrap();
    let log = EventLog::create(session.path(), recorder(|_| {})).unwrap();
    log.with(|recorder| recorder.app_activated(0, Some("code.exe"), None, None, None));
    log.with(|recorder| recorder.key_down(3 * SECOND, &press(0x4B, "k", &[])));
    log.flush(5 * SECOND).unwrap();
    // Later than the hold-back window: clamped, so the file stays in order.
    log.with(|recorder| recorder.key_down(2 * SECOND, &press(0x4A, "j", &[])));
    let summary = log.stop(6 * SECOND, None).unwrap();
    assert_eq!(summary.count, 3);
    assert_eq!(summary.relative_path, "events.ndjson");
    assert_eq!(summary.problem, None);
    assert_eq!(log.stop(7 * SECOND, None), None);

    let written = fs::read_to_string(log.path()).unwrap();
    assert!(written.starts_with(&format!(
        "{{\"type\":\"header\",\"schema\":\"stalker-events/1\",\"timescale\":1000000,\"clock\":\"qpc\",\"sessionID\":\"{SESSION}\",\"keyboard\":\"all\",\"mouse\":true,\"clicks\":true,\"scroll\":true,\"cursor\":true,\"clipboard\":\"preview\",\"screens\":[{{\"track\":\"screen\",\"rect\":[0,0,1000,500],\"scale\":1}}],\"ordered\":true}}\n"
    )));
    let contents = read(log.path()).unwrap();
    assert_eq!(contents.header.platform(), Platform::Windows);
    let times: Vec<_> = contents.events.iter().map(|event| event.t).collect();
    assert_eq!(times, [0, 3 * SECOND, 3 * SECOND]);
}

#[test]
fn a_cut_last_line_is_skipped_and_a_header_is_required() {
    let header = InputEventsHeader::new(
        Platform::Mac,
        Uuid::random().unwrap(),
        &settings(),
        Some("com.apple.keylayout.Spanish".into()),
        vec![InputScreen::new("screen", [0.0, 0.0, 1512.0, 982.0], 2.0)],
    );
    let event = InputEvent::new(10, InputEventKind::Typing);
    let line = encode_event(&event).unwrap();
    let mut bytes = encode_header(&header).unwrap();
    bytes.extend(&line);
    bytes.extend(b"{\"t\":");
    let contents = parse(&bytes).unwrap();
    assert_eq!(contents.header, header);
    assert_eq!(contents.events, [event]);
    assert_eq!(contents.skipped_lines, 1);
    assert_eq!(parse(&line).unwrap_err().code, code::INVALID_EVENTS);
    assert_eq!(parse(b"").unwrap_err().code, code::INVALID_EVENTS);
    let mods = ["cmd", "ctrl", "opt", "shift"];
    assert_eq!(combo(&mods, "ArrowUp"), "⌃⌥⇧⌘↑");
}

#[test]
fn clicks_are_counted_with_the_persons_limits() {
    let mut clicks = ClickCounter::new(500_000, 4.0, 4.0);
    let mut press = |t, x| clicks.press(t, MouseButton::Left, x, 10.0);
    assert_eq!(press(0, 10.0), 1);
    assert_eq!(press(200_000, 11.0), 2);
    assert_eq!(press(400_000, 11.0), 3);
    assert_eq!(press(600_000, 20.0), 1);
    assert_eq!(press(1_200_000, 20.0), 1);
    assert_eq!(clicks.release(MouseButton::Left), 1);
    assert_eq!(clicks.press(1_300_000, MouseButton::Right, 20.0, 10.0), 1);
}

#[test]
fn the_wheel_has_the_macs_signs() {
    assert_eq!(windows::wheel(120, false), [0.0, 48.0]);
    assert_eq!(windows::wheel(-240, true), [96.0, 0.0]);
}
