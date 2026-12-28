use crate::{Error, Result, SessionManifest, SessionStatus, Uuid, code, layout, naming};
use nu9ve_fs::{AtomicWriteError, LockMode, SyncMode};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const MANIFEST: &str = "manifest.json";

/// Folder of the library with one lock per session, outside the bundle because the bundle is renamed.
const LOCKS: &str = ".devyat-mutations";
/// Names tried before giving up on a free one.
const ATTEMPTS: std::ops::RangeInclusive<u32> = 1..=99;
/// Waits, in milliseconds, before renaming again a folder that another program holds.
const PATIENCE: [u64; 5] = [50, 100, 250, 500, 1_000];

/// A session after [`complete`]: where it ended up and the manifest it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct Completed {
    pub path: PathBuf,
    pub manifest: SessionManifest,
}

/// Makes the folder of a new session in `library`, with `sources/` and its first manifest. `utc_offset` is the
/// local offset at `createdAt`, in seconds. An existing folder is never reused.
pub fn create(library: &Path, manifest: &SessionManifest, utc_offset: i32) -> Result<PathBuf> {
    require_mounted(library)?;
    // Before touching the disk: a manifest that cannot be written leaves no folder behind.
    let bytes = manifest.to_json()?;
    fs::create_dir_all(library).map_err(|error| storage("crear la biblioteca", library, &error))?;
    for attempt in ATTEMPTS {
        let bundle = library.join(naming::provisional(
            manifest.created_at,
            utc_offset,
            attempt,
        ));
        match fs::create_dir(&bundle) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(storage("crear", &bundle, &error)),
        }
        let sources = bundle.join(layout::SOURCES);
        fs::create_dir(&sources).map_err(|error| storage("crear", &sources, &error))?;
        replace(&bundle.join(MANIFEST), &bytes, SyncMode::Plain)?;
        return Ok(bundle);
    }
    Err(Error::new(
        code::STORAGE,
        "No se pudo crear una carpeta de sesión nueva.",
    ))
}

/// Replaces the manifest of a session in progress, atomically. The caller keeps its writes in order. Only
/// [`complete`] writes `completed`, and nothing is written after it.
pub fn save(bundle: &Path, manifest: &SessionManifest) -> Result<()> {
    if manifest.status == SessionStatus::Completed {
        return Err(Error::new(
            code::SESSION_COMPLETED,
            "Sólo el cierre de la sesión escribe «completed».",
        ));
    }
    require_unfinished(bundle, &manifest.session_id)?;
    // `Plain`: a capture may be writing to the same drive.
    replace(
        &bundle.join(MANIFEST),
        &manifest.to_json()?,
        SyncMode::Plain,
    )
}

/// Marks a session `completed`, the last write it ever gets. Every file in it must be closed.
///
/// Order: every file is flushed; with a project the folder is renamed, without replacing anything, to its
/// contract name (`-N[]` when taken); then the manifest is replaced with `status: completed`. An
/// interruption leaves the previous manifest, so a bundle is never `completed` half-way. A rename that fails
/// keeps the current name, with a warning. `utc_offset` is the local offset at `createdAt`, in seconds.
pub fn complete(bundle: &Path, manifest: &SessionManifest, utc_offset: i32) -> Result<Completed> {
    let library = parent(bundle);
    let _exclusion = lock(library, &manifest.session_id)?;
    let mut manifest = manifest.clone();
    manifest.status = SessionStatus::Completed;
    manifest.validate()?;
    require_unfinished(bundle, &manifest.session_id)?;
    sync_tree(bundle)?;
    let (path, warning) = rename_to_contract(bundle, &manifest, utc_offset);
    manifest.warnings.extend(warning);
    replace(&path.join(MANIFEST), &manifest.to_json()?, SyncMode::Full)?;
    Ok(Completed { path, manifest })
}

