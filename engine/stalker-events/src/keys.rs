//! Names of keys and modifiers in the contract, and which combinations are commands on each system.

use crate::{Platform, windows};

/// The modifiers held, with the contract's names: on Windows Win is `cmd` and Alt is `opt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Modifiers {
    pub ctrl: bool,
    pub opt: bool,
    pub shift: bool,
    pub cmd: bool,
    /// Fn, which only the Mac reports.
    pub function: bool,
    /// `opt` comes from AltGr, which types text like ⌥ on the Mac. It is not written: Windows also reports a
    /// Ctrl nobody pressed, and `ctrl` must leave it out ([`windows::modifiers`]).
    pub alt_gr: bool,
}

impl Modifiers {
    pub const NONE: Self = Self {
        ctrl: false,
        opt: false,
        shift: false,
        cmd: false,
        function: false,
        alt_gr: false,
    };

    /// The contract's names, in its order: `ctrl`, `opt`, `shift`, `cmd`, `fn`.
    pub fn names(self) -> Vec<String> {
        self.entries()
            .into_iter()
            .filter(|(_, held)| *held)
            .map(|(name, _)| name.to_owned())
            .collect()
    }

    /// Names it does not know are ignored.
    pub fn from_names<S: AsRef<str>>(names: &[S]) -> Self {
        let held = |name: &str| names.iter().any(|other| other.as_ref() == name);
        Self {
            ctrl: held("ctrl"),
            opt: held("opt"),
            shift: held("shift"),
            cmd: held("cmd"),
            function: held("fn"),
            alt_gr: false,
        }
    }

    pub fn is_held(self, name: &str) -> bool {
        self.entries().contains(&(name, true))
    }

    pub(crate) fn without_function(self) -> Self {
        Self {
            function: false,
            ..self
        }
    }

    fn entries(self) -> [(&'static str, bool); 5] {
        [
            ("ctrl", self.ctrl),
            ("opt", self.opt),
            ("shift", self.shift),
            ("cmd", self.cmd),
            ("fn", self.function),
        ]
    }
}

/// Name of a key whose meaning does not depend on the layout. `extended` is Windows' flag of the key, which
/// tells the numeric pad's Enter apart; the Mac ignores it.
pub fn special_key(platform: Platform, code: i64, extended: bool) -> Option<&'static str> {
    match platform {
        Platform::Mac => mac_special_key(code),
        Platform::Windows => windows::special_key(code, extended),
    }
}

/// Carbon's `kVK_*`.
fn mac_special_key(code: i64) -> Option<&'static str> {
    Some(match code {
        36 => "Return",
        76 => "Enter",
        48 => "Tab",
        49 => "Space",
        51 => "Backspace",
        117 => "Delete",
        53 => "Escape",
        123 => "ArrowLeft",
        124 => "ArrowRight",
        125 => "ArrowDown",
        126 => "ArrowUp",
        115 => "Home",
        119 => "End",
        116 => "PageUp",
        121 => "PageDown",
        114 => "Help",
        122 => "F1",
        120 => "F2",
        99 => "F3",
        118 => "F4",
        96 => "F5",
        97 => "F6",
        98 => "F7",
        100 => "F8",
        101 => "F9",
        109 => "F10",
        103 => "F11",
        111 => "F12",
        105 => "F13",
        107 => "F14",
        113 => "F15",
        106 => "F16",
        64 => "F17",
        79 => "F18",
        80 => "F19",
        90 => "F20",
        72 => "VolumeUp",
        73 => "VolumeDown",
        74 => "Mute",
        _ => return None,
    })
}

/// Keys that are only seen through `mods` events, and Caps Lock, which is never logged.
pub fn is_modifier_code(platform: Platform, code: i64) -> bool {
    match platform {
        Platform::Mac => (54..=63).contains(&code),
        Platform::Windows => code == windows::VK_CAPITAL || modifier_name(platform, code).is_some(),
    }
}

/// The modifier a key holds, either side of the keyboard.
pub fn modifier_name(platform: Platform, code: i64) -> Option<&'static str> {
    match platform {
        Platform::Mac => match code {
            54 | 55 => Some("cmd"),
            56 | 60 => Some("shift"),
            58 | 61 => Some("opt"),
            59 | 62 => Some("ctrl"),
            63 => Some("fn"),
            _ => None,
        },
        Platform::Windows => windows::modifier_name(code),
    }
}

/// macOS sets the Fn flag on these keys even when Fn is not pressed.
pub(crate) fn has_implicit_function(key: &str) -> bool {
    let is_function = key
        .strip_prefix('F')
        .is_some_and(|number| number.parse::<u8>().is_ok());
    is_function
        || matches!(
            key,
            "ArrowLeft"
                | "ArrowRight"
                | "ArrowDown"
                | "ArrowUp"
                | "Home"
                | "End"
                | "PageUp"
                | "PageDown"
                | "Delete"
                | "Help"
        )
}

/// Keys that make a `keySequences` run.
pub fn is_navigation(key: &str) -> bool {
    matches!(
        key,
        "ArrowLeft"
            | "ArrowRight"
            | "ArrowDown"
            | "ArrowUp"
            | "Tab"
            | "Return"
            | "Enter"
            | "Escape"
            | "Home"
            | "End"
            | "PageUp"
            | "PageDown"
    )
}

/// Whether the combination is a command instead of text.
///
/// - Mac: with ⌘ or ⌃. ⌥ types other characters.
/// - Windows: with Ctrl or Win, and also with Alt, which opens menus and switches windows. AltGr types text, and
///   so does Alt with the numeric pad (character codes).
pub fn is_command_like(platform: Platform, mods: Modifiers, code: i64) -> bool {
    mods.cmd
        || mods.ctrl
        || (platform == Platform::Windows
            && mods.opt
            && !mods.alt_gr
            && !windows::is_numpad_digit(code))
}

/// The key as a person reads it: `⏎`, `↓`, `P`.
pub fn symbol(key: &str) -> String {
    let symbol = match key {
        "Return" => "⏎",
        "Enter" => "⌤",
        "Tab" => "⇥",
        "Space" => "␣",
        "Backspace" => "⌫",
        "Delete" => "⌦",
        "Escape" => "⎋",
        "ArrowLeft" => "←",
        "ArrowRight" => "→",
        "ArrowDown" => "↓",
        "ArrowUp" => "↑",
        "Home" => "↖",
        "End" => "↘",
        "PageUp" => "⇞",
        "PageDown" => "⇟",
        _ if crate::text::count(key) == 1 => return key.to_uppercase(),
        _ => key,
    };
    symbol.to_owned()
}

/// `["cmd", "shift"]` and `p` give `⇧⌘P`: the contract's symbols on every system.
pub fn combo<S: AsRef<str>>(mods: &[S], key: &str) -> String {
    let symbols = [
        ("ctrl", "⌃"),
        ("opt", "⌥"),
        ("shift", "⇧"),
        ("cmd", "⌘"),
        ("fn", "fn"),
    ];
    let mut text: String = symbols
        .iter()
        .filter(|(name, _)| mods.iter().any(|held| held.as_ref() == *name))
        .map(|(_, symbol)| *symbol)
        .collect();
    text.push_str(&symbol(key));
    text
}
