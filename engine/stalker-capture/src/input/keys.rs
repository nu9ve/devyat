//! From what the keyboard hook gets to a key of the log: which modifiers are held, whether it repeats, what it
//! types. The layout is a [`Layout`], so nothing here calls Windows.

use super::signal::{HeldKeys, RawKey};
use super::text::{Composer, Typed};
use stalker_events::{
    Modifiers, Platform, is_command_like, is_modifier_code, special_key, windows,
};

const VK_SHIFT: usize = 0x10;
const VK_CONTROL: usize = 0x11;
const VK_MENU: usize = 0x12;
const VK_CAPITAL: u16 = 0x14;
const VK_LCONTROL: u16 = 0xA2;
const VK_RMENU: u16 = 0xA5;
/// A character that a program types, without a key.
const VK_PACKET: u16 = 0xE7;

/// A key down again this soon is the keyboard repeating it: Windows waits one second at most before the first
/// repetition. Later, its release was lost.
const REPEAT_LIMIT: i64 = 1_100_000;

/// The keyboard layout of the app in front.
pub(super) trait Layout {
    /// Whether the right Alt is AltGr.
    fn has_alt_gr(&self) -> bool;
    /// The character printed on a key.
    fn base(&self, vk: u16, scan: u32) -> Option<String>;
    /// What a key types with the keyboard in a state (0x80 for a key down, 1 for a lock on), without changing
    /// the system's dead keys.
    fn typed(&self, vk: u16, scan: u32, state: &[u8; 256]) -> Typed;
}

/// A key ready for the log.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct KeyStep {
    pub vk: u16,
    pub extended: bool,
    pub down: bool,
    pub mods: Modifiers,
    pub base: Option<String>,
    pub chars: Option<String>,
    pub repeat: bool,
    /// It writes or erases text, so it says something about what was typed.
    pub is_text: bool,
}

impl KeyStep {
    pub fn is_modifier(&self) -> bool {
        is_modifier_code(Platform::Windows, i64::from(self.vk))
    }
}

/// The keyboard as the hook has seen it.
#[derive(Debug)]
pub(super) struct Keyboard {
    held: HeldKeys,
    caps_lock: bool,
    /// When each key last went down, while it is down.
    downs: [Option<i64>; 256],
    composer: Composer,
}

impl Keyboard {
    pub fn new(held: HeldKeys, caps_lock: bool) -> Self {
        Self {
            held,
            caps_lock,
            downs: [None; 256],
            composer: Composer::default(),
        }
    }

    /// The modifiers held, one step each, for the start of the log.
    pub fn held_steps(&self, layout: &dyn Layout) -> Vec<KeyStep> {
        let mut held = HeldKeys::default();
        self.held
            .keys()
            .map(|vk| {
                held = held.with(vk, true);
                modifier_step(vk, true, held, layout)
            })
            .collect()
    }

    /// The steps of an event: usually one, with the releases that were lost before it. `wants_text` is false
    /// when no text may be kept, and then none is asked for.
    pub fn read(&mut self, key: RawKey, layout: &dyn Layout, wants_text: bool) -> Vec<KeyStep> {
        let code = i64::from(key.vk);
        if windows::is_alt_gr_control(code, key.scan) {
            return Vec::new();
        }
        let mut steps = self.lost_releases(key, layout);
        self.held = key.held.with(key.vk, key.down);
        let repeat = self.track(key);
        if key.vk == VK_CAPITAL && key.down && !repeat {
            self.caps_lock = !self.caps_lock;
        }
        let mods = modifiers(self.held, layout);
        let is_modifier = is_modifier_code(Platform::Windows, code);
        let special = special_key(Platform::Windows, code, key.extended);
        let is_text = !is_modifier
            && !is_command_like(Platform::Windows, mods, code)
            && special.is_none_or(|name| matches!(name, "Space" | "Backspace"));
        let mut step = KeyStep {
            vk: key.vk,
            extended: key.extended,
            down: key.down,
            mods,
            base: None,
            chars: None,
            repeat,
            is_text,
        };
        if key.down && !is_modifier && !(is_text && wants_text) {
            // An accent does not join a letter typed after something else, or after what must not be known.
            self.composer.clear();
        }
        if is_text && key.down && wants_text {
            step.chars = self.type_key(key, mods, layout);
        }
        if key.vk == VK_PACKET {
            step.base.clone_from(&step.chars);
        } else if special.is_none() && !is_modifier && (!is_text || wants_text) {
            step.base = layout.base(key.vk, key.scan);
        }
        steps.push(step);
        steps
    }

