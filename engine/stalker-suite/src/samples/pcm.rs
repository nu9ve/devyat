//! The plain audio of AIFF and CAF, which Windows does not read by itself and the Mac's apps write. What is
//! compressed inside of them is not read.

use std::fs::File;
use std::io::{Read, Result, Seek, SeekFrom};
use std::path::Path;

pub(super) struct PcmFile {
    file: File,
    /// Where the audio starts, in bytes.
    start: u64,
    sample: Sample,
    pub channels: u16,
    pub rate: f64,
    pub frames: u64,
    position: u64,
}

#[derive(Clone, Copy)]
struct Sample {
    bytes: usize,
    is_float: bool,
    is_little: bool,
}

impl Sample {
    fn is_known(self) -> bool {
        match self.is_float {
            true => matches!(self.bytes, 4 | 8),
            false => matches!(self.bytes, 1..=4),
        }
    }

    fn decode(self, raw: &[u8]) -> f32 {
        // The first bytes of `big` are the ones that weigh the most.
        let mut big = [0_u8; 8];
        for (index, place) in big.iter_mut().take(self.bytes).enumerate() {
            let from = if self.is_little {
                self.bytes - 1 - index
            } else {
                index
            };
            *place = raw[from];
        }
        let first = [big[0], big[1], big[2], big[3]];
        match (self.is_float, self.bytes) {
            (true, 8) => f64::from_be_bytes(big) as f32,
            (true, _) => f32::from_be_bytes(first),
            (false, _) => (f64::from(i32::from_be_bytes(first)) / 2_f64.powi(31)) as f32,
        }
    }
}

/// What the headers say.
#[derive(Default)]
struct Found {
    sample: Option<Sample>,
    channels: u16,
    rate: f64,
    /// Only AIFF counts them.
    frames: Option<u64>,
    /// Start and length, in bytes.
    data: Option<(u64, u64)>,
}

impl PcmFile {
    /// `None` when it is neither of them, or not plain audio.
    pub fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let length = file.metadata().ok()?.len();
        let magic: [u8; 4] = take(&mut file, 0)?;
        let found = match &magic {
            b"FORM" => aiff(&mut file, length),
            b"caff" => caf(&mut file, length),
            _ => None,
        }?;
        let sample = found.sample.filter(|sample| sample.is_known())?;
        let (start, bytes) = found.data?;
        if found.channels == 0 || !(1.0..=1_000_000.0).contains(&found.rate) {
            return None;
        }
        // One that was cut has fewer than it says.
        let there = bytes.min(length.saturating_sub(start))
            / (sample.bytes as u64 * u64::from(found.channels));
        Some(Self {
            file,
            start,
            sample,
            channels: found.channels,
            rate: found.rate,
            frames: found.frames.unwrap_or(there).min(there),
            position: 0,
        })
    }

    pub fn seek(&mut self, frame: u64) {
        self.position = frame.min(self.frames);
    }

    /// Replaces `samples` with the next `frames` frames, or with those that are left. Returns how many; 0 is the end.
    pub fn read(&mut self, frames: usize, samples: &mut Vec<f32>) -> Result<usize> {
        samples.clear();
        let wanted = (self.frames - self.position).min(frames as u64) as usize;
        let width = self.sample.bytes * usize::from(self.channels);
        let mut raw = vec![0; wanted * width];
        let at = self.start + self.position * width as u64;
        self.file.seek(SeekFrom::Start(at))?;
        self.file.read_exact(&mut raw)?;
        samples.extend(
            raw.chunks_exact(self.sample.bytes)
                .map(|one| self.sample.decode(one)),
        );
        self.position += wanted as u64;
        Ok(wanted)
    }
}

