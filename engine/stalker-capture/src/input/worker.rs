//! The thread that takes what the hooks and watchers send, passes it through the [`Pipeline`] and writes the
//! file once per second.

use super::clipboard::ClipboardWatch;
use super::focus::FocusWatch;
use super::front::{self, FrontReader};
use super::health::{self, Health, Sample, assess};
use super::hooks::Restorer;
use super::keys::modifiers;
use super::layout::ActiveLayout;
use super::pipeline::{FrontApp, Pipeline};
use super::signal::{Seen, Signal, Spot};
use crate::apps;
use crate::clock::{self, Epoch};
use crate::displays::PhysicalPixels;
use stalker_events::EventLog;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::Duration;

/// How often the file is written and the hooks are checked.
const TICK: i64 = 1_000_000;
/// How often the queue is looked at while something waits in it.
const BUSY_WAIT: i64 = 20_000;
/// How often another desktop is asked whether it is still there.
const DESKTOP_WATCH: i64 = 250_000;
/// The least time between two looks at the focus.
const FOCUS_INTERVAL: i64 = 120_000;
/// How long the end waits for the last text and the last copy.
const FAREWELL: i64 = 900_000;
/// The hooks are not installed again more often than this on a mere doubt.
const DOUBT_INTERVAL: i64 = 5_000_000;

/// What the worker needs, made by [`super::InputCapture::start`].
pub(super) struct Parts {
    pub receiver: Receiver<Signal>,
    pub pipeline: Pipeline,
    pub log: Arc<EventLog>,
    pub epoch: Epoch,
    pub focus: FocusWatch,
    pub clipboard: Option<ClipboardWatch>,
    pub restorer: Restorer,
    pub seen: Arc<Seen>,
    pub overflowed: Arc<AtomicBool>,
    /// Whether the mouse has a hook.
    pub has_mouse: bool,
}

struct Worker {
    parts: Parts,
    layout: ActiveLayout,
    reader: FrontReader,
    /// The window in front as last heard of.
    window: isize,
    /// Whether each process is Stalker's.
    own: HashMap<u32, bool>,
    sample: Sample,
    next_tick: i64,
    next_desktop: i64,
    next_focus: i64,
    next_doubt: i64,
    /// Reads of the clipboard without an answer yet.
    reading: usize,
}

/// The body of the thread. It ends with [`Signal::Stop`], or when nobody can send any more.
pub(super) fn run(parts: Parts) {
    // The pointer and the windows are read in physical pixels, as the hooks give them.
    let _pixels = PhysicalPixels::new();
    let mut worker = Worker {
        parts,
        layout: ActiveLayout::new(),
        reader: FrontReader::new(),
        window: 0,
        own: HashMap::new(),
        sample: Sample::now(),
        next_tick: 0,
        next_desktop: 0,
        next_focus: 0,
        next_doubt: 0,
        reading: 0,
    };
    worker.begin();
    let end = worker.attend();
    worker.finish(end);
}

impl Worker {
    fn now(&self) -> i64 {
        self.parts.epoch.micros(clock::now())
    }

    /// What was already there: the app in front, the focus and the modifiers held. It goes at 0, before any
    /// input that the hooks may have sent already.
    fn begin(&mut self) {
        self.next_tick = self.now() + TICK;
        self.show_front(0, front::window());
        self.look_at_desktop(0);
        self.parts.focus.ask();
        self.parts
            .pipeline
            .held_at_start(0, &self.layout, health::cursor());
    }

    /// Runs until the end of the session, and says when that was.
    fn attend(&mut self) -> i64 {
        loop {
            match self.parts.receiver.recv_timeout(self.wait()) {
                Ok(Signal::Stop { t }) => return t,
                Ok(signal) => self.take(signal),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return self.now(),
            }
            self.advance();
            let now = self.now();
            if self.parts.pipeline.is_desktop_hidden() && now >= self.next_desktop {
                self.look_at_desktop(now);
            }
            if now >= self.next_tick {
                self.next_tick = now + TICK;
                self.tick(now);
            }
        }
    }

    fn wait(&self) -> Duration {
        let now = self.now();
        let mut until = self.next_tick;
        if !self.parts.pipeline.is_empty() {
            until = until.min(now + BUSY_WAIT);
        }
        if self.parts.pipeline.wants_focus_check() {
            until = until.min(self.next_focus);
        }
        if self.parts.pipeline.is_desktop_hidden() {
            until = until.min(self.next_desktop);
        }
        Duration::from_micros((until - now).max(1).unsigned_abs())
    }

