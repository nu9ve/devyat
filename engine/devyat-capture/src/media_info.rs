//! What a file of sound or video really has inside, without decoding it.

use crate::Result;
use crate::clock::TICKS_PER_SECOND;
use crate::media_reader::MediaReader;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE,
    MFMediaType_Audio, MFMediaType_Video,
};
use windows::core::GUID;

#[derive(Clone, Debug, PartialEq)]
pub struct MediaInfo {
    /// `None` when the file does not say, as one that was never closed.
    pub duration_s: Option<f64>,
    pub streams: Vec<StreamInfo>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StreamInfo {
    Video {
        codec: String,
        width: u32,
        height: u32,
    },
    Audio {
        codec: String,
        sample_rate: u32,
        channels: u32,
        /// 0 when the codec does not have a number of its own.
        bits_per_sample: u32,
    },
}

/// Reads the streams of a file.
pub fn describe(path: &Path) -> Result<MediaInfo> {
    let reader = MediaReader::open(path)?;
    let mut streams = Vec::new();
    for index in 0.. {
        let Some(kind) = reader.native_type(index)? else {
            break;
        };
        streams.extend(stream(&kind));
    }
    Ok(MediaInfo {
        duration_s: reader
            .duration()
            .map(|ticks| ticks as f64 / TICKS_PER_SECOND as f64),
        streams,
    })
}

fn stream(kind: &IMFMediaType) -> Option<StreamInfo> {
    // SAFETY: a live media type and a key that outlives the call, here and below.
    let guid = |key: &GUID| unsafe { kind.GetGUID(key) }.unwrap_or_default();
    // SAFETY: as above.
    let number = |key: &GUID| unsafe { kind.GetUINT32(key) }.unwrap_or(0);
    let codec = codec(&guid(&MF_MT_SUBTYPE));
    let major = guid(&MF_MT_MAJOR_TYPE);
    if major == MFMediaType_Video {
        // SAFETY: as above. Width goes on top and height below.
        let size = unsafe { kind.GetUINT64(&MF_MT_FRAME_SIZE) }.unwrap_or(0);
        return Some(StreamInfo::Video {
            codec,
            width: (size >> 32) as u32,
            height: size as u32,
        });
    }
    (major == MFMediaType_Audio).then(|| StreamInfo::Audio {
        codec,
        sample_rate: number(&MF_MT_AUDIO_SAMPLES_PER_SECOND),
        channels: number(&MF_MT_AUDIO_NUM_CHANNELS),
        bits_per_sample: number(&MF_MT_AUDIO_BITS_PER_SAMPLE),
    })
}

/// A subtype starts with the four letters of its codec, or with its number in WAV.
fn codec(subtype: &GUID) -> String {
    match subtype.data1 {
        0x0001 => return "lpcm".to_owned(),
        0x0003 => return "lpcm float".to_owned(),
        0x0055 => return "mp3".to_owned(),
        0x1610 | 0x00FF => return "aac".to_owned(),
        0x6C61 => return "alac".to_owned(),
        0xF1AC => return "flac".to_owned(),
        _ => {}
    }
    let letters = subtype.data1.to_le_bytes();
    if letters.iter().all(u8::is_ascii_graphic) {
        letters.iter().map(|byte| char::from(*byte)).collect()
    } else {
        format!("0x{:X}", subtype.data1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Media::MediaFoundation::{
        MFAudioFormat_AAC, MFAudioFormat_PCM, MFVideoFormat_H264, MFVideoFormat_HEVC,
    };

    #[test]
    fn codecs_have_the_name_people_know() {
        assert_eq!(codec(&MFAudioFormat_AAC), "aac");
        assert_eq!(codec(&MFAudioFormat_PCM), "lpcm");
        assert_eq!(codec(&MFVideoFormat_H264), "H264");
        assert_eq!(codec(&MFVideoFormat_HEVC), "HEVC");
        assert_eq!(codec(&GUID::from_u128(0x0000_0002 << 96)), "0x2");
    }
}
