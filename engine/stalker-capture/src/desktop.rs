//! The windows that can be recorded, as Windows lists them. [`crate::sources`] turns them into sources.

use crate::apps;
use crate::com;
use crate::displays::PhysicalPixels;
use crate::geometry::PixelRect;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWINDOWATTRIBUTE, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GWL_EXSTYLE, GetShellWindow, GetWindowLongW, GetWindowTextW, IsIconic, IsWindow,
    IsWindowVisible, WINDOW_EX_STYLE, WS_EX_APPWINDOW, WS_EX_TOOLWINDOW,
};
use windows::core::BOOL;

/// The desktop, the taskbars and the surfaces of Windows itself.
const SHELL_CLASSES: [&str; 5] = [
    "Progman",
    "WorkerW",
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "Windows.UI.Core.CoreWindow",
];
const SMALLEST: i32 = 16;

/// A window that can be recorded.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct OpenWindow {
    pub handle: isize,
    pub title: String,
    pub process: u32,
    /// What is seen of it, without its shadow.
    pub bounds: PixelRect,
    /// The display it is on, or most of it.
    pub display: isize,
}

/// The windows that can be recorded now, from front to back, without Stalker's own.
pub(crate) fn recordable() -> Vec<OpenWindow> {
    let _pixels = PhysicalPixels::new();
    let mut windows: Vec<HWND> = Vec::new();
    // SAFETY: `collect` runs only during this call, while `windows` is alive and nobody else uses it.
    let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut windows as isize)) };
    windows.into_iter().filter_map(describe).collect()
}

pub(crate) fn is_open(handle: isize) -> bool {
    // SAFETY: takes any value.
    unsafe { IsWindow(Some(HWND(handle as *mut _))) }.as_bool()
}

/// Where a window is seen now. `None` while it is minimized, when Windows puts it far away.
pub(crate) fn shown_bounds(handle: isize) -> Option<PixelRect> {
    let window = HWND(handle as *mut _);
    // SAFETY: takes any value; a window that no longer exists is not minimized.
    if unsafe { IsIconic(window) }.as_bool() {
        return None;
    }
    let bounds: PixelRect = attribute::<RECT>(window, DWMWA_EXTENDED_FRAME_BOUNDS)?.into();
    (bounds.width > 0 && bounds.height > 0).then_some(bounds)
}

unsafe extern "system" fn collect(window: HWND, windows: LPARAM) -> BOOL {
    // SAFETY: `recordable` passes a pointer to its own vector, alive during the enumeration.
    unsafe { (*(windows.0 as *mut Vec<HWND>)).push(window) };
    true.into()
}

/// What decides whether a window is offered.
struct Traits<'a> {
    is_visible: bool,
    /// Hidden by Windows: on another virtual desktop, or an app that is suspended.
    is_cloaked: bool,
    style: WINDOW_EX_STYLE,
    class: &'a str,
    title: &'a str,
    size: (i32, i32),
}

impl Traits<'_> {
    fn is_recordable(&self) -> bool {
        // Palettes and floating bars stay out unless they ask for a place in the taskbar.
        let is_tool =
            self.style.contains(WS_EX_TOOLWINDOW) && !self.style.contains(WS_EX_APPWINDOW);
        self.is_visible
            && !self.is_cloaked
            && !is_tool
            && !self.title.trim().is_empty()
            && self.size.0 >= SMALLEST
            && self.size.1 >= SMALLEST
            && !SHELL_CLASSES.contains(&self.class)
    }
}

fn describe(window: HWND) -> Option<OpenWindow> {
    let handle = window.0 as isize;
    // SAFETY: both take any value or none.
    let (is_visible, shell) = unsafe { (IsWindowVisible(window).as_bool(), GetShellWindow()) };
    // Most windows are invisible: leave before asking anything else.
    if !is_visible || window == shell {
        return None;
    }
    let bounds = shown_bounds(handle)?;
    let title = title(window);
    // SAFETY: takes any value; a window that no longer exists gives 0.
    let style = unsafe { GetWindowLongW(window, GWL_EXSTYLE) };
    let traits = Traits {
        is_visible,
        is_cloaked: attribute::<u32>(window, DWMWA_CLOAKED).is_some_and(|reason| reason != 0),
        style: WINDOW_EX_STYLE(style as u32),
        class: &apps::class_name(window),
        title: &title,
        size: (bounds.width, bounds.height),
    };
    if !traits.is_recordable() {
        return None;
    }
    let process = apps::window_process(handle)?;
    if apps::is_own(process) {
        return None;
    }
    // SAFETY: takes any value and always answers with a display.
    let display = unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST) };
    Some(OpenWindow {
        handle,
        title,
        process,
        bounds,
        display: display.0 as isize,
    })
}

fn title(window: HWND) -> String {
    let mut buffer = [0u16; 1_024];
    // SAFETY: the buffer outlives the call. For windows of other processes it reads the title that Windows
    // keeps, so an app that does not respond cannot block it.
    let length = unsafe { GetWindowTextW(window, &mut buffer) };
    com::text(&buffer[..usize::try_from(length).unwrap_or(0)])
}

fn attribute<T: Default>(window: HWND, name: DWMWINDOWATTRIBUTE) -> Option<T> {
    let mut value = T::default();
    // SAFETY: only called with `RECT` and `u32`, the types of the two attributes asked, and with their size.
    unsafe { DwmGetWindowAttribute(window, name, (&raw mut value).cast(), size_of::<T>() as u32) }
        .ok()?;
    Some(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Traits<'static> {
        Traits {
            is_visible: true,
            is_cloaked: false,
            style: WINDOW_EX_STYLE(0),
            class: "Editor",
            title: "Notas",
            size: (800, 600),
        }
    }

    #[test]
    fn only_windows_a_person_sees_are_offered() {
        assert!(editor().is_recordable());
        let hidden = [
            Traits {
                is_visible: false,
                ..editor()
            },
            Traits {
                is_cloaked: true,
                ..editor()
            },
            Traits {
                title: "  ",
                ..editor()
            },
            Traits {
                size: (800, 15),
                ..editor()
            },
            Traits {
                class: "Shell_TrayWnd",
                ..editor()
            },
            Traits {
                style: WS_EX_TOOLWINDOW,
                ..editor()
            },
        ];
        assert!(hidden.iter().all(|window| !window.is_recordable()));
        let palette = Traits {
            style: WS_EX_TOOLWINDOW | WS_EX_APPWINDOW,
            ..editor()
        };
        assert!(palette.is_recordable());
    }
}