fn take<const N: usize>(file: &mut File, at: u64) -> Option<[u8; N]> {
    let mut bytes = [0; N];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

/// The bytes of `bytes` from `at`, as many as asked for.
fn part<const N: usize>(bytes: &[u8], at: usize) -> [u8; N] {
    let mut part = [0; N];
    part.copy_from_slice(&bytes[at..at + N]);
    part
}

fn aiff(file: &mut File, length: u64) -> Option<Found> {
    let kind: [u8; 4] = take(file, 8)?;
    let is_compressed = match &kind {
        b"AIFF" => false,
        b"AIFC" => true,
        _ => return None,
    };
    let mut found = Found::default();
    let mut at = 12;
    while at + 8 <= length && (found.sample.is_none() || found.data.is_none()) {
        let head: [u8; 8] = take(file, at)?;
        let size = u64::from(u32::from_be_bytes(part(&head, 4)));
        match &head[..4] {
            b"COMM" => {
                let common: [u8; 18] = take(file, at + 8)?;
                let bits = u16::from_be_bytes(part(&common, 6));
                let coding = match is_compressed {
                    true => take(file, at + 26)?,
                    false => *b"NONE",
                };
                let (is_float, is_little) = match &coding {
                    b"NONE" | b"twos" | b"in24" | b"in32" => (false, false),
                    b"sowt" => (false, true),
                    b"fl32" | b"FL32" | b"fl64" | b"FL64" => (true, false),
                    _ => return None,
                };
                found.channels = u16::from_be_bytes(part(&common, 0));
                found.frames = Some(u64::from(u32::from_be_bytes(part(&common, 2))));
                found.rate = extended(part(&common, 8));
                found.sample = Some(Sample {
                    bytes: usize::from(bits.div_ceil(8)),
                    is_float,
                    is_little,
                });
            }
            b"SSND" => {
                let offset = u64::from(u32::from_be_bytes(take(file, at + 8)?));
                found.data = Some((at + 16 + offset, size.saturating_sub(8 + offset)));
            }
            _ => {}
        }
        at += 8 + size + size % 2;
    }
    Some(found)
}

/// The 80-bit number of the rate of an AIFF.
fn extended(bytes: [u8; 10]) -> f64 {
    let exponent = i32::from(u16::from_be_bytes(part(&bytes, 0)) & 0x7FFF);
    u64::from_be_bytes(part(&bytes, 2)) as f64 * 2_f64.powi(exponent - 16_383 - 63)
}

fn caf(file: &mut File, length: u64) -> Option<Found> {
    const FLOAT: u32 = 1;
    const LITTLE: u32 = 2;
    let mut found = Found::default();
    let mut at = 8;
    while at + 12 <= length && (found.sample.is_none() || found.data.is_none()) {
        let head: [u8; 12] = take(file, at)?;
        // −1 in the audio of a file that was still being written: up to the end.
        let size = u64::try_from(i64::from_be_bytes(part(&head, 4))).ok();
        let inside = at + 12;
        match &head[..4] {
            b"desc" => {
                let form: [u8; 32] = take(file, inside)?;
                let word = |at| u32::from_be_bytes(part(&form, at));
                let (flags, packet, channels, bits) = (word(12), word(16), word(24), word(28));
                let is_plain = form[8..12] == *b"lpcm" && word(20) == 1 && channels > 0;
                if !is_plain || packet.checked_mul(8) != channels.checked_mul(bits) {
                    return None;
                }
                found.channels = u16::try_from(channels).ok()?;
                found.rate = f64::from_be_bytes(part(&form, 0));
                found.sample = Some(Sample {
                    bytes: (bits / 8) as usize,
                    is_float: flags & FLOAT != 0,
                    is_little: flags & LITTLE != 0,
                });
            }
            b"data" => {
                // Its first 4 bytes count the edits.
                let size = size.unwrap_or(length.saturating_sub(inside));
                found.data = Some((inside + 4, size.saturating_sub(4)));
            }
            _ => {}
        }
        let Some(next) = size.and_then(|size| inside.checked_add(size)) else {
            break;
        };
        at = next;
    }
    Some(found)
}
