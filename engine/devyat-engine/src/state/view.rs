//! The state as it goes out, always with every key.

use super::{Event, MonitorView, State};
use crate::project;
use devyat_session::SessionProject;
use serde_json::{Value, json};
use std::path::Path;

pub fn view(state: &State, revision: u64) -> Value {
    json!({
        "revision": revision,
        "recording": recording(state),
        "library": library(state),
        "project": {
            "name": state.project_name,
            "country": state.project_country,
            "preview": project::preview(state),
            "last": state.library.last_project.as_ref().map(project),
            "suggestions": project::suggestions(state),
        },
        "last_session": state.last_session.as_ref().map(|last| json!({
            "path": last.path.to_string_lossy(),
            "completed": last.is_completed,
            "project": last.project.as_ref().map(project),
            "can_retitle": last.can_retitle,
            "summary": last.summary,
        })),
        "unfinished": state
            .unfinished
            .iter()
            .map(|folder| folder.to_string_lossy())
            .collect::<Vec<_>>(),
        "message": {"error": state.error, "obstacle": state.shown_obstacle(), "notice": state.notice},
        "monitor": monitor(&state.monitor),
        "notes": state.shown_notes(),
        "scene": state.scene,
        "controller": state.controller,
        "lights": state.lights,
        "settings": state.settings,
        "events": state.events().map(event).collect::<Vec<_>>(),
    })
}

fn recording(state: &State) -> Value {
    let recording = &state.recording;
    json!({
        "phase": recording.phase.name(),
        "countdown": recording.countdown,
        "elapsed_s": recording.elapsed_s,
        "epoch_us": recording.started.map(|started| started.unix_ms() * 1_000),
        "session_id": recording.session_id,
        "session_path": recording.session_path.as_ref().map(|path| path.to_string_lossy()),
        "markers": recording.markers,
        "issues": recording.issues,
        "confirming_low_space": recording.confirming.is_some(),
        "confirming_source": recording.confirming.and(recording.asked_by).map(|source| source.as_str()),
        "screen": recording.screen,
        "microphone_received": recording.microphone_received,
        "system_audio_received": recording.system_audio_received,
        "wants_quiet": state.wants_quiet(),
        "hears_devyat": recording.hears_devyat(),
    })
}

fn library(state: &State) -> Value {
    let library = &state.library;
    json!({
        "presets": library.presets,
        "selected_preset_id": library.selected_preset_id,
        "output_directory": library.output_directory,
        "output_display": display(&library.output_directory, state.home.as_deref()),
        "reveal_after_recording": library.reveal_after_recording,
        "available": state.is_available,
        "problem": state.library_problem,
        "space": state.space.map(|space| json!({
            "available_bytes": space.available_bytes,
            "estimated_minutes": space.estimated_minutes,
            "is_low": space.is_low(),
        })),
    })
}

fn project(project: &SessionProject) -> Value {
    json!({"name": project.name, "country": project.country})
}

fn monitor(monitor: &MonitorView) -> Value {
    json!({
        "running": monitor.is_running,
        "listening": monitor.is_listening,
        "notes": monitor.notes,
        "testing": monitor.is_testing,
        "test_result": monitor.test_result,
        "suggested_gain_db": monitor.suggested_gain_db,
    })
}

fn event(event: &Event) -> Value {
    let mut fields = event.fields.clone();
    fields.insert("seq".to_owned(), event.seq.into());
    fields.insert("type".to_owned(), event.kind.into());
    Value::Object(fields)
}

/// The path with the person's folder as `~`, so it is short and does not say their name.
pub(crate) fn display(path: &str, home: Option<&Path>) -> String {
    let rest = home.and_then(|home| Path::new(path).strip_prefix(home).ok());
    match rest {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Some(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, rest.display()),
        None => path.to_owned(),
    }
}
