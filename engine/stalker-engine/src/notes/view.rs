//! `state.notes` (§5.1 and §5.8).

use serde_json::{Value, json};
use stalker_suite::notes::{NoteMode, ResolvedLanguage, origin};
use stalker_suite::speech::{Model, ModelState};
use stalker_voice::notes::{Discard, MicProblem, MicProblemKind};
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Phase {
    #[default]
    Idle,
    Capturing,
    Saving,
}

impl Phase {
    fn name(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Capturing => "capturing",
            Self::Saving => "saving",
        }
    }
}

/// An input that the bubble offers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Input {
    pub id: String,
    pub name: String,
}

/// The language the notes are heard in, and where it comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Language {
    pub value: String,
    origin: &'static str,
    is_own: bool,
    problems: Vec<String>,
}

impl From<ResolvedLanguage> for Language {
    fn from(found: ResolvedLanguage) -> Self {
        Self {
            origin: origin(found.layer),
            is_own: found.is_own(),
            value: found.value,
            problems: found.problems,
        }
    }
}

/// What turns the notes into text, and what can be installed for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct SpeechView {
    /// `no_agent`, `old_agent`, `failed`, `unsupported`, `missing`, `installing` or `ready`.
    pub state: &'static str,
    /// The one that hears the notes. `None` when there is none.
    pub model: Option<String>,
    pub installing: Option<String>,
    /// Bytes of the installation.
    pub done: u64,
    pub total: Option<u64>,
    /// Why the last installation, or the agent, failed.
    pub problem: Option<String>,
    pub models: Vec<Model>,
}

impl Default for SpeechView {
    fn default() -> Self {
        Self {
            state: "no_agent",
            model: None,
            installing: None,
            done: 0,
            total: None,
            problem: None,
            models: Vec::new(),
        }
    }
}

