//! The file where the interface reads the name of the pipe.

use super::code;
use nu9ve_fs::SyncMode;
use serde_json::json;
use stalker_session::{Error, Result};
use std::path::{Path, PathBuf};

pub(super) struct Endpoint {
    file: PathBuf,
    content: Vec<u8>,
}

impl Endpoint {
    /// Written whole and only once the pipe answers: a client that sees it can call.
    pub fn publish(file: &Path, pipe: &str) -> Result<Self> {
        let failed = |error: String| {
            Error::new(
                code::ENDPOINT,
                format!("No se pudo decir a la app dónde está el motor: {error}."),
            )
        };
        let pid = std::process::id();
        let start_us = nu9ve_ipc::process(pid).map(|process| process.start_us);
        let content = json!({"pipe": pipe, "pid": pid, "process_start_us": start_us});
        let content = content.to_string().into_bytes();
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder).map_err(|error| failed(error.to_string()))?;
        }
        nu9ve_fs::atomic_write_with(file, &content, SyncMode::Plain)
            .map_err(|error| failed(error.to_string()))?;
        Ok(Self {
            file: file.to_path_buf(),
            content,
        })
    }

    /// Unless another engine wrote its own meanwhile.
    pub fn remove(&self) {
        if std::fs::read(&self.file).is_ok_and(|content| content == self.content) {
            let _ = std::fs::remove_file(&self.file);
        }
    }
}
