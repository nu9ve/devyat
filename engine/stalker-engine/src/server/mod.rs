//! `serve`: the engine of the app on its pipe, or the public methods by lines (`docs/windows-engine-api.md` §1).

mod endpoint;

use crate::app::{Engine, Options, Quit, Timing};
use crate::devices::Machine;
use crate::os::{self, Parent};
use crate::{controller, dispatch, lights, mcp, notes, scene, signal};
use endpoint::Endpoint;
use nu9ve_fs::LockMode;
use nu9ve_ipc::pipe;
use stalker_session::{Error, Result};
use stalker_suite::{Paths, installed};
use std::fs::File;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::Duration;

const PIPE_PREFIX: &str = "stalker-engine";
/// Several `state` wait at once, and the rest must still get in.
const MAX_CLIENTS: usize = 16;
/// The waits are released before the pipe stops: this is only for the answers to leave.
const STOP_WAIT: Duration = Duration::from_millis(500);
/// Held while the engine runs: two of them would write the same files.
pub(crate) const LOCK: &str = "engine.lock";

const USAGE: &str = "Uso: stalker-engine serve [--parent-pid <pid> --endpoint <archivo> [--app-version <versión>] [--hidden true]]";

/// The code of the errors of this module.
pub mod code {
    pub const PARENT_GONE: &str = "parent_gone";
    pub const PIPE: &str = "pipe_unavailable";
    pub const ENDPOINT: &str = "endpoint_unavailable";
}

