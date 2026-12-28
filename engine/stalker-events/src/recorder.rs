use crate::keys::has_implicit_function;
use crate::tracker::ClipboardTracker;
use crate::{
    ClipboardOp, InputEvent, InputEventKind, InputEventsHeader, InputScreen, ModifierState,
    Modifiers, MouseButton, Platform, Snapshot, clipboard_op, describe, is_command_like,
    is_modifier_code, special_key, windows,
};
use stalker_session::{ClipboardCapture, InputCaptureSettings, KeyboardCapture, Real, Uuid};

/// Events younger than this stay in memory, so a late one finds its place and the click that stops the
/// recording can be removed.
const HOLD_BACK: i64 = 1_500_000;
/// 60 Hz.
const MOVE_INTERVAL: i64 = 16_666;
const SCROLL_INTERVAL: i64 = 50_000;
/// Margin around the icon of [`Recorder::stop`].
const TRIM_MARGIN: f64 = 8.0;

/// What a session logs, decided before it starts. A signal whose hook could not be installed is turned off in
/// `settings`, so the header does not promise it.
#[derive(Clone, Debug)]
pub struct RecorderConfig {
    pub platform: Platform,
    pub session_id: Uuid,
    pub settings: InputCaptureSettings,
    pub keyboard_layout: Option<String>,
    pub screens: Vec<InputScreen>,
    /// Stalker's own shortcuts, which are left out.
    pub own_hotkeys: Vec<HotKey>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HotKey {
    pub code: i64,
    pub mods: Modifiers,
}

/// A key as the hook read it.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyInput<'a> {
    /// The system's virtual key.
    pub code: i64,
    /// Windows' extended flag; false on the Mac.
    pub extended: bool,
    /// What is held after this event.
    pub mods: Modifiers,
    /// The character printed on the key in the active layout, without modifiers.
    pub base: Option<&'a str>,
    /// The text it types. Kept only at the level `all`; [`Recorder::wants_text`] tells whether to ask for it.
    pub chars: Option<&'a str>,
    /// The key was already down.
    pub repeat: bool,
    /// Where the pointer is, which anchors a modifier held to zoom.
    pub pointer: Option<[f64; 2]>,
}

/// A position in the unit of [`InputScreen::rect`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pointer {
    pub x: f64,
    pub y: f64,
    /// It is over a window of Stalker. Those are not in the video, so their clicks, drags and scrolls are not
    /// logged.
    pub on_own_window: bool,
}

/// Why nothing was logged for a while.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GapReason {
    /// The focus is in a password field (Secure Input on the Mac).
    SecureInput,
    /// An excluded app is in front. [`Recorder::app_activated`] opens and closes these.
    ExcludedApp,
    /// The system dropped the hook and it was installed again.
    TapDisabled,
    /// Windows only: a window with more privileges is in front, and the hook does not see its input.
    ElevatedApp,
}

impl GapReason {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::SecureInput => "secureInput",
            Self::ExcludedApp => "excludedApp",
            Self::TapDisabled => "tapDisabled",
            Self::ElevatedApp => "elevatedApp",
        }
    }
}

#[derive(Clone, Debug)]
struct App {
    bundle: String,
    name: Option<String>,
    pid: Option<i64>,
}

#[derive(Clone, Copy, Debug)]
struct Scroll {
    t: i64,
    dx: f64,
    dy: f64,
    at: [f64; 2],
}

/// Turns what the hook reads into the lines of `events.ndjson`, with the rules of each privacy level. It does
/// no input or output: every time is a parameter, in µs since the session epoch.
///
/// Nothing is logged while a gap is open, before the epoch or after [`Recorder::stop`].
#[derive(Debug)]
pub struct Recorder {
    platform: Platform,
    settings: InputCaptureSettings,
    header: InputEventsHeader,
    own_hotkeys: Vec<HotKey>,
    pending: Vec<InputEvent>,
    screens: Vec<InputScreen>,
    front: Option<App>,
    gaps: Vec<(GapReason, i64)>,
    modifiers: ModifierState,
    last_move: Option<(i64, [f64; 2])>,
    scroll: Option<Scroll>,
    clipboard: ClipboardTracker,
    stopped: bool,
}

