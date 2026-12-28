//! What one invocation of `notes.capture` does.

/// The two forms of `notes.capture`, its argument.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteMode {
    /// One press starts, the next one stops.
    #[default]
    Toggle,
    /// Records while the control or the key is held.
    Hold,
}

impl NoteMode {
    pub const ALL: [Self; 2] = [Self::Toggle, Self::Hold];

    pub fn name(self) -> &'static str {
        match self {
            Self::Toggle => "toggle",
            Self::Hold => "hold",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name() == name)
    }

    /// No argument, or one that is not known, is the toggle.
    pub fn from_argument(argument: Option<&str>) -> Self {
        argument.and_then(Self::from_name).unwrap_or_default()
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Toggle => "Alternar",
            Self::Hold => "Mantener para hablar",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteDecision {
    Start(NoteMode),
    Stop,
    Nothing,
}

/// `value` is surface §4's: 1 on press and 0 on release of a momentary action; `None` from the menu, a shortcut
/// or a plain press. Without a value a hold behaves as a toggle, so nothing is lost on an agent that does not
/// send releases.
pub fn decide(argument: Option<&str>, value: Option<f64>, capturing: bool) -> NoteDecision {
    let mode = NoteMode::from_argument(argument);
    match (mode, value.map(|value| value >= 0.5)) {
        (_, None) | (NoteMode::Toggle, Some(true)) => {
            if capturing {
                NoteDecision::Stop
            } else {
                NoteDecision::Start(mode)
            }
        }
        (NoteMode::Hold, Some(true)) if !capturing => NoteDecision::Start(NoteMode::Hold),
        (NoteMode::Hold, Some(false)) if capturing => NoteDecision::Stop,
        _ => NoteDecision::Nothing,
    }
}

/// The global shortcut in both forms with one key: a short tap toggles, and holding past [`Self::HOLD_AFTER_S`]
/// records until the key goes up. Times are seconds of any clock that only goes forward.
#[derive(Clone, Copy, Debug, Default)]
pub struct HotKeyNoteGesture {
    pressed_at: Option<f64>,
    /// The press that is down started the note being taken.
    has_started: bool,
}

impl HotKeyNoteGesture {
    pub const HOLD_AFTER_S: f64 = 0.45;

    pub fn press(&mut self, capturing: bool, at_s: f64) -> NoteDecision {
        if self.pressed_at.is_some() {
            // The key repeats while it is down.
            return NoteDecision::Nothing;
        }
        self.pressed_at = Some(at_s);
        self.has_started = !capturing;
        if capturing {
            NoteDecision::Stop
        } else {
            NoteDecision::Start(NoteMode::Toggle)
        }
    }

    pub fn release(&mut self, capturing: bool, at_s: f64) -> NoteDecision {
        let Self {
            pressed_at,
            has_started,
        } = std::mem::take(self);
        match pressed_at {
            Some(pressed) if has_started && capturing && at_s - pressed >= Self::HOLD_AFTER_S => {
                NoteDecision::Stop
            }
            _ => NoteDecision::Nothing,
        }
    }
}
