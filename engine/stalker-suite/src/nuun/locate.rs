//! Which engine of nüün Stalker uses: the one `NUUN_ENGINE` names, for QA and development; the one the person chose
//! in Configuración; the one that the installed nüün announces (nu9ve-registry-v1 §10); or the one of its package.
//! It is never searched for in the disk or the `PATH`.
//!
//! nüün for Windows is an MSIX package that does not announce itself in `installed\` yet, so Windows is asked for
//! the package, by its name and its publisher.

use super::code;
use crate::Paths;
use crate::paths::Env;
use nu9ve_ipc::installed::{self, Found, Serve};
use stalker_session::Error;
use std::path::{Path, PathBuf};

pub const ENGINE_VARIABLE: &str = "NUUN_ENGINE";
const APP: &str = "nuun";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Environment,
    Chosen,
    /// The record of `installed\`.
    Announced,
    Package,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Located {
    pub program: PathBuf,
    pub source: Source,
}

impl Located {
    /// The same for the same nüün, also after an update moved its package.
    pub fn name(&self) -> String {
        match self.source {
            Source::Package => "package:app.nu9ve.media".to_owned(),
            _ => self.program.to_string_lossy().into_owned(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missing {
    NotInstalled,
    /// The one that was chosen, or named by the variable, is not there.
    Gone,
    /// It is installed, but its engine is not to be trusted, with the reason of registry §10.
    Rejected(&'static str),
}

impl From<Missing> for Error {
    /// Never with a path (registry §10.5).
    fn from(missing: Missing) -> Self {
        let message = match missing {
            Missing::NotInstalled => {
                "nüün no está instalada. Instálala, o elige su motor en Configuración.".to_owned()
            }
            Missing::Gone => {
                "El motor de nüün que se eligió ya no está. Elige otro en Configuración.".to_owned()
            }
            Missing::Rejected(reason) => {
                format!("nüün está instalada, pero su motor no pasó la comprobación ({reason}).")
            }
        };
        Self::new(code::NOT_FOUND, message)
    }
}

/// `chosen` is `archiverScript` of the presets. In QA nüün's package is the person's, and is not used.
pub fn locate(env: Env, chosen: Option<&Path>, paths: &Paths) -> Result<Located, Missing> {
    let explicit = env(ENGINE_VARIABLE)
        .map(PathBuf::from)
        .filter(|path| path.is_absolute());
    let named = explicit
        .map(|path| (path, Source::Environment))
        .or_else(|| Some((chosen?.to_path_buf(), Source::Chosen)));
    if let Some((program, source)) = named {
        return if program.is_file() {
            Ok(Located { program, source })
        } else {
            Err(Missing::Gone)
        };
    }
    if let Some(program) = announced(paths.suite.installed.as_deref())? {
        return Ok(Located {
            program,
            source: Source::Announced,
        });
    }
    let package = if paths.is_qa() { None } else { package() };
    package
        .map(|program| Located {
            program,
            source: Source::Package,
        })
        .ok_or(Missing::NotInstalled)
}

/// The engine of the record of `installed\`, once it passes the checks of registry §10.4.
fn announced(folder: Option<&Path>) -> Result<Option<PathBuf>, Missing> {
    match installed::find(None, folder, APP, None) {
        Ok(Found::Installed(launch)) if launch.serve == Serve::Lines => Ok(Some(launch.program)),
        Ok(_) => Err(Missing::Rejected("serve_frames")),
        // Also when the app was removed and its record stayed.
        Err(installed::Missing::NotInstalled) => Ok(None),
        Err(installed::Missing::Rejected(reason) | installed::Missing::Invalid(reason)) => {
            Err(Missing::Rejected(reason))
        }
    }
}

#[cfg(not(windows))]
fn package() -> Option<PathBuf> {
    None
}

/// The engine inside nüün's package. Windows checked its signature when it was installed, and nobody else writes
/// there.
#[cfg(windows)]
fn package() -> Option<PathBuf> {
    PUBLISHERS
        .iter()
        .filter_map(|publisher| package::folder(PACKAGE, publisher))
        .map(|folder| folder.join("engine").join("nuun-engine.exe"))
        .find(|program| program.is_file())
}

/// `Identity` of nüün's `AppxManifest.template.xml`.
#[cfg(windows)]
const PACKAGE: &str = "app.nu9ve.media";
/// Who signs it: `scripts/windows/package-msix.ps1`. A package with the same name and another publisher is not nüün.
#[cfg(windows)]
const PUBLISHERS: [&str; 1] = ["CN=nu9ve dev (local)"];

#[cfg(windows)]
mod package {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::PathBuf;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
    use windows_sys::Win32::Storage::Packaging::Appx::{
        GetPackagePathByFullName, GetPackagesByPackageFamily,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Where the package of this person is, whatever its version.
    pub fn folder(name: &str, publisher: &str) -> Option<PathBuf> {
        let family = nu9ve_ipc::installed::publisher_id(publisher)?;
        let family = wide(&format!("{name}_{family}"));
        let full_name = full_name(&family)?;
        let path = filled(|length, buffer| {
            // SAFETY: the name ends in 0, and `buffer` has room for `length` characters or is null with 0.
            unsafe { GetPackagePathByFullName(full_name.as_ptr(), length, buffer) }
        })?;
        let end = path.iter().position(|&unit| unit == 0)?;
        Some(OsString::from_wide(&path[..end]).into())
    }

    /// The installed package of a family. There is one at most: it has no resource packages.
    fn full_name(family: &[u16]) -> Option<Vec<u16>> {
        let (mut count, mut length) = (0_u32, 0_u32);
        // SAFETY: the family ends in 0. Without buffers it only says what they need.
        let status = unsafe {
            GetPackagesByPackageFamily(
                family.as_ptr(),
                &mut count,
                null_mut(),
                &mut length,
                null_mut(),
            )
        };
        if status != ERROR_INSUFFICIENT_BUFFER || count == 0 {
            return None;
        }
        let mut names = vec![null_mut::<u16>(); count as usize];
        let mut buffer = vec![0_u16; length as usize];
        // SAFETY: both buffers have the sizes that the first call gave and that `count` and `length` carry.
        let status = unsafe {
            GetPackagesByPackageFamily(
                family.as_ptr(),
                &mut count,
                names.as_mut_ptr(),
                &mut length,
                buffer.as_mut_ptr(),
            )
        };
        if status != ERROR_SUCCESS || count == 0 {
            return None;
        }
        // The first name starts the buffer, with its 0.
        let end = buffer.iter().position(|&unit| unit == 0)?;
        Some(buffer[..=end].to_vec())
    }

    /// Calls it twice, as these functions want: for the size, and with a buffer of it.
    fn filled(mut call: impl FnMut(*mut u32, *mut u16) -> u32) -> Option<Vec<u16>> {
        let mut length = 0_u32;
        if call(&mut length, null_mut()) != ERROR_INSUFFICIENT_BUFFER {
            return None;
        }
        let mut buffer = vec![0_u16; length as usize];
        (call(&mut length, buffer.as_mut_ptr()) == ERROR_SUCCESS).then_some(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::QA_VARIABLE;
    use nu9ve_ipc::installed::Installed;
    use std::fs;

    /// The engine of a QA folder, with the variables and the choice of a test.
    fn found(
        root: &Path,
        variable: Option<&Path>,
        chosen: Option<&Path>,
    ) -> Result<Located, Missing> {
        let env = |key: &str| match key {
            QA_VARIABLE => Some(root.to_string_lossy().into_owned()),
            ENGINE_VARIABLE => variable.map(|path| path.to_string_lossy().into_owned()),
            _ => None,
        };
        locate(&env, chosen, &Paths::new(&env, None).unwrap())
    }

    #[test]
    fn the_variable_wins_over_the_choice_and_both_over_what_is_installed() {
        let root = tempfile::tempdir().unwrap();
        assert_eq!(found(root.path(), None, None), Err(Missing::NotInstalled));

        let [named, chosen] = ["a.exe", "b.exe"].map(|name| root.path().join(name));
        assert_eq!(found(root.path(), None, Some(&chosen)), Err(Missing::Gone));
        fs::write(&named, "").unwrap();
        fs::write(&chosen, "").unwrap();
        let source = |variable, chosen| found(root.path(), variable, chosen).unwrap().source;
        assert_eq!(source(Some(&named), Some(&chosen)), Source::Environment);
        assert_eq!(source(None, Some(&chosen)), Source::Chosen);
        // One that is not absolute names nothing.
        assert_eq!(
            source(Some(Path::new("a.exe")), Some(&chosen)),
            Source::Chosen
        );
    }

    #[test]
    fn the_record_has_to_point_inside_its_app() {
        let root = tempfile::tempdir().unwrap();
        let env =
            |key: &str| (key == QA_VARIABLE).then(|| root.path().to_string_lossy().into_owned());
        let folder = Paths::new(&env, None).unwrap().suite.installed.unwrap();
        let app = root.path().join("app");
        fs::create_dir_all(app.join("engine")).unwrap();
        let announce = |bundle: &Path, engine: &str| {
            let record = Installed {
                app: APP.to_owned(),
                app_version: "1.0.0".to_owned(),
                bundle: bundle.to_path_buf(),
                engine: engine.to_owned(),
                serve: Serve::Lines,
                profile_arg: false,
                team_id: None,
                written_at: "2026-12-24T00:00:00Z".to_owned(),
            };
            installed::publish(&folder, &record).unwrap();
            found(root.path(), None, None)
        };
        assert_eq!(
            announce(&app, "engine/nuun-engine.exe"),
            Err(Missing::Rejected("engine_missing"))
        );
        let engine = app.join("engine").join("nuun-engine.exe");
        fs::write(&engine, "").unwrap();
        assert_eq!(
            announce(&app, "engine/nuun-engine.exe"),
            Ok(Located {
                program: engine,
                source: Source::Announced
            })
        );
        assert_eq!(
            announce(&app, "engine"),
            Err(Missing::Rejected("engine_unsafe"))
        );
        // The app is gone.
        assert_eq!(
            announce(&root.path().join("otra"), "engine/nuun-engine.exe"),
            Err(Missing::NotInstalled)
        );
    }

    #[test]
    fn what_is_missing_is_said_without_a_path() {
        for missing in [
            Missing::NotInstalled,
            Missing::Gone,
            Missing::Rejected("bad_json"),
        ] {
            let error = Error::from(missing);
            assert_eq!(error.code, code::NOT_FOUND);
            assert!(!error.message.contains('\\'));
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_package_of_somebody_else_is_not_found() {
        assert_eq!(package::folder("app.nu9ve.no-existe", "CN=nadie"), None);
    }
}
