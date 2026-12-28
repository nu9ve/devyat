//! Files of sound and video, read by the source reader of Media Foundation.

use crate::com::{failed, join_apartment};
use crate::media_types::MediaFoundation;
use crate::{Error, Result, code};
use std::path::{Path, PathBuf};
use windows::Win32::Media::MediaFoundation::{
    IMFMediaType, IMFSample, IMFSourceReader, MF_E_INVALIDSTREAMNUMBER, MF_MT_MAJOR_TYPE,
    MF_PD_DURATION, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ANY_STREAM,
    MF_SOURCE_READER_FIRST_AUDIO_STREAM, MF_SOURCE_READER_MEDIASOURCE,
    MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MFCreateSourceReaderFromURL,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, HSTRING};

/// The first stream of sound of a file.
pub(crate) const SOUND: u32 = MF_SOURCE_READER_FIRST_AUDIO_STREAM.0 as u32;
const ANY: u32 = MF_SOURCE_READER_ANY_STREAM.0 as u32;

/// An open file. It lives in the thread that opened it.
pub(crate) struct MediaReader {
    reader: IMFSourceReader,
    name: String,
    /// The last to go: the reader needs it.
    _running: MediaFoundation,
}

/// What one read gives.
#[derive(Default)]
pub(crate) struct Piece {
    pub stream: u32,
    pub sample: Option<IMFSample>,
    /// Time of the sample in the file, in ticks.
    pub time: i64,
    pub has_ended: bool,
    pub has_new_type: bool,
}

impl MediaReader {
    pub fn open(path: &Path) -> Result<Self> {
        join_apartment()?;
        let name = path.file_name().unwrap_or_default();
        let name = name.to_string_lossy().into_owned();
        let running = MediaFoundation::start().map_err(|error| {
            failed(
                code::MEDIA,
                "No se pudo iniciar Media Foundation. En Windows N falta el Media Feature Pack",
                &error,
            )
        })?;
        let url = HSTRING::from(without_prefix(path).as_path());
        // SAFETY: the path outlives the call and there are no attributes.
        let reader = unsafe { MFCreateSourceReaderFromURL(&url, None) }
            .map_err(|error| failed(code::MEDIA, &format!("No se pudo leer {name}"), &error))?;
        Ok(Self {
            reader,
            name,
            _running: running,
        })
    }

    /// The name of the file, for messages.
    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn wrong(&self, error: &windows::core::Error) -> Error {
        failed(
            code::MEDIA,
            &format!("No se pudo leer {}", self.name),
            error,
        )
    }

    /// How long the file says it is, in ticks. Some do not say.
    pub fn duration(&self) -> Option<i64> {
        // SAFETY: a live reader; the value returned is ours.
        let value: PROPVARIANT = unsafe {
            self.reader
                .GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)
        }
        .ok()?;
        let ticks = u64::try_from(&value).ok()?;
        i64::try_from(ticks).ok().filter(|ticks| *ticks > 0)
    }

    /// The format a stream has in the file, or `None` when there is no such stream.
    pub fn native_type(&self, stream: u32) -> Result<Option<IMFMediaType>> {
        // SAFETY: a live reader and plain numbers.
        match unsafe { self.reader.GetNativeMediaType(stream, 0) } {
            Ok(kind) => Ok(Some(kind)),
            Err(error) if error.code() == MF_E_INVALIDSTREAMNUMBER => Ok(None),
            Err(error) => Err(self.wrong(&error)),
        }
    }

    /// The first stream whose major type is `major`, and its format in the file.
    pub fn first(&self, major: &GUID) -> Result<Option<(u32, IMFMediaType)>> {
        for stream in 0.. {
            let Some(kind) = self.native_type(stream)? else {
                break;
            };
            // SAFETY: a live media type.
            if unsafe { kind.GetGUID(&MF_MT_MAJOR_TYPE) }.is_ok_and(|found| found == *major) {
                return Ok(Some((stream, kind)));
            }
        }
        Ok(None)
    }

    /// Reads these streams and no other.
    pub fn select(&self, streams: &[u32]) -> Result<()> {
        // SAFETY: a live reader and plain numbers.
        unsafe {
            self.reader
                .SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)
                .and_then(|()| {
                    streams
                        .iter()
                        .try_for_each(|stream| self.reader.SetStreamSelection(*stream, true))
                })
        }
        .map_err(|error| self.wrong(&error))
    }

    /// Asks for a stream in another format, with the decoder it needs.
    pub fn ask(&self, stream: u32, kind: &IMFMediaType) -> windows::core::Result<()> {
        // SAFETY: a live reader and a type that outlives the call.
        unsafe { self.reader.SetCurrentMediaType(stream, None, kind) }
    }

    /// The format in which a stream is delivered.
    pub fn current_type(&self, stream: u32) -> Result<IMFMediaType> {
        // SAFETY: a live reader.
        unsafe { self.reader.GetCurrentMediaType(stream) }.map_err(|error| self.wrong(&error))
    }

    /// Goes to a time in ticks, or a little before. A file that cannot stays at its beginning.
    pub fn seek(&self, ticks: i64) {
        let position = PROPVARIANT::from(ticks);
        // SAFETY: the format null means ticks; both values outlive the call.
        let _ = unsafe {
            self.reader
                .SetCurrentPosition(&GUID::zeroed(), &raw const position)
        };
    }

    /// The next piece of any of the chosen streams.
    pub fn read(&self) -> Result<Piece> {
        let mut piece = Piece::default();
        let mut flags = 0;
        // SAFETY: a live reader; every output outlives the call.
        unsafe {
            self.reader.ReadSample(
                ANY,
                0,
                Some(&mut piece.stream),
                Some(&mut flags),
                Some(&mut piece.time),
                Some(&mut piece.sample),
            )
        }
        .map_err(|error| self.wrong(&error))?;
        let has = |flag: i32| flags & flag as u32 != 0;
        if has(MF_SOURCE_READERF_ERROR.0) {
            return Err(Error::new(
                code::MEDIA,
                format!("{} está dañado o incompleto.", self.name),
            ));
        }
        piece.has_ended = has(MF_SOURCE_READERF_ENDOFSTREAM.0);
        piece.has_new_type = has(MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0);
        Ok(piece)
    }
}

/// Media Foundation takes a path as a URL, and does not know the `\\?\` that Windows puts on resolved ones.
fn without_prefix(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{share}"));
    }
    match text.strip_prefix(r"\\?\") {
        Some(plain) => PathBuf::from(plain),
        None => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolved_paths_lose_their_prefix() {
        let plain = |text: &str| without_prefix(Path::new(text));
        assert_eq!(plain(r"\\?\C:\a\b.wav"), Path::new(r"C:\a\b.wav"));
        assert_eq!(plain(r"\\?\UNC\nas\a.wav"), Path::new(r"\\nas\a.wav"));
        assert_eq!(plain(r"C:\a.wav"), Path::new(r"C:\a.wav"));
    }
}
