//! Where the scene window shows its picture on the desktop, so that the picture of a display does not have itself
//! inside, and inside that, without end.
//!
//! Windows can only leave a window out of a capture by hiding it from every app, and this one is there to be shared.
//! What is covered by another window stays as it is: with the scene behind what is being shown, nothing is hidden.

use crate::shape::without;
use stalker_capture::geometry::PixelRect;
use std::sync::atomic::{AtomicIsize, Ordering};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::WindowsAndMessaging::{
    GW_HWNDPREV, GWL_EXSTYLE, GetClientRect, GetWindow, GetWindowDisplayAffinity, GetWindowLongW,
    IsIconic, IsWindowVisible, WDA_NONE, WS_EX_LAYERED, WS_EX_TRANSPARENT,
};

/// The order of the windows can change while it is read, so the walk has an end.
const MOST: usize = 1_000;

/// The scene window while there is one, for whoever captures a display.
#[derive(Debug, Default)]
pub(crate) struct OwnWindow(AtomicIsize);

impl OwnWindow {
    pub fn set(&self, window: Option<isize>) {
        self.0.store(window.unwrap_or(0), Ordering::Release);
    }

    /// Its picture in pixels of the desktop, covered or not.
    pub fn bounds(&self) -> Option<PixelRect> {
        let window = self.handle()?;
        // SAFETY: the calls only read, take any handle and fail with one that is gone.
        unsafe {
            if IsIconic(window).as_bool() || !IsWindowVisible(window).as_bool() {
                return None;
            }
            let (mut inside, mut corner) = (RECT::default(), POINT::default());
            GetClientRect(window, &mut inside).ok()?;
            ClientToScreen(window, &mut corner)
                .as_bool()
                .then(|| PixelRect::new(corner.x, corner.y, inside.right, inside.bottom))
        }
    }

    /// The parts of `bounds` that no other window covers.
    pub fn seen(&self, bounds: PixelRect) -> Vec<PixelRect> {
        let mut seen = vec![bounds];
        let Some(mut window) = self.handle() else {
            return Vec::new();
        };
        for _ in 0..MOST {
            // SAFETY: takes any handle. It fails after the one on top.
            let Ok(above) = (unsafe { GetWindow(window, GW_HWNDPREV) }) else {
                break;
            };
            if let Some(cover) = opaque(above) {
                seen = without(&seen, cover);
            }
            if seen.is_empty() {
                break;
            }
            window = above;
        }
        seen
    }

    fn handle(&self) -> Option<HWND> {
        let window = self.0.load(Ordering::Acquire);
        (window != 0).then_some(HWND(window as *mut _))
    }
}

/// What a window hides of the ones below in a capture. `None` when it can be seen through, or is not in it.
fn opaque(window: HWND) -> Option<PixelRect> {
    // SAFETY: the calls only read, take any handle and fail with one that is gone; the outputs outlive them and have
    // the size that is said.
    unsafe {
        if !IsWindowVisible(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        let style = GetWindowLongW(window, GWL_EXSTYLE) as u32;
        if style & (WS_EX_LAYERED.0 | WS_EX_TRANSPARENT.0) != 0 {
            return None;
        }
        let mut affinity = WDA_NONE.0;
        if GetWindowDisplayAffinity(window, &mut affinity).is_ok() && affinity != WDA_NONE.0 {
            return None;
        }
        let mut cloaked = 0u32;
        let read = DwmGetWindowAttribute(
            window,
            DWMWA_CLOAKED,
            (&raw mut cloaked).cast(),
            size_of::<u32>() as u32,
        );
        if read.is_ok() && cloaked != 0 {
            return None;
        }
        let mut bounds = RECT::default();
        DwmGetWindowAttribute(
            window,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            (&raw mut bounds).cast(),
            size_of::<RECT>() as u32,
        )
        .ok()?;
        Some(PixelRect::from(bounds))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_a_window_nothing_is_hidden() {
        let own = OwnWindow::default();
        assert_eq!(own.bounds(), None);
        assert_eq!(own.seen(PixelRect::new(0, 0, 10, 10)), []);
        // One that is already gone.
        own.set(Some(1));
        assert_eq!(own.bounds(), None);
        own.set(None);
        assert_eq!(own.bounds(), None);
    }
}