pub fn run(arguments: &[String]) -> ExitCode {
    let Some(mode) = Mode::parse(arguments) else {
        eprintln!("{USAGE}");
        return ExitCode::from(2);
    };
    let served = Paths::current().and_then(|paths| match mode {
        Mode::Lines => mcp::serve_lines(&paths).map_err(|error| {
            Error::new(
                code::PIPE,
                format!("Se cortó la entrada o la salida: {error}."),
            )
        }),
        Mode::App(app) => serve_app(paths, app),
    });
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            // Only the code: a message may have the person's paths.
            eprintln!("stalker-engine: {}", error.code);
            ExitCode::FAILURE
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Mode {
    Lines,
    App(App),
}

#[derive(Debug, PartialEq, Eq)]
struct App {
    parent: u32,
    endpoint: PathBuf,
    version: Option<String>,
    /// The app opened with no window, for something the page of the suite asked.
    is_hidden: bool,
}

impl Mode {
    /// `None` when it is not understood.
    fn parse(arguments: &[String]) -> Option<Self> {
        if arguments.is_empty() {
            return Some(Self::Lines);
        }
        let (mut parent, mut endpoint, mut version) = (None, None, None);
        let mut is_hidden = false;
        for pair in arguments.chunks(2) {
            let [name, value] = pair else {
                return None;
            };
            match name.as_str() {
                "--parent-pid" => parent = Some(value.parse::<u32>().ok().filter(|pid| *pid != 0)?),
                "--endpoint" => endpoint = Some(PathBuf::from(value)),
                "--app-version" => version = Some(value.clone()),
                "--hidden" => is_hidden = value == "true",
                _ => return None,
            }
        }
        Some(Self::App(App {
            parent: parent?,
            endpoint: endpoint.filter(|file| file.is_absolute())?,
            version,
            is_hidden,
        }))
    }
}

fn serve_app(paths: Paths, app: App) -> Result<()> {
    let parent = Parent::open(app.parent)
        .map_err(|_| Error::new(code::PARENT_GONE, "La app que abrió el motor ya no está."))?;
    let version = app
        .version
        .unwrap_or_else(|| env!("CARGO_PKG_VERSION").to_owned());
    let options = Options {
        // In QA the person's folder is the root.
        home: paths
            .qa_root
            .clone()
            .or_else(|| std::env::var_os("USERPROFILE").map(PathBuf::from)),
        paths: paths.clone(),
        app_version: version.clone(),
        timing: Timing::default(),
    };
    let server = Server::start(options, &app.endpoint, |options| {
        Engine::open(options, Box::new(Machine), Box::new(Machine))
    })?;
    publish_installed(&paths, &version);
    // Here and not in `Engine::open`: a test must never open a real controller nor ask a real agent.
    lights::start_with_registry(server.engine(), &paths);
    controller::start_with_windows(server.engine(), app.is_hidden);
    scene::start_with_windows(server.engine());
    notes::speech::start_with_registry(server.engine(), &paths);
    notes::others::start(server.engine(), &paths);
    if let Some(folder) = paths.suite.recording.clone() {
        signal::follow_suite(server.engine(), folder);
    }
    let quit = server.engine().quit().clone();
    watch_parent(parent, quit.clone())?;
    os::watch_closing(Box::new(move |must_finish| {
        quit.ask();
        if must_finish {
            quit.wait_finished();
        }
    }));
    server.run();
    Ok(())
}

/// Says where the installed app is, for the rest of the suite. Without it everything else still works.
fn publish_installed(paths: &Paths, app_version: &str) {
    let engine = std::env::current_exe().ok();
    let Some(bundle) = engine.as_deref().and_then(Path::parent) else {
        return;
    };
    let env = |key: &str| std::env::var(key).ok();
    if let Err(error) = installed::publish(paths, &env, bundle, app_version) {
        eprintln!("stalker-engine: {}", error.code);
    }
}

fn watch_parent(parent: Parent, quit: Quit) -> Result<()> {
    std::thread::Builder::new()
        .name("stalker-parent".to_owned())
        .spawn(move || {
            parent.wait();
            quit.ask();
        })
        .map(|_| ())
        .map_err(|error| {
            Error::new(
                crate::error::code::INTERNAL,
                format!("No se pudo iniciar el motor: {error}."),
            )
        })
}

/// An engine that answers on its pipe, and that other apps find in the registry.
pub struct Server {
    engine: Arc<Engine>,
    pipe: pipe::Server,
    registration: Option<nu9ve_ipc::Registration>,
    endpoint: Endpoint,
    only: File,
}

impl Server {
    /// `open` runs once this is known to be the only engine of the person.
    pub fn start(
        options: Options,
        endpoint: &Path,
        open: impl FnOnce(Options) -> Result<Arc<Engine>>,
    ) -> Result<Self> {
        let only = be_the_only_one(&options.paths)?;
        let (paths, app_version) = (options.paths.clone(), options.app_version.clone());
        let engine = open(options)?;
        let answers = Arc::clone(&engine);
        let pipe = pipe::Server::start_with(
            PIPE_PREFIX,
            pipe::Options {
                max_clients: MAX_CLIENTS,
                stop_wait: Some(STOP_WAIT),
            },
            move |request| dispatch::respond(&answers, request),
        )
        .map_err(|error| {
            Error::new(
                code::PIPE,
                format!("No se pudo abrir el canal del motor: {}", error.message),
            )
        })?;
        let version = env!("CARGO_PKG_VERSION");
        let registration = match installed::register(&paths, pipe.name(), &app_version, version) {
            // Without it other apps do not find Stalker, but the person can still record.
            Err(error) if error.code == installed::code::NOT_REGISTERED => {
                engine.tell(&error.message);
                None
            }
            registered => registered?,
        };
        let endpoint = Endpoint::publish(endpoint, pipe.name())?;
        Ok(Self {
            engine,
            pipe,
            registration,
            endpoint,
            only,
        })
    }

    pub fn engine(&self) -> &Arc<Engine> {
        &self.engine
    }

    /// Serves until someone asks to quit, and returns with everything saved and closed.
    pub fn run(self) {
        let Self {
            engine,
            pipe,
            registration,
            endpoint,
            only,
        } = self;
        // Looking at the disks must not delay the first answer. Without the thread it does.
        let settling = std::thread::Builder::new()
            .name("stalker-settle".to_owned())
            .spawn({
                let engine = Arc::clone(&engine);
                move || engine.settle()
            });
        if settling.is_err() {
            engine.settle();
        }
        engine.quit().wait_asked();
        engine.shut_down();
        // Nobody finds a pipe that is closing.
        drop(registration);
        endpoint.remove();
        engine.quit().finish();
        engine.shared.release();
        pipe.stop();
        drop(only);
    }
}

fn be_the_only_one(paths: &Paths) -> Result<File> {
    let unusable = |error: std::io::Error| {
        Error::new(
            stalker_session::code::STORAGE,
            format!("No se pudo abrir la carpeta de datos de Stalker: {error}."),
        )
    };
    std::fs::create_dir_all(&paths.support).map_err(unusable)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(paths.support.join(LOCK))
        .map_err(unusable)?;
    match nu9ve_fs::lock(&file, LockMode::Exclusive, Duration::ZERO) {
        Ok(()) => Ok(file),
        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Err(Error::new(
            installed::code::ENGINE_RUNNING,
            "Stalker ya está abierto.",
        )),
        Err(error) => Err(unusable(error)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(arguments: &[&str]) -> Option<Mode> {
        let arguments: Vec<String> = arguments.iter().map(|&text| text.to_owned()).collect();
        Mode::parse(&arguments)
    }

    #[test]
    fn serve_is_by_lines_or_for_the_app() {
        assert_eq!(parse(&[]), Some(Mode::Lines));
        let app = parse(&["--endpoint", r"C:\qa\engine.json", "--parent-pid", "42"]);
        let expected = App {
            parent: 42,
            endpoint: r"C:\qa\engine.json".into(),
            version: None,
            is_hidden: false,
        };
        assert_eq!(app, Some(Mode::App(expected)));
        let hidden = parse(&[
            "--endpoint",
            r"C:\qa\engine.json",
            "--parent-pid",
            "42",
            "--hidden",
            "true",
        ]);
        assert!(matches!(hidden, Some(Mode::App(app)) if app.is_hidden));
    }

    #[test]
    fn half_an_order_is_not_understood() {
        for arguments in [
            &["--parent-pid", "42"][..],
            &["--endpoint", r"C:\qa\engine.json"],
            &["--parent-pid", "0", "--endpoint", r"C:\qa\engine.json"],
            &["--parent-pid", "42", "--endpoint", "engine.json"],
            &["--parent-pid", "42", "--endpoint"],
            &["--help", "42"],
        ] {
            assert_eq!(parse(arguments), None);
        }
    }
}
