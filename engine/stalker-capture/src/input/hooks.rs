//! The hooks of the keyboard and the mouse, and the events of windows, all on one thread that does nothing else.
//!
//! Windows waits for each hook before passing the input on, and drops one that takes long. So they read a few
//! values, put them in a queue that never blocks, and return. They never change or stop an input.

use super::front;
use super::health::tick_count;
use super::layout::{held_now, is_down};
use super::signal::{Outbox, RawKey, Seen, Signal, Spot};
use crate::clock::{self, Epoch};
use crate::displays::PhysicalPixels;
use crate::{Error, Result, code, com};
use stalker_events::MouseButton;
use std::cell::RefCell;
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, EVENT_OBJECT_FOCUS, EVENT_SYSTEM_DESKTOPSWITCH,
    EVENT_SYSTEM_FOREGROUND, GetMessageW, HC_ACTION, HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED,
    LLKHF_UP, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WINEVENT_OUTOFCONTEXT,
    WM_APP, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEHWHEEL,
    WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_QUIT, WM_RBUTTONDOWN, WM_RBUTTONUP, WM_XBUTTONDOWN,
    WM_XBUTTONUP, WindowFromPoint,
};

/// Asks the thread to install its hooks again. `wparam` is 1 when it is known that Windows dropped them.
const RESTORE: u32 = WM_APP + 1;
/// The recorder keeps 60 moves per second. The rest, up to 8000 from some mice, stay out of the queue.
const MOVE_INTERVAL: i64 = 16_666;
/// Left, right, middle and the two at the side.
const MOUSE_BUTTONS: [u16; 5] = [0x01, 0x02, 0x04, 0x05, 0x06];

/// Which inputs are wanted. Without any the thread still follows the app in front.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wanted {
    pub keyboard: bool,
    pub clicks: bool,
    pub scroll: bool,
    pub cursor: bool,
}

impl Wanted {
    pub fn mouse(self) -> bool {
        self.clicks || self.scroll || self.cursor
    }
}

/// The thread of the hooks. Dropping it removes them: none is running or comes after.
pub(super) struct Hooks {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl Hooks {
    pub fn start(wanted: Wanted, outbox: Outbox, seen: Arc<Seen>, epoch: Epoch) -> Result<Self> {
        let (ready, started) = channel();
        let tap = Tap {
            wanted,
            outbox,
            seen,
            epoch,
            last_move: i64::MIN,
        };
        let failed = |detail: String| {
            Error::new(
                code::CAPTURE,
                format!("No se pudo registrar el teclado y el mouse: {detail}."),
            )
        };
        let thread = std::thread::Builder::new()
            .name("stalker-input-hooks".to_owned())
            .spawn(move || run(tap, &ready))
            .map_err(|error| failed(error.to_string()))?;
        let answer = started
            .recv()
            .map_err(|_| failed("el hilo terminó".to_owned()))?;
        let id = answer.map_err(|error| {
            com::failed(
                code::CAPTURE,
                "Windows no permitió registrar el teclado y el mouse",
                &error,
            )
        })?;
        Ok(Self {
            id,
            thread: Some(thread),
        })
    }

