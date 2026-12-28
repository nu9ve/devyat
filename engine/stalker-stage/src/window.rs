//! The window that is shared in a call: a normal one, with its title, that keeps the shape of the scene. It has a
//! thread of its own, since Windows holds the messages while someone drags it. It draws nothing; that is
//! [`crate::stage`].

use crate::shape::{
    Border, Edge, Placement, first_place, height_for, inside, keep_aspect, least_width,
};
use crate::win::{or, spawn};
use crate::{Error, Result, code, lock};
use stalker_capture::geometry::PixelRect;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, GetMonitorInfoW, GetStockObject, HBRUSH, HMONITOR, MONITOR_DEFAULTTONEAREST,
    MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint,
    MonitorFromRect, MonitorFromWindow,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_SHIFT};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetClientRect, GetMessageW, GetWindowLongPtrW, GetWindowRect, HICON, HWND_NOTOPMOST,
    HWND_TOPMOST, IDC_ARROW, IsIconic, IsZoomed, LoadCursorW, MINMAXINFO, MSG, PostMessageW,
    PostQuitMessage, RegisterClassExW, SIZE_MINIMIZED, SW_RESTORE, SW_SHOWNORMAL, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, TranslateMessage, WINDOW_EX_STYLE, WM_APP, WM_CLOSE, WM_DESTROY, WM_DPICHANGED,
    WM_EXITSIZEMOVE, WM_GETMINMAXINFO, WM_KEYDOWN, WM_NCCREATE, WM_SIZE, WM_SIZING, WMSZ_BOTTOM,
    WMSZ_BOTTOMLEFT, WMSZ_LEFT, WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT, WNDCLASSEXW,
    WS_OVERLAPPEDWINDOW,
};
use windows::core::{HSTRING, PCWSTR, w};

const CLASS: PCWSTR = w!("Nu9veStalkerScene");
const TITLE: PCWSTR = w!("Escena · Stalker");

/// The scene has another shape: the window follows it, as wide as it was.
const RESHAPE: u32 = WM_APP + 1;
/// The person asked for it again: it comes back and to the front.
const RAISE: u32 = WM_APP + 2;
/// Its surface is gone, so it can go too.
const LEAVE: u32 = WM_APP + 3;

/// What happens in the window, from its thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WindowEvent {
    /// The person closed it. It is still there until [`Window::close`].
    Closing,
    /// It was minimized, or it came back.
    Minimized(bool),
    /// The person left it here.
    Placed(Placement),
}

pub(crate) type OnEvent = Box<dyn Fn(WindowEvent) + Send>;

pub(crate) struct Window {
    handle: isize,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

struct Shared {
    /// The size of its picture: the width in the upper half.
    size: AtomicU64,
    aspect: Mutex<f64>,
}

/// What the procedure of the window has at hand. Only its thread sees it.
struct Desk {
    shared: Arc<Shared>,
    on_event: OnEvent,
}

impl Window {
    /// Opens it in front, where the person left it if that is still on a screen.
    pub fn open(aspect: f64, place: Option<Placement>, on_event: OnEvent) -> Result<Self> {
        let shared = Arc::new(Shared {
            size: AtomicU64::new(0),
            aspect: Mutex::new(aspect),
        });
        let desk = Desk {
            shared: Arc::clone(&shared),
            on_event,
        };
        let (ready, opened) = sync_channel(1);
        let thread = spawn("stalker-scene-window", move || {
            run(desk, aspect, place, &ready);
        })?;
        let handle = opened.recv().unwrap_or_else(|_| {
            Err(Error::new(
                code::SCENE,
                "No se pudo abrir la ventana de escena.",
            ))
        })?;
        Ok(Self {
            handle,
            shared,
            thread: Some(thread),
        })
    }

    pub fn handle(&self) -> isize {
        self.handle
    }

