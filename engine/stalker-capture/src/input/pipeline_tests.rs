//! The privacy of the log, with invented keys, apps and answers about the focus.

use super::super::keys::tests::{Spanish, raw};
use super::super::signal::HeldKeys;
use super::*;
use stalker_events::{InputEvent, InputEventKind, InputScreen, Platform, RecorderConfig};
use stalker_session::{ClipboardCapture, Uuid};
use tempfile::TempDir;

const SECOND: i64 = 1_000_000;
const CTRL: u16 = 0xA2;
const SHIFT: u16 = 0xA0;
const A: u16 = 0x41;
const B: u16 = 0x42;
const TAB: u16 = 0x09;

struct Bench {
    pipeline: Pipeline,
    log: Arc<EventLog>,
    _folder: TempDir,
}

impl Bench {
    /// Logs everything, in an ordinary field of an editor.
    fn new() -> Self {
        Self::with(KeyboardCapture::All)
    }

    fn with(keyboard: KeyboardCapture) -> Self {
        let settings = InputCaptureSettings {
            keyboard,
            clicks: true,
            scroll: true,
            cursor: true,
            clipboard: ClipboardCapture::Preview,
            excluded_bundle_ids: vec!["KeePass.exe".to_owned()],
        };
        let own_hotkeys = vec![HotKey {
            code: 0x39,
            mods: Modifiers::from_names(&["ctrl", "shift"]),
        }];
        let folder = tempfile::tempdir().unwrap();
        let recorder = Recorder::new(RecorderConfig {
            platform: Platform::Windows,
            session_id: Uuid::parse("F75AA72E-E8BD-4D30-A41C-247AA7027249").unwrap(),
            settings: settings.clone(),
            keyboard_layout: None,
            screens: vec![InputScreen::new("screen", [0.0, 0.0, 1000.0, 500.0], 1.0)],
            own_hotkeys: own_hotkeys.clone(),
        });
        let log = Arc::new(EventLog::create(folder.path(), recorder).unwrap());
        let config = PipelineConfig {
            settings,
            own_hotkeys,
            plane: Plane::default(),
            clicks: ClickCounter::new(500_000, 4.0, 4.0),
            keyboard: Keyboard::new(HeldKeys::default(), false),
        };
        let mut bench = Self {
            pipeline: Pipeline::new(Arc::clone(&log), config),
            log,
            _folder: folder,
        };
        bench.pipeline.focus_checked(0, Verdict::Plain);
        bench.pipeline.front(0, app("editor.exe"));
        bench
    }

    fn press(&mut self, t: i64, vk: u16, held: &[u16]) {
        self.pipeline.key(raw(t, vk, true, held), &Spanish, None);
    }

    fn release(&mut self, t: i64, vk: u16, held: &[u16]) {
        self.pipeline.key(raw(t, vk, false, held), &Spanish, None);
    }

    /// The log without its first line, which is the editor in front.
    fn finish(mut self, t: i64) -> Vec<InputEvent> {
        self.pipeline.advance(t + SECOND);
        self.log.stop(t, None).unwrap();
        let mut events = stalker_events::read(self.log.path()).unwrap().events;
        assert_eq!(events.remove(0).kind, InputEventKind::App);
        events
    }
}

fn app(executable: &str) -> FrontApp {
    FrontApp {
        process: executable.len() as u32,
        id: Some(executable.to_owned()),
        executable: Some(executable.to_owned()),
        name: Some(executable.to_owned()),
        ..FrontApp::default()
    }
}

fn text(content: &str) -> Snapshot {
    Snapshot {
        types: vec!["CF_UNICODETEXT".to_owned()],
        text: Some(content.to_owned()),
        files: Vec::new(),
    }
}

/// Each line in a word: the text or name of a key, the reason of a gap, or the type.
fn words(events: &[InputEvent]) -> Vec<String> {
    let word = |event: &InputEvent| {
        let phase = event.phase.clone().unwrap_or_default();
        match event.kind {
            InputEventKind::Key => {
                let key = event
                    .chars
                    .clone()
                    .or(event.key.clone())
                    .unwrap_or_default();
                format!("{key} {phase}")
            }
            InputEventKind::Gap => event.reason.clone().unwrap_or_default(),
            InputEventKind::App => event.bundle.clone().unwrap_or_default(),
            InputEventKind::Clipboard => event.op.clone().unwrap_or_default(),
            kind => format!("{kind:?}").to_lowercase(),
        }
    };
    events.iter().map(word).collect()
}

#[test]
fn text_leaves_only_after_the_focus_was_checked_again() {
    let mut bench = Bench::new();
    bench.press(SECOND, A, &[]);
    bench.pipeline.advance(SECOND + SETTLE);
    assert!(!bench.pipeline.is_empty());
    assert!(bench.pipeline.wants_focus_check());
    bench
        .pipeline
        .focus_checked(SECOND + SETTLE, Verdict::Plain);
    assert!(!bench.pipeline.wants_focus_check());
    bench.pipeline.advance(SECOND + SETTLE);
    assert!(bench.pipeline.is_empty());
    bench.release(SECOND + 100_000, A, &[]);
    assert_eq!(words(&bench.finish(2 * SECOND)), ["a down", "a up"]);
}

