//! The order and the privacy of the log. Events wait here a moment, in order of time, until what decides about
//! them is known: which app is in front and what has the focus. Then they go to the recorder or are dropped.
//!
//! No calls to Windows: the worker brings what it read, with the time as a parameter, and does what
//! [`Pipeline::requests`] asks for.

use super::keys::{KeyStep, Keyboard, Layout};
use super::plane::Plane;
use super::privacy::{Cause, Causes, FocusLog, Verdict};
use super::signal::RawKey;
use crate::geometry::PixelRect;
use stalker_events::{
    ClickCounter, ClipboardOp, EventLog, HotKey, KeyInput, Modifiers, MouseButton, Pointer,
    Recorder, Snapshot, windows,
};
use stalker_session::{InputCaptureSettings, KeyboardCapture};
use std::collections::VecDeque;
use std::sync::Arc;

/// The news of another app in front, or another focus, takes this long to arrive. Every event waits for it.
const SETTLE: i64 = 80_000;
/// The mark of the system for content that clipboard tools must not look at.
const CONCEALED: &str = "ExcludeClipboardContentFromMonitorProcessing";

/// The app in front.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct FrontApp {
    pub process: u32,
    /// AppUserModelID, or the executable in lowercase. `None` when Windows does not say.
    pub id: Option<String>,
    pub executable: Option<String>,
    pub name: Option<String>,
    /// The hooks do not see its input.
    pub elevated: bool,
    /// It is a window of Windows that asks for credentials.
    pub asks_credentials: bool,
}

/// What is needed to start.
pub(super) struct PipelineConfig {
    pub settings: InputCaptureSettings,
    pub own_hotkeys: Vec<HotKey>,
    pub plane: Plane,
    pub clicks: ClickCounter,
    pub keyboard: Keyboard,
}

/// What the worker has to do for the pipeline.
#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct Requests {
    /// Reads of the clipboard: the time of the event that asked, and whether it was a paste.
    pub clipboard: Vec<(i64, bool)>,
}

#[derive(Debug)]
enum Step {
    Key(KeyStep, Option<[f64; 2]>),
    Button {
        button: MouseButton,
        down: bool,
        clicks: i64,
        mods: Modifiers,
        pointer: Pointer,
    },
    Move {
        pointer: Pointer,
        dragging: bool,
    },
    Wheel {
        delta: i32,
        horizontal: bool,
        pointer: Pointer,
    },
    Front(FrontApp),
    Cause(Cause, bool),
    HooksLost,
    ClipboardChanged,
    ScreenMoved(String, [f64; 4]),
}

#[derive(Debug)]
struct Held {
    t: i64,
    step: Step,
}

impl Held {
    /// A key whose text or rhythm must be judged. Its release says nothing new: it is kept only if this was.
    fn is_typing(&self) -> bool {
        matches!(&self.step, Step::Key(key, _) if key.is_text && key.down)
    }
}

pub(super) struct Pipeline {
    log: Arc<EventLog>,
    settings: InputCaptureSettings,
    own_hotkeys: Vec<HotKey>,
    plane: Plane,
    clicks: ClickCounter,
    keyboard: Keyboard,
    /// In order of time.
    held: VecDeque<Held>,
    focus: FocusLog,
    causes: Causes,
    /// The desktop and the focus as last heard of. What is in [`Pipeline::held`] may not have got there yet.
    desktop_hidden: bool,
    in_password: bool,
    front: Option<FrontApp>,
    front_excluded: bool,
    /// The keys down whose press is in the log.
    logged: [bool; 256],
    /// The clipboard has something copied where nothing may be logged.
    secret_clip: bool,
    /// Time of the last event that left.
    last: i64,
    requests: Requests,
}

