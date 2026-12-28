//! nüün as Stalker asks it, after `NuunBackend.swift`, `ArchivedSessions.swift`, `RetitleClient.swift` and
//! `CoordinatedRetitle.swift`: where its engine is, which projects its archive has, which sessions already have a
//! verified copy, and the change of a finished session's project, which nüün coordinates.
//!
//! nüün is a child that lives for one conversation: nothing of it runs while Stalker is idle. What asks takes a
//! [`Nuun`], so the tests need none.

pub mod archive;
mod child;
mod locate;
pub mod retitle;

pub use child::NuunEngine;
pub use locate::{ENGINE_VARIABLE, Located, Missing, Source, locate};

use nu9ve_ipc::child::Checks;
use serde_json::{Value, json};
use stalker_session::{Error, Result};
use std::time::Duration;

/// `protocol` of nüün's `engine_info`: an engine that speaks another one is not used.
pub const PROTOCOL: &str = "nuun-media/1";

const CAPABILITIES_LIMIT: Duration = Duration::from_secs(10);
/// How long the archive may take to give its projects.
pub const PROJECTS_LIMIT: Duration = Duration::from_secs(20);

/// The `code` of the errors of this module; the rest are nüün's own.
pub mod code {
    pub const NOT_FOUND: &str = "nuun_not_found";
    /// The engine speaks another protocol, or is not nüün.
    pub const INCOMPATIBLE: &str = "nuun_incompatible";
    /// It did not start, did not answer in time, or answered something else.
    pub const FAILED: &str = "nuun_failed";
}

/// Why a question has no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    /// nüün answered with an error of its own: nothing else is unknown.
    Refused(Error),
    /// Nobody knows whether nüün did what it was asked.
    Unknown(Error),
}

impl From<Problem> for Error {
    fn from(problem: Problem) -> Self {
        match problem {
            Problem::Refused(error) => Self::new(
                &error.code,
                format!("nüün: {}", with_period(&error.message)),
            ),
            Problem::Unknown(error) => error,
        }
    }
}

fn with_period(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) {
        text.to_owned()
    } else {
        format!("{text}.")
    }
}

/// Someone who can start talking to nüün.
pub trait Nuun: Send + Sync {
    fn open(&self) -> std::result::Result<Box<dyn Conversation>, Problem>;
}

/// An engine that already said who it is. It ends when it is dropped.
pub trait Conversation {
    /// Its `engine_info`.
    fn info(&self) -> &Value;

    fn ask(
        &mut self,
        method: &str,
        params: Value,
        limit: Duration,
    ) -> std::result::Result<Value, Problem>;
}

/// What nüün and the apps beside it can do. It is only to show: it never permits a change.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub version: Option<String>,
    pub can_retitle: bool,
}

/// Asks what it can do. A nüün that does not answer about the other apps still counts, without the change of
/// project.
pub fn capabilities(talk: &mut dyn Conversation) -> Capabilities {
    let version = talk.info()["version"].as_str().map(str::to_owned);
    // On Windows nüün says that it does not have it, and then what the other apps can do is not enough.
    let has_method = has_method(talk.info(), retitle::METHOD);
    let can_retitle = has_method
        && talk
            .ask("integration_capabilities", json!({}), CAPABILITIES_LIMIT)
            .is_ok_and(|report| {
                let stalker = &report["stalker"];
                stalker["available"] == true
                    && stalker["capabilities"]
                        .as_array()
                        .is_some_and(|names| names.iter().any(|name| name == retitle::CAPABILITY))
            });
    Capabilities {
        version,
        can_retitle,
    }
}

fn has_method(info: &Value, method: &str) -> bool {
    Checks {
        methods: vec![method.to_owned()],
        ..Checks::default()
    }
    .check(info)
    .is_ok()
}

/// The names of the archive's projects, the newest first.
pub fn projects(talk: &mut dyn Conversation, limit: Duration) -> Result<Vec<String>> {
    let answer = talk.ask("projects", json!({}), limit)?;
    let rows = answer
        .as_array()
        .ok_or_else(|| failed("nüün no devolvió proyectos."))?;
    rows.iter()
        .map(|row| row["project"].as_str().map(str::to_owned))
        .collect::<Option<_>>()
        .ok_or_else(|| failed("nüün no devolvió proyectos."))
}