    fn take(&mut self, signal: Signal) {
        match signal {
            Signal::Key(key) => {
                self.layout.refresh();
                self.parts.pipeline.key(key, &self.layout, health::cursor());
            }
            Signal::Button {
                t,
                button,
                down,
                held,
                at,
            } => {
                let mods = modifiers(held, &self.layout);
                let is_own = self.is_own(at);
                self.parts
                    .pipeline
                    .button(t, (button, down), (at.x, at.y), is_own, mods);
            }
            Signal::Move { t, dragging, at } => {
                let is_own = self.is_own(at);
                self.parts.pipeline.moved(t, (at.x, at.y), is_own, dragging);
            }
            Signal::Wheel {
                t,
                delta,
                horizontal,
                at,
            } => {
                let is_own = self.is_own(at);
                self.parts
                    .pipeline
                    .wheel(t, (delta, horizontal), (at.x, at.y), is_own);
            }
            Signal::Foreground { t, window } => {
                self.show_front(t, window);
                // The field with the focus in the new window may not announce itself.
                self.parts.focus.ask();
            }
            Signal::FocusChanged { t } => {
                self.parts.pipeline.focus_changed(t);
                self.parts.focus.ask();
            }
            Signal::DesktopSwitched { t } => self.switch_desktop(t),
            Signal::HooksRestored { t, lost } => {
                if lost {
                    self.parts.pipeline.hooks_lost(t);
                }
            }
            Signal::FocusChecked { asked, verdict } => {
                self.parts.pipeline.focus_checked(asked, verdict);
            }
            Signal::ClipboardChanged { t } => self.parts.pipeline.clipboard_changed(t),
            Signal::ClipboardRead { t, paste, snapshot } => {
                self.reading = self.reading.saturating_sub(1);
                if let Some(snapshot) = snapshot {
                    self.parts.pipeline.clipboard_read(t, paste, &snapshot);
                }
            }
            Signal::ScreenMoved { t, track, bounds } => {
                self.parts.pipeline.screen_moved(t, track, bounds);
            }
            // `attend` sees it first; a second one adds nothing.
            Signal::Stop { .. } => {}
        }
    }

    /// Passes on what is ready and does what that needs.
    fn advance(&mut self) {
        let now = self.now();
        let requests = self.parts.pipeline.advance(now);
        if let Some(clipboard) = &self.parts.clipboard {
            for (t, paste) in requests.clipboard {
                self.reading += usize::from(clipboard.read(t, paste));
            }
        }
        if self.parts.pipeline.wants_focus_check() && now >= self.next_focus {
            self.next_focus = now + FOCUS_INTERVAL;
            self.parts.focus.ask();
        }
    }

    fn tick(&mut self, now: i64) {
        // An error stays in the summary of the log.
        let _ = self.parts.log.flush(now);
        if self.parts.overflowed.swap(false, Ordering::Relaxed) {
            self.parts.pipeline.hooks_lost(now);
        }
        // The announcement of a new window in front can be missed.
        let window = front::window();
        if window != 0 && window != self.window {
            self.show_front(now, window);
        }
        if !self.parts.pipeline.is_desktop_hidden() {
            self.look_at_desktop(now);
        }
        self.look_at_hooks(now);
    }

    fn look_at_hooks(&mut self, now: i64) {
        let sample = Sample::now();
        let before = std::mem::replace(&mut self.sample, sample);
        if self.parts.pipeline.is_blind() {
            return;
        }
        match assess(before, sample, self.parts.seen.time(), self.parts.has_mouse) {
            Health::Fine => {}
            Health::Lost => self.parts.restorer.restore(true),
            Health::Doubtful => {
                if now >= self.next_doubt {
                    self.next_doubt = now + DOUBT_INTERVAL;
                    self.parts.restorer.restore(false);
                }
            }
        }
    }

    fn show_front(&mut self, t: i64, window: isize) {
        // A process that ended can leave its number to another.
        self.own.clear();
        self.window = window;
        let app = self.reader.read(window).or_else(|| {
            // It is already gone: the one that took its place counts from now on.
            self.window = front::window();
            self.reader.read(self.window)
        });
        // Nobody knows whose it was: nothing is logged until the next one.
        let app = app.unwrap_or_else(|| FrontApp {
            elevated: true,
            ..FrontApp::default()
        });
        self.parts.pipeline.front(t, app);
    }

    /// Windows announces the change before or after it is done. The gap opens in both cases, and the next look
    /// closes it if there was nothing to hide.
    fn switch_desktop(&mut self, t: i64) {
        let is_back = self.parts.pipeline.is_desktop_hidden() && health::cursor().is_some();
        self.next_desktop = self.now() + DESKTOP_WATCH;
        self.parts.pipeline.desktop(t, !is_back);
    }

    fn look_at_desktop(&mut self, now: i64) {
        self.next_desktop = self.now() + DESKTOP_WATCH;
        self.parts.pipeline.desktop(now, health::cursor().is_none());
    }

    fn is_own(&mut self, at: Spot) -> bool {
        at.process != 0
            && *self
                .own
                .entry(at.process)
                .or_insert_with_key(|process| apps::is_own(*process))
    }

    /// Lets what happened until `end` through, without waiting long for anyone.
    fn finish(&mut self, end: i64) {
        let deadline = self.now() + FAREWELL;
        while let Ok(signal) = self.parts.receiver.try_recv() {
            self.take(signal);
        }
        loop {
            self.parts.pipeline.cut(end);
            self.advance();
            let is_done = self.parts.pipeline.is_empty() && self.reading == 0;
            if is_done || self.now() >= deadline {
                return;
            }
            let wait = Duration::from_micros(BUSY_WAIT.unsigned_abs());
            if let Ok(signal) = self.parts.receiver.recv_timeout(wait) {
                // Only answers: the input of the session is already here.
                if matches!(
                    signal,
                    Signal::FocusChecked { .. } | Signal::ClipboardRead { .. }
                ) {
                    self.take(signal);
                }
            }
        }
    }
}
