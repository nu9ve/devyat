//! Reading a WAV or RF64 back, also one that a cut left without its last header.

use super::format::WaveFormat;
use crate::{invalid, storage};
use stalker_session::Result;
use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

/// The samples of a WAV as interleaved `f32`, in order. It never loads the whole file.
#[derive(Debug)]
pub struct WavReader {
    file: File,
    path: PathBuf,
    format: WaveFormat,
    data_start: u64,
    frames: u64,
    position: u64,
    bytes: Vec<u8>,
}

/// Where the audio is, by the header.
struct Found {
    format: WaveFormat,
    data_start: u64,
    data_bytes: u64,
    /// The audio is the last thing the header knows of.
    is_last: bool,
    /// Where the header says the file ends.
    end: u64,
}

impl WavReader {
    /// Opens the file. What was recorded after the header's last update counts; a last frame cut in half does
    /// not.
    pub fn open(path: &Path) -> Result<Self> {
        let failed = |error: std::io::Error| storage("leer", path, &error);
        let mut file = File::open(path).map_err(|error| storage("abrir", path, &error))?;
        let length = file.metadata().map_err(failed)?.len();
        let found = scan(&mut file, path)?;
        let available = length.saturating_sub(found.data_start);
        // The writer's header is late: everything after it is audio. A finished file ends where it says, and
        // what other tools add after the audio is not audio.
        let data = if found.is_last && length > found.end {
            available
        } else {
            found.data_bytes.min(available)
        };
        file.seek(SeekFrom::Start(found.data_start))
            .map_err(failed)?;
        Ok(Self {
            file,
            path: path.to_path_buf(),
            format: found.format,
            data_start: found.data_start,
            frames: data / found.format.frame_bytes() as u64,
            position: 0,
            bytes: Vec::new(),
        })
    }

    pub fn format(&self) -> WaveFormat {
        self.format
    }

    /// Whole frames in the file.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The next frame [`Self::read`] gives.
    pub fn position(&self) -> u64 {
        self.position
    }

    /// Goes to `frame`, or to the end when there is no such frame.
    pub fn seek(&mut self, frame: u64) -> Result<()> {
        let frame = frame.min(self.frames);
        let offset = self.data_start + frame * self.format.frame_bytes() as u64;
        self.file
            .seek(SeekFrom::Start(offset))
            .map_err(|error| storage("leer", &self.path, &error))?;
        self.position = frame;
        Ok(())
    }

    /// Replaces `samples` with the next `frames` frames, or with those that are left. Returns how many; 0 is the
    /// end.
    pub fn read(&mut self, frames: usize, samples: &mut Vec<f32>) -> Result<usize> {
        samples.clear();
        let left = self.frames - self.position;
        let wanted = left.min(frames as u64) as usize;
        self.bytes.resize(wanted * self.format.frame_bytes(), 0);
        self.file
            .read_exact(&mut self.bytes)
            .map_err(|error| storage("leer", &self.path, &error))?;
        self.format.sample.decode(&self.bytes, samples);
        self.position += wanted as u64;
        Ok(wanted)
    }
}

/// Walks the chunks up to `data`.
fn scan(file: &mut File, path: &Path) -> Result<Found> {
    let unknown = || {
        let name = path.file_name().unwrap_or(path.as_os_str());
        invalid(format!(
            "{} no es un WAV que se pueda leer.",
            name.to_string_lossy()
        ))
    };
    let mut read = |at: u64, bytes: &mut [u8]| {
        file.seek(SeekFrom::Start(at))
            .and_then(|_| file.read_exact(bytes))
            .map_err(|error| match error.kind() {
                ErrorKind::UnexpectedEof => unknown(),
                _ => storage("leer", path, &error),
            })
    };
    let mut start = [0_u8; 12];
    read(0, &mut start)?;
    let is_riff = matches!(&start[..4], b"RIFF" | b"RF64" | b"BW64");
    if !is_riff || &start[8..] != b"WAVE" {
        return Err(unknown());
    }
    let mut riff_bytes = u64::from(word(&start[4..]));
    let mut long_data = None;
    let mut format = None;
    let mut at = 12_u64;
    loop {
        let mut chunk = [0_u8; 8];
        read(at, &mut chunk)?;
        let size = word(&chunk[4..]);
        let content = at + 8;
        match &chunk[..4] {
            b"ds64" => {
                let mut sizes = [0_u8; 16];
                read(content, &mut sizes)?;
                riff_bytes = long(&sizes[..8]);
                long_data = Some(long(&sizes[8..]));
            }
            b"fmt " => {
                let mut description = vec![0_u8; size.min(64) as usize];
                read(content, &mut description)?;
                format = Some(WaveFormat::decode(&description)?);
            }
            b"data" => {
                let data_bytes = match long_data {
                    Some(bytes) if size == u32::MAX => bytes,
                    _ => u64::from(size),
                };
                let end = riff_bytes.saturating_add(8);
                return Ok(Found {
                    format: format.ok_or_else(unknown)?,
                    data_start: content,
                    data_bytes,
                    is_last: content.saturating_add(data_bytes) >= end.saturating_sub(1),
                    end,
                });
            }
            _ => {}
        }
        at = content + u64::from(size) + u64::from(size % 2);
    }
}

fn word(bytes: &[u8]) -> u32 {
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

fn long(bytes: &[u8]) -> u64 {
    u64::from(word(bytes)) | (u64::from(word(&bytes[4..])) << 32)
}
