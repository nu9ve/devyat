//! The files of a change of project: paths that are what they say, manifests read whole, locks, and writes that
//! survive a cut.

use super::code;
use crate::files;
use nu9ve_fs::{AtomicWriteError, LockMode, SyncMode};
use stalker_session::{Error, MANIFEST, Result, Uuid};
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf, Prefix};
use std::time::Duration;

const MAX_MANIFEST: u64 = 1 << 20;
/// The library's folder of locks, the one of `stalker_session`: outside the session, because its folder is renamed.
const LOCKS: &str = ".stalker-mutations";
/// Waits, in milliseconds, before renaming again a folder that another program holds for a moment.
const PATIENCE: [u64; 5] = [50, 100, 250, 500, 1_000];

pub(super) fn unsafe_path(message: impl Into<String>) -> Error {
    Error::new(code::UNSAFE_PATH, message)
}

/// Refuses a path that is not absolute, goes back, or passes through a link. With `may_be_missing`, its last parts
/// may not exist yet.
pub(super) fn check(path: &Path, may_be_missing: bool) -> Result<()> {
    let text = path.to_string_lossy();
    let goes_back = text
        .split(std::path::is_separator)
        .any(|part| part == "." || part == "..");
    let is_plain = match path.components().next() {
        Some(Component::Prefix(prefix)) => {
            matches!(prefix.kind(), Prefix::Disk(_) | Prefix::UNC(..))
        }
        Some(Component::RootDir) => cfg!(not(windows)),
        _ => false,
    };
    // `archivo:flujo` names something inside a file.
    let has_stream = cfg!(windows)
        && path.components().any(
            |part| matches!(part, Component::Normal(name) if name.to_string_lossy().contains(':')),
        );
    if !path.is_absolute() || !is_plain || goes_back || has_stream {
        return Err(unsafe_path("Se requiere una ruta absoluta y directa."));
    }
    let mut so_far = PathBuf::new();
    for part in path.components() {
        so_far.push(part);
        if !matches!(part, Component::Normal(_)) {
            continue;
        }
        match fs::symlink_metadata(&so_far) {
            // On Windows, junctions too.
            Ok(entry) if entry.file_type().is_symlink() && !is_system_alias(&so_far) => {
                return Err(unsafe_path(format!(
                    "No se admiten enlaces: {}.",
                    files::name(&so_far)
                )));
            }
            Ok(_) => {}
            Err(error) if may_be_missing && error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                return Err(unsafe_path(format!(
                    "Falta o no se puede leer {}.",
                    files::name(&so_far)
                )));
            }
        }
    }
    Ok(())
}

/// The public folders of macOS that are links.
fn is_system_alias(path: &Path) -> bool {
    cfg!(target_os = "macos")
        && ["/var", "/tmp", "/etc"]
            .iter()
            .any(|alias| path == Path::new(alias))
}

/// The session's folder with its library written as the disk has it, so nüün and Stalker name it the same.
pub(super) fn canonical_bundle(bundle: &Path) -> Result<PathBuf> {
    let bundle = std::path::absolute(bundle)
        .map_err(|_| unsafe_path("Se requiere una ruta absoluta y directa."))?;
    check(&bundle, true)?;
    let missing = || unsafe_path("La biblioteca de la sesión falta o no se puede leer.");
    let library = bundle
        .parent()
        .and_then(|library| library.canonicalize().ok())
        .ok_or_else(missing)?;
    let name = bundle.file_name().ok_or_else(missing)?;
    Ok(plain(&library).join(name))
}

/// Without the `\\?\` that Windows puts before a canonical path.
fn plain(path: &Path) -> PathBuf {
    let text = path.to_string_lossy();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{rest}").into();
    }
    match text.strip_prefix(r"\\?\") {
        Some(rest) => rest.into(),
        None => path.to_path_buf(),
    }
}

/// The bytes of a session's manifest: a normal file of up to 1 MiB with no other name.
pub(super) fn raw_manifest(bundle: &Path) -> Result<Vec<u8>> {
    let path = bundle.join(MANIFEST);
    check(&path, false)?;
    let irregular = || unsafe_path("El manifest no es un archivo normal o es demasiado grande.");
    let file = File::open(&path).map_err(|_| unsafe_path("No se pudo abrir el manifest."))?;
    let entry = file.metadata().map_err(|_| irregular())?;
    if !entry.is_file() || entry.len() > MAX_MANIFEST || names(&file) != Some(1) {
        return Err(irregular());
    }
    let mut bytes = Vec::new();
    file.take(MAX_MANIFEST + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| files::storage("leer", &path, &error))?;
    if bytes.len() as u64 > MAX_MANIFEST {
        return Err(irregular());
    }
    Ok(bytes)
}

/// How many names a file has on its disk.
#[cfg(windows)]
fn names(file: &File) -> Option<u64> {
    use std::os::windows::io::AsRawHandle;
    information(file.as_raw_handle()).map(|entry| u64::from(entry.nNumberOfLinks))
}

#[cfg(unix)]
fn names(file: &File) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    file.metadata().ok().map(|entry| entry.nlink())
}

#[cfg(windows)]
use windows_sys::Win32::Storage::FileSystem::BY_HANDLE_FILE_INFORMATION;

/// What Windows says of an open handle, which may be someone else's: one that is not of a file gives `None`.
#[cfg(windows)]
pub(super) fn information(
    handle: std::os::windows::io::RawHandle,
) -> Option<BY_HANDLE_FILE_INFORMATION> {
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_TYPE_DISK, GetFileInformationByHandle, GetFileType,
    };
    let mut entry = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: neither call keeps the handle, and one that is not valid only makes them fail; `entry` outlives
    // the call.
    let is_known = unsafe {
        GetFileType(handle) == FILE_TYPE_DISK && GetFileInformationByHandle(handle, &mut entry) != 0
    };
    is_known.then_some(entry)
}

