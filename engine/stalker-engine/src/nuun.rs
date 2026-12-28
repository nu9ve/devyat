//! What nüün does for Stalker (`docs/windows-engine-api.md` §5.6): the projects of its archive, the sessions it keeps
//! a copy of, and the change of project of a finished one.
//!
//! It is asked when the engine opens and when the app does, never by itself. Without nüün everything else works, and
//! only `nuun_status` says why.

use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::lock;
use crate::params::Params;
use crate::state::State;
use serde_json::{Value, json};
use stalker_session::{Error, SessionProject};
use stalker_suite::nuun::archive::{self, Candidate};
use stalker_suite::nuun::retitle::RetitleClient;
use stalker_suite::nuun::{
    self, Capabilities, Conversation, Missing, Nuun, NuunEngine, PROJECTS_LIMIT,
};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const METHODS: &[&str] = &[
    "nuun_status",
    "nuun_choose_engine",
    "projects_refresh",
    "archive_review",
    "retitle_last",
];

/// What is known of nüün since it last answered.
#[derive(Default)]
pub(crate) struct Connection {
    /// Held while nüün is asked: one engine of it at a time.
    turn: Mutex<()>,
    known: Mutex<Known>,
    /// The one of the tests.
    given: Mutex<Option<Arc<dyn Nuun>>>,
}

#[derive(Default)]
struct Known {
    /// Grows with each choice of engine: what an earlier one answers late is not used.
    choice: u64,
    can_retitle: bool,
    /// When its projects were read.
    projects_at: Option<Instant>,
}

/// The nüün there is to ask.
struct Found {
    nuun: Arc<dyn Nuun>,
    /// Which one it is, for a change of project that is left halfway.
    name: String,
    program: Option<PathBuf>,
}

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "nuun_status" => Ok(engine.nuun_status()),
        "nuun_choose_engine" => engine.choose_nuun(params.optional_text("path")?),
        "projects_refresh" => {
            engine.refresh_projects();
            engine.done()
        }
        "archive_review" => {
            let folder = params.optional_text("folder")?;
            engine.review_archive(folder)
        }
        "retitle_last" => engine.retitle_last(params.text("name")?, params.text("country")?),
        _ => Err(crate::dispatch::unknown(method)),
    }
}

impl Engine {
    /// Stalker talks to this nüün from now on. For the tests.
    pub fn use_nuun(&self, nuun: Arc<dyn Nuun>) {
        *lock(&self.nuun.given) = Some(nuun);
    }

    fn find_nuun(&self) -> Result<Found, Missing> {
        if let Some(nuun) = lock(&self.nuun.given).clone() {
            return Ok(Found {
                nuun,
                name: "prueba".to_owned(),
                program: None,
            });
        }
        let chosen = self.chosen_nuun();
        let env = |key: &str| std::env::var(key).ok();
        let located = nuun::locate(&env, chosen.as_deref(), &self.paths)?;
        Ok(Found {
            name: located.name(),
            nuun: Arc::new(NuunEngine::new(located.program.clone())),
            program: Some(located.program),
        })
    }

    fn chosen_nuun(&self) -> Option<PathBuf> {
        self.shared
            .read(|state| state.library.archiver_script.clone())
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    }

    /// Asks nüün something, one at a time.
    fn ask_nuun<T>(
        &self,
        ask: impl FnOnce(&mut dyn Conversation) -> stalker_session::Result<T>,
    ) -> stalker_session::Result<T> {
        let _turn = lock(&self.nuun.turn);
        let found = self.find_nuun()?;
        let mut talk = found.nuun.open()?;
        ask(talk.as_mut())
    }

    fn nuun_status(&self) -> Value {
        let choice = self.nuun_choice();
        let found = self.find_nuun();
        let program = found.as_ref().ok().and_then(|found| found.program.clone());
        let mut version = None;
        let (state, message) = match found {
            Err(missing) => {
                let state = match missing {
                    Missing::Rejected(_) => "failed",
                    Missing::NotInstalled | Missing::Gone => "not_found",
                };
                (state, Some(Error::from(missing).message))
            }
            Ok(_) => match self.ask_nuun(|talk| Ok(nuun::capabilities(talk))) {
                Ok(can) => {
                    version.clone_from(&can.version);
                    self.know_nuun(choice, &can);
                    ("ready", None)
                }
                Err(error) if error.code == nuun::code::INCOMPATIBLE => {
                    ("incompatible", Some(error.message))
                }
                Err(error) => ("failed", Some(error.message)),
            },
        };
        let folder = self
            .shared
            .read(|state| state.library.output_directory.clone());
        json!({
            "state": state,
            "engine": program.map(|path| path.to_string_lossy().into_owned()),
            "chosen": self.chosen_nuun().map(|path| path.to_string_lossy().into_owned()),
            "version": version,
            "message": message,
            "can_retitle": state == "ready" && self.can_retitle(),
            "archive_folder": folder,
        })
    }

    /// `None` goes back to the installed one.
    fn choose_nuun(&self, path: Option<&str>) -> Answer {
        let path = path.filter(|path| !path.is_empty());
        if let Some(path) = path {
            let program = Path::new(path);
            if !program.is_absolute() {
                return Err(Failure::invalid(
                    "El motor de nüün tiene que ser una ruta completa.",
                ));
            }
            if !program.is_file() {
                return Err(Failure::new(code::NOT_FOUND, "Ese archivo no existe."));
            }
        }
        {
            let mut known = lock(&self.nuun.known);
            known.choice += 1;
            known.can_retitle = false;
        }
        self.change_library(|state| {
            state.library.archiver_script = path.map(str::to_owned);
            state.archive_projects.clear();
            state.allow_retitle(false);
        });
        self.refresh_projects();
        self.done()
    }

