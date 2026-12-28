//! The app side of nu9ve-speech-v1: the voice of a note becomes text in this computer, with a model that the suite's
//! agent runs. Nothing here downloads a model by itself: [`Speech::install`] is only for when the person asks.
//!
//! Every call blocks. The agent runs one transcription at a time and keeps each result for a day under its
//! `progress_id`, so a note that was asked for before Stalker closed is picked up where it was.

use crate::files;
use crate::lights::{AgentError, code as agent};
use nu9ve_ipc::{
    BUSY_RETRY_DELAYS, DEFAULT_TIMEOUT, Record, State, read_entry, request_retrying_busy,
};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const CAPABILITY: &str = "speech_v1";
/// The agent's engine in the registry.
const SUITE: &str = "suite";
/// The longest transcript nu9ve-transcript-v1 takes, and some more to say that it is too long.
const MAX_TRANSCRIPT: u64 = 64 * 1024 * 1024;

type Result<T> = std::result::Result<T, AgentError>;

/// The `code` of what can go wrong.
pub mod code {
    pub use super::agent::{ENGINE_UNAVAILABLE, INVALID_RESPONSE, NOT_FOUND, NOT_SUPPORTED};
    pub const MODEL_MISSING: &str = "model_missing";
    pub const RUNNER_MISSING: &str = "runner_missing";
    pub const ACTION_RUNNING: &str = "action_running";
    /// Whoever asked for it no longer waits.
    pub const CANCELLED: &str = "cancelled";
}

/// Whether trying again later, with the same note, may work: what is missing is the agent or the model.
pub fn is_waiting(error: &AgentError) -> bool {
    matches!(
        error.code.as_str(),
        code::ENGINE_UNAVAILABLE
            | code::NOT_SUPPORTED
            | code::MODEL_MISSING
            | code::RUNNER_MISSING
            | code::CANCELLED
    )
}

/// One call to the agent. A trait so the tests have one of their own.
pub trait Agent: Send + Sync {
    fn call(&self, method: &str, params: Value) -> Result<Value>;
}

/// The agent of this machine, by the folder of the registry.
#[derive(Clone, Debug)]
pub struct Registry {
    pub engines: PathBuf,
}

impl Registry {
    fn record(&self) -> Option<Record> {
        match read_entry(&self.engines, SUITE).ok()??.state {
            State::Live(record) => Some(record),
            _ => None,
        }
    }
}

impl Agent for Registry {
    fn call(&self, method: &str, params: Value) -> Result<Value> {
        let record = self.record().ok_or_else(|| {
            AgentError::new(
                code::ENGINE_UNAVAILABLE,
                "El agente de la suite no está corriendo.",
            )
        })?;
        if !record.has_capability(CAPABILITY) {
            return Err(AgentError::new(
                code::NOT_SUPPORTED,
                "Este agente todavía no pasa voz a texto (hace falta el 0.21.0).",
            ));
        }
        request_retrying_busy(
            &record,
            method,
            Some(params),
            None,
            DEFAULT_TIMEOUT,
            &BUSY_RETRY_DELAYS,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ModelState {
    Missing,
    Installing,
    Installed,
}

/// A model that this computer can run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Model {
    pub id: String,
    pub title: String,
    pub state: ModelState,
    /// What is left to download, with the program that runs it.
    pub download_bytes: u64,
    pub is_default: bool,
    /// Of its installation, while there is one.
    pub progress_id: Option<String>,
}

impl Model {
    fn read(row: &Value) -> Option<Self> {
        if row["task"] != "asr" || row["supported"] != true {
            return None;
        }
        let state = match row["state"].as_str()? {
            "installed" => ModelState::Installed,
            "installing" => ModelState::Installing,
            _ => ModelState::Missing,
        };
        Some(Self {
            id: row["id"].as_str()?.to_owned(),
            title: row["title"].as_str()?.to_owned(),
            state,
            download_bytes: row["download_bytes"].as_u64().unwrap_or(0),
            is_default: row["default"] == true,
            progress_id: row["progress_id"].as_str().map(str::to_owned),
        })
    }
}

/// The one that hears the notes: the suite's own if it is there, or any other that is.
pub fn chosen(models: &[Model]) -> Option<&Model> {
    let mut ready = models
        .iter()
        .filter(|model| model.state == ModelState::Installed);
    let first = ready.clone().next();
    ready.find(|model| model.is_default).or(first)
}

/// How a long action of the agent goes (nu9ve-action-v1 §3).
#[derive(Clone, Debug, PartialEq)]
pub enum Progress {
    /// Not in the agent, or not written yet.
    Unknown,
    Running {
        done: u64,
        total: Option<u64>,
    },
    Complete,
    Cancelled,
    Failed(AgentError),
}

impl Progress {
    fn read(record: &Value) -> Self {
        match record["state"].as_str() {
            Some("running") => Self::Running {
                done: record["overall_done"].as_u64().unwrap_or(0),
                total: record["overall_total"].as_u64().filter(|total| *total > 0),
            },
            Some("complete") => Self::Complete,
            Some("cancelled") => Self::Cancelled,
            Some("failed") => {
                let error = &record["error"];
                Self::Failed(AgentError::new(
                    error["code"].as_str().unwrap_or("failed"),
                    error["message"]
                        .as_str()
                        .unwrap_or("El agente no pudo terminar."),
                ))
            }
            _ => Self::Unknown,
        }
    }
}

/// What Stalker asks of the voice of the suite.
pub struct Speech<'a>(pub &'a dyn Agent);

impl Speech<'_> {
    /// The models for this computer. Empty when none of them runs here.
    pub fn models(&self) -> Result<Vec<Model>> {
        let answer = self.0.call("model_local_state", json!({}))?;
        let rows = answer["models"]
            .as_array()
            .ok_or_else(|| unreadable("model_local_state"))?;
        Ok(rows.iter().filter_map(Model::read).collect())
    }

