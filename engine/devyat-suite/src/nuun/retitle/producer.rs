//! Changes the session, when nüün calls `devyat-engine nuun-retitle …` while it holds its locks. The media is never
//! opened to be written.
//!
//! The order of a change: the journal, the folder's new name, the manifest, `library.json`, and the journal again.
//! After a cut the same request goes on from where it was. `status` never writes.

use super::disk::{self, unsafe_path};
use super::{APPLIED, CAPABILITY, PENDING, RESULT_SCHEMA, RetitleResult, base64, code, patch};
use crate::paths::Env;
use crate::{Paths, files, json as writer};
use devyat_session::{
    Error, LibraryPointer, Result, SessionManifest, SessionProject, SessionStatus, Timestamp, Uuid,
    capture_names, naming,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_JOURNAL: u64 = 4 << 20;
const MAX_POINTER: u64 = 1 << 20;
const MAX_NAME: usize = 120;
const ATTEMPTS: std::ops::RangeInclusive<u32> = 1..=99;
/// The locks nüün holds and its child inherits: the editor's and the catalog's, separated by a comma. On Windows
/// they are handles.
const LOCKS_VARIABLE: &str = "NUUN_RETITLE_LOCK_FDS";
const FIXTURE_ROOT: &str = "STALKER_RETITLE_FIXTURE_ROOT";
const FIXTURE_PAUSE: &str = "STALKER_RETITLE_FIXTURE_PAUSE";
const FIXTURE_CRASH: &str = "STALKER_RETITLE_FIXTURE_CRASH";

/// Told each step before and after it is taken; its error cuts the change there.
type Checkpoint<'a> = &'a mut dyn FnMut(&str) -> Result<()>;

/// What nüün asks for.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
struct Request {
    schema: String,
    operation_id: String,
    path: String,
    session_id: String,
    expected_manifest_sha256: String,
    project: SessionProject,
    catalog_id: String,
}

/// `<operation_id>.json`. The bytes go in base64.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Journal {
    /// The whole request in its canonical form, with the keys devyat does not know.
    request: String,
    request_sha256: String,
    target: String,
    #[serde(rename = "oldManifest")]
    old_manifest: String,
    #[serde(rename = "newManifest")]
    new_manifest: String,
    result: RetitleResult,
}

/// Where the producer keeps its things.
struct Producer {
    state: PathBuf,
    /// `library.json`.
    pointer: PathBuf,
    editor_lock: PathBuf,
    /// The value of [`LOCKS_VARIABLE`].
    locks: String,
}

/// Answers `capabilities`, `status` or `apply` with one JSON object. The two last take nüün's request in `data`.
pub fn respond(action: &str, data: &[u8], paths: &Paths, env: Env) -> Result<Vec<u8>> {
    if action == "capabilities" {
        return Ok(nu9ve_json::canonical(
            &json!({"schema": "stalker-capabilities/1", "capabilities": [CAPABILITY]}),
        ));
    }
    let locks = env(LOCKS_VARIABLE).unwrap_or_default();
    if let Some(root) = env(FIXTURE_ROOT) {
        return respond_in_fixture(action, data, Path::new(&root), locks, env);
    }
    let home = match &paths.qa_root {
        Some(root) => Some(root.clone()),
        None => env(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from),
    };
    let home = home.ok_or_else(|| unsafe_path("Windows no dice cuál es la carpeta personal."))?;
    Producer {
        state: paths.retitle(),
        pointer: paths.library_pointer(),
        editor_lock: editor_lock(&home),
        locks,
    }
    .operate(action, data, &mut |_| Ok(()))
}

/// The lock of Clipper's editor.
fn editor_lock(home: &Path) -> PathBuf {
    home.join(".cache")
        .join("clipper")
        .join(".media-access.lock")
}