    /// The hooks missed what happened: another desktop, an app with more privileges, or they were dropped.
    pub fn forget(&mut self) {
        self.downs = [None; 256];
        self.composer.clear();
    }

    /// Another app is in front: a pending accent stays with the one before.
    pub fn forget_accent(&mut self) {
        self.composer.clear();
    }

    fn type_key(&mut self, key: RawKey, mods: Modifiers, layout: &dyn Layout) -> Option<String> {
        if key.vk == VK_PACKET {
            return self.composer.packet(key.scan as u16);
        }
        if mods.opt && !mods.alt_gr {
            // Alt with the numeric pad: its digits are a character code, not text.
            return None;
        }
        let typed = layout.typed(key.vk, key.scan, &self.state(key.vk, mods));
        let text = self.composer.next(typed)?;
        (!text.contains(char::is_control)).then_some(text)
    }

    /// Modifiers that were down and Windows says are up, although nobody saw them go.
    fn lost_releases(&self, key: RawKey, layout: &dyn Layout) -> Vec<KeyStep> {
        let mut held = self.held;
        self.held
            .keys()
            .filter(|vk| *vk != key.vk && !key.held.has(*vk))
            .map(|vk| {
                held = held.with(vk, false);
                modifier_step(vk, false, held, layout)
            })
            .collect()
    }

    /// Notes the key and says whether it repeats.
    fn track(&mut self, key: RawKey) -> bool {
        let Some(down) = self.downs.get_mut(usize::from(key.vk)) else {
            return false;
        };
        let before = std::mem::replace(down, key.down.then_some(key.t));
        key.down && before.is_some_and(|before| key.t - before <= REPEAT_LIMIT)
    }

    fn state(&self, vk: u16, mods: Modifiers) -> [u8; 256] {
        let mut state = [0_u8; 256];
        let mut press = |key: usize| {
            if let Some(key) = state.get_mut(key) {
                *key = 0x80;
            }
        };
        self.held.keys().for_each(|key| press(usize::from(key)));
        if mods.shift {
            press(VK_SHIFT);
        }
        if mods.alt_gr {
            // To a layout, AltGr is Ctrl and Alt.
            [
                VK_CONTROL,
                VK_MENU,
                usize::from(VK_LCONTROL),
                usize::from(VK_RMENU),
            ]
            .into_iter()
            .for_each(&mut press);
        }
        press(usize::from(vk));
        state[usize::from(VK_CAPITAL)] = u8::from(self.caps_lock);
        state
    }
}

pub(super) fn modifiers(held: HeldKeys, layout: &dyn Layout) -> Modifiers {
    windows::modifiers(layout.has_alt_gr(), |vk| {
        u16::try_from(vk).is_ok_and(|vk| held.has(vk))
    })
}