#[test]
fn a_password_field_is_a_gap_even_when_the_news_come_late() {
    let mut bench = Bench::new();
    bench.press(SECOND, TAB, &[]);
    bench.pipeline.advance(SECOND + SETTLE);
    bench.press(SECOND + 200_000, A, &[]);
    bench.release(SECOND + 230_000, A, &[]);
    bench.pipeline.moved(SECOND + 240_000, (5, 5), false, false);
    // Only now is it known that the field was a password's.
    bench.pipeline.focus_changed(SECOND + 50_000);
    bench
        .pipeline
        .focus_checked(SECOND + 250_000, Verdict::Password);
    bench.pipeline.advance(2 * SECOND);
    assert!(bench.pipeline.wants_focus_check());
    bench.press(2 * SECOND, B, &[]);
    bench.pipeline.focus_checked(3 * SECOND, Verdict::Plain);
    bench.release(3 * SECOND + 1, B, &[]);
    bench.press(3 * SECOND + 10, A, &[]);
    bench
        .pipeline
        .focus_checked(3 * SECOND + 20, Verdict::Plain);
    let events = bench.finish(5 * SECOND);
    assert_eq!(
        words(&events),
        ["Tab down", "secureInput", "editor.exe", "a down"]
    );
    assert_eq!(events[1].t, SECOND + 50_000);
    assert_eq!(events[1].until, Some(3 * SECOND));
}

#[test]
fn in_doubt_the_text_is_left_out_and_the_rest_stays() {
    for keyboard in [KeyboardCapture::All, KeyboardCapture::Shortcuts] {
        let mut bench = Bench::with(keyboard);
        bench.pipeline.focus_checked(10, Verdict::Unknown);
        bench.press(SECOND, A, &[]);
        bench.release(SECOND + 1, A, &[]);
        bench.press(SECOND + 2, 0x4B, &[CTRL]);
        bench.press(SECOND + 3, 0x0D, &[]);
        bench.pipeline.focus_checked(SECOND + 10, Verdict::Unknown);
        let events = bench.finish(2 * SECOND);
        let keys: Vec<_> = events
            .iter()
            .filter(|event| event.kind != InputEventKind::Mods)
            .map(|event| event.key.as_deref())
            .collect();
        assert_eq!(keys, [Some("k"), Some("Return")]);
    }
}

#[test]
fn without_an_answer_the_text_is_dropped_and_nothing_waits_forever() {
    let mut bench = Bench::new();
    bench.press(SECOND, A, &[]);
    bench.pipeline.moved(SECOND + 1, (5, 5), false, false);
    bench.pipeline.advance(SECOND + 599_999);
    assert!(!bench.pipeline.is_empty());
    bench.pipeline.advance(SECOND + 600_000);
    assert!(bench.pipeline.is_empty());
    assert_eq!(words(&bench.finish(2 * SECOND)), ["move"]);
}

#[test]
fn an_excluded_app_hides_its_keys_and_their_releases() {
    let mut bench = Bench::new();
    // The key arrives first, although the app was already in front.
    bench.press(SECOND + 10, A, &[]);
    bench.pipeline.front(SECOND, app("keepass.exe"));
    bench.pipeline.focus_checked(SECOND + 20, Verdict::Plain);
    bench.pipeline.advance(SECOND + SETTLE + 10);
    bench.press(2 * SECOND, 0x4B, &[CTRL]);
    bench.pipeline.front(3 * SECOND, app("editor.exe"));
    bench.release(3 * SECOND + 10, 0x4B, &[]);
    bench.pipeline.moved(3 * SECOND + 20, (5, 5), false, false);
    let events = bench.finish(4 * SECOND);
    let seen: Vec<_> = words(&events)
        .into_iter()
        .filter(|word| word != "mods")
        .collect();
    assert_eq!(seen, ["excludedApp", "editor.exe", "move"]);
    assert_eq!(events[0].t, SECOND);
}

#[test]
fn a_packaged_app_is_excluded_by_its_executable_too() {
    let mut bench = Bench::new();
    let packaged = FrontApp {
        id: Some("Alguien.KeePass_abc!App".to_owned()),
        ..app("KeePass.exe")
    };
    bench.pipeline.front(SECOND, packaged);
    bench.press(SECOND + 10, 0x0D, &[]);
    assert_eq!(words(&bench.finish(2 * SECOND)), ["excludedApp"]);
}

