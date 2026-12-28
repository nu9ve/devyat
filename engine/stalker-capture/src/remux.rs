//! A copy of a fragmented movie as a normal MP4, with its picture and its sound as they are: nothing is decoded.
//!
//! `screen.mp4` is written in fragments so that a cut loses little, and some editors read those badly or not at
//! all when the file was never closed. The original is only read.

use crate::aac::{PACKET, encoder_delay, time_of, to_pcm};
use crate::clock::TICKS_PER_SECOND;
use crate::com::failed;
use crate::media_reader::MediaReader;
use crate::media_types::{CHANNELS, SAMPLE_RATE, aac, attributes, pcm, pcm_sample};
use crate::{Error, Result, code};
use stalker_voice::WavReader;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::{
    IMFByteStream, IMFMediaType, IMFSample, IMFSinkWriter, MF_ACCESSMODE_READWRITE,
    MF_FILEFLAGS_NONE, MF_OPENMODE_FAIL_IF_EXIST, MF_SINK_WRITER_DISABLE_THROTTLING,
    MF_TRANSCODE_CONTAINERTYPE, MFCreateFile, MFCreateSinkWriterFromURL, MFMediaType_Audio,
    MFMediaType_Video, MFTranscodeContainerType_MPEG4,
};
use windows::core::{HSTRING, PCWSTR};

/// The copy may differ this much from the original, in ticks: a packet of sound and rounding.
const TOLERANCE: i64 = TICKS_PER_SECOND / 10;

/// Copies the picture and the sound of `input` to `output`, which must not exist. After an error there is no
/// output.
pub fn remux(input: &Path, output: &Path) -> Result<()> {
    let reader = MediaReader::open(input)?;
    let (Some(video), Some(audio)) = (
        reader.first(&MFMediaType_Video)?,
        reader.first(&MFMediaType_Audio)?,
    ) else {
        return Err(Error::new(
            code::MEDIA,
            format!(
                "{} no trae las dos pistas: pantalla y audio de la computadora.",
                reader.name()
            ),
        ));
    };
    make(output, |file| {
        Copying::open(&reader, file, [video, audio]).and_then(Copying::run)
    })
}

/// Copies the picture of `input` to `output`, which must not exist, with the sound of `sound`: a WAV of 48 kHz in
/// stereo whose second X is second X of the movie. After an error there is no output.
pub fn attach_sound(input: &Path, sound: &Path, output: &Path) -> Result<()> {
    let reader = MediaReader::open(input)?;
    let Some((stream, video)) = reader.first(&MFMediaType_Video)? else {
        return Err(Error::new(
            code::MEDIA,
            format!("{} no trae pantalla.", reader.name()),
        ));
    };
    reader.select(&[stream])?;
    let mut sound = WavReader::open(sound)?;
    let format = sound.format();
    if i64::from(format.sample_rate) != SAMPLE_RATE || usize::from(format.channels) != CHANNELS {
        return Err(Error::new(
            code::MEDIA,
            "El audio de la computadora no está en 48 kHz y estéreo.",
        ));
    }
    // The encoder answers that late (see [`crate::aac`]).
    sound.seek(encoder_delay().unsigned_abs())?;
    let wrong = |error: windows::core::Error| {
        failed(code::MEDIA, "No se pudo escribir el respaldo", &error)
    };
    make(output, |file| {
        let writer = pcm()
            .and_then(|pcm| sink_writer(file, [(&video, &video), (&aac()?, &pcm)]))
            .map_err(|error| failed(code::MEDIA, "No se pudo preparar el respaldo", &error))?;
        let mut samples = Vec::new();
        let mut at = 0;
        // Frames of sound up to `until`, with silence after the end of the file.
        let mut hear = |until: i64| -> Result<()> {
            while at < until {
                let wanted = (until - at).min(PACKET);
                sound.read(wanted as usize, &mut samples)?;
                samples.resize(wanted as usize * CHANNELS, 0.0);
                let time = time_of(at);
                at += wanted;
                pcm_sample(&to_pcm(&samples), time, time_of(at) - time)
                    // SAFETY: a live writer, and a sample in the format of its stream.
                    .and_then(|sample| unsafe { writer.WriteSample(1, &sample) })
                    .map_err(wrong)?;
            }
            Ok(())
        };
        let mut end = 0;
        loop {
            let piece = reader.read()?;
            if let Some(sample) = piece.sample.as_ref().filter(|_| piece.stream == stream) {
                end = end.max(piece.time + duration_of(sample));
                // SAFETY: a live writer, and a sample in the format its stream was given.
                unsafe { writer.WriteSample(0, sample) }.map_err(wrong)?;
                hear(frames_of(end))?;
            }
            if piece.has_ended && piece.stream == stream {
                break;
            }
        }
        // Only whole packets come out of the encoder.
        hear((frames_of(end) + PACKET - 1) / PACKET * PACKET)?;
        // SAFETY: a live writer, not used again.
        unsafe { writer.Finalize() }.map_err(wrong)?;
        Ok(end)
    })
}