    /// Width and height of its picture. Zero while it is minimized.
    pub fn size(&self) -> (u32, u32) {
        let both = self.shared.size.load(Ordering::Acquire);
        ((both >> 32) as u32, both as u32)
    }

    pub fn reshape(&self, aspect: f64) {
        let before = std::mem::replace(&mut *lock(&self.shared.aspect), aspect);
        if (before - aspect).abs() > f64::EPSILON {
            self.post(RESHAPE);
        }
    }

    pub fn raise(&self) {
        self.post(RAISE);
    }

    /// Returns when it is gone. Its surface has to go first.
    pub fn close(mut self) {
        self.leave();
    }

    fn leave(&mut self) {
        if let Some(thread) = self.thread.take() {
            self.post(LEAVE);
            let _ = thread.join();
        }
    }

    fn post(&self, message: u32) {
        // SAFETY: takes any handle, and fails when the window is gone.
        let _ = unsafe { PostMessageW(Some(window(self.handle)), message, WPARAM(0), LPARAM(0)) };
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        self.leave();
    }
}

fn window(handle: isize) -> HWND {
    HWND(handle as *mut _)
}

fn run(desk: Desk, aspect: f64, place: Option<Placement>, ready: &SyncSender<Result<isize>>) {
    // It outlives the window, whose procedure uses it: the messages end when the window is destroyed.
    let desk = Box::new(desk);
    let window = match create(&desk, aspect, place) {
        Ok(window) => window,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let _ = ready.send(Ok(window.0 as isize));
    raise(window);
    let mut message = MSG::default();
    // SAFETY: the output outlives the calls. It is 0 after `PostQuitMessage` and -1 when it fails.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        // SAFETY: a message that Windows just wrote.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
}

fn create(desk: &Desk, aspect: f64, place: Option<Placement>) -> Result<HWND> {
    let instance = register().map_err(or("No se pudo preparar la ventana de escena"))?;
    let frame = first_frame(aspect, place);
    let desk: *const Desk = desk;
    // SAFETY: the class is registered, the texts are constants, and the desk outlives the window.
    let window = unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            CLASS,
            TITLE,
            WS_OVERLAPPEDWINDOW,
            frame.x,
            frame.y,
            frame.width,
            frame.height,
            None,
            None,
            Some(instance),
            Some(desk.cast()),
        )
    }
    .map_err(or("No se pudo abrir la ventana de escena"))?;
    let is_dark = windows::core::BOOL::from(true);
    // SAFETY: a live window of this thread, and a value of the size that is said. Only the looks depend on it.
    unsafe {
        let _ = DwmSetWindowAttribute(
            window,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const is_dark).cast(),
            size_of_val(&is_dark) as u32,
        );
        // Windows ignores the first one of a program that was started hidden, as the engine is.
        let _ = ShowWindow(window, SW_SHOWNORMAL);
        let _ = ShowWindow(window, SW_SHOWNORMAL);
    }
    Ok(window)
}

/// The class lives as long as the process.
fn register() -> windows::core::Result<HINSTANCE> {
    static CLASS_MADE: OnceLock<windows::core::Result<()>> = OnceLock::new();
    // SAFETY: the handle of this program is always valid.
    let instance = HINSTANCE::from(unsafe { GetModuleHandleW(None) }?);
    let made = CLASS_MADE.get_or_init(|| {
        let icon = icon();
        // SAFETY: the texts are constants, the procedure has the right signature, and the class is copied.
        unsafe {
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(procedure),
                hInstance: instance,
                hIcon: icon,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                lpszClassName: CLASS,
                ..Default::default()
            };
            if RegisterClassExW(&class) == 0 {
                return Err(windows::core::Error::from_thread());
            }
        }
        Ok(())
    });
    made.clone().map(|()| instance)
}

