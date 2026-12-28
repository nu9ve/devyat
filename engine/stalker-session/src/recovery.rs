//! What recovery needs from a session on disk. Nothing here changes a session.

use crate::files::storage;
use crate::{Error, MANIFEST, Result, SessionManifest, SessionStatus, code, naming};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Sessions of `library` that never reached `completed`, newest name first. A bundle without a readable
/// manifest is listed too, unless only the metadata Finder leaves behind remains in it. A library that does
/// not exist has none.
pub fn unfinished(library: &Path) -> Result<Vec<PathBuf>> {
    let failed = |error: io::Error| storage("leer", library, &error);
    let entries = match fs::read_dir(library) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(failed(error)),
    };
    let mut found = Vec::new();
    for entry in entries {
        let entry = entry.map_err(failed)?;
        let path = entry.path();
        let is_bundle = path.extension().is_some_and(|ext| ext == naming::EXTENSION)
            && entry.file_type().is_ok_and(|kind| kind.is_dir());
        if is_bundle && is_unfinished(&path) {
            found.push(path);
        }
    }
    found.sort_unstable_by(|a, b| b.file_name().cmp(&a.file_name()));
    Ok(found)
}

fn is_unfinished(bundle: &Path) -> bool {
    let manifest = fs::read(bundle.join(MANIFEST))
        .ok()
        .and_then(|bytes| SessionManifest::from_json(&bytes).ok());
    match manifest {
        Some(manifest) => manifest.status != SessionStatus::Completed,
        // An empty folder is still a capture worth reviewing: only a trace of Finder makes it residue.
        None => finder_residue(bundle) != Some(true),
    }
}

/// `None` when something else is in the folder or it cannot be read; otherwise whether Finder left a file.
fn finder_residue(folder: &Path) -> Option<bool> {
    let mut seen = false;
    for entry in fs::read_dir(folder).ok()? {
        let entry = entry.ok()?;
        let kind = entry.file_type().ok()?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if kind.is_dir() {
            seen |= finder_residue(&entry.path())?;
        } else if kind.is_file() && (name == ".DS_Store" || name.starts_with("._")) {
            seen = true;
        } else {
            return None;
        }
    }
    Some(seen)
}

/// The real path of a file named by the manifest. Fails if it is missing or leaves the session, also through
/// a link.
pub fn contained(bundle: &Path, relative: &str) -> Result<PathBuf> {
    let resolve =
        |path: &Path| fs::canonicalize(path).map_err(|error| storage("abrir", path, &error));
    let root = resolve(bundle)?;
    let path = resolve(&bundle.join(relative))?;
    if path == root || !path.starts_with(&root) {
        return Err(unsafe_path("Una fuente apunta fuera de la sesión."));
    }
    Ok(path)
}

/// Checks where a recovered file will be written: outside every session, and never over another file.
pub fn new_output(path: &Path) -> Result<PathBuf> {
    let path = std::path::absolute(path).map_err(|error| storage("resolver", path, &error))?;
    let folder = path.parent().unwrap_or(&path);
    let real = fs::canonicalize(folder).map_err(|error| storage("abrir", folder, &error))?;
    let suffix = format!(".{}", naming::EXTENSION);
    let in_bundle = |folder: &Path| {
        folder.components().any(|part| {
            let name = part.as_os_str().to_string_lossy();
            name.to_ascii_lowercase().ends_with(&suffix)
        })
    };
    if in_bundle(folder) || in_bundle(&real) {
        return Err(unsafe_path(
            "El destino de recuperación debe estar fuera de cualquier bundle .stalker.",
        ));
    }
    if fs::symlink_metadata(&path).is_ok() {
        return Err(unsafe_path(&format!(
            "El destino ya existe; no se sobreescribe: {}",
            path.display()
        )));
    }
    Ok(path)
}

fn unsafe_path(message: &str) -> Error {
    Error::new(code::UNSAFE_PATH, message)
}