#[test]
fn what_was_copied_out_of_sight_is_not_read_when_pasted() {
    let mut bench = Bench::new();
    bench.pipeline.front(SECOND, app("keepass.exe"));
    bench.pipeline.clipboard_changed(SECOND + 10);
    bench.pipeline.front(2 * SECOND, app("editor.exe"));
    bench.press(2 * SECOND + 10, 0x56, &[CTRL]);
    assert_eq!(
        bench.pipeline.advance(3 * SECOND),
        Requests::default(),
        "nadie debe leer ese portapapeles"
    );
    // Something copied in sight is read again.
    bench.pipeline.clipboard_changed(3 * SECOND);
    let requests = bench.pipeline.advance(4 * SECOND);
    assert_eq!(requests.clipboard, [(3 * SECOND, false)]);
    bench
        .pipeline
        .clipboard_read(3 * SECOND, false, &text("hola"));
    let events = bench.finish(5 * SECOND);
    let clips: Vec<_> = events
        .iter()
        .filter(|event| event.kind == InputEventKind::Clipboard)
        .collect();
    assert_eq!(clips.len(), 2);
    assert_eq!(clips[0].op.as_deref(), Some("paste"));
    assert_eq!(clips[0].redacted.as_deref(), Some("concealed"));
    assert_eq!(clips[1].preview.as_deref(), Some("hola"));
}

#[test]
fn a_clipboard_read_too_late_is_dropped() {
    let mut bench = Bench::new();
    bench.pipeline.clipboard_changed(SECOND);
    assert_eq!(bench.pipeline.advance(2 * SECOND).clipboard.len(), 1);
    bench.pipeline.front(2 * SECOND, app("keepass.exe"));
    bench.pipeline.advance(3 * SECOND);
    bench.pipeline.clipboard_read(SECOND, false, &text("hola"));
    assert_eq!(words(&bench.finish(4 * SECOND)), ["excludedApp"]);
}

#[test]
fn stalkers_own_shortcut_leaves_no_key_behind() {
    let mut bench = Bench::new();
    bench.press(SECOND, 0x39, &[CTRL, SHIFT]);
    // Ctrl and Shift go first: the 9 alone would look like text.
    bench.release(SECOND + 10, 0x39, &[]);
    let events = bench.finish(2 * SECOND);
    assert!(
        events
            .iter()
            .all(|event| event.kind == InputEventKind::Mods)
    );
}

#[test]
fn an_app_of_the_administrator_and_a_credentials_window_are_gaps() {
    let mut bench = Bench::new();
    let elevated = FrontApp {
        elevated: true,
        ..app("regedit.exe")
    };
    let credentials = FrontApp {
        asks_credentials: true,
        ..app("credentialuibroker.exe")
    };
    bench.pipeline.front(SECOND, elevated);
    bench.pipeline.advance(SECOND + SETTLE);
    assert!(bench.pipeline.is_blind());
    bench.pipeline.front(2 * SECOND, credentials);
    bench.pipeline.advance(2 * SECOND + SETTLE);
    assert!(!bench.pipeline.is_blind());
    bench.pipeline.front(3 * SECOND, app("editor.exe"));
    let events = bench.finish(4 * SECOND);
    assert_eq!(words(&events), ["elevatedApp", "secureInput", "editor.exe"]);
    assert_eq!(events[0].until, Some(2 * SECOND));
    assert_eq!(events[1].until, Some(3 * SECOND));
}

#[test]
fn another_desktop_is_a_gap_and_lost_hooks_a_mark() {
    let mut bench = Bench::new();
    bench.pipeline.desktop(SECOND, true);
    bench.pipeline.desktop(SECOND + 10, true);
    bench.pipeline.desktop(2 * SECOND, false);
    bench.pipeline.hooks_lost(3 * SECOND);
    let events = bench.finish(4 * SECOND);
    assert_eq!(words(&events), ["secureInput", "editor.exe", "tapDisabled"]);
    assert_eq!(events[0].until, Some(2 * SECOND));
}

#[test]
fn clicks_are_counted_and_nothing_after_the_end_stays() {
    let mut bench = Bench::new();
    for t in [SECOND, SECOND + 200_000] {
        for down in [true, false] {
            bench.pipeline.button(
                t,
                (MouseButton::Left, down),
                (100, 50),
                false,
                Modifiers::NONE,
            );
        }
    }
    bench
        .pipeline
        .wheel(2 * SECOND, (120, false), (100, 50), false);
    bench
        .pipeline
        .moved(3 * SECOND + 1, (300, 50), false, false);
    bench.pipeline.cut(3 * SECOND);
    let events = bench.finish(3 * SECOND);
    let clicks: Vec<_> = events.iter().filter_map(|event| event.clicks).collect();
    assert_eq!(clicks, [1, 1, 2, 2]);
    assert_eq!(words(&events).last().map(String::as_str), Some("scroll"));
    assert_eq!(events[0].n.map(|n| n.map(|side| side.0)), Some([0.1, 0.1]));
}

#[test]
fn a_window_that_moves_takes_its_coordinates_along() {
    let mut bench = Bench::new();
    let bounds = PixelRect::new(100, 100, 200, 100);
    bench
        .pipeline
        .screen_moved(SECOND, "screen".to_owned(), bounds);
    bench.pipeline.moved(SECOND + 1, (150, 150), false, false);
    let events = bench.finish(2 * SECOND);
    assert_eq!(words(&events), ["canvas", "move"]);
    assert_eq!(events[1].n.map(|n| n.map(|side| side.0)), Some([0.25, 0.5]));
}
