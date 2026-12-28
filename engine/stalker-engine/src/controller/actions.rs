//! The actions of the catalog in the engine: what state each one has, and running one, from a control or for the
//! interface. All of them go through the methods the interface uses.

use crate::app::Engine;
use crate::dispatch::dispatch;
use crate::error::{Answer, Failure, code};
use crate::state::{Phase, State};
use serde_json::{Map, Value, json};
use stalker_scene::Source;
use stalker_suite::actions::{
    self, ActionContext, Arguments, NotesState, RecordingState, state_title,
};
use stalker_suite::midi::ActionState;
use stalker_suite::notes::{NoteDecision, NoteMode, decide};
use std::sync::Arc;

/// What the actions depend on, but for the lights, which are only told by their revision.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Look {
    pub context: ActionContext,
    pub names: Arguments,
    lights: Option<u64>,
}

impl Look {
    pub fn of(state: &State) -> Self {
        let scene = &state.scene;
        let scenes: Vec<(String, String)> = scene["scenes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|scene| {
                let id = scene["id"].as_str()?;
                Some((
                    id.to_owned(),
                    scene["name"].as_str().unwrap_or(id).to_owned(),
                ))
            })
            .collect();
        let presets: Vec<_> = state
            .library
            .presets
            .iter()
            .map(|preset| (preset.id.clone(), preset.name.clone()))
            .collect();
        let context = ActionContext {
            recording: match state.recording.phase {
                Phase::Idle => RecordingState::Idle,
                Phase::Countdown => RecordingState::Countdown,
                Phase::Preparing => RecordingState::Preparing,
                Phase::Recording => RecordingState::Recording,
                Phase::Stopping => RecordingState::Stopping,
            },
            can_record: state.is_available,
            presets: presets.iter().map(|(id, _)| id.clone()).collect(),
            selected_preset: Some(state.library.selected_preset_id.clone()),
            confirming: state.recording.confirming.is_some(),
            scenes: scenes.iter().map(|(id, _)| id.clone()).collect(),
            selected_scene: scene["id"].as_str().map(str::to_owned),
            scene_window_open: scene["window_open"] == true,
            pip: scene["pip"].as_bool(),
            notes: notes_state(&state.notes),
            lights: None,
        };
        Self {
            context,
            names: Arguments { presets, scenes },
            lights: state.lights["revision"].as_u64(),
        }
    }
}

fn notes_state(notes: &Value) -> NotesState {
    match notes["phase"].as_str() {
        Some("idle") => NotesState::Idle,
        Some("capturing") => NotesState::Capturing(NoteMode::from_argument(notes["mode"].as_str())),
        Some("saving") => NotesState::Saving,
        _ => NotesState::Unavailable,
    }
}

pub(super) fn unknown(action: &str) -> Failure {
    Failure::new(
        code::NOT_FOUND,
        format!("Stalker no tiene la acción «{action}»."),
    )
}

fn state_name(state: ActionState) -> &'static str {
    match state {
        ActionState::Off => "off",
        ActionState::Available => "available",
        ActionState::Active => "active",
        ActionState::Warning => "warning",
    }
}

impl Engine {
    /// What the actions depend on now, with the lights.
    pub(super) fn look(&self) -> Look {
        let mut look = self.shared.read(Look::of);
        look.context.lights = self.lights.snapshot();
        look
    }

    pub(super) fn actions_catalog(&self) -> Value {
        let Look { context, names, .. } = self.look();
        let lights = context.lights.as_deref();
        let face = self.controller.face();
        let mut groups: Vec<(&str, Vec<Value>)> = Vec::new();
        for action in actions::offered(lights.is_some()) {
            let rows = context.arguments(action).into_iter().map(|argument| {
                let argument = argument.as_deref();
                let state = context.state(action.id, argument);
                json!({
                    "action": action.id,
                    "argument": argument,
                    "title": names.action_title(action.id, argument, lights),
                    "keys": action.keys,
                    "state": state_name(state),
                    "state_title": state_title(state),
                    "mapping": face.label(action.id, argument),
                })
            });
            match groups.iter_mut().find(|(title, _)| *title == action.group) {
                Some((_, all)) => all.extend(rows),
                None => groups.push((action.group, rows.collect())),
            }
        }
        let groups: Vec<Value> = groups
            .into_iter()
            .map(|(title, rows)| json!({"title": title, "rows": rows}))
            .collect();
        json!({"groups": groups})
    }

