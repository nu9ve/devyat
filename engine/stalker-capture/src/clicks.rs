//! The clicks that the video shows as a circle, with «Mostrar clics» in the preset.
//!
//! On the Mac the system draws them. Windows does not, so a hook of the mouse keeps where and when each one was,
//! and [`crate::paint`] draws them. The hook exists only while a recording asks for them.

use crate::clock::{self, TICKS_PER_SECOND};
use crate::displays::PhysicalPixels;
use crate::geometry::PixelRect;
use crate::sources::{CaptureItem, CaptureTarget};
use crate::{Error, Result, code, com};
use std::cell::RefCell;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GA_ROOT, GetAncestor, GetMessageW, HC_ACTION, MSG, MSLLHOOKSTRUCT, PM_NOREMOVE,
    PeekMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx, WH_MOUSE_LL,
    WM_LBUTTONDOWN, WM_MBUTTONDOWN, WM_QUIT, WM_RBUTTONDOWN, WM_XBUTTONDOWN, WindowFromPoint,
};

/// The circle stays whole this long and is gone at the end of the other.
const WHOLE: i64 = 15 * TICKS_PER_SECOND / 100;
const LASTS: i64 = TICKS_PER_SECOND / 2;
/// The video is never this far behind the mouse.
const KEPT: i64 = 30 * TICKS_PER_SECOND;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Click {
    /// In the ticks of [`clock`].
    ticks: i64,
    /// Pixels of the desktop.
    x: i32,
    y: i32,
    /// The top window that got it.
    window: isize,
}

/// The last clicks, from oldest to newest.
#[derive(Debug, Default)]
struct Clicks(Mutex<Vec<Click>>);

impl Clicks {
    fn add(&self, click: Click) {
        let mut list = lock(&self.0);
        list.retain(|old| click.ticks - old.ticks < KEPT);
        list.push(click);
    }
}

/// A circle to draw, in pixels of the captured picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Mark {
    pub x: f32,
    pub y: f32,
    /// From 1 down to 0.
    pub opacity: f32,
}

/// The clicks as one captured source sees them.
#[derive(Clone, Debug)]
pub(crate) struct ClickView {
    clicks: Arc<Clicks>,
    /// Where the captured picture starts, in pixels of the desktop.
    origin: Arc<Mutex<(i32, i32)>>,
    /// Only the clicks of this window, when it is a window that is captured.
    window: Option<isize>,
    scale: f32,
}

impl ClickView {
    fn new(clicks: Arc<Clicks>, target: &CaptureTarget) -> Self {
        // The capture of a region is that of its whole display.
        let (left, top) = target.crop.map_or((0, 0), |crop| (crop.x, crop.y));
        Self {
            clicks,
            origin: Arc::new(Mutex::new((target.bounds.x - left, target.bounds.y - top))),
            window: match target.item {
                CaptureItem::Window(handle) => Some(handle),
                CaptureItem::Display(_) => None,
            },
            scale: target.screen.geometry.point_pixel_scale.0 as f32,
        }
    }

    /// The source is now somewhere else ([`crate::screen::ScreenSink::moved`]).
    pub fn moved(&self, bounds: PixelRect) {
        *lock(&self.origin) = (bounds.x, bounds.y);
    }

    /// Pixels per point, for the size of the circle.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The circles there are at an instant.
    pub fn at(&self, ticks: i64) -> Vec<Mark> {
        let origin = *lock(&self.origin);
        lock(&self.clicks.0)
            .iter()
            .filter(|click| self.sees(click))
            .filter_map(|click| {
                let opacity = opacity(ticks - click.ticks)?;
                Some(Mark {
                    x: (click.x - origin.0) as f32,
                    y: (click.y - origin.1) as f32,
                    opacity,
                })
            })
            .collect()
    }

    /// When the picture of `after` stops being right, `step` later at least: a click began or fades. The last
    /// answer for a click is after its end, so a picture without its circle is made too.
    pub fn next_change(&self, after: i64, step: i64) -> Option<i64> {
        lock(&self.clicks.0)
            .iter()
            .filter(|click| self.sees(click) && click.ticks + LASTS > after)
            .map(|click| click.ticks.max(after + step))
            .min()
    }

