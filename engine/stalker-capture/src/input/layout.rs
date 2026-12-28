//! The keyboard layout of the window in front, asked to Windows.

use super::keys::Layout;
use super::signal::HeldKeys;
use super::text::Typed;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, HKL, ToUnicodeEx, VK_CAPITAL,
};
use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

/// Leaves the dead keys of the system as they are (Windows 10 1607).
const KEEP_STATE: u32 = 1 << 2;
/// The virtual keys that a layout gives characters to.
const WRITING_KEYS: [std::ops::RangeInclusive<u16>; 4] =
    [0x30..=0x39, 0x41..=0x5A, 0xBA..=0xC0, 0xDB..=0xE2];

pub(super) struct ActiveLayout {
    handle: HKL,
    has_alt_gr: bool,
}

impl ActiveLayout {
    pub fn new() -> Self {
        let mut layout = Self {
            // SAFETY: takes any thread; 0 is this one.
            handle: unsafe { GetKeyboardLayout(0) },
            has_alt_gr: false,
        };
        layout.has_alt_gr = layout.finds_alt_gr();
        layout.refresh();
        layout
    }

    /// Each window has its own layout, and the person can change it at any time.
    pub fn refresh(&mut self) {
        // SAFETY: both take any value or none; without a window in front the thread is 0.
        let handle = unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
            if thread == 0 {
                return;
            }
            GetKeyboardLayout(thread)
        };
        // The windows of the console do not say theirs.
        if handle.is_invalid() || handle == self.handle {
            return;
        }
        self.handle = handle;
        self.has_alt_gr = self.finds_alt_gr();
    }

    /// Its name in the header of the log: language and variant, as `0000080A`.
    pub fn name(&self) -> String {
        format!("{:08X}", self.handle.0 as usize as u32)
    }

    /// Whether some key types something with Ctrl and Alt.
    fn finds_alt_gr(&self) -> bool {
        let mut state = [0_u8; 256];
        for key in [0x11, 0x12, 0xA2, 0xA5] {
            state[key] = 0x80;
        }
        WRITING_KEYS
            .into_iter()
            .flatten()
            .any(|vk| match self.typed(vk, 0, &state) {
                Typed::Nothing => false,
                Typed::Dead(_) => true,
                Typed::Text(text) => !text.contains(char::is_control),
            })
    }
}

impl Layout for ActiveLayout {
    fn has_alt_gr(&self) -> bool {
        self.has_alt_gr
    }

    fn base(&self, vk: u16, scan: u32) -> Option<String> {
        match self.typed(vk, scan, &[0; 256]) {
            Typed::Nothing => None,
            Typed::Dead(accent) => Some(accent.to_string()),
            Typed::Text(text) => Some(text),
        }
    }

    fn typed(&self, vk: u16, scan: u32, state: &[u8; 256]) -> Typed {
        let mut buffer = [0_u16; 8];
        // SAFETY: the state and the buffer outlive the call, which knows their lengths.
        let count = unsafe {
            ToUnicodeEx(
                u32::from(vk),
                scan,
                state,
                &mut buffer,
                KEEP_STATE,
                Some(self.handle),
            )
        };
        let length = usize::try_from(count.unsigned_abs()).unwrap_or(0);
        let text = String::from_utf16_lossy(&buffer[..length.min(buffer.len())]);
        match count {
            0 => Typed::Nothing,
            1.. => Typed::Text(text),
            _ => text.chars().next().map_or(Typed::Nothing, Typed::Dead),
        }
    }
}

/// Whether a key is down now, for the whole system.
pub(super) fn is_down(vk: u16) -> bool {
    // SAFETY: takes any virtual key.
    unsafe { GetAsyncKeyState(i32::from(vk)) < 0 }
}

pub(super) fn held_now() -> HeldKeys {
    HeldKeys::read(is_down)
}

pub(super) fn caps_lock_is_on() -> bool {
    // SAFETY: takes any virtual key. The low bit is the state of a lock.
    unsafe { GetKeyState(i32::from(VK_CAPITAL.0)) & 1 != 0 }
}