/// The one of the app, whose program is next to the engine or right above. Without it, the one of Windows.
fn icon() -> HICON {
    let engine = std::env::current_exe().unwrap_or_default();
    let folders = engine.ancestors().skip(1).take(2);
    for program in folders.map(|folder| folder.join("Stalker.exe")) {
        if !program.is_file() {
            continue;
        }
        let mut icon = HICON::default();
        // SAFETY: the path and the output outlive the call, and there is room for the one icon it asks for.
        let count =
            unsafe { ExtractIconExW(&HSTRING::from(&*program), 0, Some(&mut icon), None, 1) };
        if count > 0 && !icon.is_invalid() {
            return icon;
        }
    }
    HICON::default()
}

// Where it is

fn border(dpi: u32) -> Border {
    let mut frame = RECT::default();
    // SAFETY: the output outlives the call. If it failed the border would be zero, which only changes the shape.
    let _ = unsafe {
        AdjustWindowRectExForDpi(
            &mut frame,
            WS_OVERLAPPEDWINDOW,
            false,
            WINDOW_EX_STYLE(0),
            dpi,
        )
    };
    Border {
        width: frame.right - frame.left,
        height: frame.bottom - frame.top,
    }
}

fn first_frame(aspect: f64, place: Option<Placement>) -> PixelRect {
    let known = place.and_then(|place| {
        let rect = PixelRect::new(place.x, place.y, place.width, place.height);
        // SAFETY: the rectangle outlives the call.
        let monitor = unsafe { MonitorFromRect(&RECT::from(rect), MONITOR_DEFAULTTONULL) };
        (!monitor.is_invalid() && place.width > 0).then_some((place, monitor))
    });
    match known {
        Some((place, monitor)) => {
            let dpi = dpi_of(monitor);
            let width = place.width.max(least_width(dpi));
            let (width, height) = inside(free_part(monitor), width, border(dpi), aspect);
            PixelRect::new(place.x, place.y, width, height)
        }
        None => {
            // SAFETY: takes a point and always finds the main monitor.
            let monitor = unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) };
            let dpi = dpi_of(monitor);
            first_place(free_part(monitor), dpi, border(dpi), aspect)
        }
    }
}

fn dpi_of(monitor: HMONITOR) -> u32 {
    let (mut across, mut down) = (0, 0);
    // SAFETY: the outputs outlive the call, which fails with a monitor that is gone.
    let read = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down) };
    if read.is_ok() && across > 0 {
        across
    } else {
        96
    }
}

/// A monitor without its taskbar.
fn free_part(monitor: HMONITOR) -> PixelRect {
    let mut information = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    // SAFETY: the output has its size written and outlives the call.
    if unsafe { GetMonitorInfoW(monitor, &mut information) }.as_bool() {
        information.rcWork.into()
    } else {
        PixelRect::new(0, 0, 1_280, 720)
    }
}

fn frame_of(window: HWND) -> Option<PixelRect> {
    let mut frame = RECT::default();
    // SAFETY: the output outlives the call.
    unsafe { GetWindowRect(window, &mut frame) }.ok()?;
    Some(frame.into())
}

fn dpi(window: HWND) -> u32 {
    // SAFETY: takes any handle; it is 0 for one that is gone.
    match unsafe { GetDpiForWindow(window) } {
        0 => 96,
        dpi => dpi,
    }
}

fn is_normal(window: HWND) -> bool {
    // SAFETY: both take any handle.
    unsafe { !IsIconic(window).as_bool() && !IsZoomed(window).as_bool() }
}

fn place(window: HWND, frame: PixelRect) {
    // SAFETY: a live window of this thread.
    let _ = unsafe {
        SetWindowPos(
            window,
            None,
            frame.x,
            frame.y,
            frame.width,
            frame.height,
            SWP_NOZORDER | SWP_NOACTIVATE,
        )
    };
}