    /// A way to ask for the hooks again from another thread.
    pub fn restorer(&self) -> Restorer {
        Restorer(self.id)
    }
}

impl Drop for Hooks {
    fn drop(&mut self) {
        // SAFETY: plain values. It fails only when the thread already ended.
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Restorer(u32);

impl Restorer {
    pub fn restore(self, lost: bool) {
        // SAFETY: plain values. It fails only when the thread already ended.
        let _ = unsafe { PostThreadMessageW(self.0, RESTORE, WPARAM(lost.into()), LPARAM(0)) };
    }
}

/// What the callbacks use. Windows calls them on the thread that installed them, and gives them no context.
struct Tap {
    wanted: Wanted,
    outbox: Outbox,
    seen: Arc<Seen>,
    epoch: Epoch,
    last_move: i64,
}

thread_local! {
    static TAP: RefCell<Option<Tap>> = const { RefCell::new(None) };
}

fn with_tap(use_tap: impl FnOnce(&mut Tap)) {
    // It is only missing while the thread ends.
    let _ = TAP.try_with(|tap| {
        if let Ok(mut tap) = tap.try_borrow_mut()
            && let Some(tap) = tap.as_mut()
        {
            use_tap(tap);
        }
    });
}

fn run(tap: Tap, ready: &Sender<windows::core::Result<u32>>) {
    let (wanted, outbox, epoch) = (tap.wanted, tap.outbox.clone(), tap.epoch);
    let seen = Arc::clone(&tap.seen);
    // The positions of the hooks come in what this thread declares.
    let _pixels = PhysicalPixels::new();
    // SAFETY: the handle is this thread's own.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) };
    let mut message = MSG::default();
    // SAFETY: the output outlives the call. It gives the thread its queue, before anyone writes to it.
    let _ = unsafe { PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE) };
    seen.mark(tick_count());
    TAP.set(Some(tap));
    let mut installed = match InputHooks::install(wanted) {
        Ok(hooks) => Some(hooks),
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _events = WindowEvents::install();
    // SAFETY: takes nothing.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    // SAFETY: the output outlives the call. 0 is the end and -1 an error.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        if message.message == RESTORE {
            let was_lost = installed.take().is_none_or(InputHooks::remove);
            // If Windows refuses now, the next look at their health asks again.
            installed = InputHooks::install(wanted).ok();
            seen.mark(tick_count());
            outbox.send(Signal::HooksRestored {
                t: epoch.micros(clock::now()),
                lost: was_lost || message.wParam.0 != 0,
            });
            continue;
        }
        // SAFETY: a message that Windows just gave.
        unsafe { DispatchMessageW(&message) };
    }
    drop(installed);
    TAP.set(None);
}

/// Both hooks. Dropping them removes them.
#[derive(Default)]
struct InputHooks {
    keyboard: Option<HHOOK>,
    mouse: Option<HHOOK>,
}

impl InputHooks {
    fn install(wanted: Wanted) -> windows::core::Result<Self> {
        let mut hooks = Self::default();
        // SAFETY: the callbacks have the signature of their hook and live as long as the program, whose module is
        // the one given. A failure drops the hook already installed.
        unsafe {
            let module = Some(GetModuleHandleW(None)?.into());
            if wanted.keyboard {
                let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0)?;
                hooks.keyboard = Some(hook);
            }
            if wanted.mouse() {
                let hook = SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0)?;
                hooks.mouse = Some(hook);
            }
        }
        Ok(hooks)
    }

    /// Whether Windows had already removed one of them.
    fn remove(mut self) -> bool {
        self.unhook()
    }

    fn unhook(&mut self) -> bool {
        let mut was_lost = false;
        for hook in [self.keyboard.take(), self.mouse.take()]
            .into_iter()
            .flatten()
        {
            // SAFETY: a hook of this thread, removed once.
            was_lost |= unsafe { UnhookWindowsHookEx(hook) }.is_err();
        }
        was_lost
    }
}

impl Drop for InputHooks {
    fn drop(&mut self) {
        self.unhook();
    }
}

/// The app in front, the focus and the desktop. Windows queues these for the thread: they are not hooks that
/// it waits for.
struct WindowEvents([HWINEVENTHOOK; 3]);

impl WindowEvents {
    fn install() -> Self {
        Self(
            [
                EVENT_SYSTEM_FOREGROUND,
                EVENT_OBJECT_FOCUS,
                EVENT_SYSTEM_DESKTOPSWITCH,
            ]
            // SAFETY: the callback has the right signature and lives as long as the program.
            .map(|event| unsafe {
                SetWinEventHook(
                    event,
                    event,
                    None,
                    Some(on_window_event),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT,
                )
            }),
        )
    }
}

impl Drop for WindowEvents {
    fn drop(&mut self) {
        for hook in self.0 {
            // SAFETY: installed by this thread and removed once. One that failed is null, which it refuses.
            let _ = unsafe { UnhookWinEvent(hook) };
        }
    }
}

unsafe extern "system" fn on_key(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with this code `data` points to the structure of the event, alive during the call.
        let key = unsafe { &*(data.0 as *const KBDLLHOOKSTRUCT) };
        with_tap(|tap| tap.key(key));
    }
    // SAFETY: the same values that came in.
    unsafe { CallNextHookEx(None, code, message, data) }
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        // SAFETY: with this code `data` points to the structure of the event, alive during the call.
        let mouse = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        with_tap(|tap| tap.mouse(message.0 as u32, mouse));
    }
    // SAFETY: the same values that came in.
    unsafe { CallNextHookEx(None, code, message, data) }
}

