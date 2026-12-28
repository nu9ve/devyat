//! Where what the person deletes goes, so it can still be taken back.

use crate::files;
use crate::paths::Paths;
use stalker_session::{Error, Result, code};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trash {
    /// The system's. On a drive without one Windows asks before deleting for good, so call it from a thread
    /// that may wait.
    RecycleBin,
    /// A plain folder, for QA and tests: the person's recycle bin never gets their files.
    Folder(PathBuf),
}

impl Trash {
    /// The recycle bin, or `<QA root>\Papelera` in QA.
    pub fn for_paths(paths: &Paths) -> Self {
        match &paths.qa_root {
            Some(root) => Self::Folder(root.join("Papelera")),
            None => Self::RecycleBin,
        }
    }

    /// Takes away a file or a whole folder. One that is not there is already away.
    pub fn take(&self, path: &Path) -> Result<()> {
        if std::fs::symlink_metadata(path).is_err() {
            return Ok(());
        }
        match self {
            Self::RecycleBin => recycle(path),
            Self::Folder(folder) => {
                let name = format!("{}-{}", nu9ve_json::uid()?, files::name(path));
                std::fs::create_dir_all(folder)
                    .and_then(|()| std::fs::rename(path, folder.join(name)))
                    .map_err(|error| files::storage("mover a la papelera", path, &error))
            }
        }
    }
}

#[cfg(windows)]
fn recycle(path: &Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::{
        FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT,
        FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW,
    };

    // A relative path would be deleted for good.
    let path = std::path::absolute(path).map_err(|error| files::storage("borrar", path, &error))?;
    // The list of paths ends with an empty one.
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let flags =
        FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT | FOF_WANTNUKEWARNING;
    let mut operation = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        fFlags: flags as u16,
        ..Default::default()
    };
    // SAFETY: `operation` and the path it points to, ended in two zeros, outlive the call; the rest is null.
    let status = unsafe { SHFileOperationW(&mut operation) };
    if status == 0 && operation.fAnyOperationsAborted == 0 {
        return Ok(());
    }
    Err(Error::new(
        code::STORAGE,
        format!(
            "No se pudo mandar {} a la papelera de reciclaje.",
            files::name(&path)
        ),
    ))
}

#[cfg(not(windows))]
fn recycle(path: &Path) -> Result<()> {
    Err(Error::new(
        code::STORAGE,
        format!("Este sistema no tiene papelera para {}.", files::name(path)),
    ))
}