/// To the front. Windows only gives the keyboard to who the person is using, and this may not be it yet; the window
/// is seen anyway.
fn raise(window: HWND) {
    // SAFETY: a live window of this thread.
    unsafe {
        if IsIconic(window).as_bool() {
            let _ = ShowWindow(window, SW_RESTORE);
        }
        if !SetForegroundWindow(window).as_bool() {
            let still = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            let _ = SetWindowPos(window, Some(HWND_TOPMOST), 0, 0, 0, 0, still);
            let _ = SetWindowPos(window, Some(HWND_NOTOPMOST), 0, 0, 0, 0, still);
        }
    }
}

// Its messages

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if message == WM_NCCREATE {
        // SAFETY: with this message Windows gives what `CreateWindowExW` got, whose parameter is the desk.
        unsafe {
            let created = &*(lparam.0 as *const CREATESTRUCTW);
            SetWindowLongPtrW(window, GWLP_USERDATA, created.lpCreateParams as isize);
        }
    }
    // SAFETY: it is zero, or the desk that `run` keeps while there are messages.
    let desk = unsafe { (GetWindowLongPtrW(window, GWLP_USERDATA) as *const Desk).as_ref() };
    // SAFETY: the parameters are those of this message.
    let answer = desk.and_then(|desk| unsafe { desk.answer(window, message, wparam, lparam) });
    // SAFETY: the parameters go on as they came.
    answer.unwrap_or_else(|| unsafe { DefWindowProcW(window, message, wparam, lparam) })
}

