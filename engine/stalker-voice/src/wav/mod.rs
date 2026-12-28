//! WAV files, and RF64 (EBU Tech 3306) for the ones over 4 GB.

mod format;
mod reader;
mod writer;

pub use format::{RF64_FROM, SampleFormat, WaveFormat, header};
pub use reader::WavReader;
pub use writer::{Placed, WavWriter};
