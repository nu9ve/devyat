//! The scene of the engine over an invented stage: what it asks of the window and the cameras, what goes out in the
//! state, what it writes and what it leaves in the session.

mod common;

use common::{Rig, eventually, lock, read_json};
use serde_json::{Value, json};
use stalker_engine::scene::{
    CameraAccess, CameraInfo, Jpeg, Listener, Placement, Program, Stage, Status, start,
};
use stalker_scene::{SceneStore, Source};
use stalker_session::{Error, Result};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Default)]
struct FakeStage {
    shown: Mutex<Vec<(Program, Option<Duration>)>>,
    /// The orders of the window and the end, in their order.
    calls: Mutex<Vec<&'static str>>,
    places: Mutex<Vec<Option<Placement>>>,
    connected: Mutex<Vec<CameraInfo>>,
    is_broken: AtomicBool,
}

impl FakeStage {
    fn last(&self) -> (Program, Option<Duration>) {
        lock(&self.shown).last().cloned().expect("no mostró nada")
    }

    fn calls(&self) -> Vec<&'static str> {
        lock(&self.calls).clone()
    }
}

/// The engine keeps the stage it opens, and the test another hand on it.
struct Shared(Arc<FakeStage>);

impl Stage for Shared {
    fn show(&self, program: Program, fade: Option<Duration>) {
        lock(&self.0.shown).push((program, fade));
    }

    fn open_window(&self, place: Option<Placement>) -> Result<()> {
        lock(&self.0.places).push(place);
        if self.0.is_broken.load(SeqCst) {
            return Err(Error::new("scene", "No hay tarjeta gráfica."));
        }
        lock(&self.0.calls).push("open");
        Ok(())
    }

    fn close_window(&self) {
        lock(&self.0.calls).push("close");
    }

    fn preview(&self) -> Result<Jpeg> {
        Ok(Jpeg {
            bytes: vec![0xff, 0xd8],
            width: 640,
            height: 360,
        })
    }

    fn cameras(&self) -> Result<Vec<CameraInfo>> {
        Ok(lock(&self.0.connected).clone())
    }

    fn access(&self) -> CameraAccess {
        CameraAccess::Allowed
    }

    fn stop(&self) {
        lock(&self.0.calls).push("stop");
    }
}

/// An engine with its stage, and the ear the stage speaks to.
fn on_stage(rig: &Rig) -> (Arc<FakeStage>, Arc<dyn Listener>) {
    let stage = Arc::new(FakeStage::default());
    let ear: Arc<Mutex<Option<Arc<dyn Listener>>>> = Arc::default();
    let (shared, heard) = (Shared(Arc::clone(&stage)), Arc::clone(&ear));
    start(
        &rig.engine,
        Box::new(move |listener| {
            *lock(&heard) = Some(listener);
            Ok(Arc::new(shared) as Arc<dyn Stage>)
        }),
    );
    let listener = lock(&ear).take().expect("no se abrió");
    (stage, listener)
}

fn scene(rig: &Rig) -> Value {
    rig.engine.view()["scene"].clone()
}

fn scenes_file(rig: &Rig) -> PathBuf {
    SceneStore::new(&rig.paths.support).path().to_path_buf()
}

fn webcam() -> CameraInfo {
    CameraInfo {
        id: "usb-1".to_owned(),
        name: "HD Webcam".to_owned(),
    }
}

#[test]
fn it_opens_with_the_scenes_of_the_factory() {
    let rig = Rig::new();
    let (stage, _ear) = on_stage(&rig);
    let state = scene(&rig);
    assert_eq!(state["id"], "pantalla");
    assert_eq!(
        state["scenes"],
        json!([
            {"id": "pantalla", "name": "Pantalla", "summary": "pantalla"},
            {
                "id": "pantalla-pip",
                "name": "Pantalla + PiP",
                "summary": "pantalla + cámara (PiP) · fundido",
            },
            {"id": "camara", "name": "Cámara", "summary": "fondo + cámara · fundido"},
        ])
    );
    assert_eq!(state["pip"], Value::Null);
    assert_eq!(state["camera"], Value::Null);
    assert_eq!(state["window_open"], false);
    assert_eq!(state["problems"], json!([]));
    assert_eq!(state["layer"]["mask"], "rounded");
    assert_eq!(state["layer"]["size"], 0.25);
    assert_eq!(stage.last().0.scene.id, "pantalla");
    assert!(stage.calls().is_empty());
    assert!(!scenes_file(&rig).exists());
}

#[test]
fn a_scene_is_chosen_with_its_fade() {
    let rig = Rig::new();
    let (stage, _ear) = on_stage(&rig);
    rig.ask("scene_select", json!({"id": "pantalla-pip"}));
    let (program, fade) = stage.last();
    assert_eq!(program.scene.id, "pantalla-pip");
    assert_eq!(fade, Some(Duration::from_millis(250)));
    assert_eq!(scene(&rig)["id"], "pantalla-pip");
    assert_eq!(scene(&rig)["pip"], true);
    let shows = lock(&stage.shown).len();
    rig.ask("scene_select", json!({"id": "pantalla-pip"}));
    assert_eq!(lock(&stage.shown).len(), shows);
    rig.ask("scene_select", json!({"id": "pantalla"}));
    assert_eq!(stage.last().1, None);
    assert_eq!(
        rig.refused("scene_select", json!({"id": "otra"})),
        "not_found"
    );
    assert_eq!(rig.refused("scene_select", json!({})), "invalid_params");
}

