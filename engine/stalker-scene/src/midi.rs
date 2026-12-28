use crate::json;
use crate::line_file::LineFile;
use serde_json::{Map, Value};
use stalker_session::Result;
use std::collections::HashMap;
use std::path::Path;

/// The messages that are kept. The clock, SysEx and pressure are not.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MidiKind {
    /// Note on and off: off is value 0.
    Note,
    Cc,
    /// One 14-bit value per channel.
    PitchBend,
}

impl MidiKind {
    pub fn from_status(status: u8) -> Option<Self> {
        match status & 0xF0 {
            0x80 | 0x90 => Some(Self::Note),
            0xB0 => Some(Self::Cc),
            0xE0 => Some(Self::PitchBend),
            _ => None,
        }
    }

    /// `k` of a line.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Note => "note",
            Self::Cc => "cc",
            Self::PitchBend => "pb",
        }
    }
}

/// One physical control.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MidiKey {
    pub kind: MidiKind,
    /// From 0; the file counts from 1.
    pub channel: u8,
    /// Note or controller number; 0 for the pitch bend.
    pub number: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MidiMessage {
    pub key: MidiKey,
    /// Velocity (0 when released), controller value, or pitch bend 0–16383.
    pub value: u16,
}

impl MidiMessage {
    /// Reads the three bytes of a channel message, as `nu9ve-midi` does. `None` for anything else.
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        let [status, first, second, ..] = *bytes else {
            return None;
        };
        if first > 0x7F || second > 0x7F {
            return None;
        }
        let kind = MidiKind::from_status(status)?;
        let (number, value) = match status & 0xF0 {
            0x80 => (first, 0),
            0xE0 => (0, (u16::from(second) << 7) | u16::from(first)),
            _ => (first, u16::from(second)),
        };
        Some(Self {
            key: MidiKey {
                kind,
                channel: status & 0x0F,
                number,
            },
            value,
        })
    }
}

/// `midi.ndjson`: the raw MIDI of a session, only the changes. The file starts at the first message, so a
/// session nobody played has none.
///
/// A line per message: `{"t", "k": "note"|"cc"|"pb", "ch": 1–16, "n", "v"}`. Before the first of each device,
/// `{"t", "device": port, "profile": id or null}`. It must be closed before the session is completed.
#[derive(Debug)]
pub struct MidiSessionLog {
    file: LineFile,
    device: Option<String>,
    last: HashMap<MidiKey, u16>,
    count: usize,
}

impl MidiSessionLog {
    pub const FILE_NAME: &'static str = "midi.ndjson";

    pub fn new(session: &Path) -> Self {
        Self {
            file: LineFile::new(session, Self::FILE_NAME),
            device: None,
            last: HashMap::new(),
            count: 0,
        }
    }

    pub fn path(&self) -> &Path {
        self.file.path()
    }

    /// Messages written, without the lines that name a device.
    pub fn count(&self) -> usize {
        self.count
    }

    /// Writes the message if it changes something, and says whether it did.
    pub fn record(
        &mut self,
        message: MidiMessage,
        t: i64,
        device: &str,
        profile: Option<&str>,
    ) -> Result<bool> {
        let is_new_device = self.device.as_deref() != Some(device);
        if !is_new_device && self.last.get(&message.key) == Some(&message.value) {
            return Ok(false);
        }
        let mut lines = Vec::new();
        if is_new_device {
            lines = json::line(object([
                ("t", Value::from(t)),
                ("device", Value::from(device)),
                ("profile", Value::from(profile)),
            ]));
        }
        lines.extend(json::line(object([
            ("t", Value::from(t)),
            ("k", Value::from(message.key.kind.as_str())),
            ("ch", Value::from(u16::from(message.key.channel) + 1)),
            ("n", Value::from(message.key.number)),
            ("v", Value::from(message.value)),
        ])));
        self.file.append(&lines)?;
        if is_new_device {
            self.device = Some(device.to_owned());
            self.last.clear();
        }
        self.last.insert(message.key, message.value);
        self.count += 1;
        Ok(true)
    }

    pub fn close(&mut self) -> Result<()> {
        self.file.close()
    }
}

fn object<const N: usize>(fields: [(&str, Value); N]) -> Map<String, Value> {
    fields
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}