pub(crate) fn failed(message: impl Into<String>) -> Error {
    Error::new(code::FAILED, message)
}

/// A nüün that answers what a test tells it, and keeps what it was asked.
#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::sync::{Arc, Mutex};

    type Answer = std::result::Result<Value, Problem>;
    type Reply = dyn Fn(&str, &Value) -> Answer + Send + Sync;

    #[derive(Clone)]
    pub struct FakeNuun {
        info: Value,
        reply: Arc<Reply>,
        pub asked: Arc<Mutex<Vec<(String, Value)>>>,
    }

    impl FakeNuun {
        pub fn new(reply: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static) -> Self {
            Self {
                info: json!({
                    "contract": "nu9ve-engine/1", "protocol": PROTOCOL, "version": "9.1",
                    "ported": ["projects", "captures", "retitle_capture"], "native": [],
                }),
                reply: Arc::new(reply),
                asked: Arc::default(),
            }
        }

        pub fn with_info(mut self, info: Value) -> Self {
            self.info = info;
            self
        }

        pub fn methods(&self) -> Vec<String> {
            let asked = self.asked.lock().unwrap();
            asked.iter().map(|(method, _)| method.clone()).collect()
        }
    }

    impl Nuun for FakeNuun {
        fn open(&self) -> std::result::Result<Box<dyn Conversation>, Problem> {
            Ok(Box::new(self.clone()))
        }
    }

    impl Conversation for FakeNuun {
        fn info(&self) -> &Value {
            &self.info
        }

        fn ask(&mut self, method: &str, params: Value, _: Duration) -> Answer {
            let answer = (self.reply)(method, &params);
            self.asked.lock().unwrap().push((method.to_owned(), params));
            answer
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeNuun;
    use super::*;

    #[test]
    fn it_can_change_a_project_only_if_everyone_can() {
        let report = |available: bool, names: Value| {
            FakeNuun::new(move |_, _| {
                Ok(json!({
                    "stalker": {"available": available, "capabilities": names},
                    "clipper": {"available": false},
                }))
            })
        };
        let mut whole = report(true, json!([retitle::CAPABILITY]));
        assert_eq!(
            capabilities(&mut whole),
            Capabilities {
                version: Some("9.1".to_owned()),
                can_retitle: true
            }
        );
        assert!(!capabilities(&mut report(false, json!([retitle::CAPABILITY]))).can_retitle);
        assert!(!capabilities(&mut report(true, json!(["otra"]))).can_retitle);

        // Without the method nobody is asked.
        let mut old = report(true, json!([retitle::CAPABILITY]))
            .with_info(json!({"ported": ["projects"], "native": []}));
        assert_eq!(capabilities(&mut old), Capabilities::default());
        assert!(old.methods().is_empty());
    }

    #[test]
    fn projects_are_names_or_an_error() {
        let mut nuun = FakeNuun::new(|_, _| {
            Ok(json!([{"project": "La fábula", "sessions": 2}, {"project": "Demo"}]))
        });
        assert_eq!(
            projects(&mut nuun, PROJECTS_LIMIT).unwrap(),
            ["La fábula", "Demo"]
        );
        for wrong in [json!({}), json!([{"name": "x"}]), Value::Null] {
            let mut nuun = FakeNuun::new(move |_, _| Ok(wrong.clone()));
            assert_eq!(
                projects(&mut nuun, PROJECTS_LIMIT).unwrap_err().code,
                code::FAILED
            );
        }
        let mut nuun =
            FakeNuun::new(|_, _| Err(Problem::Refused(Error::new("catalog_locked", "En uso"))));
        let error = projects(&mut nuun, PROJECTS_LIMIT).unwrap_err();
        assert_eq!(error.code, "catalog_locked");
        assert_eq!(error.message, "nüün: En uso.");
    }
}
