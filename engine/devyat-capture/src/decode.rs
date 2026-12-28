//! Reads the sound of a file with Media Foundation: MP3, M4A, WAV, FLAC, or the sound of an MP4. It only reads.

use crate::audio::AudioFormat;
use crate::clock::TICKS_PER_SECOND;
use crate::media_reader::{MediaReader, SOUND};
use crate::{Error, Result, code};
use std::path::Path;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSample, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MFAudioFormat_Float,
    MFAudioFormat_PCM, MFCreateMediaType, MFMediaType_Audio,
};
use windows::core::GUID;

/// Read before the start asked for: a decoder of AAC or MP3 needs the packets before the one it gives.
const LEAD: i64 = TICKS_PER_SECOND / 5;

/// What the sound of a file is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AudioInfo {
    pub duration_s: f64,
    pub sample_rate: u32,
    pub channels: u16,
}

/// Sound in memory.
#[derive(Clone, Debug, PartialEq)]
pub struct DecodedAudio {
    pub format: AudioFormat,
    /// Interleaved, in whole frames.
    pub samples: Vec<f32>,
}

/// What the sound of a file is, as [`decode`] gives it.
pub fn probe(path: &Path) -> Result<AudioInfo> {
    let mut sound = Sound::open(path)?;
    let ticks = match sound.reader.duration() {
        Some(ticks) => ticks,
        // A file that was never closed does not say.
        None => sound.measure()?,
    };
    Ok(AudioInfo {
        duration_s: ticks as f64 / TICKS_PER_SECOND as f64,
        sample_rate: sound.format.sample_rate,
        channels: sound.format.channels,
    })
}

/// The sound of a file from `start_s`, `duration_s` at most, with its own rate and channels. It ends where the
/// file does.
pub fn decode(path: &Path, start_s: f64, duration_s: f64) -> Result<DecodedAudio> {
    let mut sound = Sound::open(path)?;
    let start = ticks(start_s);
    if start > LEAD {
        sound.reader.seek(start - LEAD);
    }
    let mut cut: Option<Cut> = None;
    while let Some((time, samples)) = sound.next()? {
        let format = sound.format;
        let cut = cut.get_or_insert_with(|| Cut::new(format, start, ticks(duration_s)));
        if cut.format != format {
            return Err(Error::new(
                code::MEDIA,
                format!("El audio de {} cambia de formato.", sound.reader.name()),
            ));
        }
        if cut.add(time, &samples) {
            break;
        }
    }
    Ok(DecodedAudio {
        format: sound.format,
        samples: cut.map_or_else(Vec::new, |cut| cut.samples),
    })
}

fn ticks(seconds: f64) -> i64 {
    // The conversion saturates, and what is not a number is 0.
    (seconds.max(0.0) * TICKS_PER_SECOND as f64).round() as i64
}

/// How the samples come out of the decoder.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sample {
    Float,
    /// Whole numbers of this many bytes, little-endian.
    Integer(usize),
}

/// The first stream of sound of a file, decoded.
struct Sound {
    reader: MediaReader,
    format: AudioFormat,
    sample: Sample,
}

impl Sound {
    fn open(path: &Path) -> Result<Self> {
        let reader = MediaReader::open(path)?;
        if reader.first(&MFMediaType_Audio)?.is_none() {
            return Err(Error::new(
                code::MEDIA,
                format!("{} no tiene audio.", reader.name()),
            ));
        }
        reader.select(&[SOUND])?;
        // Not every decoder gives float, and nothing converts for it.
        let asked = wanted(&MFAudioFormat_Float)
            .and_then(|kind| reader.ask(SOUND, &kind))
            .or_else(|_| wanted(&MFAudioFormat_PCM).and_then(|kind| reader.ask(SOUND, &kind)));
        asked.map_err(|error| reader.wrong(&error))?;
        let (format, sample) = delivered(&reader)?;
        Ok(Self {
            reader,
            format,
            sample,
        })
    }

