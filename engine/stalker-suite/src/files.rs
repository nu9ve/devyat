//! Small shared pieces for files: errors for the person, durable writes and folders that are not links.

use nu9ve_fs::{AtomicWriteError, SyncMode};
use stalker_session::{Error, Result, code};
use std::io::{self, Read};
use std::path::Path;

pub(crate) fn storage(action: &str, path: &Path, error: &io::Error) -> Error {
    Error::new(
        code::STORAGE,
        format!("No se pudo {action} {}: {error}.", name(path)),
    )
}

pub(crate) fn name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Replaces `path` whole, making its folder first. `Plain`: a capture may be writing to the same drive.
pub(crate) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder).map_err(|error| storage("crear", folder, &error))?;
    }
    nu9ve_fs::atomic_write_with(path, bytes, SyncMode::Plain).map_err(|error| match error {
        AtomicWriteError::BeforeRename(error) => storage("escribir", path, &error),
        AtomicWriteError::AfterRename(error) => Error::new(
            code::RENAMED_NOT_DURABLE,
            format!(
                "{} ya se reemplazó, pero no se pudo confirmar en disco: {error}.",
                name(path)
            ),
        ),
    })
}

/// The SHA-256 of a file and its size, without having it whole in memory.
pub(crate) fn hash(path: &Path) -> Result<(String, u64)> {
    let failed = |error| storage("leer", path, &error);
    let file = std::fs::File::open(path).map_err(failed)?;
    let bytes = file.metadata().map_err(failed)?.len();
    let hash = nu9ve_json::sha256_hex_of(file).map_err(failed)?;
    Ok((hash, bytes))
}

/// At most `limit` bytes and one more, so the caller sees a file that is over. `None` when there is no file;
/// a link or a folder is an error, never followed.
pub(crate) fn read_capped(path: &Path, limit: u64) -> io::Result<Option<Vec<u8>>> {
    match std::fs::symlink_metadata(path) {
        Ok(entry) if entry.is_file() => {}
        Ok(_) => return Err(io::Error::other("no es un archivo normal")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}