impl Recorder {
    pub fn new(config: RecorderConfig) -> Self {
        let header = InputEventsHeader::new(
            config.platform,
            config.session_id,
            &config.settings,
            config.keyboard_layout,
            config.screens.clone(),
        );
        Self {
            platform: config.platform,
            settings: config.settings,
            header,
            own_hotkeys: config.own_hotkeys,
            pending: Vec::with_capacity(1024),
            screens: config.screens,
            front: None,
            gaps: Vec::new(),
            modifiers: ModifierState::new(config.platform),
            last_move: None,
            scroll: None,
            clipboard: ClipboardTracker::default(),
            stopped: false,
        }
    }

    /// Whether the settings ask for anything: without it there is no `events.ndjson`.
    pub fn is_needed(settings: &InputCaptureSettings) -> bool {
        settings.keyboard != KeyboardCapture::Off
            || settings.clipboard != ClipboardCapture::Off
            || settings.clicks
            || settings.scroll
            || settings.cursor
    }

    pub fn header(&self) -> &InputEventsHeader {
        &self.header
    }

    /// Whether [`KeyInput::chars`] is of any use.
    pub fn wants_text(&self) -> bool {
        self.settings.keyboard == KeyboardCapture::All && self.is_open()
    }

    /// Whether the clipboard may be read now: never inside a gap.
    pub fn wants_clipboard(&self) -> bool {
        self.settings.clipboard != ClipboardCapture::Off && self.is_open()
    }

    // MARK: Keyboard

    /// Any key going down, modifiers included. A copy, cut or paste is returned so the caller can follow it:
    ///
    /// - After a paste it reads the clipboard and calls [`Recorder::clipboard_pasted`] with this same `t`.
    /// - A copy or cut waits for [`Recorder::clipboard_changed`]. If nothing changes, nothing was copied.
    pub fn key_down(&mut self, t: i64, input: &KeyInput) -> Option<ClipboardOp> {
        if !self.accepts_key(t, input) {
            return None;
        }
        let mods = self.key_modifiers(input);
        let wants_gesture = self.settings.clipboard != ClipboardCapture::Off && !input.repeat;
        let gesture =
            clipboard_op(self.platform, mods, input.code, input.base).filter(|_| wants_gesture);
        if let Some(op @ (ClipboardOp::Copy | ClipboardOp::Cut)) = gesture {
            self.clipboard.gesture(op, t);
        }
        self.log_key(t, input, mods, true);
        gesture
    }

    pub fn key_up(&mut self, t: i64, input: &KeyInput) {
        if self.accepts_key(t, input) {
            self.log_key(t, input, self.key_modifiers(input), false);
        }
    }

    /// Common to both directions. A modifier becomes its `mods` line here.
    fn accepts_key(&mut self, t: i64, input: &KeyInput) -> bool {
        if !self.accepts(t) {
            return false;
        }
        self.flush_scroll();
        if is_modifier_code(self.platform, input.code) {
            self.log_modifier(t, input);
            return false;
        }
        let held = input.mods.without_function().names();
        !self
            .own_hotkeys
            .iter()
            .any(|own| own.code == input.code && own.mods.without_function().names() == held)
    }

    fn log_modifier(&mut self, t: i64, input: &KeyInput) {
        if self.settings.keyboard == KeyboardCapture::Off {
            return;
        }
        let Some(mut event) = self.modifiers.update(t, input.code, input.mods) else {
            return;
        };
        if let Some(at) = input.pointer.filter(|_| self.settings.cursor) {
            self.locate(&mut event, at);
        }
        self.pending.push(event);
    }

    /// Arrows, F-keys, Home, End… carry the Fn flag even when Fn is not pressed.
    fn key_modifiers(&self, input: &KeyInput) -> Modifiers {
        match special_key(self.platform, input.code, input.extended) {
            Some(key) if has_implicit_function(key) => input.mods.without_function(),
            _ => input.mods,
        }
    }

    fn log_key(&mut self, t: i64, input: &KeyInput, mods: Modifiers, down: bool) {
        let special = special_key(self.platform, input.code, input.extended);
        let is_command = is_command_like(self.platform, mods, input.code);
        match self.settings.keyboard {
            KeyboardCapture::Off => return,
            KeyboardCapture::Shortcuts if special.is_none() && !is_command => {
                // Rhythm without content: no key code and no character.
                if down {
                    self.pending
                        .push(InputEvent::new(t, InputEventKind::Typing));
                }
                return;
            }
            KeyboardCapture::Shortcuts | KeyboardCapture::All => {}
        }
        let mut event = InputEvent::new(t, InputEventKind::Key);
        event.phase = Some(if down { "down" } else { "up" }.to_owned());
        event.code = Some(input.code);
        event.key = Some(special.map_or_else(|| self.base_name(input), str::to_owned));
        event.mods = Some(mods.names());
        if down {
            event.repeat = Some(input.repeat);
            let types = self.settings.keyboard == KeyboardCapture::All
                && !is_command
                && special.is_none_or(|key| key == "Space");
            event.chars = input
                .chars
                .filter(|chars| types && !chars.is_empty())
                .map(str::to_owned);
        }
        self.pending.push(event);
    }

