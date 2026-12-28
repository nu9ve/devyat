//! The delay of the AAC encoder, and PCM for it.
//!
//! An AAC encoder answers late: its first packets hold silence, and sound that went in at second X comes out of
//! any decoder a little after X (the *priming*). QuickTime hides it with an edit list; the fragmented MP4 sink
//! of Media Foundation writes none, so the whole track would lag by that much. Stalker's rule is that second X of
//! the file is second X of the session, so [`crate::video`] feeds the encoder that many frames ahead: it leaves
//! out the first `encoder_delay()` frames and keeps the times of the file from 0. What is lost is that first
//! instant (some hundredths of a second, which come out silent) and everything after it falls in place.
//!
//! Microsoft does not document the number, so it is measured once per process, with a click that goes through the
//! encoder and the decoder of Windows in memory.

use crate::clock::TICKS_PER_SECOND;
use crate::media_types::{CHANNELS, SAMPLE_RATE, aac, empty_sample, pcm, pcm_sample};
use std::mem::ManuallyDrop;
use std::sync::OnceLock;
use windows::Win32::Media::MediaFoundation::{
    AACMFTEncoder, CMSAACDecMFT, IMFSample, IMFTransform, MF_E_TRANSFORM_NEED_MORE_INPUT,
    MF_E_TRANSFORM_STREAM_CHANGE, MF_MT_SUBTYPE, MFAudioFormat_PCM, MFT_MESSAGE_COMMAND_DRAIN,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_END_OF_STREAM,
    MFT_MESSAGE_NOTIFY_START_OF_STREAM, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_PROVIDES_SAMPLES,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::Result;

/// Sample frames in one AAC packet.
pub(crate) const PACKET: i64 = 1_024;
/// The least an AAC-LC encoder can take, for a Windows where the measure fails.
const USUAL_DELAY: i64 = PACKET;
/// Where the click goes, and how much sound it goes in.
const CLICK_AT: usize = 10 * PACKET as usize;
const TEST_PACKETS: usize = 32;

/// How many sample frames late the encoder answers. Media Foundation must be running.
pub(crate) fn encoder_delay() -> i64 {
    static DELAY: OnceLock<i64> = OnceLock::new();
    *DELAY.get_or_init(|| measure().ok().flatten().unwrap_or(USUAL_DELAY))
}

/// Full-scale float samples as 16 bits.
pub(crate) fn to_pcm(samples: &[f32]) -> Vec<i16> {
    let full = f32::from(i16::MAX);
    samples
        .iter()
        .map(|sample| (sample.clamp(-1.0, 1.0) * full).round() as i16)
        .collect()
}

fn measure() -> Result<Option<i64>> {
    // SAFETY: COM is ready in this process; both classes ship with Windows.
    let (encoder, decoder): (IMFTransform, IMFTransform) = unsafe {
        (
            CoCreateInstance(&AACMFTEncoder, None, CLSCTX_INPROC_SERVER)?,
            CoCreateInstance(&CMSAACDecMFT, None, CLSCTX_INPROC_SERVER)?,
        )
    };
    // SAFETY: live transforms with one stream each way.
    unsafe {
        encoder.SetInputType(0, &pcm()?, 0)?;
        encoder.SetOutputType(0, &aac()?, 0)?;
        decoder.SetInputType(0, &encoder.GetOutputCurrentType(0)?, 0)?;
    }
    choose_pcm(&decoder)?;
    let mut sound = vec![0i16; TEST_PACKETS * PACKET as usize * CHANNELS];
    sound[CLICK_AT * CHANNELS..][..CHANNELS].fill(28_000);
    let blocks = sound
        .chunks(PACKET as usize * CHANNELS)
        .zip(0..)
        .map(|(block, index)| pcm_sample(block, time_of(index * PACKET), time_of(PACKET)))
        .collect::<Result<Vec<_>>>()?;
    let packets = convert(&encoder, &blocks)?;
    let Some(first) = packets.first() else {
        return Ok(None);
    };
    // SAFETY: a live sample. One without a time counts from 0.
    let start = unsafe { first.GetSampleTime() }.unwrap_or(0);
    let mut decoded = Vec::new();
    for sample in convert(&decoder, &packets)? {
        append_first_channel(&sample, &mut decoded)?;
    }
    Ok(delay(&decoded, packets.len(), start))
}

/// The delay seen in the decoded sound: where the click is, plus the packets that the decoder kept for itself and
/// the time the encoder gave to the first one.
fn delay(decoded: &[i16], packets: usize, start: i64) -> Option<i64> {
    let (peak, at) = decoded
        .iter()
        .zip(0..)
        .map(|(sample, at): (&i16, i64)| (sample.unsigned_abs(), at))
        .max_by_key(|(level, at)| (*level, -at))?;
    let missing = (packets as i64 * PACKET - decoded.len() as i64).max(0);
    let delay = at - CLICK_AT as i64 + missing + start * SAMPLE_RATE / TICKS_PER_SECOND;
    (peak > 4_000 && (0..=8 * PACKET).contains(&delay)).then_some(delay)
}

pub(crate) fn time_of(frames: i64) -> i64 {
    frames * TICKS_PER_SECOND / SAMPLE_RATE
}

/// Asks the decoder for the 16-bit PCM it offers.
fn choose_pcm(decoder: &IMFTransform) -> Result<()> {
    for index in 0.. {
        // SAFETY: a live transform. Past the last type the call fails, which ends the loop.
        unsafe {
            let kind = decoder.GetOutputAvailableType(0, index)?;
            if kind.GetGUID(&MF_MT_SUBTYPE)? == MFAudioFormat_PCM {
                return decoder.SetOutputType(0, &kind, 0);
            }
        }
    }
    Ok(())
}

/// Everything a synchronous transform makes of `input`, to its end.
fn convert(transform: &IMFTransform, input: &[IMFSample]) -> Result<Vec<IMFSample>> {
    let mut output = Vec::new();
    // SAFETY: a live transform with its types set, called in the order it documents.
    unsafe {
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
    }
    for sample in input {
        // SAFETY: as above; the previous output was taken, so it accepts input.
        unsafe { transform.ProcessInput(0, sample, 0) }?;
        take_output(transform, &mut output)?;
    }
    // SAFETY: as above.
    unsafe {
        transform.ProcessMessage(MFT_MESSAGE_NOTIFY_END_OF_STREAM, 0)?;
        transform.ProcessMessage(MFT_MESSAGE_COMMAND_DRAIN, 0)?;
    }
    take_output(transform, &mut output)?;
    Ok(output)
}

fn take_output(transform: &IMFTransform, output: &mut Vec<IMFSample>) -> Result<()> {
    loop {
        // SAFETY: a live transform with its types set.
        let info = unsafe { transform.GetOutputStreamInfo(0) }?;
        let brings_its_own = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
        let sample = if brings_its_own {
            None
        } else {
            Some(empty_sample(info.cbSize.max(8 * PACKET as u32))?)
        };
        let mut buffers = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(sample),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0;
        // SAFETY: one buffer for the only stream; its fields are taken back just below.
        let result = unsafe { transform.ProcessOutput(0, &mut buffers, &mut status) };
        let [buffer] = buffers;
        drop(ManuallyDrop::into_inner(buffer.pEvents));
        let sample = ManuallyDrop::into_inner(buffer.pSample);
        match result {
            Ok(()) => output.extend(sample),
            Err(error) if error.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(()),
            Err(error) if error.code() == MF_E_TRANSFORM_STREAM_CHANGE => choose_pcm(transform)?,
            Err(error) => return Err(error),
        }
    }
}

fn append_first_channel(sample: &IMFSample, sound: &mut Vec<i16>) -> Result<()> {
    // SAFETY: the buffer is locked while it is read, and only the length it reports. Media Foundation aligns its
    // buffers to 16 bytes, which suits `i16`.
    unsafe {
        let buffer = sample.ConvertToContiguousBuffer()?;
        let mut start = std::ptr::null_mut();
        let mut length = 0;
        buffer.Lock(&mut start, None, Some(&mut length))?;
        let samples = std::slice::from_raw_parts(start.cast::<i16>(), length as usize / 2);
        sound.extend(samples.iter().step_by(CHANNELS));
        buffer.Unlock()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::com;
    use crate::media_types::MediaFoundation;

    #[test]
    fn floats_become_sixteen_bits_without_wrapping() {
        assert_eq!(
            to_pcm(&[0.0, 1.0, -1.0, 2.0, -9.0, 0.5]),
            [0, 32_767, -32_767, 32_767, -32_767, 16_384]
        );
    }

    #[test]
    fn the_delay_is_where_the_click_came_out() {
        let mut sound = vec![0i16; 32 * 1_024];
        sound[CLICK_AT + 1_024] = -20_000;
        assert_eq!(delay(&sound, 32, 0), Some(1_024));
        // The decoder kept one packet.
        assert_eq!(delay(&sound, 33, 0), Some(2_048));
        // Nothing came out, or it makes no sense.
        assert_eq!(delay(&[0; 4_096], 4, 0), None);
        assert_eq!(delay(&[], 0, 0), None);
        let mut early = vec![0i16; 32 * 1_024];
        early[10] = 20_000;
        assert_eq!(delay(&early, 32, 0), None);
    }

    /// Prints the delay of this Windows. It needs its AAC codecs, but no screen or sound device.
    #[test]
    #[ignore = "usa los códecs de Media Foundation"]
    fn this_windows_can_be_measured() {
        com::join_apartment().unwrap();
        let _running = MediaFoundation::start().unwrap();
        let delay = measure().unwrap().expect("no se oyó el clic");
        println!("retardo del codificador AAC: {delay} muestras");
        assert!((0..=8 * PACKET).contains(&delay));
    }
}