    fn nuun_choice(&self) -> u64 {
        lock(&self.nuun.known).choice
    }

    /// nüün, and every app beside it, can change the project of a finished session.
    pub(crate) fn can_retitle(&self) -> bool {
        lock(&self.nuun.known).can_retitle
    }

    /// Whether the answer is still of the engine that is chosen.
    fn know_nuun(&self, choice: u64, can: &Capabilities) -> bool {
        {
            let mut known = lock(&self.nuun.known);
            if known.choice != choice {
                return false;
            }
            known.can_retitle = can.can_retitle;
        }
        let can_retitle = can.can_retitle;
        self.shared.try_update(|state| {
            let last = state.last_session.as_ref()?;
            let is_other = last.can_retitle != (can_retitle && last.is_completed);
            is_other.then(|| state.allow_retitle(can_retitle))
        });
        true
    }

    /// [`Self::refresh_projects`] when the ones there are were read longer ago than this.
    pub(crate) fn refresh_old_projects(&self, age: Duration) {
        let read = lock(&self.nuun.known).projects_at;
        if read.is_none_or(|read| read.elapsed() >= age) {
            self.refresh_projects();
        }
    }

    /// Asks nüün what it can do and for the archive's projects. A nüün that is not there, or does not answer, leaves
    /// what there was: they are only suggestions.
    pub(crate) fn refresh_projects(&self) {
        let choice = self.nuun_choice();
        let answer = self.ask_nuun(|talk| {
            let can = nuun::capabilities(talk);
            Ok((can, nuun::projects(talk, PROJECTS_LIMIT)))
        });
        let Ok((can, projects)) = answer else {
            return;
        };
        if self.know_nuun(choice, &can)
            && let Ok(projects) = projects
        {
            lock(&self.nuun.known).projects_at = Some(Instant::now());
            self.shared.try_update(|state| {
                (state.archive_projects != projects).then(|| state.archive_projects = projects)
            });
        }
    }

    fn review_archive(&self, folder: Option<&str>) -> Answer {
        let folder = folder.map_or_else(
            || {
                self.shared
                    .read(|state| state.library.output_directory.clone())
            },
            str::to_owned,
        );
        let folder = PathBuf::from(folder);
        if !folder.is_absolute() {
            return Err(Failure::invalid(
                "La carpeta tiene que ser una ruta completa.",
            ));
        }
        if !folder.is_dir() {
            return Err(Failure::new(
                code::FOLDER_UNAVAILABLE,
                "Esa carpeta no existe o su disco no está conectado.",
            ));
        }
        let found = self.ask_nuun(|talk| archive::review(talk, &folder))?;
        let bytes: u64 = found.iter().map(|candidate| candidate.bytes).sum();
        let candidates: Vec<Value> = found.iter().map(candidate_json).collect();
        Ok(json!({"candidates": candidates, "bytes": bytes}))
    }

    /// Gives the last session another project, and its folder the name that follows. nüün coordinates it: after a
    /// failure the session is whole, and asking for the same again finishes it.
    fn retitle_last(&self, name: &str, country: &str) -> Answer {
        self.require_idle("El proyecto se cambia")?;
        let last = self
            .shared
            .read(|state| state.last_session.clone())
            .filter(|last| last.is_completed)
            .ok_or_else(|| {
                Failure::new(
                    code::NOT_FOUND,
                    "No hay una última sesión completa a la que cambiarle el proyecto.",
                )
            })?;
        let project = SessionProject::new(name, country);
        project.validate()?;
        if last.project.as_ref() == Some(&project) {
            return Ok(json!({"path": last.path.to_string_lossy()}));
        }
        let (path, manifest) = self
            .run_retitle(&last.path, &project)
            .map_err(|error| Error::new(&error.code, unconfirmed(&error)))?;
        let shown = path.to_string_lossy().into_owned();
        self.change_library(|state| {
            // Another recording may have ended meanwhile, and then that one is the last.
            if let Some(current) = &mut state.last_session
                && current.path == last.path
            {
                current.path.clone_from(&path);
                current.project.clone_from(&manifest.project);
                state.library.last_session_path = Some(shown.clone());
            }
            state.library.last_country = Some(project.country.clone());
            state.library.last_project = Some(project);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            state.notice = Some(format!("Sesión renombrada: {name}"));
        });
        Ok(json!({"path": shown}))
    }

    fn run_retitle(
        &self,
        bundle: &Path,
        project: &SessionProject,
    ) -> stalker_session::Result<(PathBuf, stalker_session::SessionManifest)> {
        let _turn = lock(&self.nuun.turn);
        let found = self.find_nuun()?;
        RetitleClient {
            nuun: &*found.nuun,
            engine: &found.name,
            state: &self.paths.retitle(),
        }
        .run(bundle, project)
    }
}

/// It may have been done or not: only nüün knows.
fn unconfirmed(error: &Error) -> String {
    format!("Cambio de proyecto sin confirmar: {}", error.message)
}

fn candidate_json(candidate: &Candidate) -> Value {
    let name = candidate.path.file_name().unwrap_or_default();
    json!({
        "path": candidate.path.to_string_lossy(),
        "name": name.to_string_lossy(),
        "session_id": candidate.session_id,
        "created_at": candidate.created_at.to_string(),
        "seconds": candidate.seconds,
        "project": candidate.project.as_ref().map(|project| {
            json!({"name": project.name, "country": project.country})
        }),
        "bytes": candidate.bytes,
    })
}

impl State {
    fn allow_retitle(&mut self, is_allowed: bool) {
        if let Some(last) = &mut self.last_session {
            last.can_retitle = is_allowed && last.is_completed;
        }
    }
}
