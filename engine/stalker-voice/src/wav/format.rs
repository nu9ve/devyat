//! The header, and the samples as bytes.

use crate::invalid;
use stalker_session::Result;

/// Size of a file, without its first 8 bytes, from which its header is RF64: the most a RIFF can say.
pub const RF64_FROM: u64 = u32::MAX as u64;

/// What `RIFF` and `data` say when the real size is in `ds64`.
const ELSEWHERE: u32 = u32::MAX;
/// Bytes of `ds64`, and of the `JUNK` that keeps its place until it is needed.
const DS64: u32 = 28;

const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xFFFE;
/// The end of every `SubFormat` GUID that names an older format tag.
const SUBFORMAT: [u8; 14] = [
    0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    Pcm16,
    Pcm24,
    Pcm32,
    Float32,
}

impl SampleFormat {
    pub fn bytes(self) -> usize {
        match self {
            Self::Pcm16 => 2,
            Self::Pcm24 => 3,
            Self::Pcm32 | Self::Float32 => 4,
        }
    }

    fn tag(self) -> u16 {
        if self == Self::Float32 { FLOAT } else { PCM }
    }

    /// Adds the samples as bytes. An integer that became a float comes back as it was; what is over full scale
    /// stays at its limit.
    pub(super) fn encode(self, samples: &[f32], bytes: &mut Vec<u8>) {
        bytes.reserve(samples.len() * self.bytes());
        let integer = |sample: f32, full: f64| {
            (f64::from(sample) * full)
                .round_ties_even()
                .clamp(-full, full - 1.0) as i32
        };
        for &sample in samples {
            match self {
                Self::Pcm16 => {
                    let value = integer(sample, 32_768.0) as i16;
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Self::Pcm24 => {
                    let value = integer(sample, 8_388_608.0).to_le_bytes();
                    bytes.extend_from_slice(&value[..3]);
                }
                Self::Pcm32 => {
                    let value = integer(sample, 2_147_483_648.0);
                    bytes.extend_from_slice(&value.to_le_bytes());
                }
                Self::Float32 => bytes.extend_from_slice(&sample.to_le_bytes()),
            }
        }
    }

    pub(super) fn decode(self, bytes: &[u8], samples: &mut Vec<f32>) {
        let values = bytes.chunks_exact(self.bytes());
        match self {
            Self::Pcm16 => samples
                .extend(values.map(|b| f32::from(i16::from_le_bytes([b[0], b[1]])) / 32_768.0)),
            // In the high bytes, so the sign is already in its place.
            Self::Pcm24 => samples.extend(values.map(|b| {
                let value = i32::from_le_bytes([0, b[0], b[1], b[2]]) >> 8;
                value as f32 / 8_388_608.0
            })),
            Self::Pcm32 => samples.extend(values.map(|b| {
                let value = i32::from_le_bytes([b[0], b[1], b[2], b[3]]);
                value as f32 / 2_147_483_648.0
            })),
            Self::Float32 => {
                samples.extend(values.map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])));
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaveFormat {
    pub sample_rate: u32,
    pub channels: u16,
    pub sample: SampleFormat,
}

impl WaveFormat {
    /// Bytes of a frame: one sample of every channel.
    pub fn frame_bytes(self) -> usize {
        usize::from(self.channels) * self.sample.bytes()
    }

    /// More than two channels or 16 bits ask for the extensible form.
    fn is_extensible(self) -> bool {
        self.channels > 2 || matches!(self.sample, SampleFormat::Pcm24 | SampleFormat::Pcm32)
    }

    /// The content of `fmt `.
    fn encode(self) -> Vec<u8> {
        let frame = self.frame_bytes() as u16;
        let bits = self.sample.bytes() as u16 * 8;
        let tag = if self.is_extensible() {
            EXTENSIBLE
        } else {
            self.sample.tag()
        };
        let mut out = Vec::with_capacity(40);
        out.extend(tag.to_le_bytes());
        out.extend(self.channels.to_le_bytes());
        out.extend(self.sample_rate.to_le_bytes());
        out.extend(
            self.sample_rate
                .saturating_mul(u32::from(frame))
                .to_le_bytes(),
        );
        out.extend(frame.to_le_bytes());
        out.extend(bits.to_le_bytes());
        if self.is_extensible() {
            // The inputs of an interface are not speakers: over two channels the mask says none.
            let mask: u32 = match self.channels {
                1 => 0x4,
                2 => 0x3,
                _ => 0,
            };
            out.extend(22_u16.to_le_bytes());
            out.extend(bits.to_le_bytes());
            out.extend(mask.to_le_bytes());
            out.extend(self.sample.tag().to_le_bytes());
            out.extend(SUBFORMAT);
        } else if self.sample == SampleFormat::Float32 {
            out.extend(0_u16.to_le_bytes());
        }
        out
    }

    pub(super) fn decode(chunk: &[u8]) -> Result<Self> {
        let unknown = || invalid("Formato de WAV no compatible.");
        let short = |at: usize| Some(u16::from_le_bytes([*chunk.get(at)?, *chunk.get(at + 1)?]));
        let read = |at: usize| short(at).ok_or_else(unknown);
        let mut tag = read(0)?;
        if tag == EXTENSIBLE {
            tag = read(24)?;
            if chunk.get(26..40) != Some(&SUBFORMAT[..]) {
                return Err(unknown());
            }
        }
        let sample = match (tag, read(14)?) {
            (PCM, 16) => SampleFormat::Pcm16,
            (PCM, 24) => SampleFormat::Pcm24,
            (PCM, 32) => SampleFormat::Pcm32,
            (FLOAT, 32) => SampleFormat::Float32,
            _ => return Err(unknown()),
        };
        let format = Self {
            sample_rate: u32::from(read(4)?) | (u32::from(read(6)?) << 16),
            channels: read(2)?,
            sample,
        };
        if format.sample_rate == 0
            || format.channels == 0
            || format.frame_bytes() != usize::from(read(12)?)
        {
            return Err(unknown());
        }
        Ok(format)
    }
}

/// Everything before the first sample, for `data_bytes` of audio. Its length depends only on `format`, so it is
/// written again in place as the file grows: RIFF with a `JUNK` that keeps the room of `ds64`, and RF64 once the
/// size reaches `rf64_from` ([`RF64_FROM`], or less in a test).
pub fn header(format: WaveFormat, data_bytes: u64, rf64_from: u64) -> Vec<u8> {
    let mut chunks = Vec::with_capacity(96);
    let description = format.encode();
    let frames = data_bytes / format.frame_bytes() as u64;
    chunks.extend(b"fmt ");
    chunks.extend((description.len() as u32).to_le_bytes());
    chunks.extend(description);
    // `RIFF`, its size and `WAVE`; `ds64` or `JUNK`; `fact`, for anything that is not plain PCM; and `data`.
    let has_fact = format.is_extensible() || format.sample == SampleFormat::Float32;
    let fact_bytes = if has_fact { 12 } else { 0 };
    let length = 12 + 8 + DS64 as usize + chunks.len() + fact_bytes + 8;
    let riff_bytes = length as u64 - 8 + data_bytes + data_bytes % 2;
    let is_rf64 = riff_bytes >= rf64_from;
    let size = |bytes: u64| {
        if is_rf64 {
            ELSEWHERE
        } else {
            u32::try_from(bytes).unwrap_or(ELSEWHERE)
        }
    };

    let mut out = Vec::with_capacity(length);
    out.extend(if is_rf64 { b"RF64" } else { b"RIFF" });
    out.extend(size(riff_bytes).to_le_bytes());
    out.extend(b"WAVE");
    out.extend(if is_rf64 { b"ds64" } else { b"JUNK" });
    out.extend(DS64.to_le_bytes());
    if is_rf64 {
        for value in [riff_bytes, data_bytes, frames] {
            out.extend(value.to_le_bytes());
        }
        // No table of other chunks.
        out.extend(0_u32.to_le_bytes());
    } else {
        out.extend([0_u8; DS64 as usize]);
    }
    out.extend(chunks);
    if has_fact {
        out.extend(b"fact");
        out.extend(4_u32.to_le_bytes());
        out.extend(size(frames).to_le_bytes());
    }
    out.extend(b"data");
    out.extend(size(data_bytes).to_le_bytes());
    out
}