    /// Starts to download a model, because the person asked for it, and returns the action to follow: another app's,
    /// if it was already installing it.
    pub fn install(&self, model: &str) -> Result<String> {
        let own = format!("stalker-modelo-{model}");
        let params = json!({"progress_id": own, "model": model});
        match self.0.call("model_install", params) {
            Ok(answer) => Ok(answer["progress_id"].as_str().unwrap_or(&own).to_owned()),
            Err(error) if error.code == code::ACTION_RUNNING => Ok(own),
            Err(error) => Err(error),
        }
    }

    pub fn cancel(&self, progress_id: &str) -> Result<()> {
        self.0
            .call("action_cancel", json!({"progress_id": progress_id}))
            .map(drop)
    }

    pub fn progress(&self, progress_id: &str) -> Result<Progress> {
        self.0
            .call("action_progress", json!({"progress_id": progress_id}))
            .map(|record| Progress::read(&record))
    }

    /// The transcript of a note in its normal form. `language` is a BCP 47 tag; without it, the model finds out.
    /// `pause` waits a moment between two looks, and says whether to go on.
    pub fn transcribe(
        &self,
        note: &str,
        audio: &Path,
        model: &str,
        language: Option<&str>,
        pause: &dyn Fn() -> bool,
    ) -> Result<Value> {
        let id = format!("stalker-nota-{note}");
        // From before Stalker closed, or before the agent did.
        match self.result(&id) {
            Err(error) if error.code == code::NOT_FOUND => {}
            answer => return answer,
        }
        let mut params =
            json!({"progress_id": id, "audio": audio.to_string_lossy(), "model": model});
        if let Some(language) = language {
            params["language"] = json!(language);
        }
        match self.0.call("transcribe", params) {
            Err(error) if error.code != code::ACTION_RUNNING => return Err(error),
            _ => {}
        }
        let mut has_begun = false;
        loop {
            match self.progress(&id)? {
                Progress::Complete => return self.result(&id),
                Progress::Failed(error) => return Err(error),
                Progress::Cancelled => {
                    return Err(AgentError::new(
                        code::CANCELLED,
                        "La transcripción se canceló.",
                    ));
                }
                Progress::Unknown if has_begun => {
                    return Err(AgentError::new(
                        code::ENGINE_UNAVAILABLE,
                        "El agente se reinició a media transcripción.",
                    ));
                }
                Progress::Unknown => {}
                Progress::Running { .. } => has_begun = true,
            }
            if !pause() {
                return Err(AgentError::new(
                    code::CANCELLED,
                    "La transcripción se dejó para después.",
                ));
            }
        }
    }

    fn result(&self, id: &str) -> Result<Value> {
        let answer = self
            .0
            .call("transcribe_result", json!({"progress_id": id}))?;
        let unusable = |why: &str| {
            AgentError::new(
                code::INVALID_RESPONSE,
                format!("La transcripción que dio el agente no sirve ({why})."),
            )
        };
        let path = answer["path"]
            .as_str()
            .map(Path::new)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| unusable("bad_path"))?;
        let bytes = files::read_capped(path, MAX_TRANSCRIPT)
            .ok()
            .flatten()
            .ok_or_else(|| unusable("unreadable"))?;
        if answer["sha256"] != nu9ve_json::sha256_hex(&bytes) {
            return Err(unusable("hash_mismatch"));
        }
        nu9ve_transcript::parse(&bytes).map_err(unusable)
    }
}

fn unreadable(method: &str) -> AgentError {
    AgentError::new(
        code::INVALID_RESPONSE,
        format!("{method}: el agente respondió otra cosa."),
    )
}

/// Between two looks at an action.
pub const LOOK: Duration = Duration::from_millis(700);
