//! Whether the hooks are still there. Windows drops a hook that took too long and says nothing, so the worker
//! compares, once per second, what the system says it received with what the hooks saw.

use windows::Win32::Foundation::POINT;
use windows::Win32::System::SystemInformation::GetTickCount;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

/// An input this recent may still be on its way to the hooks.
const SLACK_MS: i32 = 250;

/// One look at the system.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Sample {
    /// When the system got its last input, of any kind, in ms of `GetTickCount`.
    pub last_input: u32,
    /// The pointer, or `None` when another desktop has it.
    pub cursor: Option<(i32, i32)>,
}

impl Sample {
    pub fn now() -> Self {
        let mut info = LASTINPUTINFO {
            cbSize: size_of::<LASTINPUTINFO>() as u32,
            dwTime: 0,
        };
        // SAFETY: the structure says its size and outlives the call.
        let known = unsafe { GetLastInputInfo(&mut info) }.as_bool();
        Self {
            last_input: if known { info.dwTime } else { 0 },
            cursor: cursor(),
        }
    }
}

/// The pointer in physical pixels, for a thread that sees them. Windows answers only to the desktop that has the
/// input, so `None` also means that UAC, the lock screen or Ctrl+Alt+Del took it.
pub(super) fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT::default();
    // SAFETY: the output outlives the call.
    unsafe { GetCursorPos(&mut point) }
        .ok()
        .map(|()| (point.x, point.y))
}

/// Milliseconds since the PC started, which wrap around every 49 days.
pub(super) fn tick_count() -> u32 {
    // SAFETY: takes nothing and cannot fail.
    unsafe { GetTickCount() }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Health {
    Fine,
    /// There was input that the hooks may not have seen. Installing them again costs nothing.
    Doubtful,
    /// There was input that they had to see.
    Lost,
}

/// `seen` is the time of the last input of the hooks. `has_mouse` is whether the mouse has one: without it, an
/// input nobody saw can be a click.
pub(super) fn assess(before: Sample, now: Sample, seen: u32, has_mouse: bool) -> Health {
    let unseen = now.last_input.wrapping_sub(seen).cast_signed() > SLACK_MS;
    let is_new = now.last_input != before.last_input;
    if !unseen || !is_new {
        return Health::Fine;
    }
    let moved = now.cursor.is_some() && now.cursor != before.cursor;
    match (has_mouse, moved) {
        (true, true) => Health::Lost,
        (true, false) => Health::Doubtful,
        (false, true) => Health::Fine,
        (false, false) => Health::Doubtful,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(last_input: u32, x: i32) -> Sample {
        Sample {
            last_input,
            cursor: Some((x, 0)),
        }
    }

    #[test]
    fn hooks_that_see_everything_are_fine() {
        let before = sample(1_000, 0);
        assert_eq!(assess(before, before, 1_000, true), Health::Fine);
        assert_eq!(assess(before, sample(1_900, 5), 1_900, true), Health::Fine);
        // The last one is still on its way.
        assert_eq!(assess(before, sample(1_900, 5), 1_700, true), Health::Fine);
        // Nothing new since the last look, which already answered for it.
        assert_eq!(assess(before, sample(1_000, 9), 100, true), Health::Fine);
    }

    #[test]
    fn a_pointer_that_moves_unseen_means_they_were_dropped() {
        let before = sample(1_000, 0);
        assert_eq!(assess(before, sample(1_900, 5), 1_000, true), Health::Lost);
        assert_eq!(
            assess(before, sample(1_900, 0), 1_000, true),
            Health::Doubtful
        );
        // Without a hook for the mouse its moves prove nothing.
        assert_eq!(assess(before, sample(1_900, 5), 1_000, false), Health::Fine);
        assert_eq!(
            assess(before, sample(1_900, 0), 1_000, false),
            Health::Doubtful
        );
    }

    #[test]
    fn the_counter_can_wrap_around() {
        let before = sample(u32::MAX - 10, 0);
        assert_eq!(assess(before, sample(500, 5), 450, true), Health::Fine);
        assert_eq!(
            assess(before, sample(500, 5), u32::MAX - 10, true),
            Health::Lost
        );
    }
}