/// For the tests of nüün with the real program: everything of the producer is in `root`, which has to be temporary,
/// and it can stop or die at a step.
fn respond_in_fixture(
    action: &str,
    data: &[u8],
    root: &Path,
    locks: String,
    env: Env,
) -> Result<Vec<u8>> {
    let is_inside = |path: &Path, folder: &Path| {
        matches!(
            (path.canonicalize(), folder.canonicalize()),
            (Ok(path), Ok(folder)) if path != folder && path.starts_with(&folder)
        )
    };
    if !is_inside(root, &std::env::temp_dir()) {
        return Err(unsafe_path("La raíz de prueba debe ser temporal."));
    }
    let (request, _) = parse(data)?;
    let library = Path::new(&request.path).parent().unwrap_or(root);
    let is_library_inside =
        library.canonicalize().ok() == root.canonicalize().ok() || is_inside(library, root);
    if !is_library_inside || !is_inside(Path::new(&request.catalog_id), root) {
        return Err(unsafe_path("La petición sale de la raíz de prueba."));
    }
    let (pause, crash) = (env(FIXTURE_PAUSE), env(FIXTURE_CRASH));
    Producer {
        state: root.join("producer"),
        pointer: root.join("library.json"),
        editor_lock: editor_lock(root),
        locks,
    }
    .operate(action, data, &mut |step| {
        if pause.as_deref() == Some(step) {
            let entered = root.join("entered");
            std::fs::write(&entered, step)
                .map_err(|error| files::storage("escribir", &entered, &error))?;
            while !root.join("resume").exists() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        if crash.as_deref() == Some(step) {
            std::process::abort();
        }
        Ok(())
    })
}

fn parse(data: &[u8]) -> Result<(Request, Vec<u8>)> {
    let invalid = |message: &str| Error::new(code::INVALID_REQUEST, message);
    let whole: Value = serde_json::from_slice(data)
        .map_err(|error| invalid(&format!("La petición no es JSON: {error}.")))?;
    let request: Request = serde_json::from_value(whole.clone())
        .map_err(|error| invalid(&format!("La petición no se entiende: {error}.")))?;
    if request.schema != CAPABILITY || request.project.version != SessionProject::CURRENT_VERSION {
        return Err(Error::new(
            code::UNSUPPORTED_VERSION,
            "El contrato o el proyecto son de otra versión.",
        ));
    }
    let is_id = |id: &str| Uuid::parse(id).is_some_and(|uuid| uuid.to_lowercase() == id);
    if !is_id(&request.operation_id) || !is_id(&request.session_id) {
        return Err(invalid("Los UUID van en minúsculas y con guiones."));
    }
    let is_hash = |text: &str| {
        text.len() == 64
            && text
                .bytes()
                .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
    };
    if !is_hash(&request.expected_manifest_sha256) {
        return Err(invalid("Se requiere el SHA-256 del manifest."));
    }
    let is_name =
        |name: &str| (1..=MAX_NAME).contains(&name.chars().count()) && naming::tag(name).is_some();
    if !is_name(&request.project.name) || !is_name(&request.project.country) {
        return Err(invalid(
            "El proyecto y el país llevan letras o números, hasta 120 caracteres.",
        ));
    }
    if !capture_names::is_bundle(Path::new(&request.path)) {
        return Err(unsafe_path(
            "Se requiere la carpeta de una sesión, .devyat o .stalker.",
        ));
    }
    disk::check(Path::new(&request.path), true)?;
    disk::check(Path::new(&request.catalog_id), false)?;
    Ok((request, nu9ve_json::canonical(&whole)))
}

impl Producer {
    fn operate(&self, action: &str, data: &[u8], checkpoint: Checkpoint) -> Result<Vec<u8>> {
        let (request, canonical) = parse(data)?;
        let result = match action {
            "status" => match self.journal(&request, &canonical)? {
                Some(journal) => journal.verified()?,
                None => RetitleResult {
                    schema: RESULT_SCHEMA.to_owned(),
                    operation_id: request.operation_id,
                    session_id: request.session_id,
                    status: "not_found".to_owned(),
                    path: None,
                    project: None,
                    previous_manifest_sha256: None,
                    manifest_sha256: None,
                },
            },
            "apply" => self.apply(&request, &canonical, checkpoint)?,
            _ => {
                return Err(Error::new(
                    code::INVALID_REQUEST,
                    "devyat no conoce esa acción.",
                ));
            }
        };
        encode(&result)
    }

    fn apply(
        &self,
        request: &Request,
        canonical: &[u8],
        checkpoint: Checkpoint,
    ) -> Result<RetitleResult> {
        self.authorize(request)?;
        disk::check(&self.state, true)?;
        std::fs::create_dir_all(&self.state)
            .map_err(|error| files::storage("crear", &self.state, &error))?;
        let source = Path::new(&request.path);
        let library = source
            .parent()
            .ok_or_else(|| unsafe_path("La sesión no está en una biblioteca."))?;
        let session = Uuid::parse(&request.session_id)
            .ok_or_else(|| Error::new(code::INVALID_REQUEST, "La sesión no tiene un UUID."))?;
        let _exclusion = disk::lock_session(library, &session)?;
        let _turn = disk::lock(
            &self
                .state
                .join(format!("operation-{}.lock", request.operation_id)),
        )?;
        let mut journal = match self.journal(request, canonical)? {
            Some(journal) if journal.result.status == APPLIED => return journal.verified(),
            Some(journal) => journal,
            None => {
                self.require_no_other(&request.session_id)?;
                let journal = plan(request, canonical)?;
                checkpoint("before_intent")?;
                self.keep(&journal)?;
                journal
            }
        };
        checkpoint("intent")?;

        let (old, new) = (
            decoded(&journal.old_manifest)?,
            decoded(&journal.new_manifest)?,
        );
        let target = Path::new(&journal.target);
        let is_moved = std::fs::symlink_metadata(source).is_err();
        // Forward only after proving that the session is one of these two.
        let raw = disk::raw_manifest(if is_moved { target } else { source })?;
        validated(&raw, request)?;
        if raw != old && raw != new {
            return Err(Error::new(
                code::REVISION_MISMATCH,
                "La sesión cambió durante la interrupción; se conserva el registro.",
            ));
        }
        checkpoint("before_rename")?;
        if !is_moved && source != target {
            disk::rename(source, target)?;
        }
        checkpoint("rename")?;
        checkpoint("before_manifest")?;
        disk::replace(&target.join(devyat_session::MANIFEST), &new)?;
        checkpoint("manifest")?;
        checkpoint("before_registry")?;
        self.publish(request, target, &new)?;
        checkpoint("registry")?;
        if disk::raw_manifest(target)? != new {
            return Err(Error::new(
                code::REVISION_MISMATCH,
                "No se pudo comprobar cómo quedó la sesión.",
            ));
        }
        checkpoint("before_applied")?;
        journal.result.status = APPLIED.to_owned();
        self.keep(&journal)?;
        checkpoint("applied")?;
        Ok(journal.result)
    }

    fn file(&self, operation: &str) -> PathBuf {
        self.state.join(format!("{operation}.json"))
    }

    fn keep(&self, journal: &Journal) -> Result<()> {
        disk::replace(&self.file(&journal.result.operation_id), &encode(journal)?)
    }

    /// What was written of this same request, if anything.
    fn journal(&self, request: &Request, canonical: &[u8]) -> Result<Option<Journal>> {
        let Some(journal) = read_journal(&self.file(&request.operation_id))? else {
            return Ok(None);
        };
        if decoded(&journal.request)? != canonical
            || journal.request_sha256 != nu9ve_json::sha256_hex(canonical)
        {
            return Err(Error::new(
                code::OPERATION_CONFLICT,
                "Ese identificador ya es de otra petición; se conserva su registro.",
            ));
        }
        Ok(Some(journal))
    }

    /// Another change of the same session that did not end goes first.
    fn require_no_other(&self, session: &str) -> Result<()> {
        let entries = std::fs::read_dir(&self.state)
            .map_err(|error| files::storage("leer", &self.state, &error))?;
        for entry in entries {
            let path = entry
                .map_err(|error| files::storage("leer", &self.state, &error))?
                .path();
            let is_journal = path
                .extension()
                .is_some_and(|extension| extension == "json")
                && path
                    .file_stem()
                    .is_some_and(|stem| Uuid::parse(&stem.to_string_lossy()).is_some());
            if !is_journal {
                continue;
            }
            if let Some(other) = read_journal(&path)?
                && other.result.session_id == session
                && other.result.status != APPLIED
            {
                return Err(Error::new(
                    code::PENDING,
                    "Hay otro cambio pendiente de esta sesión.",
                ));
            }
        }
        Ok(())
    }

    /// nüün must hold its two locks, and prove it with what this process inherited.
    fn authorize(&self, request: &Request) -> Result<()> {
        let inherited: Vec<usize> = self
            .locks
            .split(',')
            .filter_map(|text| text.trim().parse().ok())
            .collect();
        let [editor, catalog] = inherited[..] else {
            return Err(unauthorized("Faltan los dos bloqueos heredados de nüün."));
        };
        if editor == catalog {
            return Err(unauthorized("Los dos bloqueos heredados son el mismo."));
        }
        let writer = Path::new(&request.catalog_id).join("writer.lock");
        for (inherited, path) in [(editor, &self.editor_lock), (catalog, &writer)] {
            disk::check(path, false)?;
            require_held(inherited, path)?;
        }
        Ok(())
    }

    /// `library.json` names the session with its new path and project, unless it already names a later one. What
    /// it has that devyat does not know stays.
    fn publish(&self, request: &Request, target: &Path, manifest: &[u8]) -> Result<()> {
        let mut lock = self.pointer.clone().into_os_string();
        lock.push(".lock");
        let _exclusion = disk::lock(Path::new(&lock))?;
        let unusable = |message: &str| Error::new(code::RECOVERY_REQUIRED, message);
        let stored = files::read_capped(&self.pointer, MAX_POINTER)
            .map_err(|error| files::storage("leer", &self.pointer, &error))?;
        let mut pointer: Map<String, Value> = match stored {
            Some(bytes) => serde_json::from_slice(&bytes)
                .map_err(|_| unusable("El registro de la biblioteca no se puede leer."))?,
            None => {
                let library = target.parent().unwrap_or(target);
                Map::from_iter([
                    ("schema".to_owned(), LibraryPointer::SCHEMA.into()),
                    ("path".to_owned(), library.to_string_lossy().into()),
                    ("previous".to_owned(), json!([])),
                ])
            }
        };
        let is_known = pointer
            .get("schema")
            .and_then(Value::as_str)
            .is_some_and(|schema| capture_names::is_schema(schema, "library/1"));
        if !is_known {
            return Err(Error::new(
                code::UNSUPPORTED_VERSION,
                "El registro de la biblioteca es de otra versión.",
            ));
        }
        let manifest: Value = serde_json::from_slice(manifest)
            .map_err(|_| unusable("El manifest nuevo no se puede leer."))?;
        let known = pointer.get("recentSession").and_then(Value::as_object);
        let is_same = |recent: &&Map<String, Value>| {
            recent
                .get("sessionID")
                .and_then(Value::as_str)
                .is_some_and(|id| id.eq_ignore_ascii_case(&request.session_id))
        };
        let mut recent = match known.filter(is_same) {
            Some(recent) => recent.clone(),
            None => {
                if let Some(other) = known {
                    let date = |value: Option<&Value>| crate::WallTime::parse(value?.as_str()?);
                    let dates = date(other.get("createdAt")).zip(date(manifest.get("createdAt")));
                    let (other, own) = dates.ok_or_else(|| {
                        unusable("El registro de la biblioteca no dice de cuándo es su sesión.")
                    })?;
                    if other > own {
                        return Ok(());
                    }
                }
                ["sessionID", "createdAt", "endedAt"]
                    .into_iter()
                    .filter_map(|key| Some((key.to_owned(), manifest.get(key)?.clone())))
                    .collect()
            }
        };
        recent.insert("path".to_owned(), target.to_string_lossy().into());
        recent.insert("project".to_owned(), request.project.name.clone().into());
        recent.insert("country".to_owned(), request.project.country.clone().into());
        pointer.insert("recentSession".to_owned(), recent.into());
        pointer.insert("updatedAt".to_owned(), Timestamp::now().to_string().into());
        disk::replace(&self.pointer, &writer::pretty(&Value::Object(pointer)))
    }
}

impl Journal {
    /// Its result, once the session is seen to be still as it was left.
    fn verified(self) -> Result<RetitleResult> {
        if self.result.status == APPLIED
            && disk::raw_manifest(Path::new(&self.target))? != decoded(&self.new_manifest)?
        {
            return Err(Error::new(
                code::REVISION_MISMATCH,
                "La sesión ya cambió después, o no está disponible.",
            ));
        }
        Ok(self.result)
    }
}

/// Everything the change will do, decided before anything changes.
fn plan(request: &Request, canonical: &[u8]) -> Result<Journal> {
    let source = Path::new(&request.path);
    let raw = disk::raw_manifest(source)?;
    let manifest = validated(&raw, request)?;
    let previous = nu9ve_json::sha256_hex(&raw);
    if previous != request.expected_manifest_sha256 {
        return Err(Error::new(
            code::REVISION_MISMATCH,
            "El manifest cambió desde que se pidió; revisa la sesión.",
        ));
    }
    let updated = patch::with_project(&raw, &request.project)?;
    let target = free_name(source, &manifest, &request.project)?;
    Ok(Journal {
        request: base64::encode(canonical),
        request_sha256: nu9ve_json::sha256_hex(canonical),
        target: target.clone(),
        old_manifest: base64::encode(&raw),
        new_manifest: base64::encode(&updated),
        result: RetitleResult {
            schema: RESULT_SCHEMA.to_owned(),
            operation_id: request.operation_id.clone(),
            session_id: request.session_id.clone(),
            status: PENDING.to_owned(),
            path: Some(target),
            project: Some(request.project.clone()),
            previous_manifest_sha256: Some(previous),
            manifest_sha256: Some(nu9ve_json::sha256_hex(&updated)),
        },
    })
}

/// The path of the session with its new name, in the time zone it was recorded in.
fn free_name(
    source: &Path,
    manifest: &SessionManifest,
    project: &SessionProject,
) -> Result<String> {
    let unix = manifest.created_at.unix();
    let offset = manifest
        .capture_time_zone
        .as_deref()
        .and_then(|zone| nu9ve_time::named_zone_offset(zone, unix))
        .or_else(|| i32::try_from(nu9ve_time::host_local(unix) - unix).ok())
        .unwrap_or(0);
    ATTEMPTS
        .map_while(|attempt| {
            naming::bundle_name(
                &manifest.producer,
                manifest.created_at,
                manifest.duration,
                project,
                offset,
                attempt,
            )
        })
        .map(|name| source.with_file_name(name))
        .find(|target| target == source || std::fs::symlink_metadata(target).is_err())
        .map(|target| target.to_string_lossy().into_owned())
        .ok_or_else(|| {
            Error::new(
                code::NAME_COLLISION,
                "No hay un nombre libre; la sesión no se tocó.",
            )
        })
}

fn validated(raw: &[u8], request: &Request) -> Result<SessionManifest> {
    let manifest = SessionManifest::from_json(raw)?;
    manifest.validate()?;
    if manifest.status != SessionStatus::Completed
        || manifest.session_id.to_lowercase() != request.session_id
    {
        return Err(Error::new(
            code::REVISION_MISMATCH,
            "Se requiere la misma sesión, y completa.",
        ));
    }
    let is_known = manifest
        .project
        .as_ref()
        .is_none_or(|project| project.version == SessionProject::CURRENT_VERSION);
    if !is_known {
        return Err(Error::new(
            code::UNSUPPORTED_VERSION,
            "El proyecto de la sesión es de otra versión.",
        ));
    }
    Ok(manifest)
}

fn read_journal(file: &Path) -> Result<Option<Journal>> {
    let unusable = || {
        Error::new(
            code::RECOVERY_REQUIRED,
            "El registro de un cambio no se puede leer; no se sabe cómo quedó.",
        )
    };
    let Some(bytes) = files::read_capped(file, MAX_JOURNAL).map_err(|_| unusable())? else {
        return Ok(None);
    };
    if bytes.len() as u64 > MAX_JOURNAL {
        return Err(unusable());
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| unusable())
}

fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    serde_json::to_value(value)
        .map(|value| nu9ve_json::canonical(&value))
        .map_err(|error| {
            Error::new(
                devyat_session::code::STORAGE,
                format!("No se pudo escribir el registro: {error}."),
            )
        })
}

