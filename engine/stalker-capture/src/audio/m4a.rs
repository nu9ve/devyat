//! The audio of a voice note: AAC, mono, 48 kHz and 96 kbit/s in an `.m4a`, as on the Mac.

use crate::aac::{PACKET, encoder_delay, time_of, to_pcm};
use crate::com::{self, failed};
use crate::media_types::{MediaFoundation, SAMPLE_RATE, attributes, pcm_sample};
use crate::{Error, Result, code};
use stalker_voice::{NoteAnalysis, NotePart};
use std::fs::{self, File};
use std::ops::Range;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::{
    IMFByteStream, IMFMediaType, IMFSinkWriter, MF_ACCESSMODE_READWRITE, MF_FILEFLAGS_NONE,
    MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, MF_MT_AAC_PAYLOAD_TYPE,
    MF_MT_ALL_SAMPLES_INDEPENDENT, MF_MT_AUDIO_AVG_BYTES_PER_SECOND, MF_MT_AUDIO_BITS_PER_SAMPLE,
    MF_MT_AUDIO_BLOCK_ALIGNMENT, MF_MT_AUDIO_NUM_CHANNELS, MF_MT_AUDIO_SAMPLES_PER_SECOND,
    MF_MT_MAJOR_TYPE, MF_MT_SUBTYPE, MF_OPENMODE_DELETE_IF_EXIST, MF_TRANSCODE_CONTAINERTYPE,
    MFAudioFormat_AAC, MFAudioFormat_PCM, MFCreateFile, MFCreateMediaType,
    MFCreateSinkWriterFromURL, MFMediaType_Audio, MFTranscodeContainerType_MPEG4,
};
use windows::core::{GUID, HSTRING, PCWSTR};

/// The audio of a finished note, in its folder.
pub const NOTE_AUDIO: &str = "audio.m4a";
/// The same while it is written.
const NOTE_PART: &str = "audio.part.m4a";

/// The rate [`M4aWriter::write`] takes.
pub const NOTE_RATE: u32 = SAMPLE_RATE as u32;
/// 96 kbit/s, one of the four rates of the encoder of Windows.
const AAC_BYTES_PER_SECOND: u32 = 12_000;
const BYTES_PER_FRAME: u32 = 2;

/// Finishes a note: its capture becomes [`NOTE_AUDIO`], processed as `mic.wav`, and is deleted once the audio is
/// in its place. `keep` is usually [`NoteAnalysis::trimmed`]; when cutting fails, the whole note is kept.
pub fn render_note(
    folder: &Path,
    analysis: &NoteAnalysis,
    keep: Option<Range<u64>>,
) -> Result<NotePart> {
    if keep.is_some()
        && let Ok(part) = render(folder, analysis, keep)
    {
        return Ok(part);
    }
    render(folder, analysis, None)
}

fn render(folder: &Path, analysis: &NoteAnalysis, keep: Option<Range<u64>>) -> Result<NotePart> {
    let temporary = folder.join(NOTE_PART);
    let rendered = M4aWriter::create(&temporary).and_then(|mut writer| {
        let part = analysis.render(folder, keep, NOTE_RATE, |samples| writer.write(samples))?;
        writer.finish()?;
        put_in_place(&temporary, &folder.join(NOTE_AUDIO))?;
        Ok(part)
    });
    if rendered.is_err() {
        let _ = fs::remove_file(&temporary);
    } else {
        // The audio is safe. A capture that stays is only finished again at the next start.
        let _ = NoteAnalysis::remove_capture(folder);
    }
    rendered
}

/// On the disk before it takes its name, since the capture is deleted right after.
fn put_in_place(temporary: &Path, audio: &Path) -> Result<()> {
    File::options()
        .write(true)
        .open(temporary)
        .and_then(|file| file.sync_all())
        .and_then(|()| fs::rename(temporary, audio))
        .map_err(|error| {
            Error::new(
                code::WRITER,
                format!("No se pudo guardar {NOTE_AUDIO}: {error}."),
            )
        })
}

/// An open `.m4a`. It stays in the thread that made it.
///
/// Decoders give this sound back some hundredths of a second late, as with any AAC. A note is not placed on the
/// clock of a session by its samples, so it keeps its whole start instead of being moved.
pub struct M4aWriter {
    writer: IMFSinkWriter,
    stream: u32,
    /// Closed by hand, after the writer finishes with it.
    file: IMFByteStream,
    frames: i64,
    /// The last to go: everything above needs it.
    _running: MediaFoundation,
}

