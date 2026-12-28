//! Where devyat and the suite keep their files (`docs/windows-engine-api.md` §2, after `DevyatPaths.swift`).
//! The only source of these paths in Rust.
//!
//! `DEVYAT_QA_ROOT`, an absolute folder, stands in for the person's home, so a QA run never reads or writes
//! their presets, notes or library. Each contract's own `NU9VE_*_DIR` still wins over it. The environment is
//! a parameter: no test touches the process's.

use devyat_session::{Error, Result};
use std::path::{Path, PathBuf};

pub const QA_VARIABLE: &str = "DEVYAT_QA_ROOT";
const AGENT_VARIABLE: &str = "NU9VE_AGENT_DIR";

/// A variable of the environment, or `None` when it is not set.
pub type Env<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Every folder of the suite devyat uses. `None` means the contract gives no folder here, for example with
/// an override that is not absolute: nothing is then read nor written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SuitePaths {
    pub engines: Option<PathBuf>,
    pub installed: Option<PathBuf>,
    pub recording: Option<PathBuf>,
    pub items: Option<PathBuf>,
    pub settings: Option<PathBuf>,
    pub controllers: Option<PathBuf>,
    pub lights: Option<PathBuf>,
    pub agent: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Paths {
    /// Set only in QA.
    pub qa_root: Option<PathBuf>,
    /// `%LOCALAPPDATA%\devyat`: everything devyat writes that is not a session.
    pub support: PathBuf,
    /// Where new sessions go until the person chooses another folder.
    pub default_library: PathBuf,
    /// What the app wrote when it was called Stalker (the app brings it over before it opens
    /// the engine, `FormerData.cs`; nothing is written there).
    pub former_support: PathBuf,
    /// The default library of then. Its sessions and notes stay there.
    pub former_library: PathBuf,
    pub suite: SuitePaths,
}

impl Paths {
    /// From the process's environment and the known Videos folder.
    pub fn current() -> Result<Self> {
        Self::new(&|key| std::env::var(key).ok(), known_videos())
    }

    /// `videos` is the person's Videos folder; without it, `Videos` in their profile. An empty QA root is
    /// none. One that is not absolute is an error, unlike on the Mac: a mistake there must not reach the
    /// person's own files.
    pub fn new(env: Env, videos: Option<PathBuf>) -> Result<Self> {
        let qa_root = match env(QA_VARIABLE) {
            Some(value) if !value.trim().is_empty() => {
                Some(absolute(value.trim()).ok_or_else(|| {
                    Error::new(
                        code::BAD_QA_ROOT,
                        format!("{QA_VARIABLE} debe ser una ruta absoluta."),
                    )
                })?)
            }
            _ => None,
        };
        let local = match &qa_root {
            Some(root) => root.join(LOCAL),
            None => local_folder(env).ok_or_else(|| {
                Error::new(
                    code::NO_LOCAL_FOLDER,
                    "Windows no dice dónde guardar los datos de devyat (falta LOCALAPPDATA).",
                )
            })?,
        };
        let videos = match &qa_root {
            Some(root) => root.join(VIDEOS),
            None => videos
                .or_else(|| Some(absolute(&env(HOME)?)?.join(VIDEOS)))
                .ok_or_else(|| {
                    Error::new(
                        code::NO_VIDEOS_FOLDER,
                        "No se encontró la carpeta Videos para guardar las sesiones.",
                    )
                })?,
        };
        Ok(Self {
            suite: SuitePaths::new(env, qa_root.as_deref(), &local),
            support: local.join("devyat"),
            default_library: videos.join("devyat"),
            former_support: local.join("Stalker"),
            former_library: videos.join("Stalker"),
            qa_root,
        })
    }

    pub fn is_qa(&self) -> bool {
        self.qa_root.is_some()
    }

    pub fn presets(&self) -> PathBuf {
        self.support.join("presets.json")
    }

    /// `library.json`, where other tools find the library ([`devyat_session::LibraryPointer`]).
    pub fn library_pointer(&self) -> PathBuf {
        self.support.join("library.json")
    }

    pub fn scenes(&self) -> PathBuf {
        self.support.join("scenes.json")
    }

    pub fn settings(&self) -> PathBuf {
        self.support.join("settings.json")
    }