    /// The character of the key, or `key<code>` when it has none.
    fn base_name(&self, input: &KeyInput) -> String {
        let base = input
            .base
            .filter(|base| !base.trim_matches(char::is_control).is_empty());
        match (self.platform, base) {
            (Platform::Mac, Some(base)) => base.to_owned(),
            // `MapVirtualKey` gives capital letters; the contract has the key without Shift.
            (Platform::Windows, Some(base)) => base.to_lowercase(),
            (Platform::Windows, None) => windows::base_character(input.code)
                .map_or_else(|| format!("key{}", input.code), String::from),
            (Platform::Mac, None) => format!("key{}", input.code),
        }
    }

    // MARK: Mouse

    /// `clicks` is 2 for a double click; Windows does not count them ([`crate::ClickCounter`]).
    pub fn mouse_down(
        &mut self,
        t: i64,
        button: MouseButton,
        clicks: i64,
        mods: Modifiers,
        pointer: Pointer,
    ) {
        self.log_button(t, button, clicks, mods, pointer, "down");
    }

    pub fn mouse_up(
        &mut self,
        t: i64,
        button: MouseButton,
        clicks: i64,
        mods: Modifiers,
        pointer: Pointer,
    ) {
        self.log_button(t, button, clicks, mods, pointer, "up");
    }

    fn log_button(
        &mut self,
        t: i64,
        button: MouseButton,
        clicks: i64,
        mods: Modifiers,
        pointer: Pointer,
        phase: &str,
    ) {
        if !self.settings.clicks || pointer.on_own_window || !self.accepts(t) {
            return;
        }
        self.flush_scroll();
        let mut event = InputEvent::new(t, InputEventKind::Mouse);
        event.phase = Some(phase.to_owned());
        event.button = Some(button.as_str().to_owned());
        event.clicks = Some(clicks);
        event.mods = Some(mods.names()).filter(|mods| !mods.is_empty());
        self.locate(&mut event, [pointer.x, pointer.y]);
        self.pending.push(event);
    }

    /// At most 60 per second, and only when the pointer really moved.
    pub fn mouse_moved(&mut self, t: i64, pointer: Pointer, dragging: bool) {
        let is_own_drag = dragging && pointer.on_own_window;
        if !self.settings.cursor || is_own_drag || !self.accepts(t) {
            return;
        }
        self.flush_scroll();
        let at = [pointer.x, pointer.y];
        if let Some((before, last)) = self.last_move
            && (t - before < MOVE_INTERVAL
                || ((at[0] - last[0]).abs() < 1.0 && (at[1] - last[1]).abs() < 1.0))
        {
            return;
        }
        self.last_move = Some((t, at));
        let mut event = InputEvent::new(t, InputEventKind::Move);
        event.drag = dragging.then_some(true);
        self.locate(&mut event, at);
        self.pending.push(event);
    }

    /// Added up in windows of 50 ms. Up and left are positive ([`windows::wheel`]).
    pub fn scrolled(&mut self, t: i64, dx: f64, dy: f64, pointer: Pointer) {
        if !self.settings.scroll || pointer.on_own_window || !self.accepts(t) {
            return;
        }
        let open = self.scroll.get_or_insert(Scroll {
            t,
            dx: 0.0,
            dy: 0.0,
            at: [pointer.x, pointer.y],
        });
        open.dx += dx;
        open.dy += dy;
        if t - open.t >= SCROLL_INTERVAL {
            self.flush_scroll();
        }
    }

    // MARK: Apps, windows and gaps

