//! What the command line does with nüün: `archived`, `retitle` and `nuun-retitle`. The last one is the other end: nüün
//! runs it to change the project of a session.

use super::{FAILED, Outcome, WRONG_USE, library};
use stalker_session::{Result, SessionProject};
use stalker_suite::Paths;
use stalker_suite::nuun::archive::{self, Candidate};
use stalker_suite::nuun::retitle::{self, RetitleClient};
use stalker_suite::nuun::{self, Nuun, NuunEngine};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Names the engine of nüün for one order, before any other.
const ENGINE: &str = "STALKER_ARCHIVER";
const FIXTURE_ROOT: &str = "STALKER_RETITLE_FIXTURE_ROOT";
const MAX_REQUEST: u64 = 1 << 20;
/// How long the router waits for the projects.
const PROJECTS_LIMIT: Duration = Duration::from_secs(8);

fn env(key: &str) -> Option<String> {
    std::env::var(key).ok().filter(|value| !value.is_empty())
}

/// The engine of nüün, and which one it is.
fn find(paths: &Paths) -> Result<(NuunEngine, String)> {
    if let Some(program) = env(ENGINE) {
        return Ok((NuunEngine::new(PathBuf::from(&program)), program));
    }
    let chosen = library(paths).and_then(|library| library.archiver_script);
    let located = nuun::locate(&env, chosen.as_deref().map(Path::new), paths)?;
    let name = located.name();
    Ok((NuunEngine::new(located.program), name))
}

/// The names of the archive's projects, or `None` when nüün is not at hand within a few seconds.
pub(super) fn projects(paths: &Paths) -> Option<Vec<String>> {
    let (engine, _) = find(paths).ok()?;
    let mut talk = engine.open().ok()?;
    nuun::projects(talk.as_mut(), PROJECTS_LIMIT).ok()
}

/// Only says it: from here nothing is freed.
pub(super) fn archived(folder: &Path) -> Result<Outcome> {
    let folder = whole(folder)?;
    let (engine, _) = find(&Paths::current()?)?;
    let mut talk = engine.open()?;
    Ok(Outcome::said(listed(&archive::review(
        talk.as_mut(),
        &folder,
    )?)))
}

fn listed(candidates: &[Candidate]) -> String {
    let mut text: String = candidates
        .iter()
        .map(|candidate| {
            let name = candidate.path.file_name().unwrap_or_default();
            format!(
                "{} · {} · {}\n",
                name.to_string_lossy(),
                size(candidate.bytes),
                candidate.session_id
            )
        })
        .collect();
    text += &format!(
        "{} sesiones archivadas. Abre nüün para revisar y aplicar un plan de liberación.\n",
        candidates.len()
    );
    text
}

/// In units of a thousand, as the Mac says it: `1.2 GB`.
fn size(bytes: u64) -> String {
    let mut value = bytes as f64;
    let mut unit = "bytes";
    for next in ["KB", "MB", "GB", "TB"] {
        if value < 1_000.0 {
            break;
        }
        value /= 1_000.0;
        unit = next;
    }
    match unit {
        "bytes" | "KB" => format!("{value:.0} {unit}"),
        "MB" => format!("{value:.1} {unit}"),
        _ => format!("{value:.2} {unit}"),
    }
}

pub(super) fn retitle(session: &Path, name: &str, country: &str) -> Outcome {
    match run_retitle(session, name, country) {
        Ok(path) => Outcome::said(format!("Retitle confirmado: {}\n", path.display())),
        Err(error) => Outcome::failed(
            FAILED,
            format!("Retitle sin confirmar: {}: {}\n", error.code, error.message),
        ),
    }
}

fn run_retitle(session: &Path, name: &str, country: &str) -> Result<PathBuf> {
    let paths = Paths::current()?;
    let session = whole(session)?;
    let (engine, engine_name) = find(&paths)?;
    let state = env(FIXTURE_ROOT).map_or_else(
        || paths.retitle(),
        |root| PathBuf::from(root).join("client"),
    );
    RetitleClient {
        nuun: &engine,
        engine: &engine_name,
        state: &state,
    }
    .run(&session, &SessionProject::new(name, country))
    .map(|(path, _)| path)
}

/// One request in the input and one answer in the output, for nüün.
pub(super) fn respond(action: &str) -> Outcome {
    let mut request = Vec::new();
    let read = std::io::stdin()
        .lock()
        .take(MAX_REQUEST + 1)
        .read_to_end(&mut request);
    if let Err(error) = read {
        return Outcome::failed(FAILED, format!("No se pudo leer la petición: {error}\n"));
    }
    if request.len() as u64 > MAX_REQUEST {
        return Outcome::failed(WRONG_USE, "Request demasiado grande\n".to_owned());
    }
    let answer =
        Paths::current().and_then(|paths| retitle::respond(action, &request, &paths, &env));
    match answer {
        Ok(answer) => Outcome::said(format!("{}\n", String::from_utf8_lossy(&answer))),
        Err(error) => Outcome::failed(FAILED, format!("{}: {}\n", error.code, error.message)),
    }
}

fn whole(path: &Path) -> Result<PathBuf> {
    std::path::absolute(path).map_err(|error| {
        stalker_session::Error::new(
            stalker_session::code::STORAGE,
            format!("No se entiende la ruta {}: {error}", path.display()),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_session::{Timestamp, Uuid};

    #[test]
    fn a_size_is_short() {
        for (bytes, text) in [
            (0, "0 bytes"),
            (999, "999 bytes"),
            (1_400, "1 KB"),
            (2_340_000, "2.3 MB"),
            (12_345_000_000, "12.35 GB"),
        ] {
            assert_eq!(size(bytes), text);
        }
    }

    #[test]
    fn a_line_for_each_session_and_what_to_do_with_them() {
        let id = Uuid::random().unwrap();
        let candidate = Candidate {
            path: "C:\\Videos\\a.stalker".into(),
            session_id: id.clone(),
            created_at: Timestamp::now(),
            seconds: None,
            project: None,
            bytes: 5_000_000,
        };
        assert_eq!(
            listed(&[candidate]),
            format!(
                "a.stalker · 5.0 MB · {id}\n\
                 1 sesiones archivadas. Abre nüün para revisar y aplicar un plan de liberación.\n"
            )
        );
        assert!(listed(&[]).starts_with("0 sesiones archivadas."));
    }
}