    pub fn agent_changes(&self) -> PathBuf {
        self.support.join(crate::agent_changes::FILE)
    }

    pub fn retitle(&self) -> PathBuf {
        self.support.join("retitle")
    }
}

impl SuitePaths {
    fn new(env: Env, qa_root: Option<&Path>, local: &Path) -> Self {
        let base = local.join("nu9ve");
        let root = qa_root.map(|root| root.to_string_lossy().into_owned());
        let root = root.as_deref();
        // An override that is not absolute gives no folder, never the person's.
        let over = |variable: &str| env(variable).map(|value| absolute(&value));
        // Registry §1 and §10.1: a QA agent's environment never sees the person's folders.
        let registry = |variable: &str, name: &str| {
            over(variable).unwrap_or_else(|| {
                (qa_root.is_some() || env(AGENT_VARIABLE).is_none()).then(|| base.join(name))
            })
        };
        let agent = over(AGENT_VARIABLE).unwrap_or_else(|| Some(base.join("agent")));
        // What the agent serves is beside its folder, so a QA agent brings its own.
        let beside = |variable: &str, name: &str| {
            over(variable).unwrap_or_else(|| Some(agent.as_deref()?.parent()?.join(name)))
        };
        Self {
            engines: registry(nu9ve_ipc::ENV_DIR, "engines"),
            installed: registry(nu9ve_ipc::installed::ENV_DIR, "installed"),
            recording: nu9ve_recording::directory_for(cfg!(windows), env, root),
            items: nu9ve_items::directory_for(cfg!(windows), env, root),
            settings: nu9ve_settings::directory_for(cfg!(windows), env, root),
            controllers: beside("NU9VE_CONTROLLERS_DIR", "controllers"),
            lights: beside("NU9VE_LIGHTS_DIR", "lights"),
            agent,
        }
    }
}

#[cfg(windows)]
const LOCAL: &str = r"AppData\Local";
#[cfg(windows)]
const VIDEOS: &str = "Videos";
#[cfg(windows)]
const HOME: &str = "USERPROFILE";
#[cfg(not(windows))]
const LOCAL: &str = "Library/Application Support";
#[cfg(not(windows))]
const VIDEOS: &str = "Movies";
#[cfg(not(windows))]
const HOME: &str = "HOME";

fn local_folder(env: Env) -> Option<PathBuf> {
    if cfg!(windows) {
        absolute(&env("LOCALAPPDATA")?)
    } else {
        Some(absolute(&env(HOME)?)?.join(LOCAL))
    }
}

/// Without the separators at its end, which would show in every path made from it.
fn absolute(value: &str) -> Option<PathBuf> {
    Path::new(value)
        .is_absolute()
        .then(|| Path::new(value).components().collect())
}

/// The Videos folder the person has, which may be on another drive.
#[cfg(windows)]
pub fn known_videos() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::Com::CoTaskMemFree;
    use windows_sys::Win32::UI::Shell::{FOLDERID_Videos, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    let mut text = std::ptr::null_mut();
    // SAFETY: the identifier is a static, a null token means the current user, and `text` receives a string
    // that this function frees below, also when the call fails.
    let path = unsafe {
        let status = SHGetKnownFolderPath(
            &FOLDERID_Videos,
            KF_FLAG_DEFAULT as u32,
            std::ptr::null_mut(),
            &mut text,
        );
        let path = (status >= 0 && !text.is_null()).then(|| {
            let length = (0..).take_while(|&at| *text.add(at) != 0).count();
            std::ffi::OsString::from_wide(std::slice::from_raw_parts(text, length))
        });
        CoTaskMemFree(text.cast());
        path
    };
    path.map(PathBuf::from).filter(|path| path.is_absolute())
}

#[cfg(not(windows))]
pub fn known_videos() -> Option<PathBuf> {
    None
}

/// The `code` of the errors of this module.
pub mod code {
    /// The system does not say where the person's local data goes.
    pub const NO_LOCAL_FOLDER: &str = "no_local_folder";
    /// `DEVYAT_QA_ROOT` is not an absolute path.
    pub const BAD_QA_ROOT: &str = "bad_qa_root";
    /// There is no Videos folder, nor a profile to put one in.
    pub const NO_VIDEOS_FOLDER: &str = "no_videos_folder";
}
