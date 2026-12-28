//! Names inside a bundle. Importers accept only these.

use crate::TrackKind;

pub const SOURCES: &str = "sources";
pub const EVENTS: &str = "events.ndjson";
pub const HIGHLIGHTS: &str = "highlights.json";
pub const VOICE_WAV: &str = "mic.wav";
pub const VOICE_CAF: &str = "mic.caf";

/// `screen`, `screen-2`… The first of each kind has no number.
pub fn track_id(kind: TrackKind, index: usize) -> String {
    format!("{}{}", kind.as_str(), suffix(index))
}

/// The files a session is made of, fixed when it is created. Every track of one session has the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Container {
    /// The Mac: QuickTime for the picture and for the audio sources.
    #[default]
    QuickTime,
    /// Windows (`stalker-clipper` 1.8): fragmented MP4 for the picture, WAV or RF64 for the audio sources.
    Windows,
}

impl Container {
    const ALL: [Self; 2] = [Self::QuickTime, Self::Windows];

    fn extension(self, kind: TrackKind) -> &'static str {
        match (self, kind) {
            (Self::QuickTime, _) => ".mov",
            (Self::Windows, TrackKind::Screen) => ".mp4",
            (Self::Windows, _) => ".wav",
        }
    }

    /// Path of a track's file inside the bundle, always with `/`.
    pub fn path(self, kind: TrackKind, index: usize) -> String {
        format!("{}{}{}", stem(kind), suffix(index), self.extension(kind))
    }

    /// The container whose contract names include `path` for `kind`, if any.
    pub fn of(path: &str, kind: TrackKind) -> Option<Self> {
        Self::ALL.into_iter().find(|container| {
            path.strip_prefix(stem(kind))
                .and_then(|rest| rest.strip_suffix(container.extension(kind)))
                .is_some_and(|number| is_number(number, kind))
        })
    }
}

/// Path of a track's file in a session of the Mac: [`Container::QuickTime`].
pub fn path(kind: TrackKind, index: usize) -> String {
    Container::QuickTime.path(kind, index)
}

/// Whether `path` is one of the contract's names for `kind`: up to 99 screens and 999 audio segments, in any
/// container.
pub fn is_valid(path: &str, kind: TrackKind) -> bool {
    Container::of(path, kind).is_some()
}

/// Nothing for the first file, or `-` and a number without leading zeros.
fn is_number(number: &str, kind: TrackKind) -> bool {
    let digits = if kind == TrackKind::Screen { 2 } else { 3 };
    number.is_empty()
        || number.strip_prefix('-').is_some_and(|number| {
            (1..=digits).contains(&number.len())
                && number.bytes().all(|byte| byte.is_ascii_digit())
                && !number.starts_with('0')
        })
}

fn stem(kind: TrackKind) -> &'static str {
    match kind {
        TrackKind::Screen => "screen",
        TrackKind::SystemAudio => "sources/system",
        TrackKind::Microphone => "sources/mic",
    }
}

fn suffix(index: usize) -> String {
    if index <= 1 {
        String::new()
    } else {
        format!("-{index}")
    }
}