unsafe extern "system" fn on_window_event(
    _hook: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    time: u32,
) {
    with_tap(|tap| tap.window_event(event, window, time));
}

impl Tap {
    fn now(&self) -> i64 {
        self.epoch.micros(clock::now())
    }

    fn key(&mut self, key: &KBDLLHOOKSTRUCT) {
        let t = self.now();
        self.seen.mark(tick_count());
        self.outbox.send(Signal::Key(RawKey {
            t,
            vk: key.vkCode as u16,
            scan: key.scanCode,
            extended: key.flags.contains(LLKHF_EXTENDED),
            down: !key.flags.contains(LLKHF_UP),
            // The key of the event itself is not in this state yet.
            held: held_now(),
        }));
    }

    fn mouse(&mut self, message: u32, mouse: &MSLLHOOKSTRUCT) {
        let t = self.now();
        self.seen.mark(tick_count());
        if message == WM_MOUSEMOVE {
            if self.wanted.cursor {
                self.moved(t, mouse.pt);
            }
            return;
        }
        if let Some((button, down)) = button(message) {
            if self.wanted.clicks {
                self.outbox.send(Signal::Button {
                    t,
                    button,
                    down,
                    held: held_now(),
                    at: spot(mouse.pt),
                });
            }
            return;
        }
        if self.wanted.scroll && matches!(message, WM_MOUSEWHEEL | WM_MOUSEHWHEEL) {
            self.outbox.send(Signal::Wheel {
                t,
                delta: wheel_delta(mouse.mouseData),
                horizontal: message == WM_MOUSEHWHEEL,
                at: spot(mouse.pt),
            });
        }
    }

    fn moved(&mut self, t: i64, point: POINT) {
        if t.saturating_sub(self.last_move) < MOVE_INTERVAL {
            return;
        }
        self.last_move = t;
        let dragging = MOUSE_BUTTONS.into_iter().any(is_down);
        self.outbox.send(Signal::Move {
            t,
            dragging,
            // Whose window it is only matters for a drag.
            at: if dragging {
                spot(point)
            } else {
                Spot {
                    x: point.x,
                    y: point.y,
                    process: 0,
                }
            },
        });
    }

    fn window_event(&mut self, event: u32, window: HWND, time: u32) {
        // It arrives a little after it happened, and says when.
        let late = tick_count()
            .wrapping_sub(time)
            .cast_signed()
            .clamp(0, 1_000);
        let t = self.now() - i64::from(late) * 1_000;
        self.outbox.send(match event {
            EVENT_SYSTEM_FOREGROUND => Signal::Foreground {
                t,
                window: window.0 as isize,
            },
            EVENT_SYSTEM_DESKTOPSWITCH => Signal::DesktopSwitched { t },
            _ => Signal::FocusChanged { t },
        });
    }
}

/// The window under a point is looked up now, because a click may close it.
fn spot(point: POINT) -> Spot {
    // SAFETY: takes any point.
    let window = unsafe { WindowFromPoint(point) };
    Spot {
        x: point.x,
        y: point.y,
        process: front::process_of(window),
    }
}

fn button(message: u32) -> Option<(MouseButton, bool)> {
    Some(match message {
        WM_LBUTTONDOWN => (MouseButton::Left, true),
        WM_LBUTTONUP => (MouseButton::Left, false),
        WM_RBUTTONDOWN => (MouseButton::Right, true),
        WM_RBUTTONUP => (MouseButton::Right, false),
        WM_MBUTTONDOWN | WM_XBUTTONDOWN => (MouseButton::Other, true),
        WM_MBUTTONUP | WM_XBUTTONUP => (MouseButton::Other, false),
        _ => return None,
    })
}

/// The high half of `mouseData`, with its sign.
fn wheel_delta(data: u32) -> i32 {
    i32::from((data >> 16) as u16 as i16)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_wheel_keeps_its_sign() {
        assert_eq!(wheel_delta(120 << 16), 120);
        assert_eq!(wheel_delta(0xFF88_0000), -120);
        assert_eq!(wheel_delta(0xFF88_0001), -120);
    }

    #[test]
    fn side_buttons_are_other() {
        assert_eq!(button(WM_XBUTTONDOWN), Some((MouseButton::Other, true)));
        assert_eq!(button(WM_LBUTTONUP), Some((MouseButton::Left, false)));
        assert_eq!(button(WM_MOUSEMOVE), None);
    }
}