    /// Runs an action. `value` is of a momentary one: 1 when it is pressed and 0 when it is let go.
    pub(super) fn run_action(
        self: &Arc<Self>,
        id: &str,
        argument: Option<&str>,
        source: Source,
        control: Option<&str>,
        value: Option<f64>,
    ) -> Answer {
        let action = crate::lights::find(id).ok_or_else(|| unknown(id))?;
        // Only a momentary action listens to the release.
        if value == Some(0.0) && !action.momentary {
            return self.done();
        }
        if action.is_lights() {
            self.run_lights(action, argument, source, control)?;
            return self.done();
        }
        let call = |method: &str, params: Value| -> Answer {
            let mut all = Map::new();
            all.insert("source".to_owned(), source.as_str().into());
            all.insert("control".to_owned(), control.into());
            if let Value::Object(params) = params {
                all.extend(params);
            }
            dispatch(self, method, &all, None)
        };
        let named = || {
            argument.ok_or_else(|| Failure::invalid(format!("{} necesita argument.", action.id)))
        };
        match action.id {
            "recording.toggle" => call("recording_toggle", json!({})),
            "recording.marker" => call("marker_add", json!({})),
            "preset.select" => call("preset_select", json!({"id": named()?})),
            "preset.next" => self.step_preset(1, call),
            "preset.previous" => self.step_preset(-1, call),
            "scene.window.toggle" => {
                let is_open = self.shared.read(|state| state.scene["window_open"] == true);
                call("scene_window", json!({"open": !is_open}))
            }
            "scene.select" => call("scene_select", json!({"id": named()?})),
            "scene.pip.toggle" => call("scene_pip_toggle", json!({})),
            "scene.pip.corner.next" => call("scene_pip_corner_next", json!({})),
            "notes.capture" => {
                let notes = self.shared.read(|state| notes_state(&state.notes));
                let is_capturing = matches!(notes, NotesState::Capturing(_));
                let trigger = json!({"trigger": match source {
                    Source::Midi => "midi",
                    Source::Keyboard => "hotkey",
                    _ => "menu",
                }});
                match decide(argument, value, is_capturing) {
                    NoteDecision::Start(NoteMode::Hold) => call("note_hold_begin", trigger),
                    NoteDecision::Start(NoteMode::Toggle) => call("note_toggle", trigger),
                    // Let go, or pressed again.
                    NoteDecision::Stop if value.is_some_and(|value| value < 0.5) => {
                        call("note_hold_end", trigger)
                    }
                    NoteDecision::Stop => call("note_stop", trigger),
                    NoteDecision::Nothing => self.done(),
                }
            }
            id => Err(unknown(id)),
        }
    }

    /// The preset beside the chosen one, from the last to the first. With only one, or while it records, nothing.
    fn step_preset(&self, step: isize, call: impl Fn(&str, Value) -> Answer) -> Answer {
        let next = self.shared.read(|state| {
            let library = &state.library;
            let count = library.presets.len();
            if !state.is_idle() || count < 2 {
                return None;
            }
            let mut presets = library.presets.iter();
            let at = presets.position(|preset| preset.id == library.selected_preset_id)?;
            let at = (at as isize + step).rem_euclid(count as isize) as usize;
            Some(library.presets[at].id.to_string())
        });
        match next {
            Some(id) => call("preset_select", json!({"id": id})),
            None => self.done(),
        }
    }

    /// Runs what a control has. Nobody waits for its answer, so what fails is told in the state; but not that an
    /// action does not apply now, which its light already says.
    pub(super) fn run_from_control(
        self: &Arc<Self>,
        action: &str,
        argument: Option<&str>,
        control: &str,
        value: Option<f64>,
    ) {
        let state = self.look().context.state(action, argument);
        let answer = self.run_action(action, argument, Source::Midi, Some(control), value);
        if let Err(failure) = answer
            && state != ActionState::Off
        {
            self.tell(&failure.message);
        }
    }
}