#[test]
fn the_pip_hides_and_goes_around_only_where_there_is_one() {
    let rig = Rig::new();
    let (stage, _ear) = on_stage(&rig);
    let shows = lock(&stage.shown).len();
    rig.ask("scene_pip_toggle", json!({}));
    rig.ask("scene_pip_corner_next", json!({}));
    assert_eq!(lock(&stage.shown).len(), shows);
    rig.ask("scene_select", json!({"id": "pantalla-pip"}));
    rig.ask("scene_pip_toggle", json!({}));
    assert_eq!(scene(&rig)["pip"], false);
    assert!(!stage.last().0.state.pip_visible);
    rig.ask("scene_pip_corner_next", json!({}));
    let state = scene(&rig);
    assert_eq!(state["pip"], true);
    assert_eq!(state["corner"], "bottomLeft");
}

#[test]
fn what_was_chosen_is_there_the_next_time() {
    let rig = Rig::new();
    let (_stage, ear) = on_stage(&rig);
    rig.ask("scene_select", json!({"id": "pantalla-pip"}));
    rig.ask("scene_pip_corner_next", json!({}));
    let place = Placement {
        x: 20,
        y: 30,
        width: 800,
        height: 450,
    };
    ear.placed(place);
    let rig = rig.again();
    let (stage, _ear) = on_stage(&rig);
    let state = scene(&rig);
    assert_eq!(state["id"], "pantalla-pip");
    assert_eq!(state["corner"], "bottomLeft");
    rig.ask("scene_window", json!({"open": true}));
    assert_eq!(*lock(&stage.places), [Some(place)]);
}

#[test]
fn the_window_opens_closes_and_can_be_closed_by_the_person() {
    let rig = Rig::new();
    let (stage, ear) = on_stage(&rig);
    rig.ask("scene_window", json!({"open": true}));
    assert_eq!(scene(&rig)["window_open"], true);
    rig.ask("scene_window", json!({"open": false}));
    assert_eq!(scene(&rig)["window_open"], false);
    rig.ask("scene_window", json!({"open": true}));
    ear.closed();
    assert_eq!(scene(&rig)["window_open"], false);
    assert_eq!(stage.calls(), ["open", "close", "open"]);
    stage.is_broken.store(true, SeqCst);
    assert_eq!(rig.refused("scene_window", json!({"open": true})), "scene");
    assert_eq!(scene(&rig)["window_open"], false);
}

#[test]
fn what_happens_on_stage_goes_to_the_state() {
    let rig = Rig::new();
    let (_stage, ear) = on_stage(&rig);
    ear.status(Status {
        is_camera_on: true,
        problems: vec!["La cámara está ocupada.".to_owned()],
    });
    let state = scene(&rig);
    assert_eq!(state["camera_on"], true);
    assert_eq!(state["problems"], json!(["La cámara está ocupada."]));
    ear.status(Status::default());
    assert_eq!(scene(&rig)["problems"], json!([]));
}

#[test]
fn the_camera_is_the_setting_and_keeps_its_name_when_it_leaves() {
    let rig = Rig::new();
    let (stage, ear) = on_stage(&rig);
    lock(&stage.connected).push(webcam());
    ear.cameras(vec![webcam()]);
    assert_eq!(
        rig.ask("scene_cameras", json!({})),
        json!({
            "cameras": [{"id": "usb-1", "name": "HD Webcam"}],
            "selected": null,
            "access": "allowed",
        })
    );
    rig.ask("scene_camera_set", json!({"id": "usb-1"}));
    let state = rig.engine.view();
    assert_eq!(state["settings"]["default_camera"], "usb-1");
    let connected = json!({"id": "usb-1", "name": "HD Webcam", "missing": false});
    assert_eq!(state["scene"]["camera"], connected);
    assert_eq!(stage.last().0.default_camera.as_deref(), Some("usb-1"));
    ear.cameras(Vec::new());
    let gone = json!({"id": "usb-1", "name": "HD Webcam", "missing": true});
    assert_eq!(scene(&rig)["camera"], gone);
    // The same value from its other method.
    rig.ask(
        "settings_set",
        json!({"key": "default_camera", "value": null}),
    );
    assert_eq!(scene(&rig)["camera"], Value::Null);
    assert_eq!(stage.last().0.default_camera, None);
    assert_eq!(rig.refused("scene_camera_set", json!({})), "invalid_params");
}