impl M4aWriter {
    /// Creates the file, in the place of the one there was.
    pub fn create(path: &Path) -> Result<Self> {
        com::join_apartment()?;
        // Declared first so that it is dropped last if something fails.
        let running = MediaFoundation::start().map_err(|error| {
            failed(
                code::WRITER,
                "No se pudo iniciar Media Foundation. En Windows N falta el Media Feature Pack",
                &error,
            )
        })?;
        // SAFETY: the path outlives the call.
        let file = unsafe {
            MFCreateFile(
                MF_ACCESSMODE_READWRITE,
                MF_OPENMODE_DELETE_IF_EXIST,
                MF_FILEFLAGS_NONE,
                &HSTRING::from(path),
            )
        }
        .map_err(|error| failed(code::WRITER, "No se pudo crear el audio de la nota", &error))?;
        match open(&file) {
            Ok((writer, stream)) => Ok(Self {
                writer,
                stream,
                file,
                frames: 0,
                _running: running,
            }),
            Err(error) => {
                // SAFETY: a live stream that nothing writes to any more.
                let _ = unsafe { file.Close() };
                Err(failed(
                    code::WRITER,
                    "No se pudo preparar el audio AAC de la nota",
                    &error,
                ))
            }
        }
    }

    /// Adds mono samples at [`NOTE_RATE`].
    pub fn write(&mut self, samples: &[f32]) -> Result<()> {
        for block in samples.chunks(SAMPLE_RATE as usize) {
            let end = self.frames + block.len() as i64;
            let time = time_of(self.frames);
            pcm_sample(&to_pcm(block), time, time_of(end) - time)
                // SAFETY: a live sample and a live writer.
                .and_then(|sample| unsafe { self.writer.WriteSample(self.stream, &sample) })
                .map_err(|error| {
                    failed(
                        code::WRITER,
                        "El audio de la nota dejó de escribirse",
                        &error,
                    )
                })?;
            self.frames = end;
        }
        Ok(())
    }

    /// Waits for the encoder and closes the file.
    pub fn finish(mut self) -> Result<()> {
        // Silence for what the encoder keeps inside, so the last word is not cut, up to a whole packet.
        let delay = encoder_delay();
        let extra = delay + (PACKET - (self.frames + delay) % PACKET) % PACKET;
        self.write(&vec![0.0; extra as usize])?;
        // SAFETY: a live writer that is not used again.
        unsafe { self.writer.Finalize() }.map_err(|error| {
            failed(
                code::WRITER,
                "No se pudo cerrar el audio de la nota",
                &error,
            )
        })
    }
}

impl Drop for M4aWriter {
    fn drop(&mut self) {
        // SAFETY: a live stream; the writer no longer needs it and may have closed it.
        let _ = unsafe { self.file.Close() };
    }
}

fn open(file: &IMFByteStream) -> windows::core::Result<(IMFSinkWriter, u32)> {
    let options = attributes(1)?;
    // SAFETY: live objects that outlive the calls. Without a URL, the container comes from the attributes.
    unsafe {
        options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        let writer = MFCreateSinkWriterFromURL(PCWSTR::null(), file, &options)?;
        let stream = writer.AddStream(&aac()?)?;
        writer.SetInputMediaType(stream, &pcm()?, None)?;
        writer.BeginWriting()?;
        Ok((writer, stream))
    }
}

fn pcm() -> windows::core::Result<IMFMediaType> {
    let kind = mono(&MFAudioFormat_PCM)?;
    // SAFETY: a live media type; every key takes a UINT32.
    unsafe {
        kind.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, BYTES_PER_FRAME)?;
        kind.SetUINT32(
            &MF_MT_AUDIO_AVG_BYTES_PER_SECOND,
            BYTES_PER_FRAME * NOTE_RATE,
        )?;
        kind.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
    }
    Ok(kind)
}

fn aac() -> windows::core::Result<IMFMediaType> {
    let kind = mono(&MFAudioFormat_AAC)?;
    // SAFETY: a live media type; every key takes a UINT32.
    unsafe {
        kind.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, AAC_BYTES_PER_SECOND)?;
        // As in the movie: raw AAC, AAC-LC level 2.
        kind.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        kind.SetUINT32(&MF_MT_AAC_AUDIO_PROFILE_LEVEL_INDICATION, 0x29)?;
    }
    Ok(kind)
}

fn mono(subtype: &GUID) -> windows::core::Result<IMFMediaType> {
    // SAFETY: creates an owned object.
    let kind = unsafe { MFCreateMediaType() }?;
    // SAFETY: a live media type; each key gets the type it documents.
    unsafe {
        kind.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        kind.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        kind.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        kind.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, NOTE_RATE)?;
        kind.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
    }
    Ok(kind)
}
