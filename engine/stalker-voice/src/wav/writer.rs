//! Writing a WAV while it is recorded.

use super::format::{RF64_FROM, SampleFormat, WaveFormat, header};
use crate::{invalid, storage};
use stalker_session::Result;
use std::fs::{self, File};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// A WAV that is readable at any moment. Every call reaches the system at once, and the header is written again
/// with each second of audio, so a cut loses nothing of the process and leaves a header at most a second late.
#[derive(Debug)]
pub struct WavWriter {
    file: File,
    path: PathBuf,
    format: WaveFormat,
    data_start: u64,
    frames: u64,
    /// Frames the header on disk already counts.
    described: u64,
    /// Whether real audio was written, not only silence.
    has_audio: bool,
    /// A write failed half way: the end of the file is unknown.
    broken: bool,
    rf64_from: u64,
    bytes: Vec<u8>,
    adjusted: Vec<f32>,
}

/// What [`WavWriter::write_at`] did to put a buffer in its place, in frames.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Placed {
    /// Silence written before the buffer.
    pub silence: u64,
    /// Start of the buffer left out, because the file already had that time.
    pub skipped: u64,
    /// Frames the buffer was stretched by, or shortened when negative, to follow the session's clock.
    pub stretched: i64,
}

impl WavWriter {
    /// Creates the file with its header. A name already taken is an error.
    pub fn create(path: &Path, format: WaveFormat) -> Result<Self> {
        Self::create_with(path, format, RF64_FROM)
    }

    /// [`Self::create`] with another size from which the file is RF64, for tests.
    pub fn create_with(path: &Path, format: WaveFormat, rf64_from: u64) -> Result<Self> {
        if format.sample_rate == 0 || format.channels == 0 {
            return Err(invalid("Formato de audio inválido."));
        }
        let start = header(format, 0, rf64_from);
        let mut file =
            nu9ve_fs::create_new(path).map_err(|error| storage("crear", path, &error))?;
        file.write_all(&start)
            .map_err(|error| storage("escribir", path, &error))?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            format,
            data_start: start.len() as u64,
            frames: 0,
            described: 0,
            has_audio: false,
            broken: false,
            rf64_from,
            bytes: Vec::new(),
            adjusted: Vec::new(),
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn format(&self) -> WaveFormat {
        self.format
    }

    /// Frames in the file, with the silence.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// Adds interleaved samples at the end, as they are.
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        self.whole_frames(samples.len())?;
        self.bytes.clear();
        self.format.sample.encode(samples, &mut self.bytes);
        self.has_audio |= !samples.is_empty();
        self.append()
    }

    /// Adds samples that are already 16-bit, in a file of that format.
    pub fn write_i16(&mut self, samples: &[i16]) -> Result<()> {
        if self.format.sample != SampleFormat::Pcm16 {
            return Err(invalid("El archivo no es de 16 bits."));
        }
        self.whole_frames(samples.len())?;
        self.bytes.clear();
        self.bytes
            .extend(samples.iter().flat_map(|sample| sample.to_le_bytes()));
        self.has_audio |= !samples.is_empty();
        self.append()
    }

    /// Writes silence up to `frame`. Nothing when the file is already there.
    pub fn pad_to(&mut self, frame: u64) -> Result<u64> {
        let missing = frame.saturating_sub(self.frames);
        let second = u64::from(self.format.sample_rate);
        let mut left = missing;
        while left > 0 {
            let part = left.min(second);
            self.bytes.clear();
            // Zero is silence in every format.
            self.bytes
                .resize(part as usize * self.format.frame_bytes(), 0);
            self.append()?;
            left -= part;
        }
        Ok(missing)
    }