fn modifier_step(vk: u16, down: bool, held: HeldKeys, layout: &dyn Layout) -> KeyStep {
    KeyStep {
        vk,
        extended: false,
        down,
        mods: modifiers(held, layout),
        base: None,
        chars: None,
        repeat: false,
        is_text: false,
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// A small Spanish keyboard: letters, `´` as a dead key, and `@` with AltGr+2.
    pub struct Spanish;

    pub const ACUTE: u16 = 0xDE;

    impl Layout for Spanish {
        fn has_alt_gr(&self) -> bool {
            true
        }

        fn base(&self, vk: u16, _scan: u32) -> Option<String> {
            match vk {
                ACUTE => Some("´".to_owned()),
                0x30..=0x5A => {
                    char::from_u32(u32::from(vk)).map(|key| key.to_ascii_lowercase().to_string())
                }
                _ => None,
            }
        }

        fn typed(&self, vk: u16, _scan: u32, state: &[u8; 256]) -> Typed {
            let is_down = |key: usize| state[key] & 0x80 != 0;
            if is_down(VK_CONTROL) && is_down(VK_MENU) {
                return if vk == 0x32 {
                    Typed::Text("@".to_owned())
                } else {
                    Typed::Nothing
                };
            }
            match vk {
                ACUTE => Typed::Dead('´'),
                0x20 => Typed::Text(" ".to_owned()),
                0x08 => Typed::Text("\u{8}".to_owned()),
                _ => match self.base(vk, 0) {
                    Some(key) if is_down(VK_SHIFT) != (state[0x14] & 1 != 0) => {
                        Typed::Text(key.to_uppercase())
                    }
                    Some(key) => Typed::Text(key),
                    None => Typed::Nothing,
                },
            }
        }
    }

    pub fn raw(t: i64, vk: u16, down: bool, held: &[u16]) -> RawKey {
        RawKey {
            t,
            vk,
            scan: 0,
            extended: false,
            down,
            held: HeldKeys::read(|key| held.contains(&key)),
        }
    }

    fn keyboard() -> Keyboard {
        Keyboard::new(HeldKeys::default(), false)
    }

    fn one(keyboard: &mut Keyboard, key: RawKey) -> KeyStep {
        let mut steps = keyboard.read(key, &Spanish, true);
        assert_eq!(steps.len(), 1);
        steps.remove(0)
    }

    #[test]
    fn letters_shift_and_caps_lock() {
        let mut keyboard = keyboard();
        assert_eq!(
            one(&mut keyboard, raw(1, 0x41, true, &[])).chars.as_deref(),
            Some("a")
        );
        let shifted = one(&mut keyboard, raw(2, 0x42, true, &[0xA0]));
        assert_eq!(shifted.chars.as_deref(), Some("B"));
        assert_eq!(shifted.base.as_deref(), Some("b"));
        one(&mut keyboard, raw(3, 0xA0, false, &[0xA0]));
        one(&mut keyboard, raw(3, 0x14, true, &[]));
        one(&mut keyboard, raw(4, 0x14, false, &[]));
        assert_eq!(
            one(&mut keyboard, raw(5, 0x41, true, &[])).chars.as_deref(),
            Some("A")
        );
    }

    #[test]
    fn an_accent_is_composed_and_does_not_cross_apps() {
        let mut keyboard = keyboard();
        assert_eq!(one(&mut keyboard, raw(1, ACUTE, true, &[])).chars, None);
        assert_eq!(
            one(&mut keyboard, raw(2, 0x41, true, &[])).chars.as_deref(),
            Some("á")
        );
        one(&mut keyboard, raw(3, ACUTE, true, &[]));
        keyboard.forget_accent();
        assert_eq!(
            one(&mut keyboard, raw(4, 0x45, true, &[])).chars.as_deref(),
            Some("e")
        );
    }

    #[test]
    fn alt_gr_types_and_its_made_up_control_is_dropped() {
        let mut keyboard = keyboard();
        let made_up = RawKey {
            scan: 0x21D,
            ..raw(1, 0xA2, true, &[])
        };
        assert!(keyboard.read(made_up, &Spanish, true).is_empty());
        let alt_gr = one(&mut keyboard, raw(1, 0xA5, true, &[0xA2]));
        assert_eq!(alt_gr.mods.names(), ["opt"]);
        let at = one(&mut keyboard, raw(2, 0x32, true, &[0xA2, 0xA5]));
        assert_eq!(at.chars.as_deref(), Some("@"));
        assert!(at.is_text);
        // Windows releases its Ctrl first. That is not a release of the person's.
        let steps = keyboard.read(raw(3, 0xA5, false, &[0xA5]), &Spanish, true);
        assert!(steps.iter().all(|step| !step.mods.ctrl));
        assert_eq!(steps.last().unwrap().mods, Modifiers::NONE);
    }

    #[test]
    fn commands_are_not_text() {
        let mut keyboard = keyboard();
        let copy = one(&mut keyboard, raw(1, 0x43, true, &[0xA2]));
        assert!(!copy.is_text);
        assert_eq!((copy.base.as_deref(), copy.chars), (Some("c"), None));
        let mut keyboard = Keyboard::new(HeldKeys::default(), false);
        assert!(!one(&mut keyboard, raw(2, 0x25, true, &[])).is_text);
        assert!(!one(&mut keyboard, raw(3, 0x0D, true, &[])).is_text);
        for vk in [0x20, 0x08] {
            assert!(one(&mut keyboard, raw(4, vk, true, &[])).is_text);
        }
    }

    #[test]
    fn without_permission_no_text_is_asked_for() {
        let mut keyboard = keyboard();
        let steps = keyboard.read(raw(1, 0x41, true, &[]), &Spanish, false);
        assert_eq!((&steps[0].base, &steps[0].chars), (&None, &None));
        assert!(steps[0].is_text);
        // An accent typed where it cannot be known does not appear on the next letter.
        keyboard.read(raw(2, ACUTE, true, &[]), &Spanish, false);
        assert_eq!(
            one(&mut keyboard, raw(3, 0x41, true, &[])).chars.as_deref(),
            Some("a")
        );
    }

    #[test]
    fn a_held_key_repeats_and_a_lost_release_does_not() {
        let mut keyboard = keyboard();
        assert!(!one(&mut keyboard, raw(0, 0x43, true, &[])).repeat);
        assert!(one(&mut keyboard, raw(500_000, 0x43, true, &[])).repeat);
        assert!(one(&mut keyboard, raw(530_000, 0x43, true, &[])).repeat);
        assert!(!one(&mut keyboard, raw(5_000_000, 0x43, true, &[])).repeat);
        one(&mut keyboard, raw(5_100_000, 0x43, false, &[]));
        assert!(!one(&mut keyboard, raw(5_200_000, 0x43, true, &[])).repeat);
    }

    #[test]
    fn a_modifier_released_unseen_is_released_before_the_next_key() {
        let mut keyboard = keyboard();
        one(&mut keyboard, raw(1, 0xA2, true, &[]));
        let steps = keyboard.read(raw(2, 0x41, true, &[]), &Spanish, true);
        assert_eq!(steps.len(), 2);
        assert_eq!((steps[0].vk, steps[0].down), (0xA2, false));
        assert_eq!(steps[0].mods, Modifiers::NONE);
        assert_eq!(steps[1].chars.as_deref(), Some("a"));
    }

    #[test]
    fn what_was_held_at_the_start_comes_first() {
        let held = HeldKeys::read(|vk| vk == 0xA0 || vk == 0xA2);
        let steps = Keyboard::new(held, false).held_steps(&Spanish);
        let names: Vec<_> = steps.iter().map(|step| step.mods.names()).collect();
        assert_eq!(names, [vec!["shift"], vec!["ctrl", "shift"]]);
    }

    #[test]
    fn a_character_typed_by_a_program_is_its_own_key() {
        let mut keyboard = keyboard();
        let packet = RawKey {
            scan: 0xF1,
            ..raw(1, VK_PACKET, true, &[])
        };
        let step = one(&mut keyboard, packet);
        assert_eq!(
            (step.base.as_deref(), step.chars.as_deref()),
            (Some("ñ"), Some("ñ"))
        );
    }
}
