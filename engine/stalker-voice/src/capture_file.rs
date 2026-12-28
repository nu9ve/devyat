//! The raw voice of a note while it is taken (`capture.f32`, with `capture.json`), and its way to the encoder.
//! Every buffer reaches the disk at once, so a note cut by a crash is finished at the next start.

use crate::monitor::channel_of;
use crate::{
    Resampler, SILENCE_DB, VoiceLevelAnalyzer, VoiceProcessor, code, invalid, mono, rms_db,
    storage, trim,
};
use serde::{Deserialize, Serialize};
use stalker_session::{Error, Real, Result, VoiceLevelMode, VoiceProcessing};
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Mono `f32`, little endian, without a header.
pub const CAPTURE: &str = "capture.f32";
pub const CAPTURE_INFO: &str = "capture.json";

/// Samples read at a time.
const CHUNK: usize = 48_000;

/// What `capture.f32` needs to be read again: its rate, and the voice of the preset the note was taken with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureInfo {
    pub sample_rate: Real,
    pub voice: VoiceProcessing,
}

/// Writes the raw voice of a note.
#[derive(Debug)]
pub struct NoteCapture {
    file: File,
    path: PathBuf,
    info: CaptureInfo,
    frames: u64,
    level_db: f32,
    peak_db: f32,
    bytes: Vec<u8>,
}

impl NoteCapture {
    /// Starts the note in its folder, with the rate of its first buffer.
    pub fn create(folder: &Path, sample_rate: u32, voice: VoiceProcessing) -> Result<Self> {
        let info = CaptureInfo {
            sample_rate: Real(f64::from(sample_rate)),
            voice,
        };
        let json = serde_json::to_vec(&info)
            .map_err(|error| invalid(format!("No se pudo escribir {CAPTURE_INFO}: {error}.")))?;
        let info_path = folder.join(CAPTURE_INFO);
        nu9ve_fs::atomic_write_with(&info_path, &json, nu9ve_fs::SyncMode::Plain)
            .map_err(|error| storage("escribir", &info_path, &std::io::Error::from(error)))?;
        let path = folder.join(CAPTURE);
        let file = nu9ve_fs::create_new(&path).map_err(|error| storage("crear", &path, &error))?;
        Ok(Self {
            file,
            path,
            info,
            frames: 0,
            level_db: SILENCE_DB,
            peak_db: SILENCE_DB,
            bytes: Vec::new(),
        })
    }

    /// Adds a buffer of the microphone, interleaved, and returns its voice, mono and without gain. A device that
    /// changes its rate ends what the note keeps.
    pub fn write(
        &mut self,
        samples: &[f32],
        channels: usize,
        sample_rate: u32,
    ) -> Result<Vec<f32>> {
        if f64::from(sample_rate) != self.info.sample_rate.0 {
            return Err(invalid("El micrófono cambió de formato."));
        }
        let voice = mono(samples, channels, channel_of(&self.info.voice));
        if voice.is_empty() {
            return Ok(voice);
        }
        self.level_db = rms_db(&voice);
        self.peak_db = self.peak_db.max(self.level_db);
        self.bytes.clear();
        self.bytes
            .extend(voice.iter().flat_map(|sample| sample.to_le_bytes()));
        self.file
            .write_all(&self.bytes)
            .map_err(|error| storage("escribir", &self.path, &error))?;
        self.frames += voice.len() as u64;
        Ok(voice)
    }

    /// RMS of the last buffer, for the bubble's wave.
    pub fn level_db(&self) -> f32 {
        self.level_db
    }

    /// RMS of the loudest buffer so far, for [`crate::notes::check`].
    pub fn peak_db(&self) -> f32 {
        self.peak_db
    }

    pub fn duration_s(&self) -> f64 {
        self.frames as f64 / self.info.sample_rate.0
    }
}

/// What a first pass over a capture finds.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteAnalysis {
    pub info: CaptureInfo,
    pub frames: u64,
    /// The gain to apply: one for the whole note, measured first when the level is automatic.
    pub gain_db: f64,
    /// RMS of every [`trim::WINDOW_S`].
    pub windows_db: Vec<f32>,
}

/// The audio a note ends with, as seconds of what was taken.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NotePart {
    pub duration_s: f64,
    /// How much of the start was cut.
    pub offset_s: f64,
    pub is_end_cut: bool,
}

impl NotePart {
    pub fn is_trimmed(&self) -> bool {
        self.offset_s > 0.0 || self.is_end_cut
    }
}

impl NoteAnalysis {
    /// Whether `folder` has a capture to finish.
    pub fn has_capture(folder: &Path) -> bool {
        folder.join(CAPTURE).is_file() && folder.join(CAPTURE_INFO).is_file()
    }