    /// The next block and its time in the file, or `None` at the end.
    fn next(&mut self) -> Result<Option<(i64, Vec<f32>)>> {
        loop {
            let piece = self.reader.read()?;
            if piece.has_new_type {
                (self.format, self.sample) = delivered(&self.reader)?;
            }
            if let Some(sample) = &piece.sample {
                let bytes = bytes_of(sample).map_err(|error| self.reader.wrong(&error))?;
                return Ok(Some((piece.time, to_float(&bytes, self.sample))));
            }
            if piece.has_ended {
                return Ok(None);
            }
        }
    }

    /// Reads it all to know how long it is.
    fn measure(&mut self) -> Result<i64> {
        let mut end = 0;
        while let Some((time, samples)) = self.next()? {
            end = end.max(time + self.format.duration(self.format.frames(samples.len())));
        }
        Ok(end)
    }
}

fn wanted(subtype: &GUID) -> windows::core::Result<IMFMediaType> {
    // SAFETY: an object of our own; both keys take a GUID.
    unsafe {
        let kind = MFCreateMediaType()?;
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        Ok(kind)
    }
}

fn delivered(reader: &MediaReader) -> Result<(AudioFormat, Sample)> {
    let kind = reader.current_type(SOUND)?;
    let number = |key: &GUID| {
        // SAFETY: a live media type and a key that outlives the call.
        unsafe { kind.GetUINT32(key) }.map_err(|error| reader.wrong(&error))
    };
    // SAFETY: a live media type.
    let is_float =
        unsafe { kind.GetGUID(&MF_MT_SUBTYPE) }.is_ok_and(|found| found == MFAudioFormat_Float);
    let bits = number(&MF_MT_AUDIO_BITS_PER_SAMPLE)?;
    let sample = match (is_float, bits) {
        (true, 32) => Some(Sample::Float),
        (false, 8 | 16 | 24 | 32) => Some(Sample::Integer(bits as usize / 8)),
        _ => None,
    };
    let sample_rate = number(&MF_MT_AUDIO_SAMPLES_PER_SECOND)?;
    let channels = u16::try_from(number(&MF_MT_AUDIO_NUM_CHANNELS)?).unwrap_or(0);
    match sample {
        Some(sample) if sample_rate > 0 && channels > 0 => Ok((
            AudioFormat {
                sample_rate,
                channels,
            },
            sample,
        )),
        _ => Err(Error::new(
            code::MEDIA,
            format!(
                "El audio de {} tiene un formato que no se puede leer.",
                reader.name()
            ),
        )),
    }
}

fn bytes_of(sample: &IMFSample) -> windows::core::Result<Vec<u8>> {
    // SAFETY: a live sample. While it is locked, the buffer has `length` bytes at `start`.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let (mut start, mut length) = (std::ptr::null_mut(), 0);
        buffer.Lock(&mut start, None, Some(&mut length))?;
        let bytes = if start.is_null() {
            Vec::new()
        } else {
            std::slice::from_raw_parts(start.cast_const(), length as usize).to_vec()
        };
        buffer.Unlock()?;
        Ok(bytes)
    }
}

fn to_float(bytes: &[u8], sample: Sample) -> Vec<f32> {
    match sample {
        Sample::Float => bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|one| f32::from_le_bytes([one[0], one[1], one[2], one[3]]))
            .collect(),
        // WAV of 8 bits has no sign.
        Sample::Integer(1) => bytes
            .iter()
            .map(|one| (f32::from(*one) - 128.0) / 128.0)
            .collect(),
        Sample::Integer(size) => bytes
            .chunks_exact(size)
            .map(|one| {
                let mut wide = [0; 4];
                wide[4 - size..].copy_from_slice(one);
                (f64::from(i32::from_le_bytes(wide)) / 2_147_483_648.0) as f32
            })
            .collect(),
    }
}

/// The part of a file that was asked for, put together from its blocks.
struct Cut {
    format: AudioFormat,
    /// Frames of the file, from the first to one past the last.
    from: i64,
    to: i64,
    /// Where the next block goes if nothing is missing.
    next: Option<i64>,
    samples: Vec<f32>,
}

impl Cut {
    fn new(format: AudioFormat, start: i64, duration: i64) -> Self {
        Self {
            format,
            from: frame_at(start, format),
            to: frame_at(start.saturating_add(duration), format),
            next: None,
            samples: Vec::new(),
        }
    }