impl SpeechView {
    fn to_json(&self) -> Value {
        let models: Vec<Value> = self
            .models
            .iter()
            .map(|model| {
                json!({
                    "id": model.id,
                    "title": model.title,
                    "download_bytes": model.download_bytes,
                    "default": model.is_default,
                    "installed": model.state == ModelState::Installed,
                })
            })
            .collect();
        json!({
            "state": self.state,
            "model": self.model,
            "installing": self.installing,
            "done": self.done,
            "total": self.total,
            "problem": self.problem,
            "models": models,
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct View {
    pub phase: Phase,
    pub id: Option<String>,
    pub mode: NoteMode,
    pub trigger: Option<&'static str>,
    pub started: Option<Instant>,
    pub problem: Option<MicProblem>,
    /// Only with a problem.
    pub inputs: Vec<Input>,
    pub flash: Option<String>,
    pub status: Option<String>,
    pub input_name: Option<String>,
    /// Why the last one was not kept, until the next one.
    pub discarded: Option<Discard>,
    pub language: Language,
    pub speech: SpeechView,
    /// How many times the lists of notes and of what assistants did have changed: whoever shows one reads it again.
    pub list_changes: u64,
}

impl View {
    /// A new note, without anything of the one before.
    pub fn begin(&mut self, mode: NoteMode, trigger: &'static str) {
        *self = Self {
            phase: Phase::Capturing,
            mode,
            trigger: Some(trigger),
            started: Some(Instant::now()),
            language: std::mem::take(&mut self.language),
            speech: std::mem::take(&mut self.speech),
            list_changes: self.list_changes,
            ..Self::default()
        };
    }

    /// The words, the problem and the input stay: they are the ones of how it ended.
    pub fn rest(&mut self) {
        self.phase = Phase::Idle;
        self.id = None;
        self.started = None;
    }

    pub fn say(&mut self, flash: impl Into<String>, status: Option<String>) {
        self.flash = Some(flash.into());
        self.status = status;
    }

    pub fn set_problem(&mut self, problem: Option<MicProblem>, inputs: Vec<Input>) {
        self.problem = problem;
        self.inputs = inputs;
    }

    pub fn to_json(&self) -> Value {
        let problem = self.problem.as_ref();
        let inputs: Vec<Value> = self
            .inputs
            .iter()
            .map(|input| json!({"id": input.id, "name": input.name}))
            .collect();
        json!({
            "phase": self.phase.name(),
            "id": self.id,
            "mode": self.mode.name(),
            "trigger": self.trigger,
            // Of the moment it is asked for: see `shown`.
            "started_ms_ago": null,
            // A model hears whole files: nothing does while it is said.
            "live_text": "",
            "problem": problem.map(MicProblem::message),
            "problem_kind": problem.map(|problem| kind_name(problem.kind)),
            "inputs": problem.map(|_| inputs),
            "flash": self.flash,
            "status": self.status,
            "discarded": self.discarded.map(discard_name),
            "input_name": self.input_name,
            "language": self.language.value,
            "language_origin": self.language.origin,
            "language_is_own": self.language.is_own,
            "language_problems": self.language.problems,
            "transcription": if self.speech.model.is_some() { "after_saving" } else { "unavailable" },
            "speech": self.speech.to_json(),
            "list_changes": self.list_changes,
        })
    }
}

/// `notes` with how long ago the note began.
pub(super) fn shown(notes: &Value, started_ms_ago: Option<u64>) -> Value {
    let mut notes = notes.clone();
    if let Some(notes) = notes.as_object_mut() {
        notes.insert("started_ms_ago".to_owned(), started_ms_ago.into());
    }
    notes
}

fn kind_name(kind: MicProblemKind) -> &'static str {
    match kind {
        MicProblemKind::NoDevice => "no_device",
        MicProblemKind::MissingChosen => "missing_chosen",
        MicProblemKind::Silent => "silent",
        MicProblemKind::Quiet => "quiet",
    }
}

fn discard_name(reason: Discard) -> &'static str {
    match reason {
        Discard::TooShort => "too_short",
        Discard::NoSignal => "no_signal",
        Discard::NoVoice => "no_voice",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_note_forgets_the_last_one_but_not_the_language() {
        let mut view = View {
            language: Language {
                value: "en".to_owned(),
                is_own: true,
                ..Language::default()
            },
            discarded: Some(Discard::TooShort),
            input_name: Some("USB".to_owned()),
            list_changes: 3,
            ..View::default()
        };
        view.say("Nada que guardar", Some("Muy corta.".to_owned()));
        let problem = MicProblem {
            kind: MicProblemKind::Silent,
            input: Some("USB".to_owned()),
        };
        let other = Input {
            id: "b".to_owned(),
            name: "Otro".to_owned(),
        };
        view.set_problem(Some(problem), vec![other]);
        let shown = view.to_json();
        assert_eq!(shown["problem_kind"], "silent");
        assert_eq!(shown["inputs"], json!([{"id": "b", "name": "Otro"}]));
        assert_eq!(shown["discarded"], "too_short");
        assert_eq!(shown["transcription"], "unavailable");

        view.begin(NoteMode::Hold, "midi");
        let shown = view.to_json();
        for key in [
            "problem",
            "problem_kind",
            "inputs",
            "flash",
            "status",
            "discarded",
        ] {
            assert_eq!(shown[key], Value::Null, "{key}");
        }
        assert_eq!(
            (&shown["phase"], &shown["mode"], &shown["trigger"]),
            (&json!("capturing"), &json!("hold"), &json!("midi"))
        );
        assert_eq!(shown["language"], "en");
        assert_eq!(shown["language_is_own"], true);
        assert_eq!(shown["list_changes"], 3);
    }

    #[test]
    fn its_time_goes_with_each_answer() {
        let notes = View::default().to_json();
        assert_eq!(shown(&notes, None)["started_ms_ago"], Value::Null);
        assert_eq!(shown(&notes, Some(1_250))["started_ms_ago"], 1_250);
        assert_eq!(shown(&Value::Null, Some(1)), Value::Null);
    }
}