    fn sees(&self, click: &Click) -> bool {
        self.window.is_none_or(|window| window == click.window)
    }
}

/// How much of a circle is left, that long after its click.
fn opacity(age: i64) -> Option<f32> {
    match age {
        ..0 | LASTS.. => None,
        0..=WHOLE => Some(1.0),
        _ => Some((LASTS - age) as f32 / (LASTS - WHOLE) as f32),
    }
}

/// The hook. Dropping it removes it.
pub(crate) struct ClickWatch {
    clicks: Arc<Clicks>,
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl ClickWatch {
    pub fn start() -> Result<Self> {
        let clicks = Arc::new(Clicks::default());
        let (ready, started) = channel();
        let seen = Arc::clone(&clicks);
        let thread = std::thread::Builder::new()
            .name("stalker-clicks".to_owned())
            .spawn(move || run(seen, &ready))
            .map_err(|error| failed(&error.to_string()))?;
        let answer = started.recv().map_err(|_| failed("el hilo terminó"))?;
        let id = answer.map_err(|error| {
            com::failed(
                code::CAPTURE,
                "No se pudieron mostrar los clics en el video",
                &error,
            )
        })?;
        Ok(Self {
            clicks,
            id,
            thread: Some(thread),
        })
    }

    pub fn view(&self, target: &CaptureTarget) -> ClickView {
        ClickView::new(Arc::clone(&self.clicks), target)
    }
}

impl Drop for ClickWatch {
    fn drop(&mut self) {
        // SAFETY: plain values. It fails only when the thread already ended.
        let _ = unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn failed(detail: &str) -> Error {
    Error::new(
        code::CAPTURE,
        format!("No se pudieron mostrar los clics en el video: {detail}."),
    )
}

thread_local! {
    /// Windows calls the hook on the thread that installed it, and gives it no context.
    static SEEN: RefCell<Option<Arc<Clicks>>> = const { RefCell::new(None) };
}

fn run(clicks: Arc<Clicks>, ready: &Sender<windows::core::Result<u32>>) {
    // The positions of the hook come in what this thread declares.
    let _pixels = PhysicalPixels::new();
    let mut message = MSG::default();
    // SAFETY: the handle is this thread's own and the output outlives the call, which gives the thread its queue
    // before anyone writes to it.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let _ = PeekMessageW(&mut message, None, 0, 0, PM_NOREMOVE);
    }
    SEEN.set(Some(clicks));
    // SAFETY: the callback has the signature of its hook and lives as long as the program, whose module this is.
    let hook = unsafe {
        GetModuleHandleW(None).and_then(|module| {
            SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), Some(module.into()), 0)
        })
    };
    let hook = match hook {
        Ok(hook) => hook,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    // SAFETY: takes nothing.
    let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));
    // SAFETY: the output outlives the call. The hook runs inside it; 0 is the end and -1 an error.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {}
    // SAFETY: a hook of this thread, removed once.
    let _ = unsafe { UnhookWindowsHookEx(hook) };
    SEEN.set(None);
}

unsafe extern "system" fn on_mouse(code: i32, message: WPARAM, data: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && is_press(message.0 as u32) {
        // SAFETY: with this code `data` points to the structure of the event, alive during the call.
        let mouse = unsafe { &*(data.0 as *const MSLLHOOKSTRUCT) };
        // It is only missing while the thread ends.
        let _ = SEEN.try_with(|seen| {
            if let Ok(seen) = seen.try_borrow()
                && let Some(clicks) = seen.as_ref()
            {
                clicks.add(click(mouse.pt));
            }
        });
    }
    // SAFETY: the same values that came in.
    unsafe { CallNextHookEx(None, code, message, data) }
}

fn is_press(message: u32) -> bool {
    matches!(
        message,
        WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_XBUTTONDOWN
    )
}

