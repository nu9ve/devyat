//! Keyboard, mouse, app in front and clipboard, into `events.ndjson`. The person turns each signal on in the
//! preset; without any, nothing here starts.
//!
//! ```text
//! hooks ──┐                    ┌── focus      (what has the focus, asked to UI Automation)
//!         ├─► queue ─► worker ─┤
//! focus, clipboard answers ─┘  └── clipboard  (reads it when the worker asks)
//! ```
//!
//! - `hooks`: `WH_KEYBOARD_LL`, `WH_MOUSE_LL` and the events of windows. It reads values, queues them and
//!   returns; it never changes or stops an input.
//! - `pipeline`: events wait there until what decides about them is known, and only then reach the
//!   [`Recorder`]. All the rules of privacy are in it and in `privacy`, without calls to Windows.
//! - `worker`: translates keys, follows the app in front, writes once per second and watches that Windows has
//!   not dropped the hooks.
//!
//! What is never written: what goes into a password field, into an excluded app, into a window of credentials
//! or on another desktop (UAC, the lock screen); text while nobody can tell what has the focus; and content
//! that its app marked as hidden from the clipboard's history.

mod clipboard;
mod focus;
mod front;
mod health;
mod hooks;
mod keys;
mod layout;
mod pipeline;
mod plane;
mod privacy;
mod signal;
mod text;
mod worker;

use crate::clock::{self, Epoch};
use crate::geometry::PixelRect;
use crate::sources::{CaptureTarget, Display};
use crate::{Error, Result, code, com};
use clipboard::ClipboardWatch;
use focus::FocusWatch;
use hooks::{Hooks, Wanted};
use keys::Keyboard;
use layout::{ActiveLayout, caps_lock_is_on, held_now};
use pipeline::{Pipeline, PipelineConfig};
use plane::Plane;
use signal::{Outbox, Seen, Signal};
use stalker_events::{
    ClickCounter, EventLog, EventsSummary, HotKey, InputScreen, Platform, Recorder, RecorderConfig,
};
use stalker_session::{ClipboardCapture, InputCaptureSettings, KeyboardCapture, Uuid};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::sync_channel;
use std::thread::JoinHandle;
use windows::Win32::UI::Input::KeyboardAndMouse::GetDoubleClickTime;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXDOUBLECLK, SM_CYDOUBLECLK};

/// Events that fit between the hooks and the worker: several seconds of the fastest typing and moving.
const QUEUE: usize = 4_096;

/// What a session logs.
#[derive(Clone, Debug)]
pub struct InputOptions<'a> {
    /// The session's folder, where `events.ndjson` is created.
    pub session: &'a Path,
    pub session_id: Uuid,
    pub settings: InputCaptureSettings,
    pub epoch: Epoch,
    /// The displays that the sources were resolved with: they give the plane of points.
    pub displays: Vec<Display>,
    /// The recorded screens ([`input_screen`]).
    pub screens: Vec<InputScreen>,
    /// Stalker's own shortcuts, which are left out.
    pub own_hotkeys: Vec<HotKey>,
}

/// A recorded source as the log describes it. `track` is the id of its track in the manifest.
pub fn input_screen(track: &str, target: &CaptureTarget) -> InputScreen {
    let place = &target.screen.geometry;
    InputScreen::new(
        track,
        [place.x.0, place.y.0, place.width.0, place.height.0],
        place.point_pixel_scale.0,
    )
}

/// Tells the log where a recorded window is. It can be kept by its [`crate::screen::ScreenSink`], and does
/// nothing after the capture stopped.
#[derive(Clone)]
pub struct ScreenTracker {
    outbox: Outbox,
    epoch: Epoch,
}

impl ScreenTracker {
    /// `bounds` is what [`crate::screen::ScreenSink::moved`] gives, in pixels of the desktop. It never waits.
    pub fn moved(&self, track: &str, bounds: PixelRect) {
        self.outbox.send(Signal::ScreenMoved {
            t: self.epoch.micros(clock::now()),
            track: track.to_owned(),
            bounds,
        });
    }
}

/// The input log of a session. Dropping it without [`InputCapture::stop`] ends it at that moment.
pub struct InputCapture {
    hooks: Option<Hooks>,
    worker: Option<JoinHandle<()>>,
    log: Arc<EventLog>,
    outbox: Outbox,
    plane: Plane,
    epoch: Epoch,
}