    /// Adds a buffer whose first sample sounds at `frame` of the session, so sample N of the file stays at
    /// instant N of the session.
    ///
    /// The first buffer, and one that is 100 ms or more away, goes exactly there: after silence, or without what
    /// the file already has. In between it is the device's clock against the session's: up to 2 ms is left alone,
    /// and past that the buffer gains or loses at most one frame in 256, which is not heard, until both agree.
    pub fn write_at(&mut self, frame: u64, samples: &[f32]) -> Result<Placed> {
        let channels = usize::from(self.format.channels);
        self.whole_frames(samples.len())?;
        let frames = samples.len() / channels;
        if frames == 0 {
            return Ok(Placed::default());
        }
        let rate = u64::from(self.format.sample_rate);
        let distance = frame.abs_diff(self.frames);
        if !self.has_audio || distance >= rate / 10 {
            let silence = self.pad_to(frame)?;
            let skipped = self.frames.saturating_sub(frame).min(frames as u64);
            self.write(&samples[skipped as usize * channels..])?;
            return Ok(Placed {
                silence,
                skipped,
                stretched: 0,
            });
        }
        if distance <= rate / 500 || frames < 2 {
            self.write(samples)?;
            return Ok(Placed::default());
        }
        let change = distance.min((frames as u64 / 256).max(1)) as usize;
        let (target, stretched) = if frame > self.frames {
            (frames + change, change as i64)
        } else {
            ((frames - change).max(1), -(change as i64))
        };
        let mut adjusted = std::mem::take(&mut self.adjusted);
        stretch(samples, channels, target, &mut adjusted);
        let written = self.write(&adjusted);
        self.adjusted = adjusted;
        written.map(|()| Placed {
            stretched,
            ..Placed::default()
        })
    }

    /// Writes the header with everything there is now. [`Self::write`] already does it every second.
    pub fn refresh(&mut self) -> Result<()> {
        let data = self.frames * self.format.frame_bytes() as u64;
        let start = header(self.format, data, self.rf64_from);
        let end = self.data_start + data;
        let written = self.rewrite(&start, end);
        self.broken |= written.is_err();
        written.map_err(|error| storage("escribir", &self.path, &error))?;
        self.described = self.frames;
        Ok(())
    }

    /// Closes the file with its final header and returns its frames. The session's close is what flushes it to
    /// the disk.
    pub fn finish(mut self) -> Result<u64> {
        let data = self.frames * self.format.frame_bytes() as u64;
        if data % 2 == 1 {
            // A chunk of odd length has one more byte, which its size does not count.
            self.file
                .write_all(&[0])
                .map_err(|error| storage("escribir", &self.path, &error))?;
        }
        self.refresh()?;
        Ok(self.frames)
    }

    /// Closes and deletes the file: a source that never gave audio leaves none.
    pub fn discard(self) -> Result<()> {
        let Self { file, path, .. } = self;
        drop(file);
        fs::remove_file(&path).map_err(|error| storage("borrar", &path, &error))
    }

    fn whole_frames(&self, samples: usize) -> Result<()> {
        if !samples.is_multiple_of(usize::from(self.format.channels)) {
            return Err(invalid("El buffer de audio no tiene cuadros completos."));
        }
        Ok(())
    }

    /// Writes `self.bytes` at the end.
    fn append(&mut self) -> Result<()> {
        if self.broken {
            return Err(invalid("El archivo dejó de aceptar audio."));
        }
        let written = self.file.write_all(&self.bytes);
        self.broken = written.is_err();
        written.map_err(|error| storage("escribir", &self.path, &error))?;
        self.frames += (self.bytes.len() / self.format.frame_bytes()) as u64;
        if self.frames - self.described >= u64::from(self.format.sample_rate) {
            self.refresh()?;
        }
        Ok(())
    }

    fn rewrite(&mut self, start: &[u8], end: u64) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(0))?;
        self.file.write_all(start)?;
        self.file.seek(SeekFrom::Start(end))?;
        Ok(())
    }
}

/// `samples` in `target` frames, with straight lines between them. The first and the last stay.
fn stretch(samples: &[f32], channels: usize, target: usize, out: &mut Vec<f32>) {
    let last = samples.len() / channels - 1;
    let step = last as f64 / (target - 1).max(1) as f64;
    out.clear();
    out.reserve(target * channels);
    for frame in 0..target {
        let position = frame as f64 * step;
        let whole = (position as usize).min(last);
        let next = (whole + 1).min(last);
        let fraction = (position - whole as f64) as f32;
        for channel in 0..channels {
            let (low, high) = (
                samples[whole * channels + channel],
                samples[next * channels + channel],
            );
            out.push(low + (high - low) * fraction);
        }
    }
}
