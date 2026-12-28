//! What Windows calls keys, modifiers, the wheel and clipboard formats, in the contract's terms. Only numbers
//! and names: the hook reads the system and asks here.

use crate::Modifiers;

const VK_BACK: i64 = 0x08;
const VK_SHIFT: i64 = 0x10;
const VK_CONTROL: i64 = 0x11;
const VK_MENU: i64 = 0x12;
pub(crate) const VK_CAPITAL: i64 = 0x14;
pub(crate) const VK_INSERT: i64 = 0x2D;
pub(crate) const VK_DELETE: i64 = 0x2E;
const VK_LWIN: i64 = 0x5B;
const VK_RWIN: i64 = 0x5C;
const VK_NUMPAD0: i64 = 0x60;
const VK_NUMPAD9: i64 = 0x69;
const VK_LSHIFT: i64 = 0xA0;
const VK_RSHIFT: i64 = 0xA1;
const VK_LCONTROL: i64 = 0xA2;
const VK_RCONTROL: i64 = 0xA3;
const VK_LMENU: i64 = 0xA4;
const VK_RMENU: i64 = 0xA5;

/// Position units of one notch of the wheel: three lines of 16.
const NOTCH: f64 = 48.0;

/// Virtual key → name in the contract, for keys whose meaning does not depend on the layout. The ones the Mac
/// does not have (`Insert`, `PrintScreen`, `ContextMenu`, media keys) follow the web's names.
pub fn special_key(vk: i64, extended: bool) -> Option<&'static str> {
    Some(match vk {
        VK_BACK => "Backspace",
        0x09 => "Tab",
        // The numeric pad's Enter is the extended one.
        0x0D if extended => "Enter",
        0x0D => "Return",
        0x13 => "Pause",
        0x1B => "Escape",
        0x20 => "Space",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x23 => "End",
        0x24 => "Home",
        0x25 => "ArrowLeft",
        0x26 => "ArrowUp",
        0x27 => "ArrowRight",
        0x28 => "ArrowDown",
        0x2C => "PrintScreen",
        VK_INSERT => "Insert",
        VK_DELETE => "Delete",
        0x2F => "Help",
        0x5D => "ContextMenu",
        0x70..=0x87 => return function_key(vk),
        0x90 => "NumLock",
        0x91 => "ScrollLock",
        0xAD => "Mute",
        0xAE => "VolumeDown",
        0xAF => "VolumeUp",
        0xB0 => "MediaTrackNext",
        0xB1 => "MediaTrackPrevious",
        0xB2 => "MediaStop",
        0xB3 => "MediaPlayPause",
        _ => return None,
    })
}

fn function_key(vk: i64) -> Option<&'static str> {
    const NAMES: [&str; 24] = [
        "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14",
        "F15", "F16", "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
    ];
    usize::try_from(vk - 0x70)
        .ok()
        .and_then(|index| NAMES.get(index).copied())
}

pub(crate) fn modifier_name(vk: i64) -> Option<&'static str> {
    match vk {
        VK_CONTROL | VK_LCONTROL | VK_RCONTROL => Some("ctrl"),
        VK_MENU | VK_LMENU | VK_RMENU => Some("opt"),
        VK_SHIFT | VK_LSHIFT | VK_RSHIFT => Some("shift"),
        VK_LWIN | VK_RWIN => Some("cmd"),
        _ => None,
    }
}

pub(crate) fn is_numpad_digit(vk: i64) -> bool {
    (VK_NUMPAD0..=VK_NUMPAD9).contains(&vk)
}

/// The character of a key when the layout gives none: letters, digits and the numeric pad, whose virtual keys
/// are fixed.
pub fn base_character(vk: i64) -> Option<char> {
    let code = u8::try_from(vk).ok()?;
    Some(match code {
        b'0'..=b'9' | b'A'..=b'Z' => char::from(code).to_ascii_lowercase(),
        0x60..=0x69 => char::from(code - 0x60 + b'0'),
        0x6A => '*',
        0x6B => '+',
        0x6D => '-',
        0x6E => '.',
        0x6F => '/',
        _ => return None,
    })
}

/// The modifiers held, from a reading of each key (`GetAsyncKeyState`). Inside a low-level hook the key of the
/// event itself is not in that state yet: `is_down` must answer for it with the event.
///
/// With a layout that has AltGr, the right Alt is AltGr and the left Ctrl Windows adds to it is left out.
pub fn modifiers(layout_has_alt_gr: bool, is_down: impl Fn(i64) -> bool) -> Modifiers {
    let right_alt = is_down(VK_RMENU);
    let alt_gr = layout_has_alt_gr && right_alt;
    Modifiers {
        ctrl: is_down(VK_RCONTROL) || (is_down(VK_LCONTROL) && !alt_gr),
        opt: is_down(VK_LMENU) || right_alt,
        shift: is_down(VK_LSHIFT) || is_down(VK_RSHIFT),
        cmd: is_down(VK_LWIN) || is_down(VK_RWIN),
        function: false,
        alt_gr,
    }
}

/// The Ctrl that Windows makes up right before AltGr, by its scan code in the hook. The hook drops it: at that
/// moment the right Alt is not down yet, so [`modifiers`] cannot tell.
pub fn is_alt_gr_control(vk: i64, scan_code: u32) -> bool {
    vk == VK_LCONTROL && scan_code == 0x21D
}

/// A wheel delta (120 per notch) as `[dx, dy]` with the Mac's signs: up and left are positive.
pub fn wheel(delta: i32, horizontal: bool) -> [f64; 2] {
    let distance = f64::from(delta) / 120.0 * NOTCH;
    if horizontal {
        [-distance, 0.0]
    } else {
        [0.0, distance]
    }
}

/// Name of a predefined clipboard format, which `GetClipboardFormatName` does not give.
pub fn standard_format_name(format: u32) -> Option<&'static str> {
    Some(match format {
        1 => "CF_TEXT",
        2 => "CF_BITMAP",
        3 => "CF_METAFILEPICT",
        6 => "CF_TIFF",
        7 => "CF_OEMTEXT",
        8 => "CF_DIB",
        13 => "CF_UNICODETEXT",
        14 => "CF_ENHMETAFILE",
        15 => "CF_HDROP",
        16 => "CF_LOCALE",
        17 => "CF_DIBV5",
        _ => return None,
    })
}