    /// An app came to the front. Also called at the start, with the one already there. `bundle` is what the
    /// lines carry: its bundle id on the Mac; on Windows its AppUserModelID, or the name of its executable.
    /// Without one, no line is written. `executable` is only compared with the exclusions, because a packaged
    /// app is excluded by either name.
    pub fn app_activated(
        &mut self,
        t: i64,
        bundle: Option<&str>,
        executable: Option<&str>,
        name: Option<&str>,
        pid: Option<i64>,
    ) {
        if self.stopped {
            return;
        }
        let t = t.max(0);
        self.front = bundle.map(|bundle| App {
            bundle: bundle.to_owned(),
            name: name.map(str::to_owned),
            pid,
        });
        let mut names = bundle.into_iter().chain(executable);
        if names.any(|name| self.is_excluded(name)) {
            self.gap_begin(t, GapReason::ExcludedApp);
        } else if self.is_gap_open(GapReason::ExcludedApp) {
            // This also writes the app now in front.
            self.gap_end(t, GapReason::ExcludedApp);
        } else {
            self.log_front(t);
        }
    }

    fn is_excluded(&self, app: &str) -> bool {
        let same = |excluded: &String| match self.platform {
            Platform::Mac => excluded == app,
            // Names of executables: `KeePass.exe` and `keepass.exe` are the same.
            Platform::Windows => excluded.to_lowercase() == app.to_lowercase(),
        };
        self.settings.excluded_bundle_ids.iter().any(same)
    }

    /// A recorded window moved: positions are normalized against its new place.
    pub fn update_screen(&mut self, t: i64, track: &str, rect: [f64; 4]) {
        let screen = self.screens.iter_mut().find(|screen| screen.track == track);
        let Some(screen) = screen.filter(|_| !self.stopped) else {
            return;
        };
        screen.rect = rect.map(Real);
        let mut event = InputEvent::new(t.max(0), InputEventKind::Canvas);
        event.track = Some(track.to_owned());
        event.rect = Some(screen.rect);
        self.pending.push(event);
    }

    /// Stops logging everything until [`Recorder::gap_end`]. Gaps of different reasons may overlap.
    pub fn gap_begin(&mut self, t: i64, reason: GapReason) {
        if self.stopped || self.is_gap_open(reason) {
            return;
        }
        self.flush_scroll();
        self.clipboard.forget_gestures();
        self.gaps.push((reason, t.max(0)));
    }

    /// Closes the gap and writes it. The first line after the last open one is the app in front, which may
    /// have changed inside without a trace.
    pub fn gap_end(&mut self, t: i64, reason: GapReason) {
        let Some(index) = self.gaps.iter().position(|(open, _)| *open == reason) else {
            return;
        };
        let (_, start) = self.gaps.remove(index);
        let end = t.max(start);
        self.log_gap(start, end, reason);
        self.log_front(end);
    }

    /// The system dropped the hook: whatever was held or moving is not known any more.
    pub fn tap_disabled(&mut self, t: i64) {
        if !self.stopped {
            self.log_gap(t.max(0), t.max(0), GapReason::TapDisabled);
        }
    }

    fn log_gap(&mut self, start: i64, end: i64, reason: GapReason) {
        self.flush_scroll();
        self.modifiers = ModifierState::new(self.platform);
        self.last_move = None;
        let mut event = InputEvent::new(start, InputEventKind::Gap);
        event.reason = Some(reason.as_str().to_owned());
        event.until = Some(end);
        self.pending.push(event);
    }

    fn log_front(&mut self, t: i64) {
        if !self.accepts(t) {
            return;
        }
        let Some(front) = self.front.clone() else {
            return;
        };
        let mut event = InputEvent::new(t, InputEventKind::App);
        event.bundle = Some(front.bundle);
        event.name = front.name;
        event.pid = front.pid;
        self.pending.push(event);
    }

    // MARK: Clipboard

    /// The clipboard has new content at `t`. With a copy or cut waiting, the line has the time of its key;
    /// otherwise it is a `change` (menu, drag, another tool) with an approximate time.
    pub fn clipboard_changed(&mut self, t: i64, snapshot: &Snapshot) {
        if self.settings.clipboard == ClipboardCapture::Off || !self.accepts(t) {
            return;
        }
        let description = describe(self.platform, snapshot, self.settings.clipboard);
        let event = self.clipboard.changed(t, description);
        self.pending.extend(event);
    }

    /// The clipboard as it was at the paste that [`Recorder::key_down`] returned. Changes seen before go first.
    pub fn clipboard_pasted(&mut self, t: i64, snapshot: &Snapshot) {
        if self.settings.clipboard == ClipboardCapture::Off || !self.accepts(t) {
            return;
        }
        let description = describe(self.platform, snapshot, self.settings.clipboard);
        let event = self.clipboard.pasted(t, description);
        self.pending.push(event);
    }

    // MARK: Writing

