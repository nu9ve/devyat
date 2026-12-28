//! The connection with nüün, with one that answers what each test says.
#![cfg(windows)]

mod common;

use common::{Rig, lock};
use serde_json::{Value, json};
use stalker_engine::app::Engine;
use stalker_session::{Error, SessionManifest};
use stalker_suite::nuun::{Conversation, Nuun, Problem};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

type Answer = Result<Value, Problem>;
type Reply = dyn Fn(&str, &Value) -> Answer + Send + Sync;

#[derive(Clone)]
struct Fake {
    info: Value,
    reply: Arc<Reply>,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Nuun for Fake {
    fn open(&self) -> Result<Box<dyn Conversation>, Problem> {
        Ok(Box::new(self.clone()))
    }
}

impl Conversation for Fake {
    fn info(&self) -> &Value {
        &self.info
    }

    fn ask(&mut self, method: &str, params: Value, _: Duration) -> Answer {
        lock(&self.asked).push(method.to_owned());
        (self.reply)(method, &params)
    }
}

/// `methods` are the ones it says it has.
fn connect(
    engine: &Engine,
    methods: &[&str],
    reply: impl Fn(&str, &Value) -> Answer + Send + Sync + 'static,
) -> Arc<Mutex<Vec<String>>> {
    let asked = Arc::default();
    engine.use_nuun(Arc::new(Fake {
        info: json!({
            "contract": "nu9ve-engine/1", "protocol": "nuun-media/1", "version": "9.1",
            "ported": methods, "native": [],
        }),
        reply: Arc::new(reply),
        asked: Arc::clone(&asked),
    }));
    asked
}

fn capable(method: &str) -> Value {
    match method {
        "integration_capabilities" => json!({
            "stalker": {"available": true, "capabilities": ["stalker-coordinated-retitle/1"]},
        }),
        "projects" => json!([{"project": "La fábula"}, {"project": "Demo"}]),
        other => panic!("nadie esperaba {other}"),
    }
}

/// The last session, complete, and its manifest.
fn recorded(rig: &Rig) -> (PathBuf, SessionManifest) {
    rig.record();
    rig.stop();
    let path = rig.engine.view()["last_session"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    (path.clone().into(), manifest(Path::new(&path)))
}

fn manifest(folder: &Path) -> SessionManifest {
    let bytes = std::fs::read(folder.join(stalker_session::MANIFEST)).unwrap();
    SessionManifest::from_json(&bytes).unwrap()
}

#[test]
fn without_nuun_everything_else_goes_on() {
    let rig = Rig::new();
    let status = rig.ask("nuun_status", json!({}));
    assert_eq!(status["state"], "not_found");
    assert_eq!(
        (&status["engine"], &status["chosen"]),
        (&Value::Null, &Value::Null)
    );
    assert!(
        status["message"]
            .as_str()
            .unwrap()
            .contains("no está instalada")
    );
    assert_eq!(status["can_retitle"], false);
    assert_eq!(
        status["archive_folder"],
        rig.engine.view()["library"]["output_directory"]
    );
    // They are only suggestions: nobody has to know.
    rig.ask("projects_refresh", json!({}));
    assert_eq!(rig.engine.view()["message"]["error"], Value::Null);
    let folder = json!({"folder": rig.root.path()});
    assert_eq!(rig.refused("archive_review", folder), "nuun_not_found");
}

#[test]
fn its_projects_are_offered_and_it_says_what_it_can_do() {
    let rig = Rig::new();
    let asked = connect(
        &rig.engine,
        &["projects", "retitle_capture"],
        |method, _| Ok(capable(method)),
    );
    recorded(&rig);
    assert_eq!(rig.engine.view()["last_session"]["can_retitle"], false);
    rig.ask("projects_refresh", json!({}));
    let view = rig.engine.view();
    assert_eq!(view["project"]["suggestions"], json!(["La fábula", "Demo"]));
    assert_eq!(view["last_session"]["can_retitle"], true);
    assert_eq!(*lock(&asked), ["integration_capabilities", "projects"]);
    let status = rig.ask("nuun_status", json!({}));
    assert_eq!(
        (&status["state"], &status["version"]),
        (&json!("ready"), &json!("9.1"))
    );
    assert_eq!(status["can_retitle"], true);
}

#[test]
fn a_nuun_that_fails_leaves_the_suggestions_there_were() {
    let rig = Rig::new();
    connect(&rig.engine, &["projects"], |method, _| Ok(capable(method)));
    rig.ask("projects_refresh", json!({}));
    connect(&rig.engine, &["projects"], |_, _| {
        Err(Problem::Refused(Error::new("catalog_locked", "En uso")))
    });
    rig.ask("projects_refresh", json!({}));
    let suggestions = rig.engine.view()["project"]["suggestions"].clone();
    assert_eq!(suggestions, json!(["La fábula", "Demo"]));
}

#[test]
fn another_engine_is_kept_with_the_library() {
    let rig = Rig::new();
    assert_eq!(
        rig.refused("nuun_choose_engine", json!({"path": "nuun-engine.exe"})),
        "invalid_params"
    );
    let program = rig.root.path().join("nuun-engine.exe");
    let choice = json!({"path": program});
    assert_eq!(
        rig.refused("nuun_choose_engine", choice.clone()),
        "not_found"
    );
    // Not a program: it does not start, and that is all.
    std::fs::write(&program, "no").unwrap();
    rig.ask("nuun_choose_engine", choice);
    let status = rig.ask("nuun_status", json!({}));
    assert_eq!(
        (&status["state"], &status["chosen"]),
        (&json!("failed"), &json!(program))
    );
    let rig = rig.again();
    assert_eq!(rig.saved_library()["archiverScript"], json!(program));
    rig.ask("nuun_choose_engine", json!({"path": null}));
    assert_eq!(rig.ask("nuun_status", json!({}))["state"], "not_found");
}

#[test]
fn what_nuun_keeps_a_copy_of_is_shown_and_never_touched() {
    let rig = Rig::new();
    let (path, manifest) = recorded(&rig);
    let is_archived = Arc::new(Mutex::new(true));
    let row = {
        let (path, is_archived) = (path.clone(), Arc::clone(&is_archived));
        let id = manifest.session_id.to_lowercase();
        move || {
            json!({"sessions": [{
                "path": path, "session_id": id, "status": "completed",
                "archived": *lock(&is_archived),
            }]})
        }
    };
    connect(&rig.engine, &["captures"], move |_, _| Ok(row()));

    let library = rig.engine.view()["library"]["output_directory"].clone();
    let review = rig.ask("archive_review", json!({"folder": library}));
    let found = &review["candidates"][0];
    assert_eq!(found["path"], json!(path));
    assert_eq!(found["name"], json!(path.file_name().unwrap().to_str()));
    assert!(review["bytes"].as_u64().unwrap() > 0);
    assert_eq!(found["bytes"], review["bytes"]);

    // The copy went away.
    *lock(&is_archived) = false;
    let review = rig.ask("archive_review", json!({"folder": library}));
    assert_eq!(
        (&review["candidates"], &review["bytes"]),
        (&json!([]), &json!(0))
    );
    // Freeing them is nüün's, with a plan.
    assert_eq!(
        rig.refused("archive_release", json!({"paths": [path]})),
        "unknown_method"
    );
    assert!(path.is_dir());
}

#[test]
fn the_last_session_changes_its_project_through_nuun() {
    let rig = Rig::new();
    let order = json!({"name": "Demo", "country": "MX"});
    assert_eq!(rig.refused("retitle_last", order.clone()), "not_found");
    let (path, _) = recorded(&rig);
    assert_eq!(rig.refused("retitle_last", order.clone()), "nuun_not_found");
    assert_eq!(
        rig.refused("retitle_last", json!({"name": "Demo", "country": ""})),
        "invalid_project"
    );
    // One that does not have it is told before anything is left halfway.
    connect(&rig.engine, &["projects"], |method, _| Ok(capable(method)));
    assert_eq!(rig.refused("retitle_last", order), "retitle_not_supported");
    assert!(!rig.paths.retitle().join("client-intent.json").exists());
    assert_eq!(rig.engine.view()["last_session"]["path"], json!(path));
    assert!(path.is_dir());
}