fn frames_of(ticks: i64) -> i64 {
    ticks * SAMPLE_RATE / TICKS_PER_SECOND
}

/// Creates `output`, fills it with `write`, which answers when its last sample ends, and reads it again.
fn make(output: &Path, write: impl FnOnce(&IMFByteStream) -> Result<i64>) -> Result<()> {
    if output.exists() {
        return Err(Error::new(
            code::MEDIA,
            "El archivo de respaldo ya existe; no se sobreescribió.",
        ));
    }
    // SAFETY: the path outlives the call. A file that appeared meanwhile makes it fail.
    let file = unsafe {
        MFCreateFile(
            MF_ACCESSMODE_READWRITE,
            MF_OPENMODE_FAIL_IF_EXIST,
            MF_FILEFLAGS_NONE,
            &HSTRING::from(output),
        )
    }
    .map_err(|error| failed(code::MEDIA, "No se pudo crear el respaldo", &error))?;
    let copied = write(&file);
    // SAFETY: a live stream that nothing writes to any more. The writer may have closed it.
    let _ = unsafe { file.Close() };
    let checked = copied.and_then(|end| check(output, end));
    if checked.is_err() {
        // The new output is disposable, and this call made it.
        let _ = std::fs::remove_file(output);
    }
    checked
}

/// Reads the copy again, as whoever receives it would.
fn check(output: &Path, end: i64) -> Result<()> {
    let copy = MediaReader::open(output)?;
    let has_both =
        copy.first(&MFMediaType_Video)?.is_some() && copy.first(&MFMediaType_Audio)?.is_some();
    if !has_both {
        return Err(Error::new(
            code::MEDIA,
            "El respaldo generado no contiene las dos pistas esperadas.",
        ));
    }
    if copy
        .duration()
        .is_none_or(|duration| (duration - end).abs() > TOLERANCE)
    {
        return Err(Error::new(
            code::MEDIA,
            "El respaldo no conservó la duración de pantalla.",
        ));
    }
    Ok(())
}

struct Copying<'a> {
    reader: &'a MediaReader,
    writer: IMFSinkWriter,
    /// Streams of the reader, in the order of those of the writer.
    streams: [u32; 2],
}

impl<'a> Copying<'a> {
    fn open(
        reader: &'a MediaReader,
        file: &IMFByteStream,
        [video, audio]: [(u32, IMFMediaType); 2],
    ) -> Result<Self> {
        let streams = [video.0, audio.0];
        reader.select(&streams)?;
        let writer = sink_writer(file, [(&video.1, &video.1), (&audio.1, &audio.1)])
            .map_err(|error| failed(code::MEDIA, "No se pudo preparar el respaldo", &error))?;
        Ok(Self {
            reader,
            writer,
            streams,
        })
    }

    /// Copies everything and closes the movie. Answers when its last sample ends.
    fn run(self) -> Result<i64> {
        let wrong = |error: windows::core::Error| {
            failed(code::MEDIA, "No se pudo escribir el respaldo", &error)
        };
        let mut end = 0;
        let mut open = [true; 2];
        while open.contains(&true) {
            let piece = self.reader.read()?;
            let Some(index) = self.streams.iter().position(|one| *one == piece.stream) else {
                continue;
            };
            if let Some(sample) = &piece.sample {
                end = end.max(piece.time + duration_of(sample));
                // SAFETY: a live writer, and a sample in the format its stream was given.
                unsafe { self.writer.WriteSample(index as u32, sample) }.map_err(wrong)?;
            }
            if piece.has_ended && std::mem::replace(&mut open[index], false) {
                // SAFETY: a live writer; the stream gets nothing else.
                unsafe { self.writer.NotifyEndOfSegment(index as u32) }.map_err(wrong)?;
            }
        }
        // SAFETY: a live writer, not used again.
        unsafe { self.writer.Finalize() }.map_err(wrong)?;
        Ok(end)
    }
}

fn duration_of(sample: &IMFSample) -> i64 {
    // SAFETY: a live sample. One without a duration counts as an instant.
    unsafe { sample.GetSampleDuration() }.unwrap_or(0)
}

/// Each stream with its format in the file and the one it is given in. The same on both sides: the writer copies.
fn sink_writer(
    file: &IMFByteStream,
    kinds: [(&IMFMediaType, &IMFMediaType); 2],
) -> windows::core::Result<IMFSinkWriter> {
    let options = attributes(2)?;
    // SAFETY: each key gets the type it documents; everything outlives the calls. Without a URL, the container
    // comes from the attributes.
    unsafe {
        options.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        options.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let writer = MFCreateSinkWriterFromURL(PCWSTR::null(), file, &options)?;
        for (kept, given) in kinds {
            let stream = writer.AddStream(kept)?;
            writer.SetInputMediaType(stream, given, None)?;
        }
        writer.BeginWriting()?;
        Ok(writer)
    }
}
