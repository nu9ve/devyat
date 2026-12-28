//! Stalker as the rest of the suite finds it (nu9ve-registry-v1), after `StalkerInstalled.swift` and
//! `StalkerEngineHost.swift`: the record of the installed app, and the one of its engine while it runs.

use crate::paths::{Env, Paths};
use nu9ve_ipc::installed::{ENV_DIR, Installed, Serve, publish_with};
use nu9ve_ipc::{EngineRef, Record, Registration, Transport};
use stalker_session::{Error, Result, Timestamp};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const APP: &str = "stalker";
/// Inside the installed folder. `<engine> serve` speaks lines, the only command the contract launches (§10.3).
pub const ENGINE: &str = "stalker-engine.exe";
/// What opens Stalker when it is not a package (§10.1).
pub const OPENER: &str = "Stalker.exe";
/// Stalker's own color on the suite page (§10.1).
pub const COLOR: &str = "red";
/// `protocol` of `engine_info`.
pub const PROTOCOL: &str = "stalker-engine/1";
const ENGINE_CONTRACT: &str = "nu9ve-engine/1";

/// The `code` of the errors of this module.
pub mod code {
    /// Another Stalker is open and registered.
    pub const ENGINE_RUNNING: &str = "engine_running";
    pub const NOT_REGISTERED: &str = "not_registered";
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Published {
    Written,
    /// The same record is already there.
    Unchanged,
    /// This is not the installed app, or there is no folder: it would take the installed one's place.
    Skipped,
}

/// Writes `installed\stalker.json`, each time the app starts. `bundle` is the folder of the app, which has
/// [`ENGINE`] in it.
///
/// A QA run and a build that is not installed (§10.2) write only to an explicit `NU9VE_INSTALLED_DIR`.
pub fn publish(paths: &Paths, env: Env, bundle: &Path, app_version: &str) -> Result<Published> {
    let is_explicit = env(ENV_DIR).is_some();
    if !is_explicit && (paths.is_qa() || !is_installed(bundle, env)) {
        return Ok(Published::Skipped);
    }
    let Some(folder) = &paths.suite.installed else {
        return Ok(Published::Skipped);
    };
    let record = Installed {
        app: APP.into(),
        app_version: app_version.into(),
        bundle: bundle.to_path_buf(),
        engine: ENGINE.into(),
        serve: Serve::Lines,
        profile_arg: false,
        team_id: team(),
        written_at: Timestamp::now().to_string(),
    };
    // The manifest of a package says what opens it.
    let opener = record.team_id.is_none().then_some(OPENER);
    match publish_with(folder, &record, Some(COLOR), opener) {
        Ok(true) => Ok(Published::Written),
        Ok(false) => Ok(Published::Unchanged),
        Err(error) => Err(Error::new(
            code::NOT_REGISTERED,
            format!("No se pudo anotar Stalker como app instalada: {error}."),
        )),
    }
}

/// Who publishes this package: the end of its family name (§10.6). `None` outside of a package.
#[cfg(windows)]
fn team() -> Option<String> {
    use windows_sys::Win32::Foundation::ERROR_SUCCESS;
    use windows_sys::Win32::Storage::Packaging::Appx::{
        GetCurrentPackageFamilyName, PACKAGE_FAMILY_NAME_MAX_LENGTH,
    };
    let mut buffer = [0_u16; PACKAGE_FAMILY_NAME_MAX_LENGTH as usize + 1];
    let mut length = buffer.len() as u32;
    // SAFETY: the buffer has the length it says.
    let status = unsafe { GetCurrentPackageFamilyName(&mut length, buffer.as_mut_ptr()) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let end = buffer.iter().position(|&unit| unit == 0)?;
    let family = String::from_utf16_lossy(&buffer[..end]);
    family.rsplit_once('_').map(|(_, team)| team.to_owned())
}

#[cfg(not(windows))]
fn team() -> Option<String> {
    None
}

/// Whether the folder is where Windows installs apps: inside `Program Files`, which also holds the MSIX packages,
/// or the person's own `Programs`.
fn is_installed(bundle: &Path, env: Env) -> bool {
    let folded = |path: &Path| PathBuf::from(path.to_string_lossy().to_lowercase());
    let bundle = folded(bundle);
    let programs = env("LOCALAPPDATA").map(|local| Path::new(&local).join("Programs"));
    [env("ProgramFiles").map(PathBuf::from), programs]
        .into_iter()
        .flatten()
        .filter(|folder| folder.is_absolute())
        .any(|folder| {
            let folder = folded(&folder);
            bundle != folder && bundle.starts_with(folder)
        })
}

/// Registers the running engine in `engines\stalker.json`, once its `pipe` (`\\.\pipe\…`) accepts connections.
/// The record goes away when the value is dropped. `None` when the contract gives no folder: the engine then
/// serves its own app and nobody else finds it.
pub fn register(
    paths: &Paths,
    pipe: &str,
    app_version: &str,
    engine_version: &str,
) -> Result<Option<Registration>> {
    let Some(folder) = &paths.suite.engines else {
        return Ok(None);
    };
    let engine = EngineRef {
        contract: ENGINE_CONTRACT.into(),
        protocol: PROTOCOL.into(),
        engine: "rust".into(),
        version: engine_version.into(),
    };
    Record::for_current_process(
        APP,
        app_version,
        Transport::Pipe { name: pipe.into() },
        engine,
        vec![crate::mcp::CAPABILITY.into()],
    )
    .and_then(|record| Registration::register(folder, &record))
    .map(Some)
    .map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => Error::new(code::ENGINE_RUNNING, "Stalker ya está abierto."),
        _ => Error::new(
            code::NOT_REGISTERED,
            format!("No se pudo anotar el motor de Stalker: {error}."),
        ),
    })
}
