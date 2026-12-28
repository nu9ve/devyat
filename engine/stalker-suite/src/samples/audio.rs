//! Reading the audio to add. WAV, AIFF and CAF are read here; anything else, by the system, through [`AudioDecoder`].

use super::pcm::PcmFile;
use super::{Cut, MAX_DURATION_S, TOLERANCE_S, code};
use crate::files;
use stalker_session::{Error, Result};
use stalker_voice::{SampleFormat, WavReader, WavWriter, WaveFormat};
use std::path::Path;

/// The ones of the Mac.
const EXTENSIONS: [&str; 7] = ["wav", "wave", "m4a", "aif", "aiff", "aifc", "caf"];
/// Frames read at a time.
const CHUNK: usize = 32_768;

/// What a file is, read before copying it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Probe {
    pub duration_s: f64,
    pub channels: u16,
    pub sample_rate: f64,
}

impl Probe {
    pub fn needs_cut(&self) -> bool {
        self.duration_s > MAX_DURATION_S + TOLERANCE_S
    }
}

/// The audio files this crate does not read: M4A, and a WAV that is not PCM nor 32-bit float.
/// `stalker-capture` has the one with Media Foundation.
pub trait AudioDecoder {
    fn probe(&self, path: &Path) -> Result<Probe>;

    /// Hands over the samples of `cut`, interleaved, with the channels and the rate of [`Self::probe`]. More
    /// than asked for is ignored.
    fn decode(
        &self,
        path: &Path,
        cut: Cut,
        sink: &mut dyn FnMut(&[f32]) -> Result<()>,
    ) -> Result<()>;
}

pub(super) fn extension(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase()
}

/// The formats that Media Foundation neither reads nor plays.
pub(super) fn is_foreign(path: &Path) -> bool {
    matches!(extension(path).as_str(), "aif" | "aiff" | "aifc" | "caf")
}

fn is_wav(path: &Path) -> bool {
    extension(path).starts_with("wav")
}

pub(super) fn probe(path: &Path, decoder: &dyn AudioDecoder) -> Result<Probe> {
    let extension = extension(path);
    if !EXTENSIONS.contains(&extension.as_str()) {
        return Err(Error::new(
            code::UNSUPPORTED,
            format!("Stalker admite WAV, M4A, AIFF y CAF, no «.{extension}»."),
        ));
    }
    if let Some(reader) = open_wav(path) {
        let format = reader.format();
        return Ok(Probe {
            duration_s: reader.frames() as f64 / f64::from(format.sample_rate),
            channels: format.channels,
            sample_rate: f64::from(format.sample_rate),
        });
    }
    let probed = if is_foreign(path) {
        PcmFile::open(path).map(|file| Probe {
            duration_s: file.frames as f64 / file.rate,
            channels: file.channels,
            sample_rate: file.rate,
        })
    } else {
        decoder.probe(path).ok()
    };
    probed
        .filter(|probe| probe.duration_s.is_finite() && probe.sample_rate >= 1.0)
        .filter(|probe| probe.channels > 0)
        .ok_or_else(|| unreadable(path))
}

fn unreadable(path: &Path) -> Error {
    Error::new(
        code::UNREADABLE,
        format!("No se pudo leer «{}» como audio.", files::name(path)),
    )
}

fn open_wav(path: &Path) -> Option<WavReader> {
    is_wav(path).then(|| WavReader::open(path).ok()).flatten()
}

/// Writes the cut of `source` as a 24-bit WAV and says what it has.
pub(super) fn write_cut(
    source: &Path,
    probe: Probe,
    cut: Cut,
    output: &Path,
    decoder: &dyn AudioDecoder,
) -> Result<Probe> {
    let channels = usize::from(probe.channels);
    let mut writer = WavWriter::create(
        output,
        WaveFormat {
            sample_rate: probe.sample_rate.round() as u32,
            channels: probe.channels,
            sample: SampleFormat::Pcm24,
        },
    )?;
    let start = (cut.start_s * probe.sample_rate).round() as u64;
    let mut left = (cut.duration_s * probe.sample_rate).round() as usize;
    if let Some(mut reader) = open_wav(source) {
        reader.seek(start)?;
        let mut samples = Vec::new();
        while left > 0 {
            let read = reader.read(left.min(CHUNK), &mut samples)?;
            if read == 0 {
                break;
            }
            writer.write(&samples)?;
            left -= read;
        }
    } else if is_foreign(source) {
        let mut file = PcmFile::open(source).ok_or_else(|| unreadable(source))?;
        file.seek(start);
        let mut samples = Vec::new();
        while left > 0 {
            let read = file
                .read(left.min(CHUNK), &mut samples)
                .map_err(|error| files::storage("leer", source, &error))?;
            if read == 0 {
                break;
            }
            writer.write(&samples)?;
            left -= read;
        }
    } else {
        decoder.decode(source, cut, &mut |samples| {
            let frames = (samples.len() / channels).min(left);
            left -= frames;
            writer.write(&samples[..frames * channels])
        })?;
    }
    let frames = writer.finish()?;
    if frames == 0 {
        return Err(Error::new(
            code::UNREADABLE,
            format!("No se pudo leer el corte de «{}».", files::name(source)),
        ));
    }
    Ok(Probe {
        duration_s: frames as f64 / probe.sample_rate,
        ..probe
    })
}