impl Pipeline {
    pub fn new(log: Arc<EventLog>, config: PipelineConfig) -> Self {
        Self {
            log,
            settings: config.settings,
            own_hotkeys: config.own_hotkeys,
            plane: config.plane,
            clicks: config.clicks,
            keyboard: config.keyboard,
            held: VecDeque::new(),
            focus: FocusLog::default(),
            causes: Causes::default(),
            desktop_hidden: false,
            in_password: false,
            front: None,
            front_excluded: false,
            logged: [false; 256],
            secret_clip: false,
            last: 0,
            requests: Requests::default(),
        }
    }

    // MARK: What arrives

    /// The modifiers that were already down.
    pub fn held_at_start(&mut self, t: i64, layout: &dyn Layout, at: Option<(i32, i32)>) {
        let at = at.map(|(x, y)| self.plane.point(x, y));
        for step in self.keyboard.held_steps(layout) {
            self.insert(t, Step::Key(step, at));
        }
    }

    pub fn key(&mut self, key: RawKey, layout: &dyn Layout, at: Option<(i32, i32)>) {
        // Whether it may be kept is not known yet: it is dropped here in the end, with nothing written.
        let wants_text = self.settings.keyboard == KeyboardCapture::All;
        let at = at.map(|(x, y)| self.plane.point(x, y));
        for step in self.keyboard.read(key, layout, wants_text) {
            self.insert(key.t, Step::Key(step, at));
        }
    }

    pub fn button(
        &mut self,
        t: i64,
        (button, down): (MouseButton, bool),
        (x, y): (i32, i32),
        on_own_window: bool,
        mods: Modifiers,
    ) {
        let clicks = if down {
            self.clicks.press(t, button, f64::from(x), f64::from(y))
        } else {
            self.clicks.release(button)
        };
        let pointer = self.pointer((x, y), on_own_window);
        self.insert(
            t,
            Step::Button {
                button,
                down,
                clicks,
                mods,
                pointer,
            },
        );
    }

    pub fn moved(&mut self, t: i64, at: (i32, i32), on_own_window: bool, dragging: bool) {
        let pointer = self.pointer(at, on_own_window);
        self.insert(t, Step::Move { pointer, dragging });
    }

    pub fn wheel(
        &mut self,
        t: i64,
        (delta, horizontal): (i32, bool),
        at: (i32, i32),
        on_own_window: bool,
    ) {
        let pointer = self.pointer(at, on_own_window);
        self.insert(
            t,
            Step::Wheel {
                delta,
                horizontal,
                pointer,
            },
        );
    }

    pub fn front(&mut self, t: i64, app: FrontApp) {
        self.keyboard.forget_accent();
        self.insert(t, Step::Front(app));
    }

    pub fn focus_changed(&mut self, t: i64) {
        self.keyboard.forget_accent();
        self.focus.changed(t);
    }

    /// The focus was looked at, starting at `asked`.
    pub fn focus_checked(&mut self, asked: i64, verdict: Verdict) {
        let before = self.focus.latest().map_or(asked, |(before, _)| before);
        self.focus.checked(asked, verdict);
        let in_password = verdict == Verdict::Password;
        if in_password == self.in_password {
            return;
        }
        self.in_password = in_password;
        // What was typed between the last check and this one is dropped, both ways: the gap covers it.
        let t = if in_password {
            let changed = self.focus.change_between(before, asked).unwrap_or(asked);
            let typed = self
                .held
                .iter()
                .find(|held| held.is_typing() && held.t > before);
            typed
                .map_or(changed, |held| held.t.min(changed))
                .max(self.last)
        } else {
            asked
        };
        self.insert(t, Step::Cause(Cause::Password, in_password));
    }

    /// Whether another desktop has the screen and the keyboard.
    pub fn desktop(&mut self, t: i64, hidden: bool) {
        if hidden != self.desktop_hidden {
            self.desktop_hidden = hidden;
            self.keyboard.forget();
            self.insert(t, Step::Cause(Cause::Desktop, hidden));
        }
    }

    /// Windows had dropped the hooks, or events were lost.
    pub fn hooks_lost(&mut self, t: i64) {
        self.keyboard.forget();
        self.insert(t, Step::HooksLost);
    }

    pub fn clipboard_changed(&mut self, t: i64) {
        self.insert(t, Step::ClipboardChanged);
    }