#[test]
fn an_edit_is_seen_at_once_and_written_after() {
    let rig = Rig::new();
    let (stage, _ear) = on_stage(&rig);
    rig.ask("scene_select", json!({"id": "pantalla-pip"}));
    rig.ask(
        "scene_layer_edit",
        json!({"mask": "rounded", "radius": 0.2, "size": 0.4, "mirror": false}),
    );
    let layer = scene(&rig)["layer"].clone();
    assert_eq!(layer["radius"], 0.2);
    assert_eq!(layer["size"], 0.4);
    assert_eq!(layer["mirror"], false);
    let pip = stage.last().0.scene.pip().cloned().unwrap();
    assert_eq!((pip.radius, pip.rect.width), (0.2, 0.4));
    let file = scenes_file(&rig);
    eventually("scenes.json", || {
        read_json(&file)["scenes"][1]["layers"][1]["radius"] == 0.2
    });
    assert_eq!(
        rig.refused("scene_layer_edit", json!({"mask": "star"})),
        "invalid_params"
    );
}

#[test]
fn a_file_that_does_not_read_is_told_and_kept() {
    let rig = Rig::new();
    let (stage, _ear) = on_stage(&rig);
    let file = scenes_file(&rig);
    std::fs::write(&file, b"{ roto").unwrap();
    rig.ask("scene_reload", json!({}));
    let problems = scene(&rig)["problems"].clone();
    let problem = problems[0].as_str().unwrap();
    assert!(problem.starts_with("scenes.json no se pudo leer"));
    assert!(problem.ends_with("se usan las escenas de fábrica."));
    assert_eq!(
        rig.refused("scene_layer_edit", json!({"feather": 0.1})),
        "invalid_scenes"
    );
    assert_eq!(std::fs::read(&file).unwrap(), b"{ roto");

    let mut document = SceneStore::defaults();
    document.scenes.remove(0);
    document.scenes[0].name = "Clase".to_owned();
    std::fs::write(&file, document.encode()).unwrap();
    rig.ask("scene_reload", json!({}));
    let state = scene(&rig);
    assert_eq!(state["problems"], json!([]));
    // The one that was on is gone: the first takes its place.
    assert_eq!(state["id"], "pantalla-pip");
    assert_eq!(state["scenes"][0]["name"], "Clase");
    assert_eq!(stage.last().0.scene.name, "Clase");
}

#[test]
fn the_files_are_there_to_be_opened() {
    let rig = Rig::new();
    let file = rig.ask("scene_open_file", json!({}));
    assert_eq!(file["path"], scenes_file(&rig).to_str().unwrap());
    assert_eq!(read_json(&scenes_file(&rig))["scenes"][0]["id"], "pantalla");
    let folder = rig.ask("scene_open_backgrounds", json!({}));
    assert!(PathBuf::from(folder["path"].as_str().unwrap()).is_dir());
}

#[test]
fn the_preview_answers_a_picture() {
    let rig = Rig::new();
    let (_stage, _ear) = on_stage(&rig);
    assert_eq!(
        rig.ask("scene_preview", json!({})),
        json!({"jpeg_base64": "/9g=", "width": 640, "height": 360})
    );
}

#[test]
fn a_session_says_each_change_and_not_what_was_there() {
    let rig = Rig::new();
    let (_stage, _ear) = on_stage(&rig);
    rig.ask("scene_select", json!({"id": "pantalla-pip"}));
    rig.ask("scene_window", json!({"open": true}));
    rig.record();
    let session = rig.fake.session();
    rig.ask("scene_pip_toggle", json!({}));
    rig.ask(
        "scene_select",
        json!({"id": "camara", "source": "midi", "control": "pad-3"}),
    );
    // Nothing changes, and nothing is written.
    rig.ask("scene_select", json!({"id": "camara"}));
    let expected = [("pip", Source::Panel), ("scene", Source::Midi)];
    assert_eq!(
        session.lines(),
        expected.map(|(kind, source)| (kind.to_owned(), source))
    );
    rig.stop();
}

#[test]
fn a_stage_that_does_not_open_is_a_problem_and_nothing_else() {
    let rig = Rig::new();
    start(
        &rig.engine,
        Box::new(|_| Err(Error::new("scene", "No hay tarjeta gráfica."))),
    );
    assert_eq!(scene(&rig)["problems"], json!(["No hay tarjeta gráfica."]));
    rig.ask("scene_select", json!({"id": "camara"}));
    assert_eq!(scene(&rig)["id"], "camara");
    let failure = rig.call("scene_preview", json!({})).unwrap_err();
    assert_eq!(failure.message, "No hay tarjeta gráfica.");
}

#[test]
fn the_end_stops_the_stage_and_writes_what_was_pending() {
    let rig = Rig::new();
    let (stage, _ear) = on_stage(&rig);
    rig.ask("scene_window", json!({"open": true}));
    rig.ask("scene_layer_edit", json!({"shadow": 0.5}));
    rig.engine.shut_down();
    assert_eq!(stage.calls(), ["open", "stop"]);
    let written = read_json(&scenes_file(&rig));
    assert_eq!(written["scenes"][1]["layers"][1]["shadow"], 0.5);
    assert_eq!(rig.refused("scene_preview", json!({})), "closing");
}