impl InputCapture {
    /// Installs the hooks and creates `events.ndjson`. `None` when the preset asks for nothing: then no thread
    /// starts and there is no file. After an error there is no file either.
    pub fn start(options: InputOptions<'_>) -> Result<Option<Self>> {
        if !Recorder::is_needed(&options.settings) {
            return Ok(None);
        }
        com::join_apartment()?;
        let settings = with_windows_exclusions(options.settings);
        let epoch = options.epoch;
        let has_clipboard = settings.clipboard != ClipboardCapture::Off;
        let wanted = Wanted {
            // It also gives the exact time of a copy or a paste.
            keyboard: settings.keyboard != KeyboardCapture::Off || has_clipboard,
            clicks: settings.clicks,
            scroll: settings.scroll,
            cursor: settings.cursor,
        };
        let config = PipelineConfig {
            settings: settings.clone(),
            own_hotkeys: options.own_hotkeys.clone(),
            plane: Plane::new(options.displays),
            clicks: click_counter(),
            keyboard: Keyboard::new(held_now(), caps_lock_is_on()),
        };
        let plane = config.plane.clone();
        let recorder = Recorder::new(RecorderConfig {
            platform: Platform::Windows,
            session_id: options.session_id,
            settings,
            keyboard_layout: wanted.keyboard.then(|| ActiveLayout::new().name()),
            screens: options.screens,
            own_hotkeys: options.own_hotkeys,
        });

        let (sender, receiver) = sync_channel(QUEUE);
        let overflowed = Arc::new(AtomicBool::new(false));
        let outbox = Outbox {
            sender,
            overflowed: Arc::clone(&overflowed),
        };
        let seen = Arc::new(Seen::default());
        let focus = FocusWatch::start(outbox.clone(), epoch)?;
        let clipboard = has_clipboard
            .then(|| ClipboardWatch::start(outbox.clone(), epoch))
            .transpose()?;
        let hooks = Hooks::start(wanted, outbox.clone(), Arc::clone(&seen), epoch)?;
        let log = Arc::new(EventLog::create(options.session, recorder)?);
        let parts = worker::Parts {
            receiver,
            pipeline: Pipeline::new(Arc::clone(&log), config),
            log: Arc::clone(&log),
            epoch,
            focus,
            clipboard,
            restorer: hooks.restorer(),
            seen,
            overflowed,
            has_mouse: wanted.mouse(),
        };
        let worker = std::thread::Builder::new()
            .name("stalker-input".to_owned())
            .spawn(move || worker::run(parts))
            .map_err(|error| {
                Error::new(
                    code::CAPTURE,
                    format!("No se pudo registrar el teclado y el mouse: {error}."),
                )
            })?;
        Ok(Some(Self {
            hooks: Some(hooks),
            worker: Some(worker),
            log,
            outbox,
            plane,
            epoch,
        }))
    }

    /// Follows the recorded windows that move.
    pub fn tracker(&self) -> ScreenTracker {
        ScreenTracker {
            outbox: self.outbox.clone(),
            epoch: self.epoch,
        }
    }

    /// Removes the hooks and closes the file. `end` is the end of the session in ticks of [`clock`]: nothing
    /// later stays. `trim` is the icon the person clicked to stop, in pixels of the desktop, whose click is not
    /// part of the recording.
    ///
    /// It takes up to a second: the last text waits to know that it was not in a password field.
    pub fn stop(mut self, end: i64, trim: Option<PixelRect>) -> EventsSummary {
        self.finish(end, trim).unwrap_or_else(|| EventsSummary {
            relative_path: stalker_session::layout::EVENTS.to_owned(),
            count: 0,
            problem: None,
        })
    }

    fn finish(&mut self, end: i64, trim: Option<PixelRect>) -> Option<EventsSummary> {
        let t = self.epoch.micros(end);
        // First the hooks, so nothing else comes.
        self.hooks = None;
        if let Some(worker) = self.worker.take() {
            // A worker that ended early left its lines in the log.
            let _ = self.outbox.sender.send(Signal::Stop { t });
            let _ = worker.join();
        }
        self.log.stop(t, trim.map(|icon| self.plane.rect(icon)))
    }
}

impl Drop for InputCapture {
    fn drop(&mut self) {
        // After `stop` there is nothing left to end.
        if self.worker.is_some() {
            self.finish(clock::now(), None);
        }
    }
}

/// A preset without its own list has the password managers of the Mac, which are other names here.
fn with_windows_exclusions(mut settings: InputCaptureSettings) -> InputCaptureSettings {
    if settings.excluded_bundle_ids == InputCaptureSettings::default_exclusions(Platform::Mac) {
        settings
            .excluded_bundle_ids
            .extend(InputCaptureSettings::default_exclusions(Platform::Windows));
    }
    settings
}

/// The person's own limits for a double click.
fn click_counter() -> ClickCounter {
    // SAFETY: they take constants or nothing, and cannot fail.
    let (interval, width, height) = unsafe {
        (
            GetDoubleClickTime(),
            GetSystemMetrics(SM_CXDOUBLECLK),
            GetSystemMetrics(SM_CYDOUBLECLK),
        )
    };
    ClickCounter::new(
        i64::from(interval) * 1_000,
        f64::from(width),
        f64::from(height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_preset_without_a_list_excludes_the_password_managers_of_windows() {
        let settings = with_windows_exclusions(InputCaptureSettings::default());
        let has = |name: &str| settings.excluded_bundle_ids.iter().any(|app| app == name);
        assert!(has("keepassxc.exe") && has("1password.exe"));
        // A list that the person edited is theirs, even empty.
        let mut own = InputCaptureSettings::new(Platform::Windows);
        own.excluded_bundle_ids.clear();
        assert!(with_windows_exclusions(own).excluded_bundle_ids.is_empty());
    }
}
