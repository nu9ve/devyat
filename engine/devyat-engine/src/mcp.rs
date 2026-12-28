//! The notes for other apps and for assistants (`docs/mcp.md`): the public methods of the engine. They are in the
//! pipe of the app and also in `serve` without arguments, by lines, when the app is closed.

use crate::app::Engine;
use crate::error::Answer;
use crate::params::Params;
use devyat_session::LibraryPointer;
use devyat_suite::installed::PROTOCOL;
use devyat_suite::settings::Flag;
use devyat_suite::{AgentChanges, NotesEngine, Paths, Reply, Settings, Trash, VoiceNotes};
use nu9ve_engine::{EngineInfo, RpcError};
use serde_json::{Map, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const METHODS: &[&str] = &devyat_suite::mcp::METHODS;

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    let (library, text_for_agents) = engine.shared.read(|state| {
        let is_on = state.settings.get(Flag::AgentsNotesText.key());
        (
            PathBuf::from(&state.library.output_directory),
            is_on.and_then(Value::as_bool).unwrap_or(false),
        )
    });
    let reply = answer(
        &engine.paths,
        library,
        text_for_agents,
        method,
        params.map(),
        params.key,
    )?;
    if reply.has_changed {
        engine.notes_changed(None);
    }
    Ok(reply.data)
}

fn answer(
    paths: &Paths,
    library: PathBuf,
    text_for_agents: bool,
    method: &str,
    params: &Map<String, Value>,
    key: Option<&str>,
) -> Answer<Reply> {
    let notes = VoiceNotes::new(paths.suite.items.clone(), library, Trash::for_paths(paths))?
        .with_former_library(paths.former_library.clone());
    let changes = AgentChanges::new(paths.agent_changes());
    let engine = NotesEngine {
        notes: &notes,
        changes: &changes,
        text_for_agents,
    };
    Ok(engine.handle(method, &Value::Object(params.clone()), key)?)
}

/// Serves only those methods, by lines, until the input ends. It is another process's: it does not register nor
/// touch anything of the app.
pub(crate) fn serve_lines(paths: &Paths) -> std::io::Result<()> {
    let info = EngineInfo {
        protocol: PROTOCOL,
        version: env!("CARGO_PKG_VERSION"),
        capabilities: &[devyat_suite::mcp::CAPABILITY],
        ported: &[],
        native: METHODS,
        extra: Map::new(),
    };
    nu9ve_engine::serve_lines(
        std::io::stdin().lock(),
        std::io::stdout().lock(),
        info,
        |request| answer_line(paths, &request),
    )
}

fn answer_line(paths: &Paths, request: &nu9ve_engine::Request<'_>) -> nu9ve_engine::Result {
    if !METHODS.contains(&request.method) {
        let failure = crate::dispatch::unknown(request.method);
        return Err(RpcError::new(&failure.code, failure.message));
    }
    // Both are read each time: the app may change them while this process serves.
    let text_for_agents = Settings::open(paths.settings()).is_on(Flag::AgentsNotesText);
    let library = LibraryPointer::read(&paths.library_pointer())
        .map(|pointer| PathBuf::from(pointer.path))
        .filter(|folder| Path::is_absolute(folder))
        .unwrap_or_else(|| paths.default_library.clone());
    let key = request.idempotency_key.as_deref();
    answer(
        paths,
        library,
        text_for_agents,
        request.method,
        request.params,
        key,
    )
    .map(|reply| reply.data.into())
    .map_err(|failure| RpcError::new(&failure.code, failure.message))
}