/// Where the bundle is afterwards, and what to tell the person if it is not under its contract name.
fn rename_to_contract(
    bundle: &Path,
    manifest: &SessionManifest,
    utc_offset: i32,
) -> (PathBuf, Option<String>) {
    let kept = bundle.to_path_buf();
    let Some(project) = &manifest.project else {
        return (kept, None);
    };
    let current = display_name(bundle);
    for attempt in ATTEMPTS {
        let Some(name) = naming::bundle_name(
            &manifest.producer,
            manifest.created_at,
            manifest.duration,
            project,
            utc_offset,
            attempt,
        ) else {
            break;
        };
        if name == current {
            return (kept, None);
        }
        let target = parent(bundle).join(&name);
        match rename_patiently(bundle, &target) {
            Ok(()) => {
                let warning = sync_directory(parent(bundle)).err().map(|error| {
                    format!("La carpeta ya se llama {name}, pero no se pudo confirmar en disco: {error}.")
                });
                return (target, warning);
            }
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => {
                let warning =
                    format!("No se pudo renombrar la carpeta: {error}. Se conservó {current}.");
                return (kept, Some(warning));
            }
        }
    }
    let warning = [naming::PROVISIONAL, naming::FORMER_PROVISIONAL]
        .iter()
        .any(|prefix| current.starts_with(prefix))
        .then(|| {
            format!("No hubo un nombre libre para la carpeta del proyecto; se conservó {current}.")
        });
    (kept, warning)
}

/// Windows does not rename a folder while somebody has a file of it open, and an antivirus opens each one that
/// was just closed, for a moment.
fn rename_patiently(from: &Path, to: &Path) -> io::Result<()> {
    for wait in PATIENCE {
        match nu9ve_fs::rename_new_locked(from, to) {
            Err(error) if is_held(&error) => std::thread::sleep(Duration::from_millis(wait)),
            result => return result,
        }
    }
    nu9ve_fs::rename_new_locked(from, to)
}

fn is_held(error: &io::Error) -> bool {
    // ERROR_ACCESS_DENIED, ERROR_SHARING_VIOLATION and ERROR_LOCK_VIOLATION.
    cfg!(windows) && matches!(error.raw_os_error(), Some(5 | 32 | 33))
}

/// Fails when the bundle holds a `completed` manifest or another session. A missing or damaged manifest is
/// what an interruption may leave, so it does not stop the write; one that cannot be read does.
fn require_unfinished(bundle: &Path, session: &Uuid) -> Result<()> {
    let path = bundle.join(MANIFEST);
    let current = match fs::read(&path) {
        Ok(bytes) => SessionManifest::from_json(&bytes).ok(),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(storage("leer", &path, &error)),
    };
    match current {
        Some(current) if current.status == SessionStatus::Completed => Err(Error::new(
            code::SESSION_COMPLETED,
            "La sesión ya está completa; no se reescribe.",
        )),
        Some(current) if current.session_id != *session => Err(Error::new(
            code::SESSION_MISMATCH,
            "La carpeta pertenece a otra sesión.",
        )),
        _ => Ok(()),
    }
}

/// The session's exclusion, the same file and lock the Mac's writers use. Dropping the file releases it.
fn lock(library: &Path, session: &Uuid) -> Result<File> {
    lock_file(
        &library
            .join(LOCKS)
            .join(format!("{}.lock", session.to_lowercase())),
    )
}

/// Takes the exclusive lock of `path`, creating the file and its folder. It does not wait: another holder is
/// `session_busy`.
pub(crate) fn lock_file(path: &Path) -> Result<File> {
    let folder = parent(path);
    make_directory(folder).map_err(|error| storage("crear", folder, &error))?;
    let busy = |message: &str| Error::new(code::SESSION_BUSY, message);
    // A lock through a link would exclude nobody.
    if fs::symlink_metadata(path).is_ok_and(|entry| !entry.is_file()) {
        return Err(busy("No se pudo abrir exclusión devyat."));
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
        .map_err(|error| storage("abrir", path, &error))?;
    match nu9ve_fs::lock(&file, LockMode::Exclusive, Duration::ZERO) {
        Ok(()) => Ok(file),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
            Err(busy("Otra operación devyat usa esta sesión/registro."))
        }
        Err(error) => Err(storage("bloquear", path, &error)),
    }
}