    /// Adds what falls inside. True when there is nothing else to wait for.
    fn add(&mut self, time: i64, block: &[f32]) -> bool {
        let channels = usize::from(self.format.channels);
        let position = frame_at(time, self.format);
        // Times are rounded: only a real jump, over 10 ms, is a hole.
        let near = i64::from(self.format.sample_rate) / 100;
        let position = match self.next {
            Some(next) if (position - next).abs() <= near => next,
            _ => position,
        };
        let end = position + (block.len() / channels) as i64;
        self.next = Some(end);
        let written = self.from + (self.samples.len() / channels) as i64;
        let first = position.max(written);
        let last = end.min(self.to);
        if last > first {
            // The first block may start late, and a hole is silence.
            let silence = (first - written) as usize * channels;
            self.samples.resize(self.samples.len() + silence, 0.0);
            let range =
                (first - position) as usize * channels..(last - position) as usize * channels;
            self.samples.extend_from_slice(&block[range]);
        }
        end >= self.to
    }
}

fn frame_at(ticks: i64, format: AudioFormat) -> i64 {
    let frames = i128::from(ticks) * i128::from(format.sample_rate);
    let ticks = i128::from(TICKS_PER_SECOND);
    ((frames + ticks / 2).div_euclid(ticks)) as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    const FORMAT: AudioFormat = AudioFormat {
        sample_rate: 1_000,
        channels: 2,
    };

    /// `frames` frames whose left channel counts from `first`.
    fn block(first: i64, frames: i64) -> Vec<f32> {
        (first..first + frames)
            .flat_map(|frame| [frame as f32, -1.0])
            .collect()
    }

    fn left(cut: &Cut) -> Vec<f32> {
        cut.samples.iter().step_by(2).copied().collect()
    }

    #[test]
    fn a_cut_leaves_out_what_the_seek_gave_before_and_after() {
        let ms = TICKS_PER_SECOND / 1_000;
        let mut cut = Cut::new(FORMAT, 100 * ms, 50 * ms);
        assert!(!cut.add(60 * ms, &block(60, 30)));
        assert!(cut.samples.is_empty());
        assert!(!cut.add(90 * ms, &block(90, 30)));
        assert!(cut.add(120 * ms, &block(120, 60)));
        let expected: Vec<f32> = (100..150).map(|frame| frame as f32).collect();
        assert_eq!(left(&cut), expected);
    }

    #[test]
    fn rounded_times_leave_no_holes_and_real_ones_are_silence() {
        let ms = TICKS_PER_SECOND / 1_000;
        let mut cut = Cut::new(FORMAT, 0, 1_000 * ms);
        cut.add(0, &block(0, 20));
        cut.add(22 * ms, &block(20, 20));
        cut.add(100 * ms, &block(100, 10));
        let left = left(&cut);
        assert_eq!(left.len(), 110);
        assert_eq!((left[21], left[50], left[105]), (21.0, 0.0, 105.0));
    }

    #[test]
    fn whole_numbers_become_float() {
        assert_eq!(
            to_float(&[0, 0x80, 0, 0x40], Sample::Integer(2)),
            [-1.0, 0.5]
        );
        assert_eq!(to_float(&[0, 0, 0xC0], Sample::Integer(3)), [-0.5]);
        assert_eq!(
            to_float(&[0, 128, 192], Sample::Integer(1)),
            [-1.0, 0.0, 0.5]
        );
        assert_eq!(to_float(&1.5f32.to_le_bytes(), Sample::Float), [1.5]);
    }

    #[test]
    fn strange_times_are_the_beginning_or_the_end() {
        assert_eq!(ticks(f64::NAN), 0);
        assert_eq!(ticks(-3.0), 0);
        assert_eq!(ticks(f64::INFINITY), i64::MAX);
        assert_eq!(ticks(1.5), 15_000_000);
        // Without an end, the cut is the rest of the file.
        let cut = Cut::new(FORMAT, 0, i64::MAX);
        assert!(cut.to > 0);
    }
}