fn decoded(text: &str) -> Result<Vec<u8>> {
    base64::decode(text).ok_or_else(|| {
        Error::new(
            code::RECOVERY_REQUIRED,
            "El registro de un cambio está dañado; no se sabe cómo quedó.",
        )
    })
}

fn unauthorized(message: &str) -> Error {
    Error::new(code::AUTHORIZATION_REQUIRED, message)
}

/// The inherited handle has to be of the lock at `path`, and someone has to hold that lock.
///
/// On the Mac the lock belongs to the descriptor, so inheriting it is having it. In Windows it belongs to the
/// process that took it: the handle proves only who started this one, and that is why the other half is that nobody
/// else can take the lock now.
#[cfg(windows)]
fn require_held(inherited: usize, path: &Path) -> Result<()> {
    use std::os::windows::io::AsRawHandle;
    let probe =
        std::fs::File::open(path).map_err(|_| unauthorized("No se puede ver un bloqueo."))?;
    let identity = |handle| {
        disk::information(handle).map(|entry| {
            (
                entry.dwVolumeSerialNumber,
                entry.nFileIndexHigh,
                entry.nFileIndexLow,
            )
        })
    };
    let own = identity(inherited as std::os::windows::io::RawHandle);
    if own.is_none() || own != identity(probe.as_raw_handle()) {
        return Err(unauthorized("Un bloqueo heredado no es el que se espera."));
    }
    require_taken(&probe)
}

