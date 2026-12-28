//! Media Foundation: its lifetime, the formats of a movie and samples of sound.

use stalker_session::VideoCodec;
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, IMFSample, MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION,
    MF_MT_AAC_PAYLOAD_TYPE, MF_MT_ALL_SAMPLES_INDEPENDENT, MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
    MF_MT_AUDIO_BITS_PER_SAMPLE, MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS,
    MF_MT_AUDIO_SAMPLES_PER_SECOND, MF_MT_AVG_BITRATE, MF_MT_FRAME_RATE, MF_MT_FRAME_SIZE,
    MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MAX_KEYFRAME_SPACING, MF_MT_MPEG2_PROFILE,
    MF_MT_PIXEL_ASPECT_RATIO, MF_MT_SUBTYPE, MF_MT_TRANSFER_FUNCTION, MF_MT_VIDEO_NOMINAL_RANGE,
    MF_MT_VIDEO_PRIMARIES, MF_MT_YUV_MATRIX, MF_VERSION, MFAudioFormat_AAC, MFAudioFormat_PCM,
    MFCreateAttributes, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample, MFMediaType_Audio,
    MFMediaType_Video, MFNominalRange_16_235, MFSTARTUP_FULL, MFShutdown, MFStartup,
    MFVideoFormat_H264, MFVideoFormat_HEVC, MFVideoFormat_NV12, MFVideoInterlace_Progressive,
    MFVideoPrimaries_BT709, MFVideoTransFunc_709, MFVideoTransferMatrix_BT709,
    eAVEncH264VProfile_High, eAVEncH265VProfile_Main_420_8,
};
use windows::core::{Error, GUID, Result};

/// The sound inside `screen.mp4`.
pub(crate) const SAMPLE_RATE: i64 = 48_000;
pub(crate) const CHANNELS: usize = 2;
/// 192 kb/s, one of the four rates the AAC encoder of Windows accepts.
const AAC_BYTES_PER_SECOND: u32 = 24_000;
const BYTES_PER_FRAME: u32 = CHANNELS as u32 * 2;

/// Media Foundation, started while this lives. Its worker threads end with the last one.
pub(crate) struct MediaFoundation(());

impl MediaFoundation {
    pub fn start() -> Result<Self> {
        // SAFETY: `Drop` pairs it with `MFShutdown`.
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL) }?;
        Ok(Self(()))
    }
}

impl Drop for MediaFoundation {
    fn drop(&mut self) {
        // SAFETY: pairs the `MFStartup` of `start`.
        let _ = unsafe { MFShutdown() };
    }
}

pub(crate) struct VideoFormat {
    pub codec: VideoCodec,
    pub width: u32,
    pub height: u32,
    pub frames_per_second: u32,
    pub bits_per_second: u32,
}

impl VideoFormat {
    pub fn subtype(&self) -> GUID {
        match self.codec {
            VideoCodec::H264 => MFVideoFormat_H264,
            VideoCodec::Hevc => MFVideoFormat_HEVC,
        }
    }

