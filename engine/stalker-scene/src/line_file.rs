use stalker_session::{Error, Result, code};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

/// A file of lines that exists from its first line on, so a session where nothing happened has none.
#[derive(Debug)]
pub(crate) struct LineFile {
    path: PathBuf,
    file: Option<File>,
}

impl LineFile {
    pub(crate) fn new(session: &Path, name: &str) -> Self {
        Self {
            path: session.join(name),
            file: None,
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn append(&mut self, lines: &[u8]) -> Result<()> {
        if self.file.is_none() {
            let opened = File::options().append(true).create(true).open(&self.path);
            self.file = Some(opened.map_err(|error| failed(&self.path, "crear", &error))?);
        }
        let Some(file) = &mut self.file else {
            return Ok(());
        };
        file.write_all(lines)
            .map_err(|error| failed(&self.path, "escribir", &error))
    }

    /// Before the session is completed: an open file stops Windows from renaming its folder.
    pub(crate) fn close(&mut self) -> Result<()> {
        match self.file.take() {
            Some(file) => file
                .sync_all()
                .map_err(|error| failed(&self.path, "sincronizar", &error)),
            None => Ok(()),
        }
    }
}

impl Drop for LineFile {
    fn drop(&mut self) {
        // Whoever needs to know calls `close`.
        let _ = self.close();
    }
}

fn failed(path: &Path, action: &str, error: &io::Error) -> Error {
    let name = path.file_name().unwrap_or(path.as_os_str());
    Error::new(
        code::STORAGE,
        format!("No se pudo {action} {}: {error}.", name.to_string_lossy()),
    )
}
