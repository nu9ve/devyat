//! «EN EL AIRE»: the look Stalker holds while it records. Recording puts it with a hold; stopping releases it slowly,
//! and the agent gives back what each light showed, unless the person changed it meanwhile.

/// Stalker's hold in the agent.
pub const HOLD: &str = "stalker-recording";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnAir {
    Put(String),
    Release,
}

impl OnAir {
    /// What to do now, if anything. `is_holding` is whether Stalker or the agent says the hold is on: one left by a
    /// Stalker that quit while recording is released when the agent shows it.
    pub fn step(is_recording: bool, look: Option<&str>, is_holding: bool) -> Option<Self> {
        match look.filter(|look| !look.is_empty()) {
            Some(look) if is_recording && !is_holding => Some(Self::Put(look.into())),
            _ if !is_recording && is_holding => Some(Self::Release),
            _ => None,
        }
    }
}