    /// The lines old enough to be written at `now`, in order. The rest stay: a gap still open is written when
    /// it closes, with the time it started, so nothing after that start leaves before it.
    pub fn take(&mut self, now: i64) -> Vec<InputEvent> {
        if self
            .scroll
            .is_some_and(|open| now - open.t >= SCROLL_INTERVAL)
        {
            self.flush_scroll();
        }
        let cutoff = self
            .gaps
            .iter()
            .map(|(_, start)| *start)
            .fold(now - HOLD_BACK, i64::min);
        let (mut ready, held): (Vec<_>, Vec<_>) =
            self.pending.drain(..).partition(|event| event.t <= cutoff);
        self.pending = held;
        ready.sort_by_key(|event| event.t);
        ready
    }

    /// Ends the log and returns what was left, in order. `trim` is the rectangle of the icon the person clicked
    /// to stop, `[x, y, width, height]`: the last clicks and moves on it are not part of the recording.
    pub fn stop(&mut self, t: i64, trim: Option<[f64; 4]>) -> Vec<InputEvent> {
        if self.stopped {
            return Vec::new();
        }
        for (reason, start) in std::mem::take(&mut self.gaps) {
            self.log_gap(start, t.max(start), reason);
        }
        self.flush_scroll();
        self.stopped = true;
        let mut last = std::mem::take(&mut self.pending);
        last.sort_by_key(|event| event.t);
        if let Some(icon) = trim {
            trim_end(&mut last, icon, self.platform);
        }
        last
    }

    fn is_open(&self) -> bool {
        !self.stopped && self.gaps.is_empty()
    }

    fn accepts(&self, t: i64) -> bool {
        t >= 0 && self.is_open()
    }

    fn is_gap_open(&self, reason: GapReason) -> bool {
        self.gaps.iter().any(|(open, _)| *open == reason)
    }

    /// Any other event closes an open scroll window, so the lines stay in the order things happened.
    fn flush_scroll(&mut self) {
        let Some(scroll) = self.scroll.take() else {
            return;
        };
        if scroll.dx == 0.0 && scroll.dy == 0.0 {
            return;
        }
        let mut event = InputEvent::new(scroll.t, InputEventKind::Scroll);
        event.dx = Some(Real(scroll.dx));
        event.dy = Some(Real(scroll.dy));
        self.locate(&mut event, scroll.at);
        self.pending.push(event);
    }

    /// `pt`, and `n` with its `track` when the point is inside a recorded screen.
    fn locate(&self, event: &mut InputEvent, [x, y]: [f64; 2]) {
        event.pt = Some([Real(round(x, 10.0)), Real(round(y, 10.0))]);
        let inside = self
            .screens
            .iter()
            .find(|screen| contains(screen.rect.map(|side| side.0), [x, y]));
        if let Some(screen) = inside {
            let [left, top, width, height] = screen.rect.map(|side| side.0);
            event.track = Some(screen.track.clone());
            event.n = Some([
                Real(round((x - left) / width, 10_000.0)),
                Real(round((y - top) / height, 10_000.0)),
            ]);
        }
    }
}

/// Removes the clicks and moves on the icon at the end of the log. On Windows clicking the notification area
/// also brings the taskbar to the front, so an app line in between does not end the search.
fn trim_end(events: &mut Vec<InputEvent>, [x, y, width, height]: [f64; 4], platform: Platform) {
    let area = [
        x - TRIM_MARGIN,
        y - TRIM_MARGIN,
        width + TRIM_MARGIN * 2.0,
        height + TRIM_MARGIN * 2.0,
    ];
    let horizon = events.last().map_or(0, |last| last.t) - HOLD_BACK;
    let mut index = events.len();
    while index > 0 && events[index - 1].t >= horizon {
        index -= 1;
        let event = &events[index];
        let is_pointer = matches!(event.kind, InputEventKind::Mouse | InputEventKind::Move);
        let is_on_icon = event
            .pt
            .is_some_and(|at| contains(area, at.map(|side| side.0)));
        if is_pointer && is_on_icon {
            events.remove(index);
        } else if platform != Platform::Windows || event.kind != InputEventKind::App {
            break;
        }
    }
}

fn contains([left, top, width, height]: [f64; 4], [x, y]: [f64; 2]) -> bool {
    width > 0.0
        && height > 0.0
        && (left..left + width).contains(&x)
        && (top..top + height).contains(&y)
}

fn round(value: f64, factor: f64) -> f64 {
    (value * factor).round() / factor
}