impl Desk {
    /// `None` leaves it to Windows.
    ///
    /// # Safety
    /// The parameters are those that Windows gave with `message`.
    unsafe fn answer(
        &self,
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> Option<LRESULT> {
        const DONE: Option<LRESULT> = Some(LRESULT(0));
        match message {
            WM_SIZE => {
                let is_minimized = wparam.0 == SIZE_MINIMIZED as usize;
                let size = if is_minimized {
                    0
                } else {
                    let (width, height) = (lparam.0 & 0xFFFF, (lparam.0 >> 16) & 0xFFFF);
                    ((width as u64) << 32) | height as u64
                };
                let before = self.shared.size.swap(size, Ordering::AcqRel);
                if (before == 0) != (size == 0) {
                    self.tell(WindowEvent::Minimized(size == 0));
                }
                DONE
            }
            WM_SIZING => {
                // SAFETY: with this message the parameter is the rectangle, to read and to change.
                let frame = unsafe { &mut *(lparam.0 as *mut RECT) };
                let dpi = dpi(window);
                *frame = keep_aspect(
                    PixelRect::from(*frame),
                    edge(wparam.0 as u32),
                    border(dpi),
                    self.aspect(),
                    least_width(dpi),
                )
                .into();
                Some(LRESULT(1))
            }
            WM_GETMINMAXINFO => {
                // SAFETY: with this message the parameter is these limits, to read and to change.
                let limits = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                let dpi = dpi(window);
                let (border, width) = (border(dpi), least_width(dpi));
                limits.ptMinTrackSize = POINT {
                    x: width + border.width,
                    y: height_for(width, self.aspect()) + border.height,
                };
                DONE
            }
            WM_EXITSIZEMOVE => {
                self.tell_place(window);
                DONE
            }
            WM_DPICHANGED => {
                // SAFETY: with this message the parameter is the rectangle Windows proposes.
                let proposed = PixelRect::from(unsafe { *(lparam.0 as *const RECT) });
                let border = border((wparam.0 & 0xFFFF) as u32);
                let height = if is_normal(window) {
                    let width = proposed.width - border.width;
                    height_for(width, self.aspect()) + border.height
                } else {
                    proposed.height
                };
                let frame = PixelRect::new(proposed.x, proposed.y, proposed.width, height);
                place(window, frame);
                DONE
            }
            WM_KEYDOWN => self.press(wparam.0).then(|| {
                self.tell(WindowEvent::Closing);
                LRESULT(0)
            }),
            // The surface goes before the window: `LEAVE` comes when it did.
            WM_CLOSE => {
                self.tell(WindowEvent::Closing);
                DONE
            }
            RESHAPE => {
                self.reshape(window);
                DONE
            }
            RAISE => {
                raise(window);
                DONE
            }
            LEAVE => {
                self.tell_place(window);
                // SAFETY: a live window of this thread.
                let _ = unsafe { DestroyWindow(window) };
                DONE
            }
            WM_DESTROY => {
                // SAFETY: ends the loop of this thread.
                unsafe { PostQuitMessage(0) };
                DONE
            }
            _ => None,
        }
    }

    /// Whether the key closes it: Ctrl+Mayús+0, as the menu says, or Ctrl+W, as on the Mac. The first is global while
    /// the interface has it, and then it never arrives here.
    fn press(&self, key: usize) -> bool {
        // SAFETY: takes any key and only reads.
        let is_down = |key: u16| unsafe { GetKeyState(i32::from(key)) } < 0;
        if !is_down(VK_CONTROL.0) {
            return false;
        }
        match u8::try_from(key) {
            Ok(b'0') => is_down(VK_SHIFT.0),
            Ok(b'W') => !is_down(VK_SHIFT.0),
            _ => false,
        }
    }

    fn reshape(&self, window: HWND) {
        let Some(frame) = frame_of(window).filter(|_| is_normal(window)) else {
            return;
        };
        let border = border(dpi(window));
        // SAFETY: takes any handle and always finds a monitor.
        let monitor = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
        let (width, height) = inside(
            free_part(monitor),
            frame.width - border.width,
            border,
            self.aspect(),
        );
        place(window, PixelRect::new(frame.x, frame.y, width, height));
    }

    fn aspect(&self) -> f64 {
        *lock(&self.shared.aspect)
    }

    fn tell(&self, event: WindowEvent) {
        (self.on_event)(event);
    }

    /// Only what the person chose: neither maximized nor minimized.
    fn tell_place(&self, window: HWND) {
        let Some(frame) = frame_of(window).filter(|_| is_normal(window)) else {
            return;
        };
        let mut picture = RECT::default();
        // SAFETY: the output outlives the call.
        if unsafe { GetClientRect(window, &mut picture) }.is_ok() {
            self.tell(WindowEvent::Placed(Placement {
                x: frame.x,
                y: frame.y,
                width: picture.right,
                height: picture.bottom,
            }));
        }
    }
}

fn edge(dragged: u32) -> Edge {
    Edge {
        is_left: [WMSZ_LEFT, WMSZ_TOPLEFT, WMSZ_BOTTOMLEFT].contains(&dragged),
        is_top: [WMSZ_TOP, WMSZ_TOPLEFT, WMSZ_TOPRIGHT].contains(&dragged),
        is_vertical: [WMSZ_TOP, WMSZ_BOTTOM].contains(&dragged),
    }
}

/// These open no window: `tests` of the stage would steal the keyboard of whoever is working.
#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{WMSZ_BOTTOMRIGHT, WMSZ_RIGHT};

    #[test]
    fn each_side_says_what_rules() {
        let both = |dragged| {
            let edge = edge(dragged);
            (edge.is_left, edge.is_top, edge.is_vertical)
        };
        assert_eq!(both(WMSZ_LEFT), (true, false, false));
        assert_eq!(both(WMSZ_RIGHT), (false, false, false));
        assert_eq!(both(WMSZ_TOP), (false, true, true));
        assert_eq!(both(WMSZ_BOTTOM), (false, false, true));
        assert_eq!(both(WMSZ_TOPLEFT), (true, true, false));
        assert_eq!(both(WMSZ_BOTTOMRIGHT), (false, false, false));
    }

    #[test]
    fn a_place_that_is_on_no_screen_is_forgotten() {
        let far = Placement {
            x: -900_000,
            y: -900_000,
            width: 960,
            height: 540,
        };
        let aspect = 16.0 / 9.0;
        assert_eq!(first_frame(aspect, Some(far)), first_frame(aspect, None));
    }
}