    /// The answer to a request of [`Requests::clipboard`].
    pub fn clipboard_read(&mut self, t: i64, paste: bool, snapshot: &Snapshot) {
        // A gap may have opened since it was asked for.
        if self.is_hidden() {
            return;
        }
        self.log.with(|recorder| {
            if paste {
                recorder.clipboard_pasted(t, snapshot);
            } else {
                recorder.clipboard_changed(t, snapshot);
            }
        });
    }

    pub fn screen_moved(&mut self, t: i64, track: String, bounds: PixelRect) {
        let rect = self.plane.rect(bounds);
        self.insert(t, Step::ScreenMoved(track, rect));
    }

    // MARK: What the worker asks

    pub fn is_empty(&self) -> bool {
        self.held.is_empty()
    }

    pub fn is_desktop_hidden(&self) -> bool {
        self.desktop_hidden
    }

    /// Whether the hooks cannot see the input now, so their silence means nothing.
    pub fn is_blind(&self) -> bool {
        self.desktop_hidden || self.causes.has(Cause::Elevated)
    }

    /// Whether the focus has to be looked at again: some text waits for it, or there is a password field to
    /// notice the end of.
    pub fn wants_focus_check(&self) -> bool {
        let checked = self.focus.latest().map_or(i64::MIN, |(asked, _)| asked);
        self.in_password
            || self
                .held
                .iter()
                .rev()
                .any(|held| held.is_typing() && held.t >= checked)
    }

    // MARK: What leaves

    /// Passes on what is ready at `now` and returns what it needs.
    pub fn advance(&mut self, now: i64) -> Requests {
        while let Some(head) = self.held.front() {
            if now - head.t < SETTLE {
                break;
            }
            let verdict = if head.is_typing() {
                match self.focus.judge(head.t, now) {
                    Some(verdict) => verdict,
                    None => break,
                }
            } else {
                Verdict::Plain
            };
            let Some(Held { t, step }) = self.held.pop_front() else {
                break;
            };
            self.last = self.last.max(t);
            self.pass(t, step, verdict);
        }
        let oldest = self.held.front().map_or(now, |held| held.t);
        self.focus.forget_before(oldest.min(now - SETTLE));
        std::mem::take(&mut self.requests)
    }

    /// Nothing after `end` belongs to the session.
    pub fn cut(&mut self, end: i64) {
        self.held.retain(|held| held.t <= end);
    }

    fn pass(&mut self, t: i64, step: Step, verdict: Verdict) {
        match step {
            Step::Key(key, at) => self.pass_key(t, &key, at, verdict),
            Step::Button {
                button,
                down,
                clicks,
                mods,
                pointer,
            } => self.log.with(|recorder| {
                if down {
                    recorder.mouse_down(t, button, clicks, mods, pointer);
                } else {
                    recorder.mouse_up(t, button, clicks, mods, pointer);
                }
            }),
            Step::Move { pointer, dragging } => self
                .log
                .with(|recorder| recorder.mouse_moved(t, pointer, dragging)),
            Step::Wheel {
                delta,
                horizontal,
                pointer,
            } => {
                let [dx, dy] = windows::wheel(delta, horizontal);
                self.log
                    .with(|recorder| recorder.scrolled(t, dx, dy, pointer));
            }
            Step::Front(app) => self.pass_front(t, app),
            Step::Cause(cause, present) => {
                let log = Arc::clone(&self.log);
                log.with(|recorder| self.set_cause(recorder, t, cause, present));
            }
            Step::HooksLost => {
                self.logged = [false; 256];
                self.log.with(|recorder| recorder.tap_disabled(t));
            }
            Step::ClipboardChanged => {
                self.secret_clip = self.is_hidden();
                if !self.secret_clip {
                    self.requests.clipboard.push((t, false));
                }
            }
            Step::ScreenMoved(track, rect) => self
                .log
                .with(|recorder| recorder.update_screen(t, &track, rect)),
        }
    }

