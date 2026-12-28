//! «Cambios de asistentes» (nu9ve-mcp-v1 §3): one line per change in `agent-changes.ndjson`, only appended. A
//! change says who, when, what and on which note, with its state before and after as revisions. It never has the
//! note's text: undoing a note deletes it, and a deleted note leaves no content anywhere.

use crate::notes::{APP, code};
use crate::{WallTime, files, json};
use nu9ve_fs::{LockMode, SyncMode};
use serde_json::{Value, json};
use stalker_session::{Error, Result};
use std::fs::File;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const FILE: &str = "agent-changes.ndjson";
const LOCK: &str = ".agent-changes.lock";
const LOCK_TIMEOUT: Duration = Duration::from_secs(5);
/// A bigger log is not read.
const MAX_BYTES: u64 = 8 << 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    NoteCreate,
    Undo,
}

impl ChangeKind {
    /// The tool that made the change.
    pub fn tool(self) -> &'static str {
        match self {
            Self::NoteCreate => "note_create",
            Self::Undo => "agent_undo",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub at: String,
    /// Who asked, as the assistant calls itself.
    pub agent: String,
    pub kind: ChangeKind,
    pub note_id: String,
    pub summary: String,
    /// The change this one undid.
    pub undoes: Option<String>,
    pub idempotency_key: Option<String>,
}

impl Change {
    pub(crate) fn new(
        agent: &str,
        kind: ChangeKind,
        note_id: String,
        summary: String,
    ) -> Result<Self> {
        Ok(Self {
            id: nu9ve_json::uid()?,
            at: WallTime::now().to_string(),
            agent: agent.into(),
            kind,
            note_id,
            summary,
            undoes: None,
            idempotency_key: None,
        })
    }

    pub(crate) fn to_value(&self) -> Value {
        let (before, after) = match self.kind {
            ChangeKind::NoteCreate => (Value::Null, json!({"rev": 1, "deleted": false})),
            ChangeKind::Undo => (json!({"deleted": false}), json!({"deleted": true})),
        };
        json!({
            "id": self.id,
            "at": self.at,
            "agent": self.agent,
            "tool": self.kind.tool(),
            "target": {"app": APP, "kind": "note", "id": self.note_id},
            "summary": self.summary,
            "before": before,
            "after": after,
            "undoes": self.undoes,
            "idempotency_key": self.idempotency_key,
        })
    }

    fn from_line(line: &[u8]) -> Option<Self> {
        let value: Value = serde_json::from_slice(line).ok()?;
        let text = |value: &Value| value.as_str().map(str::to_owned);
        Some(Self {
            id: text(&value["id"])?,
            at: text(&value["at"])?,
            agent: text(&value["agent"])?,
            kind: [ChangeKind::NoteCreate, ChangeKind::Undo]
                .into_iter()
                .find(|kind| value["tool"] == kind.tool())?,
            note_id: text(&value["target"]["id"])?,
            summary: text(&value["summary"])?,
            undoes: text(&value["undoes"]),
            idempotency_key: text(&value["idempotency_key"]),
        })
    }
}

/// The log, in [`crate::paths::Paths::agent_changes`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentChanges {
    file: PathBuf,
}

impl AgentChanges {
    pub fn new(file: PathBuf) -> Self {
        Self { file }
    }

    /// Every change, oldest first. Lines that do not read are skipped.
    pub fn all(&self) -> Vec<Change> {
        self.bytes()
            .split(|&byte| byte == b'\n')
            .filter_map(Change::from_line)
            .collect()
    }

    fn bytes(&self) -> Vec<u8> {
        files::read_capped(&self.file, MAX_BYTES)
            .ok()
            .flatten()
            .filter(|bytes| bytes.len() as u64 <= MAX_BYTES)
            .unwrap_or_default()
    }

    /// Writes the change `make` gives from the ones there are, under the log's lock, and returns it with `true`.
    /// If `make` gives one that is already there, nothing is written.
    pub(crate) fn append(
        &self,
        make: impl FnOnce(&[Change]) -> Result<Change>,
    ) -> Result<(Change, bool)> {
        let folder = self.file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder).map_err(|error| self.failed(&error))?;
        let _lock = self.lock(&folder.join(LOCK))?;
        let existing = self.all();
        let change = make(&existing)?;
        if existing.iter().any(|other| other.id == change.id) {
            return Ok((change, false));
        }
        self.write(&change).map_err(|error| self.failed(&error))?;
        Ok((change, true))
    }

    fn write(&self, change: &Change) -> std::io::Result<()> {
        let mut line = json::line(&change.to_value());
        // A line cut by a crash must not take this one with it.
        if self.bytes().last().is_some_and(|&byte| byte != b'\n') {
            line.insert(0, b'\n');
        }
        let mut file = File::options().create(true).append(true).open(&self.file)?;
        file.write_all(&line)?;
        nu9ve_fs::sync_file(&file, SyncMode::Plain)
    }

    fn lock(&self, path: &Path) -> Result<File> {
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(|error| self.failed(&error))?;
        match nu9ve_fs::lock(&file, LockMode::Exclusive, LOCK_TIMEOUT) {
            Ok(()) => Ok(file),
            Err(error) if error.kind() == ErrorKind::WouldBlock => Err(Error::new(
                code::ENGINE_BUSY,
                "Otro proceso escribe el registro de cambios; inténtalo de nuevo.",
            )),
            Err(error) => Err(self.failed(&error)),
        }
    }

    fn failed(&self, error: &std::io::Error) -> Error {
        Error::new(
            code::WRITE_FAILED,
            format!("No se pudo escribir el registro de cambios: {error}."),
        )
    }
}

/// Whether some change undid this one.
pub(crate) fn is_undone(change: &Change, all: &[Change]) -> bool {
    all.iter()
        .any(|other| other.undoes.as_deref() == Some(change.id.as_str()))
}