/// The exclusion of one session, the same as every writer of Stalker takes. Dropping it releases it.
pub(super) fn lock_session(library: &Path, session: &Uuid) -> Result<File> {
    lock(
        &library
            .join(LOCKS)
            .join(format!("{}.lock", session.to_lowercase())),
    )
}

/// Takes an exclusive lock without waiting, creating its file.
pub(super) fn lock(path: &Path) -> Result<File> {
    let busy = |message: &str| Error::new(stalker_session::code::SESSION_BUSY, message);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder).map_err(|error| files::storage("crear", folder, &error))?;
    }
    // A lock through a link would exclude nobody.
    if fs::symlink_metadata(path).is_ok_and(|entry| !entry.is_file()) {
        return Err(busy("No se pudo abrir la exclusión de Stalker."));
    }
    let mut options = File::options();
    options.read(true).write(true).create(true).truncate(false);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options
        .open(path)
        .map_err(|error| files::storage("abrir", path, &error))?;
    match nu9ve_fs::lock(&file, LockMode::Exclusive, Duration::ZERO) {
        Ok(()) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Err(busy(
            "Otra operación de Stalker usa esta sesión o el registro de la biblioteca.",
        )),
        Err(error) => Err(files::storage("bloquear", path, &error)),
    }
}

/// Replaces a file whole and waits for the disk to have it.
pub(super) fn replace(path: &Path, bytes: &[u8]) -> Result<()> {
    nu9ve_fs::atomic_write_with(path, bytes, SyncMode::Full).map_err(|error| match error {
        AtomicWriteError::BeforeRename(error) => files::storage("escribir", path, &error),
        AtomicWriteError::AfterRename(error) => Error::new(
            stalker_session::code::RENAMED_NOT_DURABLE,
            format!(
                "{} ya se reemplazó, pero no se pudo confirmar en disco: {error}.",
                files::name(path)
            ),
        ),
    })
}

/// Makes the names of a folder durable. On Windows its renames already are, and there is nothing else to ask.
pub(super) fn sync(folder: &Path) -> Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    nu9ve_fs::sync_dir(folder, SyncMode::Plain)
        .map_err(|error| files::storage("sincronizar", folder, &error))
}

/// Renames a session's folder without replacing anything. An antivirus holds each file for a moment.
pub(super) fn rename(from: &Path, to: &Path) -> Result<()> {
    let mut patience = PATIENCE.iter();
    loop {
        let error = match nu9ve_fs::rename_new_locked(from, to) {
            Ok(()) => return sync(to.parent().unwrap_or(to)),
            Err(error) => error,
        };
        let is_held = cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33));
        match patience.next() {
            Some(wait) if is_held => std::thread::sleep(Duration::from_millis(*wait)),
            _ if error.kind() == io::ErrorKind::AlreadyExists => {
                return Err(Error::new(
                    code::NAME_COLLISION,
                    "Apareció otra carpeta con ese nombre; no se sobrescribió y el cambio queda pendiente.",
                ));
            }
            _ => return Err(files::storage("renombrar", from, &error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_has_to_be_absolute_direct_and_there() {
        let root = tempfile::tempdir().unwrap();
        let root = plain(&root.path().canonicalize().unwrap());
        let file = root.join("a.txt");
        fs::write(&file, "x").unwrap();
        check(&file, false).unwrap();
        check(&root.join("nada").join("más"), true).unwrap();
        let back = format!("{0}{1}..{1}x", root.display(), std::path::MAIN_SEPARATOR);
        for (path, may_be_missing) in [
            (PathBuf::from("a.txt"), true),
            (root.join("nada"), false),
            (PathBuf::from(back), true),
        ] {
            assert_eq!(
                check(&path, may_be_missing).unwrap_err().code,
                code::UNSAFE_PATH,
                "{}",
                path.display()
            );
        }
        #[cfg(windows)]
        for path in [r"\\?\C:\x", r"\\.\pipe\x", r"C:x"] {
            assert!(check(Path::new(path), true).is_err(), "{path}");
        }
        #[cfg(windows)]
        assert!(check(&root.join("a.txt:otro"), true).is_err());
    }

    #[test]
    fn a_manifest_with_another_name_is_not_read() {
        let root = tempfile::tempdir().unwrap();
        let bundle = canonical_bundle(root.path()).unwrap();
        fs::write(bundle.join(MANIFEST), "{}").unwrap();
        assert_eq!(raw_manifest(&bundle).unwrap(), b"{}");
        fs::hard_link(bundle.join(MANIFEST), bundle.join("otro.json")).unwrap();
        assert_eq!(raw_manifest(&bundle).unwrap_err().code, code::UNSAFE_PATH);
    }

    #[test]
    fn a_rename_never_replaces() {
        let root = tempfile::tempdir().unwrap();
        let [from, to] = ["a", "b"].map(|name| root.path().join(name));
        fs::create_dir(&from).unwrap();
        fs::create_dir(&to).unwrap();
        assert_eq!(rename(&from, &to).unwrap_err().code, code::NAME_COLLISION);
        fs::remove_dir(&to).unwrap();
        rename(&from, &to).unwrap();
        assert!(to.is_dir() && !from.exists());
    }

    #[test]
    fn a_lock_is_for_one() {
        let root = tempfile::tempdir().unwrap();
        let session = Uuid::random().unwrap();
        let held = lock_session(root.path(), &session).unwrap();
        assert_eq!(
            lock_session(root.path(), &session).unwrap_err().code,
            stalker_session::code::SESSION_BUSY
        );
        drop(held);
        lock_session(root.path(), &session).unwrap();
    }
}
