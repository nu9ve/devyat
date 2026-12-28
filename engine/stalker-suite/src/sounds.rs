//! What each moment of Stalker sounds like (nu9ve-sound-v1), after `StalkerSounds.swift`. The engine says the
//! moment ([`SoundMoment::cue`], the `sound` event); the interface plays it, with the person's volume and theme.
//!
//! The edges of a recording sound outside it: the start before the countdown, the end once the capture is
//! closed. The pages and windows of the interface sound by themselves and are not here, nor does the bubble of a note:
//! it sounds as it comes in and as it bursts, and only when it is on screen.

/// The person's `sounds_while_recording`: the values of `while_recording` in nu9ve-sound-v1 §7.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WhileRecording {
    #[default]
    KeepPlaying,
    /// Only results and notices sound.
    QuietInterface,
    QuietAll,
}

impl WhileRecording {
    pub fn name(self) -> &'static str {
        match self {
            Self::KeepPlaying => "keep_playing",
            Self::QuietInterface => "quiet_interface",
            Self::QuietAll => "quiet_all",
        }
    }

    /// `quiet` is what earlier versions kept.
    pub fn from_name(name: &str) -> Option<Self> {
        if name == "quiet" {
            return Some(Self::QuietAll);
        }
        [Self::KeepPlaying, Self::QuietInterface, Self::QuietAll]
            .into_iter()
            .find(|policy| policy.name() == name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SoundMoment {
    RecordingStarts,
    CountdownCancelled,
    RecordingSaved,
    RecordingFailed,
    Marker,
}

impl SoundMoment {
    pub const ALL: [Self; 5] = [
        Self::RecordingStarts,
        Self::CountdownCancelled,
        Self::RecordingSaved,
        Self::RecordingFailed,
        Self::Marker,
    ];

    /// How a finished recording sounds.
    pub fn saved(has_failed: bool) -> Self {
        if has_failed {
            Self::RecordingFailed
        } else {
            Self::RecordingSaved
        }
    }

    /// `cue` of the engine's `sound` event.
    pub fn cue(self) -> &'static str {
        match self {
            Self::RecordingStarts => "recording_starts",
            Self::CountdownCancelled => "countdown_cancelled",
            Self::RecordingSaved => "recording_saved",
            Self::RecordingFailed => "recording_failed",
            Self::Marker => "marker",
        }
    }

    /// The component signal of nu9ve-sound-v1 §2 that the interface plays for it.
    pub fn signal(self) -> &'static str {
        match self {
            Self::RecordingStarts => "toggleOn",
            Self::CountdownCancelled => "toggleOff",
            Self::RecordingSaved => "jobSucceeded",
            Self::RecordingFailed => "jobFailed",
            Self::Marker => "select",
        }
    }

    /// A result, and not the interface answering to a hand.
    fn is_result(self) -> bool {
        matches!(self, Self::RecordingSaved | Self::RecordingFailed)
    }

    /// Whether it sounds while someone on this machine records (nu9ve-recording-v1 `quiet`). The end of a
    /// recording always does: its capture is already closed, though the signal may still say otherwise. All of
    /// them sound with Stalker in the background: they are its own surface in front.
    pub fn plays(self, while_recording: WhileRecording, is_recording: bool) -> bool {
        !is_recording || self.is_result() || while_recording == WhileRecording::KeepPlaying
    }
}
