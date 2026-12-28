//! The formats of WASAPI, and samples as `f32`.

use super::AudioFormat;
use windows::Win32::Media::Audio::{WAVE_FORMAT_PCM, WAVEFORMATEX, WAVEFORMATEXTENSIBLE};
use windows::Win32::Media::KernelStreaming::{KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Encoding {
    Float32,
    Pcm16,
    Pcm24,
    /// Also 24 bits in the high part of 32.
    Pcm32,
}

impl Encoding {
    fn bytes(self) -> usize {
        match self {
            Self::Pcm16 => 2,
            Self::Pcm24 => 3,
            Self::Float32 | Self::Pcm32 => 4,
        }
    }
}

/// How a device puts its samples in a buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Layout {
    pub format: AudioFormat,
    encoding: Encoding,
}

impl Layout {
    /// [`AudioFormat::SYSTEM`] as [`float`] describes it.
    pub const SYSTEM: Self = Self {
        format: AudioFormat::SYSTEM,
        encoding: Encoding::Float32,
    };

    /// Reads a description of Windows. `None` when it is not one that can be read here.
    ///
    /// # Safety
    /// `format` points to a `WAVEFORMATEX` followed by the `cbSize` bytes it announces.
    pub unsafe fn read(format: *const WAVEFORMATEX) -> Option<Self> {
        // SAFETY: by this function's contract. The structure is packed, so it is copied without alignment.
        let basic = unsafe { format.read_unaligned() };
        let mut tag = u32::from(basic.wFormatTag);
        let extra = size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>();
        if tag == WAVE_FORMAT_EXTENSIBLE && usize::from(basic.cbSize) >= extra {
            // SAFETY: as above, with the size just checked.
            let whole = unsafe { format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() };
            let kind = whole.SubFormat;
            tag = if kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                WAVE_FORMAT_IEEE_FLOAT
            } else if kind == KSDATAFORMAT_SUBTYPE_PCM {
                WAVE_FORMAT_PCM
            } else {
                return None;
            };
        }
        let encoding = match (tag, basic.wBitsPerSample) {
            (WAVE_FORMAT_IEEE_FLOAT, 32) => Encoding::Float32,
            (WAVE_FORMAT_PCM, 16) => Encoding::Pcm16,
            (WAVE_FORMAT_PCM, 24) => Encoding::Pcm24,
            (WAVE_FORMAT_PCM, 32) => Encoding::Pcm32,
            _ => return None,
        };
        let layout = Self {
            format: AudioFormat {
                sample_rate: basic.nSamplesPerSec,
                channels: basic.nChannels,
            },
            encoding,
        };
        (basic.nSamplesPerSec > 0
            && basic.nChannels > 0
            && usize::from(basic.nBlockAlign) == layout.frame_bytes())
        .then_some(layout)
    }

    pub fn frame_bytes(self) -> usize {
        usize::from(self.format.channels) * self.encoding.bytes()
    }

    /// Adds the samples of a buffer.
    pub fn decode(self, bytes: &[u8], samples: &mut Vec<f32>) {
        match self.encoding {
            Encoding::Float32 => {
                samples.extend(
                    bytes
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|b| f32::from_le_bytes(*b)),
                );
            }
            Encoding::Pcm16 => samples.extend(
                bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0),
            ),
            // In the high bytes, so the sign is already in its place.
            Encoding::Pcm24 => samples.extend(
                bytes
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .map(|b| full_scale(i32::from_le_bytes([0, b[0], b[1], b[2]]))),
            ),
            Encoding::Pcm32 => samples.extend(
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|b| full_scale(i32::from_le_bytes(*b))),
            ),
        }
    }
}

fn full_scale(sample: i32) -> f32 {
    (f64::from(sample) / 2_147_483_648.0) as f32
}

/// `f32` samples of one or two channels, to ask WASAPI for them. It converts from what the device has.
pub(super) fn float(format: AudioFormat) -> WAVEFORMATEX {
    let frame = format.channels * 4;
    WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT as u16,
        nChannels: format.channels,
        nSamplesPerSec: format.sample_rate,
        nAvgBytesPerSec: format.sample_rate * u32::from(frame),
        nBlockAlign: frame,
        wBitsPerSample: 32,
        cbSize: 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pcm(bits: u16, channels: u16) -> WAVEFORMATEX {
        WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: channels,
            nSamplesPerSec: 44_100,
            wBitsPerSample: bits,
            nBlockAlign: channels * bits / 8,
            ..WAVEFORMATEX::default()
        }
    }

    fn read(format: &WAVEFORMATEX) -> Option<Layout> {
        // SAFETY: a whole description, without anything after it.
        unsafe { Layout::read(format) }
    }

    #[test]
    fn what_is_asked_is_what_is_read() {
        assert_eq!(read(&float(AudioFormat::SYSTEM)), Some(Layout::SYSTEM));
        assert_eq!(Layout::SYSTEM.frame_bytes(), 8);
    }

    #[test]
    fn an_extensible_format_says_its_samples_apart() {
        let mut whole = WAVEFORMATEXTENSIBLE {
            Format: WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
                cbSize: 22,
                ..pcm(32, 6)
            },
            SubFormat: KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
            ..WAVEFORMATEXTENSIBLE::default()
        };
        // SAFETY: the description is whole and says its size.
        let layout = unsafe { Layout::read((&raw const whole).cast()) }.unwrap();
        assert_eq!(layout.format.channels, 6);
        assert_eq!(layout.encoding, Encoding::Float32);
        whole.SubFormat = windows::core::GUID::zeroed();
        // SAFETY: as above.
        assert_eq!(unsafe { Layout::read((&raw const whole).cast()) }, None);
    }

    #[test]
    fn strange_formats_are_refused() {
        assert!(read(&pcm(16, 2)).is_some());
        assert_eq!(read(&pcm(8, 2)), None);
        assert_eq!(read(&pcm(16, 0)), None);
        let padded = WAVEFORMATEX {
            nBlockAlign: 8,
            ..pcm(24, 2)
        };
        assert_eq!(read(&padded), None);
    }

    #[test]
    fn integers_keep_their_sign_and_scale() {
        let decode = |bits, bytes: &[u8]| {
            let mut samples = Vec::new();
            read(&pcm(bits, 1)).unwrap().decode(bytes, &mut samples);
            samples
        };
        assert_eq!(decode(16, &[0, 0x80, 0, 0x40]), [-1.0, 0.5]);
        assert_eq!(decode(24, &[0, 0, 0x80, 0, 0, 0x40]), [-1.0, 0.5]);
        assert_eq!(decode(32, &[0, 0, 0, 0xC0]), [-0.5]);
    }
}
