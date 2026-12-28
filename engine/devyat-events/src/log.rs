//! Reading `events.ndjson`, and the bytes of its lines.

use crate::{InputEvent, InputEventsHeader, code};
use devyat_session::{Error, Result, capture_names, json};
use std::fs;
use std::path::Path;

/// A log as read.
#[derive(Clone, Debug, PartialEq)]
pub struct Contents {
    pub header: InputEventsHeader,
    pub events: Vec<InputEvent>,
    /// Lines that could not be read, typically a last line cut by a crash.
    pub skipped_lines: usize,
}

pub fn read(path: &Path) -> Result<Contents> {
    let bytes = fs::read(path).map_err(|error| {
        Error::new(
            devyat_session::code::STORAGE,
            format!("No se pudo leer events.ndjson: {error}."),
        )
    })?;
    parse(&bytes)
}

/// The first line must be a header of this schema; any other line that cannot be read is skipped.
pub fn parse(bytes: &[u8]) -> Result<Contents> {
    let mut lines = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty());
    let first = lines
        .next()
        .ok_or_else(|| Error::new(code::INVALID_EVENTS, "events.ndjson está vacío."))?;
    let header = serde_json::from_slice::<InputEventsHeader>(first)
        .ok()
        .filter(|header| capture_names::is_schema(&header.schema, "events/1"))
        .ok_or_else(|| {
            Error::new(
                code::INVALID_EVENTS,
                format!(
                    "events.ndjson no empieza con un encabezado {}.",
                    InputEventsHeader::SCHEMA
                ),
            )
        })?;
    let mut events = Vec::new();
    let mut skipped_lines = 0;
    for line in lines {
        match serde_json::from_slice(line) {
            Ok(event) => events.push(event),
            Err(_) => skipped_lines += 1,
        }
    }
    Ok(Contents {
        header,
        events,
        skipped_lines,
    })
}

/// The header's line, with its `\n`.
pub fn encode_header(header: &InputEventsHeader) -> Result<Vec<u8>> {
    json::struct_line(header).map_err(unwritable)
}

/// An event's line, with its `\n`. A number that is not finite is an error.
pub fn encode_event(event: &InputEvent) -> Result<Vec<u8>> {
    json::struct_line(event).map_err(unwritable)
}

pub(crate) fn unwritable(error: serde_json::Error) -> Error {
    Error::new(
        code::INVALID_EVENTS,
        format!("No se pudo escribir el JSON: {error}."),
    )
}
