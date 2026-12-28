//! Micrófono, audio de la computadora y el monitor.
//!
//! - [`devices`]: the inputs there are, which one a preset means, and what changes while something runs.
//! - [`microphone`]: one input, with its own rate and every channel.
//! - [`system`]: what the computer plays, all of it or some apps, always as [`AudioFormat::SYSTEM`].
//! - [`source`]: the files of one track, `sources/*.wav`, written on their own thread.
//! - [`monitor`]: the meters, the test and the live listening of Configuración.
//! - [`note`]: the microphone of a voice note, and [`m4a`] the file it ends in.
//! - [`permission`]: whether Windows lets anyone hear the microphone.
//!
//! A capture has one thread and hands everything to an [`AudioSink`]. Dropping it stops it: no call to its sink
//! is in progress or comes after. Nothing runs between captures.

mod client;
mod com_object;
pub mod devices;
mod format;
pub mod m4a;
pub mod microphone;
mod mixer;
pub mod monitor;
pub mod note;
pub mod permission;
mod playback;
mod processes;
mod queue;
mod segments;
mod silence;
pub mod source;
pub mod system;
mod worker;

use crate::Error;
use crate::clock::{Epoch, TICKS_PER_SECOND};

/// The `code` of the errors that only the sound has.
pub mod code {
    /// Windows does not let Stalker hear the microphone: see [`super::permission`].
    pub const MICROPHONE_BLOCKED: &str = "microphone_blocked";
    /// There is no input, or the one of the preset is not connected.
    pub const NO_MICROPHONE: &str = "no_microphone";
}

/// Rate and channels of interleaved `f32` samples. Both are at least 1 in everything a capture delivers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AudioFormat {
    pub sample_rate: u32,
    pub channels: u16,
}

impl AudioFormat {
    /// The computer's audio, as [`crate::video::ScreenWriter::write_audio`] takes it.
    pub const SYSTEM: Self = Self {
        sample_rate: 48_000,
        channels: 2,
    };

    /// Whole frames in that many samples.
    pub fn frames(self, samples: usize) -> usize {
        samples / usize::from(self.channels.max(1))
    }

    /// How long that many frames sound, in ticks.
    pub fn duration(self, frames: usize) -> i64 {
        (frames as i64).saturating_mul(TICKS_PER_SECOND) / i64::from(self.sample_rate.max(1))
    }
}

/// Sound as it was captured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioBuffer<'a> {
    /// Interleaved, in whole frames.
    pub samples: &'a [f32],
    pub format: AudioFormat,
    /// When the first frame sounded, in the ticks of [`crate::clock`]. It grows from one buffer to the next.
    pub ticks: i64,
    /// Something was lost just before, as the device says.
    pub is_discontinuous: bool,
}

impl AudioBuffer<'_> {
    pub fn frames(&self) -> usize {
        self.format.frames(self.samples.len())
    }

    /// When its last frame ends.
    pub fn end(&self) -> i64 {
        self.ticks + self.format.duration(self.frames())
    }

    /// The part that sounds before an instant.
    pub(crate) fn until(self, limit: i64) -> Self {
        queue::before(self, limit)
    }

    /// Where a buffer of [`AudioFormat::SYSTEM`] goes in a movie that starts at `epoch`, in frames. Buffers that
    /// follow each other have positions that follow each other, without a frame more or less.
    pub fn movie_position(&self, epoch: Epoch) -> i64 {
        mixer::frame_of(self.ticks) - mixer::frame_of(epoch.ticks())
    }
}

/// What happens to a capture besides its sound. None of it stops it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AudioEvent {
    /// A device was opened, the first one or another. What follows comes from it, maybe with another format.
    Opened { name: String, format: AudioFormat },
    /// The device is gone. The capture waits for it, or for another default one, and opens it by itself.
    Lost(Error),
    /// Something the person should know.
    Notice(String),
}

/// What a capture delivers, always from its own thread, which has the priority of sound: every call must return
/// at once, and never touch the disk.
pub trait AudioSink: Send + Sync + 'static {
    fn buffer(&self, buffer: AudioBuffer<'_>);

    fn event(&self, _event: AudioEvent) {}

    /// Nothing more will come. The capture still has to be dropped.
    fn ended(&self, error: Error);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_buffer_knows_where_it_ends() {
        let samples = [0.0; 960];
        let buffer = AudioBuffer {
            samples: &samples,
            format: AudioFormat::SYSTEM,
            ticks: 1_000,
            is_discontinuous: false,
        };
        assert_eq!(buffer.frames(), 480);
        assert_eq!(buffer.end(), 1_000 + TICKS_PER_SECOND / 100);
    }

    #[test]
    fn buffers_that_touch_stay_together_in_the_movie() {
        let epoch = Epoch::at(123_456_789);
        let first = mixer::frame_of(epoch.ticks()) + 100;
        for block in 0..1_000 {
            let buffer = AudioBuffer {
                samples: &[],
                format: AudioFormat::SYSTEM,
                ticks: mixer::ticks_of(first + block * 479),
                is_discontinuous: false,
            };
            assert_eq!(buffer.movie_position(epoch), 100 + block * 479);
        }
    }
}
