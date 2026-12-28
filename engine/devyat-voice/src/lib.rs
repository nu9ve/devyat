//! The voice and every other sound of devyat, without devices: levels, the voice's processor, when a track has
//! signal, the WAV files of a session and `mic.wav`, and what a voice note keeps.
//!
//! The rules are those of `apps/mac/Sources/DevyatCapture` (`VoiceProcessing.swift`, `MediaWriter.swift`,
//! `AudioMonitor.swift`, `SessionFinalizer.swift`, `NoteRecorder.swift`) and `apps/mac/Sources/DevyatCore/VoiceNotes.swift`.
//!
//! Samples are always `f32`, interleaved, with their channels and rate next to them. Times of a session are
//! ticks of 100 ns from its epoch: see [`TICKS_PER_SECOND`].

mod activity;
mod capture_file;
mod level;
mod monitor;
pub mod notes;
mod processor;
mod render;
mod resample;
pub mod trim;
pub mod wav;

pub use activity::{
    ActivityTracker, AudioTrackStats, MICROPHONE_THRESHOLD_DB, SYSTEM_THRESHOLD_DB, Span,
};
pub use capture_file::{CAPTURE, CAPTURE_INFO, CaptureInfo, NoteAnalysis, NoteCapture, NotePart};
pub use devyat_session::{Error, Result};
pub use level::{SILENCE_DB, decibels, mono, peak, rms_db};
pub use monitor::{Levels, MonitorMeter, TestResult, TestTake};
pub use processor::{VoiceLevelAnalyzer, VoiceProcessor, metered_peak};
pub use render::{render_voice, voice_sources};
pub use resample::Resampler;
pub use wav::{Placed, SampleFormat, WavReader, WavWriter, WaveFormat};

/// Ticks of the session clock in a second: `timescale` of its `MediaTime`.
pub const TICKS_PER_SECOND: i64 = 10_000_000;

/// The frame that sounds `ticks` after the epoch, to the nearest one. Before the epoch it is 0.
pub fn frame_at(ticks: i64, sample_rate: u32) -> u64 {
    let scaled = i128::from(ticks.max(0)) * i128::from(sample_rate);
    let second = i128::from(TICKS_PER_SECOND);
    u64::try_from((scaled + second / 2) / second).unwrap_or(u64::MAX)
}

/// The `code` of the errors that only this crate returns; the rest are `devyat_session::code`.
pub mod code {
    /// The audio cannot be read: another format, or a damaged file.
    pub const INVALID_AUDIO: &str = "invalid_audio";
    /// There is no audio to work with.
    pub const NO_AUDIO: &str = "no_audio";
    /// A buffer is older than the one before it.
    pub const OUT_OF_ORDER: &str = "audio_out_of_order";
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(code::INVALID_AUDIO, message)
}

/// A failure of the file system, with the file's name.
fn storage(action: &str, path: &std::path::Path, error: &std::io::Error) -> Error {
    let name = path.file_name().unwrap_or(path.as_os_str());
    Error::new(
        devyat_session::code::STORAGE,
        format!("No se pudo {action} {}: {error}.", name.to_string_lossy()),
    )
}