/// The window is looked up now, because the click may close it.
fn click(point: POINT) -> Click {
    // SAFETY: any point, and the window found there or none.
    let window = unsafe { GetAncestor(WindowFromPoint(point), GA_ROOT) };
    Click {
        ticks: clock::now(),
        x: point.x,
        y: point.y,
        window: window.0 as isize,
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_session::{Real, ScreenGeometry, ScreenTarget};

    const MS: i64 = TICKS_PER_SECOND / 1_000;

    fn target(item: CaptureItem, bounds: PixelRect, crop: Option<PixelRect>) -> CaptureTarget {
        CaptureTarget {
            item,
            crop,
            bounds,
            screen: ScreenTarget {
                label: "Prueba".to_owned(),
                width: i64::from(bounds.width),
                height: i64::from(bounds.height),
                geometry: ScreenGeometry {
                    display_uuid: None,
                    x: Real(0.0),
                    y: Real(0.0),
                    width: Real(100.0),
                    height: Real(100.0),
                    point_pixel_scale: Real(1.5),
                },
            },
        }
    }

    fn clicked(list: &[(i64, i32, i32, isize)]) -> Arc<Clicks> {
        let clicks = Arc::new(Clicks::default());
        for &(ms, x, y, window) in list {
            clicks.add(Click {
                ticks: ms * MS,
                x,
                y,
                window,
            });
        }
        clicks
    }

    #[test]
    fn a_circle_stays_whole_and_then_fades_until_it_is_gone() {
        assert_eq!(opacity(-1), None);
        assert_eq!(opacity(0), Some(1.0));
        assert_eq!(opacity(WHOLE), Some(1.0));
        let half = opacity((WHOLE + LASTS) / 2).unwrap();
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(opacity(LASTS), None);
    }

    #[test]
    fn a_region_counts_from_the_corner_of_its_display() {
        let display = CaptureItem::Display(1);
        // A display to the left of the main one, with a region 100 pixels inside.
        let bounds = PixelRect::new(-1_820, 100, 800, 600);
        let crop = Some(PixelRect::new(100, 100, 800, 600));
        let view = ClickView::new(
            clicked(&[(0, -1_720, 250, 7)]),
            &target(display, bounds, crop),
        );
        let mark = view.at(0)[0];
        assert_eq!((mark.x, mark.y), (200.0, 250.0));
        assert!((view.scale() - 1.5).abs() < f32::EPSILON);
    }

    #[test]
    fn a_window_shows_only_its_own_clicks_and_follows_its_place() {
        let bounds = PixelRect::new(300, 200, 800, 600);
        let clicks = clicked(&[(0, 310, 220, 7), (10, 310, 220, 8)]);
        let view = ClickView::new(clicks, &target(CaptureItem::Window(7), bounds, None));
        assert_eq!(view.at(20 * MS).len(), 1);
        assert_eq!((view.at(0)[0].x, view.at(0)[0].y), (10.0, 20.0));
        view.moved(PixelRect::new(305, 200, 800, 600));
        assert_eq!((view.at(0)[0].x, view.at(0)[0].y), (5.0, 20.0));
    }

    #[test]
    fn a_still_screen_is_drawn_until_the_circle_is_gone() {
        let bounds = PixelRect::new(0, 0, 800, 600);
        let view = ClickView::new(
            clicked(&[(1_000, 1, 1, 7)]),
            &target(CaptureItem::Display(1), bounds, None),
        );
        let step = 33 * MS;
        // The first one is the click itself, however old the picture is.
        assert_eq!(view.next_change(0, step), Some(1_000 * MS));
        let mut time = 1_000 * MS;
        let mut pictures = 0;
        while let Some(next) = view.next_change(time, step) {
            assert_eq!(next, time + step);
            time = next;
            pictures += 1;
        }
        assert_eq!(pictures, 16);
        // The last picture has no circle left.
        assert!(view.at(time).is_empty());
    }

    #[test]
    fn old_clicks_are_forgotten() {
        let clicks = clicked(&[(0, 1, 1, 7), (29_000, 1, 1, 7), (31_000, 1, 1, 7)]);
        assert_eq!(lock(&clicks.0).len(), 2);
    }
}