#[cfg(unix)]
fn require_held(inherited: usize, path: &Path) -> Result<()> {
    use std::os::fd::{BorrowedFd, RawFd};
    use std::os::unix::fs::MetadataExt;
    let wrong = || unauthorized("Un bloqueo heredado no es el que se espera.");
    let descriptor = RawFd::try_from(inherited)
        .ok()
        .filter(|fd| *fd > 2)
        .ok_or_else(wrong)?;
    // SAFETY: the descriptor stays open: this process never closes what it inherited. One that is not open only
    // makes the calls fail.
    let inherited = unsafe { BorrowedFd::borrow_raw(descriptor) };
    let inherited = std::fs::File::from(inherited.try_clone_to_owned().map_err(|_| wrong())?);
    let probe = std::fs::File::open(path).map_err(|_| wrong())?;
    let identity =
        |file: &std::fs::File| file.metadata().ok().map(|entry| (entry.dev(), entry.ino()));
    if identity(&inherited).is_none() || identity(&inherited) != identity(&probe) {
        return Err(wrong());
    }
    require_taken(&probe)?;
    nu9ve_fs::lock(&inherited, nu9ve_fs::LockMode::Exclusive, Duration::ZERO)
        .map_err(|_| unauthorized("El bloqueo heredado no es de nüün."))
}

fn require_taken(probe: &std::fs::File) -> Result<()> {
    match nu9ve_fs::lock(probe, nu9ve_fs::LockMode::Shared, Duration::ZERO) {
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(()),
        _ => Err(unauthorized("nüün no tiene tomado un bloqueo.")),
    }
}

#[cfg(test)]
mod tests;