    /// Reads the whole capture once. A last sample cut in half by a crash does not count.
    pub fn read(folder: &Path) -> Result<Self> {
        let path = folder.join(CAPTURE_INFO);
        let bytes = fs::read(&path).map_err(|error| storage("leer", &path, &error))?;
        let info: CaptureInfo = serde_json::from_slice(&bytes)
            .map_err(|error| invalid(format!("{CAPTURE_INFO} no se pudo leer: {error}.")))?;
        let rate = info.sample_rate.0;
        if !(1.0..=f64::from(u32::MAX)).contains(&rate) {
            return Err(invalid("La nota no tiene formato de audio."));
        }
        let window = trim::window_frames(rate) as usize;
        let mut analyzer = VoiceLevelAnalyzer::new(rate);
        let mut frames = 0_u64;
        let mut windows_db = Vec::new();
        let mut pending: Vec<f32> = Vec::new();
        for_each_chunk(&folder.join(CAPTURE), |samples| {
            frames += samples.len() as u64;
            if info.voice.level == VoiceLevelMode::Auto {
                analyzer.add(samples);
            }
            pending.extend_from_slice(samples);
            let whole = pending.len() / window * window;
            windows_db.extend(pending[..whole].chunks(window).map(rms_db));
            pending.drain(..whole);
            Ok(())
        })?;
        if !pending.is_empty() {
            windows_db.push(rms_db(&pending));
        }
        let gain_db = if info.voice.level == VoiceLevelMode::Auto {
            VoiceLevelAnalyzer::gain(analyzer.speech_db(), info.voice.target_db.0)
        } else {
            info.voice.live_gain_db()
        };
        Ok(Self {
            info,
            frames,
            gain_db,
            windows_db,
        })
    }

    pub fn duration_s(&self) -> f64 {
        self.frames as f64 / self.info.sample_rate.0
    }

    /// The loudest window.
    pub fn peak_db(&self) -> f32 {
        self.windows_db.iter().copied().fold(SILENCE_DB, f32::max)
    }

    pub fn activity(&self) -> bool {
        trim::activity(&self.windows_db)
    }

    /// The frames to keep without the silence of the ends. `None` keeps them all.
    pub fn trimmed(&self) -> Option<Range<u64>> {
        trim::plan(&self.windows_db, self.info.sample_rate.0, self.frames)
    }

    /// Hands over the voice of `keep`, or all of it, processed as `mic.wav` and at `output_rate`, mono, ready for
    /// the encoder. The capture stays: whoever writes the audio deletes it with [`remove_capture`] once the
    /// audio is in its place, and with an error can try again with the whole note.
    ///
    /// [`remove_capture`]: Self::remove_capture
    pub fn render(
        &self,
        folder: &Path,
        keep: Option<Range<u64>>,
        output_rate: u32,
        mut sink: impl FnMut(&[f32]) -> Result<()>,
    ) -> Result<NotePart> {
        if self.frames == 0 {
            return Err(Error::new(code::NO_AUDIO, "La nota no tiene audio."));
        }
        let keep = keep.unwrap_or(0..self.frames);
        let (start, end) = (keep.start, keep.end.min(self.frames));
        if start >= end {
            return Err(Error::new(
                code::NO_AUDIO,
                "La parte de la nota que se guarda está vacía.",
            ));
        }
        let rate = self.info.sample_rate.0;
        let voice = &self.info.voice;
        let mut processor = voice
            .is_active()
            .then(|| VoiceProcessor::new(voice, rate, self.gain_db));
        let input_rate = rate.round() as u32;
        let mut resampler =
            (input_rate != output_rate).then(|| Resampler::new(input_rate, output_rate, 1));
        let mut converted = Vec::new();
        let mut position = 0_u64;
        for_each_chunk(&folder.join(CAPTURE), |samples| {
            let from = position;
            position += samples.len() as u64;
            let (low, high) = (start.max(from), end.min(position));
            if low >= high {
                return Ok(());
            }
            let samples = &mut samples[(low - from) as usize..(high - from) as usize];
            if let Some(processor) = &mut processor {
                processor.process(samples);
            }
            match &mut resampler {
                None => sink(samples),
                Some(resampler) => {
                    converted.clear();
                    resampler.process(samples, &mut converted);
                    sink(&converted)
                }
            }
        })?;
        if let Some(resampler) = &mut resampler {
            converted.clear();
            resampler.finish(&mut converted);
            sink(&converted)?;
        }
        Ok(NotePart {
            duration_s: (end - start) as f64 / rate,
            offset_s: start as f64 / rate,
            is_end_cut: end < self.frames,
        })
    }

    /// Deletes the capture of a note whose audio is already written.
    pub fn remove_capture(folder: &Path) -> Result<()> {
        for name in [CAPTURE, CAPTURE_INFO] {
            let path = folder.join(name);
            match fs::remove_file(&path) {
                Err(error) if error.kind() != ErrorKind::NotFound => {
                    return Err(storage("borrar", &path, &error));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// The samples of a raw capture, about a second at a time.
fn for_each_chunk(path: &Path, mut body: impl FnMut(&mut [f32]) -> Result<()>) -> Result<()> {
    let failed = |error: std::io::Error| storage("leer", path, &error);
    let mut file = File::open(path).map_err(failed)?;
    let mut bytes = Vec::with_capacity(CHUNK * 4);
    loop {
        bytes.clear();
        Read::by_ref(&mut file)
            .take(CHUNK as u64 * 4)
            .read_to_end(&mut bytes)
            .map_err(failed)?;
        let (whole, _) = bytes.as_chunks::<4>();
        if whole.is_empty() {
            return Ok(());
        }
        let mut samples: Vec<f32> = whole.iter().map(|b| f32::from_le_bytes(*b)).collect();
        body(&mut samples)?;
    }
}
