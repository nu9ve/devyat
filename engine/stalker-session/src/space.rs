//! How long a preset can record in the space that is left. The caller asks the system for the free space.

use crate::{Container, RecordingPreset, files};
use std::path::{Path, PathBuf};

/// Free space where new sessions go, and how long the selected preset could record there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LibrarySpace {
    pub available_bytes: i64,
    pub estimated_minutes: Option<i64>,
}

/// The audio of the machine, which decides part of the estimate.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioSpace {
    pub microphone_channels: i64,
    pub microphone_sample_rate: f64,
    pub container: Container,
    /// Bytes of one sample of one channel in `sources/`.
    pub backup_sample_bytes: i64,
}

impl Default for AudioSpace {
    /// A stereo microphone at 48 kHz on the Mac.
    fn default() -> Self {
        Self {
            microphone_channels: 2,
            microphone_sample_rate: 48_000.0,
            container: Container::QuickTime,
            backup_sample_bytes: 2,
        }
    }
}

impl LibrarySpace {
    /// Below this many minutes, or 2 GiB, Stalker asks before recording.
    pub const WARNING_MINUTES: i64 = 30;
    const WARNING_BYTES: i64 = 2 * 1024 * 1024 * 1024;

    pub fn new(available_bytes: i64, preset: &RecordingPreset, audio: &AudioSpace) -> Self {
        let per_minute = bytes_per_minute(preset, audio);
        Self {
            available_bytes,
            estimated_minutes: (per_minute > 0).then(|| available_bytes / per_minute),
        }
    }

    pub fn is_low(&self) -> bool {
        self.estimated_minutes
            .is_some_and(|minutes| minutes < Self::WARNING_MINUTES)
            || self.available_bytes < Self::WARNING_BYTES
    }
}

/// The nearest folder that exists, to ask its volume for the free space before the library is created. `None`
/// when its volume is not there.
pub fn volume_folder(library: &Path) -> Option<PathBuf> {
    files::require_mounted(library).ok()?;
    let library = std::path::absolute(library).ok()?;
    library
        .ancestors()
        .find(|folder| folder.exists())
        .map(Path::to_path_buf)
}

/// Estimate at the preset's video target, plus the copies of the audio written live and the voice made at the
/// end. Not an upper bound: the bitrate, the devices and the space used while closing vary.
pub fn bytes_per_minute(preset: &RecordingPreset, audio: &AudioSpace) -> i64 {
    /// Stereo at 48 kHz, one byte per sample.
    const STEREO: i64 = 48_000 * 2 * 60;
    /// AAC at 192 kbit/s inside `screen.mp4`.
    const EMBEDDED_AAC: i64 = 192_000 / 8 * 60;
    /// `mic.wav` is always 16-bit.
    const VOICE_SAMPLE: i64 = 2;

    let screens = 1 + preset.active_additional_displays().len() as i64;
    let video = preset.video_bitrate_mbps * 1_000_000 / 8 * 60 * screens;
    let channels = audio.microphone_channels.clamp(1, 64);
    let rate = if audio.microphone_sample_rate.is_finite() {
        audio.microphone_sample_rate.clamp(8_000.0, 384_000.0) as i64
    } else {
        48_000
    };
    // The backup keeps the voice's input alone unless every input is asked for.
    let kept = if preset.microphone_backup_input().is_some() {
        1
    } else {
        channels
    };
    let rendered = if preset.voice.is_active() {
        1
    } else {
        channels
    };
    let mut total = video;
    if preset.system_audio_enabled {
        total += STEREO * audio.backup_sample_bytes;
        total += match audio.container {
            Container::QuickTime => STEREO * 2,
            Container::Windows => EMBEDDED_AAC,
        };
    }
    if preset.microphone_enabled {
        total += rate * (kept * audio.backup_sample_bytes + rendered * VOICE_SAMPLE) * 60;
    }
    total
}
