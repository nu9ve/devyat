use crate::keys::modifier_name;
use crate::{InputEvent, InputEventKind, Modifiers, Platform};

/// Turns readings of the modifiers into `mods` lines, one per change of the whole snapshot.
///
/// On the Mac only the transition of virtual key 63 proves Fn: arrows and F-keys carry its flag by themselves.
#[derive(Clone, Debug)]
pub struct ModifierState {
    platform: Platform,
    last: Option<Modifiers>,
    function_down: bool,
}

impl ModifierState {
    const MAC_FN: i64 = 63;

    pub fn new(platform: Platform) -> Self {
        Self {
            platform,
            last: None,
            function_down: false,
        }
    }

    /// `code` is the key that changed and `raw` what is held after it. `None` when the snapshot is the same,
    /// as when one Ctrl is released with the other still down, or a held key repeats.
    pub fn update(&mut self, t: i64, code: i64, raw: Modifiers) -> Option<InputEvent> {
        if self.platform == Platform::Mac && code == Self::MAC_FN {
            self.function_down = raw.function;
        }
        let mods = Modifiers {
            function: self.function_down,
            alt_gr: false,
            ..raw
        };
        if self.last == Some(mods) {
            return None;
        }
        let previous = self.last.replace(mods).unwrap_or_default();
        let mut event = InputEvent::new(t, InputEventKind::Mods);
        // An empty list explicitly releases every modifier.
        event.mods = Some(mods.names());
        if let Some(name) = modifier_name(self.platform, code)
            && previous.is_held(name) != mods.is_held(name)
        {
            event.code = Some(code);
            event.key = Some(name.to_owned());
            event.phase = Some(if mods.is_held(name) { "down" } else { "up" }.to_owned());
        }
        Some(event)
    }
}