/// Creates missing folders and makes each of them durable.
fn make_directory(folder: &Path) -> io::Result<()> {
    let missing: Vec<_> = folder
        .ancestors()
        .take_while(|ancestor| !ancestor.as_os_str().is_empty() && !ancestor.exists())
        .collect();
    fs::create_dir_all(folder)?;
    for created in missing.into_iter().rev() {
        sync_directory(created)?;
        sync_directory(parent(created))?;
    }
    Ok(())
}

/// Flushes every regular file below `folder`, without following links, then the drive's cache once.
fn sync_tree(folder: &Path) -> Result<()> {
    let mut last = None;
    let mut pending = vec![folder.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let failed = |error: io::Error| storage("leer", &folder, &error);
        for entry in fs::read_dir(&folder).map_err(failed)? {
            let entry = entry.map_err(failed)?;
            let kind = entry.file_type().map_err(failed)?;
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                sync_file(&entry.path(), SyncMode::Plain)?;
                last = Some(entry.path());
            }
        }
    }
    last.map_or(Ok(()), |path| sync_file(&path, SyncMode::Full))
}

fn sync_file(path: &Path, mode: SyncMode) -> Result<()> {
    // Windows flushes only a handle that can write.
    File::options()
        .read(true)
        .write(cfg!(windows))
        .open(path)
        .and_then(|file| nu9ve_fs::sync_file(&file, mode))
        .map_err(|error| storage("sincronizar", path, &error))
}

/// On Windows the renames are already write-through, and there is no equivalent flush (nu9ve-fs-v1 §6).
fn sync_directory(folder: &Path) -> io::Result<()> {
    if cfg!(windows) {
        return Ok(());
    }
    nu9ve_fs::sync_dir(folder, SyncMode::Plain)
}

pub(crate) fn replace(path: &Path, bytes: &[u8], mode: SyncMode) -> Result<()> {
    nu9ve_fs::atomic_write_with(path, bytes, mode).map_err(|error| match error {
        AtomicWriteError::BeforeRename(error) => storage("reemplazar", path, &error),
        AtomicWriteError::AfterRename(error) => Error::new(
            code::RENAMED_NOT_DURABLE,
            format!(
                "{} ya se reemplazó, pero no se pudo confirmar en disco: {error}.",
                display_name(path)
            ),
        ),
    })
}

/// Never create a phantom folder of an external volume on the system disk while the volume is away. On Windows
/// a missing drive letter already fails by itself.
#[cfg(target_os = "macos")]
pub(crate) fn require_mounted(library: &Path) -> Result<()> {
    use std::os::unix::fs::MetadataExt;
    let volumes = Path::new("/Volumes");
    let library =
        std::path::absolute(library).map_err(|error| storage("resolver", library, &error))?;
    let Some(name) = library
        .strip_prefix(volumes)
        .ok()
        .and_then(|rest| rest.components().next())
    else {
        return Ok(());
    };
    // A mounted volume is on another device than the folder that holds the mount points.
    let device = |path: &Path| fs::symlink_metadata(path).ok().map(|entry| entry.dev());
    let mount = device(&volumes.join(name));
    if mount.is_some() && mount != device(volumes) {
        return Ok(());
    }
    let name = name.as_os_str().to_string_lossy();
    Err(Error::new(
        code::VOLUME_UNAVAILABLE,
        format!("El volumen {name} no está montado. Conéctalo o elige otra biblioteca."),
    ))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn require_mounted(_: &Path) -> Result<()> {
    Ok(())
}

pub(crate) fn storage(action: &str, path: &Path, error: &io::Error) -> Error {
    Error::new(
        code::STORAGE,
        format!("No se pudo {action} {}: {error}.", display_name(path)),
    )
}

fn display_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
