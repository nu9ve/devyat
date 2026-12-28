//! The voice of the suite, with an agent of the test's own.

mod common;

use common::text;
use serde_json::{Value, json};
use stalker_suite::lights::AgentError;
use stalker_suite::speech::{Agent, Model, ModelState, Progress, Speech, chosen, code, is_waiting};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::Mutex;
use tempfile::tempdir;

/// Gives each answer once, in order, for the method it is of.
#[derive(Default)]
struct Script {
    answers: Mutex<VecDeque<(&'static str, Result<Value, AgentError>)>>,
    asked: Mutex<Vec<(String, Value)>>,
}

impl Script {
    fn new<const N: usize>(answers: [(&'static str, Result<Value, AgentError>); N]) -> Self {
        Self {
            answers: Mutex::new(answers.into()),
            asked: Mutex::default(),
        }
    }

    fn asked(&self) -> Vec<(String, Value)> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }
}

impl Agent for Script {
    fn call(&self, method: &str, params: Value) -> Result<Value, AgentError> {
        self.asked.lock().unwrap().push((method.to_owned(), params));
        let (expected, answer) = self.answers.lock().unwrap().pop_front().unwrap();
        assert_eq!(method, expected);
        answer
    }
}

fn refused(code: &str) -> Result<Value, AgentError> {
    Err(AgentError::new(code, "No."))
}

fn row(id: &str, state: &str, is_default: bool) -> Value {
    json!({
        "id": id, "task": "asr", "title": id.to_uppercase(), "state": state, "default": is_default,
        "supported": true, "download_bytes": 574_000_000_u64, "progress_id": null,
    })
}

/// A finished transcription as the agent leaves it.
fn result(folder: &Path, document: &Value) -> Result<Value, AgentError> {
    let bytes = nu9ve_json::canonical(document);
    let path = folder.join("n1.transcript");
    std::fs::write(&path, &bytes).unwrap();
    Ok(json!({
        "path": text(&path), "bytes": bytes.len(), "sha256": nu9ve_json::sha256_hex(&bytes),
    }))
}

fn transcript() -> Value {
    json!({
        "contract": "nu9ve-transcript/1", "duration": 1.0, "language": "es", "provider": "whisper_cpp",
        "model": "turbo", "text": "hola", "segments": [],
        "words": [{"word": "hola", "start": 0.1, "end": 0.5}],
    })
}

#[test]
fn only_the_models_that_run_here_are_offered() {
    let mut other = row("grande", "installed", false);
    other["supported"] = json!(false);
    let rows = json!({"folder": "C:\\m", "models": [
        other, row("turbo", "missing", true), row("small", "installed", false),
    ]});
    let agent = Script::new([("model_local_state", Ok(rows))]);
    let models = Speech(&agent).models().unwrap();
    assert_eq!(models.len(), 2);
    assert_eq!(
        models[0],
        Model {
            id: "turbo".to_owned(),
            title: "TURBO".to_owned(),
            state: ModelState::Missing,
            download_bytes: 574_000_000,
            is_default: true,
            progress_id: None,
        }
    );
    // The suite's own, when it is there.
    assert_eq!(chosen(&models).unwrap().id, "small");
    let both = [
        models[1].clone(),
        Model {
            state: ModelState::Installed,
            ..models[0].clone()
        },
    ];
    assert_eq!(chosen(&both).unwrap().id, "turbo");
    assert_eq!(chosen(&models[..1]), None);
}

#[test]
fn an_installation_is_followed_also_when_it_is_of_another_app() {
    let agent = Script::new([
        (
            "model_install",
            Ok(json!({"progress_id": "clipper-1", "model": "turbo"})),
        ),
        ("model_install", refused("action_running")),
        (
            "action_progress",
            Ok(json!({"state": "running", "overall_done": 5, "overall_total": 10})),
        ),
        (
            "action_progress",
            Ok(
                json!({"state": "failed", "error": {"code": "download_failed", "message": "Se cortó."}}),
            ),
        ),
    ]);
    let speech = Speech(&agent);
    assert_eq!(speech.install("turbo").unwrap(), "clipper-1");
    let own = speech.install("turbo").unwrap();
    assert_eq!(own, "stalker-modelo-turbo");
    assert_eq!(
        speech.progress(&own).unwrap(),
        Progress::Running {
            done: 5,
            total: Some(10)
        }
    );
    let Progress::Failed(error) = speech.progress(&own).unwrap() else {
        panic!("no falló");
    };
    assert_eq!(error.message, "Se cortó.");
}

#[test]
fn a_note_is_heard_and_its_transcript_is_checked() {
    let root = tempdir().unwrap();
    let running = || Ok(json!({"state": "running", "overall_done": 0}));
    let agent = Script::new([
        ("transcribe_result", refused("not_found")),
        (
            "transcribe",
            Ok(json!({"progress_id": "stalker-nota-n1", "model": "turbo"})),
        ),
        ("action_progress", running()),
        ("action_progress", Ok(json!({"state": "complete"}))),
        ("transcribe_result", result(root.path(), &transcript())),
    ]);
    let audio = root.path().join("audio.m4a");
    let hear = |agent: &Script, language: Option<&str>| {
        Speech(agent).transcribe("n1", &audio, "turbo", language, &|| true)
    };
    let heard = hear(&agent, Some("es")).unwrap();
    assert_eq!(heard["text"], "hola");
    // Its normal form, whatever came.
    assert_eq!(heard["segments"].as_array().unwrap().len(), 1);
    assert_eq!(
        agent.asked()[1].1,
        json!({"progress_id": "stalker-nota-n1", "audio": text(&audio), "model": "turbo", "language": "es"})
    );

    // What was asked for before Stalker closed is there, or still on its way.
    let agent = Script::new([("transcribe_result", result(root.path(), &transcript()))]);
    assert_eq!(hear(&agent, None).unwrap()["text"], "hola");
    let agent = Script::new([
        ("transcribe_result", refused("not_found")),
        ("transcribe", refused("action_running")),
        ("action_progress", Ok(json!({"state": "complete"}))),
        ("transcribe_result", result(root.path(), &transcript())),
    ]);
    assert_eq!(hear(&agent, None).unwrap()["text"], "hola");

    // A file that is not the one it says.
    let mut other = result(root.path(), &transcript()).unwrap();
    other["sha256"] = json!("00");
    let agent = Script::new([("transcribe_result", Ok(other))]);
    assert_eq!(hear(&agent, None).unwrap_err().code, code::INVALID_RESPONSE);
}

#[test]
fn what_is_missing_can_wait_and_what_cannot_be_read_does_not() {
    let hear = |agent: &Script, goes_on: bool| {
        Speech(agent)
            .transcribe("n1", Path::new("C:\\a.m4a"), "turbo", None, &|| goes_on)
            .unwrap_err()
    };
    let running = || Ok(json!({"state": "running"}));
    let begun = |then: Result<Value, AgentError>| {
        Script::new([
            ("transcribe_result", refused("not_found")),
            ("transcribe", Ok(json!({}))),
            ("action_progress", running()),
            ("action_progress", then),
        ])
    };
    let agent = Script::new([
        ("transcribe_result", refused("not_found")),
        ("transcribe", refused("model_missing")),
    ]);
    assert!(is_waiting(&hear(&agent, true)));
    // The agent was updated halfway.
    assert!(is_waiting(&hear(
        &begun(Ok(json!({"state": "unknown"}))),
        true
    )));
    assert_eq!(hear(&begun(running()), false).code, code::CANCELLED);
    let failed =
        json!({"state": "failed", "error": {"code": "bad_audio", "message": "No se lee."}});
    let error = hear(&begun(Ok(failed)), true);
    assert!(!is_waiting(&error));
    assert_eq!(error.message, "No se lee.");
}