    /// What the encoder delivers: High (H.264) or Main (HEVC) at the preset's average rate.
    pub fn encoded(&self) -> Result<IMFMediaType> {
        let kind = self.picture(&self.subtype())?;
        let profile = match self.codec {
            VideoCodec::H264 => eAVEncH264VProfile_High.0,
            VideoCodec::Hevc => eAVEncH265VProfile_Main_420_8.0,
        };
        // SAFETY: a live media type; every key takes a UINT32.
        unsafe {
            kind.SetUINT32(&MF_MT_AVG_BITRATE, self.bits_per_second)?;
            kind.SetUINT32(&MF_MT_MPEG2_PROFILE, profile as u32)?;
            kind.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, self.frames_per_second * 2)?;
        }
        Ok(kind)
    }

    /// What the encoder receives: NV12.
    pub fn converted(&self) -> Result<IMFMediaType> {
        let kind = self.picture(&MFVideoFormat_NV12)?;
        // SAFETY: a live media type; the key takes a UINT32.
        unsafe { kind.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)? };
        Ok(kind)
    }

    /// Progressive, square pixels, BT.709 with video range, said on both sides of the encoder so the file
    /// carries it.
    fn picture(&self, subtype: &GUID) -> Result<IMFMediaType> {
        // SAFETY: creates an owned object.
        let kind = unsafe { MFCreateMediaType() }?;
        // SAFETY: a live media type; each key gets the type it documents.
        unsafe {
            kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
            kind.SetUINT64(&MF_MT_FRAME_SIZE, pair(self.width, self.height))?;
            kind.SetUINT64(&MF_MT_FRAME_RATE, pair(self.frames_per_second, 1))?;
            kind.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
            kind.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
            kind.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
            kind.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
            kind.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
            kind.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        }
        Ok(kind)
    }
}

/// Media Foundation packs two UINT32 in one UINT64, the first one on top.
fn pair(high: u32, low: u32) -> u64 {
    (u64::from(high) << 32) | u64::from(low)
}

pub(crate) fn attributes(capacity: u32) -> Result<IMFAttributes> {
    let mut attributes = None;
    // SAFETY: the output outlives the call.
    unsafe { MFCreateAttributes(&mut attributes, capacity) }?;
    attributes.ok_or_else(Error::empty)
}

/// PCM of 16 bits, the only input the AAC encoder of Windows takes.
pub(crate) fn pcm() -> Result<IMFMediaType> {
    let kind = sound(&MFAudioFormat_PCM)?;
    // SAFETY: a live media type; every key takes a UINT32.
    unsafe {
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, BYTES_PER_FRAME)?;
        kind.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            BYTES_PER_FRAME * SAMPLE_RATE as u32,
        )?;
        kind.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    }
    Ok(kind)
}

pub(crate) fn aac() -> Result<IMFMediaType> {
    let kind = sound(&MFAudioFormat_AAC)?;
    // SAFETY: a live media type; every key takes a UINT32.
    unsafe {
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
        // Raw AAC, as MP4 stores it, and AAC-LC level 2, which covers 48 kHz in stereo.
        kind.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        kind.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
    }
    Ok(kind)
}

fn sound(subtype: &GUID) -> Result<IMFMediaType> {
    // SAFETY: creates an owned object.
    let kind = unsafe { MFCreateMediaType() }?;
    // SAFETY: a live media type; each key gets the type it documents.
    unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE as u32)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, CHANNELS as u32)?;
    }
    Ok(kind)
}

/// A sample that owns a buffer of `capacity` bytes, empty.
pub(crate) fn empty_sample(capacity: u32) -> Result<IMFSample> {
    // SAFETY: creates owned objects; the sample keeps the buffer.
    unsafe {
        let sample = MFCreateSample()?;
        sample.AddBuffer(&MFCreateMemoryBuffer(capacity)?)?;
        Ok(sample)
    }
}

/// Interleaved PCM as a sample at `time`, both times in ticks.
pub(crate) fn pcm_sample(pcm: &[i16], time: i64, duration: i64) -> Result<IMFSample> {
    let bytes = size_of_val(pcm);
    let sample = empty_sample(bytes as u32)?;
    // SAFETY: the buffer has room for `bytes`, is locked while it is written, and `pcm` cannot overlap it.
    unsafe {
        let buffer = sample.GetBufferByIndex(0)?;
        let mut start = std::ptr::null_mut();
        buffer.Lock(&mut start, None, None)?;
        std::ptr::copy_nonoverlapping(pcm.as_ptr().cast::<u8>(), start, bytes);
        buffer.Unlock()?;
        buffer.SetCurrentLength(bytes as u32)?;
        sample.SetSampleTime(time)?;
        sample.SetSampleDuration(duration)?;
    }
    Ok(sample)
}