    fn pass_key(&mut self, t: i64, key: &KeyStep, at: Option<[f64; 2]>, verdict: Verdict) {
        let input = KeyInput {
            code: i64::from(key.vk),
            extended: key.extended,
            mods: key.mods,
            base: key.base.as_deref(),
            chars: key.chars.as_deref(),
            repeat: key.repeat,
            pointer: at,
        };
        let hidden = self.is_hidden() || verdict != Verdict::Plain || self.is_own_hotkey(key);
        let was_logged = self
            .logged
            .get_mut(usize::from(key.vk))
            .is_some_and(|logged| std::mem::replace(logged, key.down && !hidden));
        if !key.down {
            // The release of a key pressed where nothing is logged would tell which one it was.
            if key.is_modifier() || was_logged {
                self.log.with(|recorder| recorder.key_up(t, &input));
            }
            return;
        }
        if hidden {
            return;
        }
        let gesture = self.log.with(|recorder| recorder.key_down(t, &input));
        if gesture == Some(ClipboardOp::Paste) {
            if self.secret_clip {
                // It was copied in a password manager that did not mark it. It is not even read.
                let concealed = Snapshot {
                    types: vec![CONCEALED.to_owned()],
                    ..Snapshot::default()
                };
                self.log
                    .with(|recorder| recorder.clipboard_pasted(t, &concealed));
            } else {
                self.requests.clipboard.push((t, true));
            }
        }
    }

    /// The causes that begin go before the app, so it is not written; those that end go after, and closing
    /// their gap writes it.
    fn pass_front(&mut self, t: i64, app: FrontApp) {
        // Another window of the same app.
        if self.front.as_ref() == Some(&app) {
            return;
        }
        let causes = [
            (Cause::Elevated, app.elevated),
            (Cause::Credentials, app.asks_credentials),
        ];
        let log = Arc::clone(&self.log);
        log.with(|recorder| {
            for (cause, _) in causes.into_iter().filter(|(_, present)| *present) {
                self.set_cause(recorder, t, cause, true);
            }
            recorder.app_activated(
                t,
                app.id.as_deref(),
                app.executable.as_deref(),
                app.name.as_deref(),
                Some(i64::from(app.process)),
            );
            for (cause, _) in causes.into_iter().filter(|(_, present)| !*present) {
                self.set_cause(recorder, t, cause, false);
            }
        });
        self.front_excluded = self.is_excluded(&app);
        self.front = Some(app);
    }

    fn set_cause(&mut self, recorder: &mut Recorder, t: i64, cause: Cause, present: bool) {
        match self.causes.set(cause, present) {
            Some((reason, true)) => recorder.gap_begin(t, reason),
            Some((reason, false)) => recorder.gap_end(t, reason),
            None => {}
        }
    }

    // MARK: Helpers

    fn insert(&mut self, t: i64, step: Step) {
        let after = self.held.iter().rev().take_while(|held| held.t > t).count();
        self.held.insert(self.held.len() - after, Held { t, step });
    }

    fn is_hidden(&self) -> bool {
        self.causes.any() || self.front_excluded
    }

    /// The same comparison as the recorder's, which keeps the gap.
    fn is_excluded(&self, app: &FrontApp) -> bool {
        [&app.id, &app.executable]
            .into_iter()
            .flatten()
            .any(|name| {
                let name = name.to_lowercase();
                self.settings
                    .excluded_bundle_ids
                    .iter()
                    .any(|excluded| excluded.to_lowercase() == name)
            })
    }

    fn is_own_hotkey(&self, key: &KeyStep) -> bool {
        self.own_hotkeys
            .iter()
            .any(|own| own.code == i64::from(key.vk) && own.mods.names() == key.mods.names())
    }

    fn pointer(&self, (x, y): (i32, i32), on_own_window: bool) -> Pointer {
        let [x, y] = self.plane.point(x, y);
        Pointer {
            x,
            y,
            on_own_window,
        }
    }
}

#[cfg(test)]
#[path = "pipeline_tests.rs"]
mod tests;
