//! The scene and its cameras (`docs/windows-engine-api.md` §5.5 and §5.8), after `SceneController.swift`.
//!
//! What it is made of is here: the scenes of `scenes.json`, which one is on, its PiP and what goes out in the state.
//! What it looks like is on a [`Stage`], which has the window, the cameras and the graphics card. Without
//! [`start`] there is none: a scene can still be chosen and edited, but nothing opens.
//!
//! **Order of the locks:** the scene, the settings, the state. No order of the stage that waits for an answer goes
//! with the scene locked, since the stage tells what happens through [`Ear`], which locks it.

mod layer;
mod memory;
mod stage;

use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::params::Params;
use crate::state::State;
use crate::timer::Timer;
use crate::{lights, lock, recording};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use memory::Memory;
use serde_json::{Value, json};
use stalker_scene::{
    Role, SceneChange, SceneDocument, SceneEvent, SceneOutcome, ScenePreset, SceneSourceRef,
    SceneState, SceneStore, Source, Transition,
};
use stalker_session::Error;
use stalker_suite::Paths;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

pub use stage::{
    CameraAccess, CameraInfo, Jpeg, Listener, OpenStage, Placement, Program, Stage, Status,
};

pub const METHODS: &[&str] = &[
    "scene_select",
    "scene_pip_toggle",
    "scene_pip_corner_next",
    "scene_window",
    "scene_cameras",
    "scene_camera_set",
    "scene_layer_edit",
    "scene_preview",
    "scene_reload",
    "scene_open_file",
    "scene_open_backgrounds",
];

/// The setting with the camera of the scenes that do not name one.
pub(crate) const DEFAULT_CAMERA: &str = "default_camera";
/// The folder of the pictures a scene can name, next to `scenes.json`.
const BACKGROUNDS: &str = "backgrounds";

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    let change = |change: SceneChange| -> Answer<()> {
        let source = recording::source(params)?;
        engine.change_scene(&change, source, params.optional_text("control")?)
    };
    match method {
        "scene_select" => change(SceneChange::Select(params.text("id")?.to_owned()))?,
        "scene_pip_toggle" => change(SceneChange::TogglePip)?,
        "scene_pip_corner_next" => change(SceneChange::NextCorner)?,
        "scene_window" => engine.open_scene_window(params.flag("open")?)?,
        "scene_cameras" => return engine.scene_cameras(),
        "scene_camera_set" => {
            let id = match params.required("id")? {
                Value::Null => Value::Null,
                Value::String(id) if id.is_empty() => Value::Null,
                Value::String(id) => Value::from(id.as_str()),
                _ => return Err(Failure::invalid("id tiene que ser texto o null.")),
            };
            return engine.set_setting(DEFAULT_CAMERA, &id);
        }
        "scene_layer_edit" => engine.edit_scene_layer(&layer::Edit::read(params)?)?,
        "scene_preview" => return engine.scene_preview(),
        "scene_reload" => engine.reload_scenes(),
        "scene_open_file" => return engine.scenes_file(),
        "scene_open_backgrounds" => return engine.backgrounds_folder(),
        _ => return Err(crate::dispatch::unknown(method)),
    }
    engine.done()
}

pub(crate) struct Scenes {
    store: SceneStore,
    memory_file: PathBuf,
    backgrounds: PathBuf,
    now: Mutex<Now>,
    stage: Mutex<Option<Arc<dyn Stage>>>,
    /// Held while the window opens or closes, so that the last one who asks is the one that stays.
    window_turn: Mutex<()>,
    /// Held while the files are written, so the last change is the one that stays.
    writing: Mutex<()>,
    pub(crate) save_timer: Timer,
}

struct Now {
    document: SceneDocument,
    state: SceneState,
    memory: Memory,
    /// `scenes.json` cannot be used. The scenes are the ones of the factory, and are not edited.
    file_problem: Option<String>,
    /// The last edit could not be written.
    edit_problem: Option<String>,
    /// There is no stage, and this is why.
    stage_problem: Option<String>,
    is_document_unsaved: bool,
    is_memory_unsaved: bool,
    is_open: bool,
    status: Status,
    /// `None` until Windows says which there are.
    cameras: Option<Vec<CameraInfo>>,
}

impl Scenes {
    pub fn new(paths: &Paths) -> Self {
        let store = SceneStore::new(&paths.support);
        let memory_file = paths.support.join(memory::FILE_NAME);
        let memory = Memory::read(&memory_file);
        let loaded = store.load();
        let document = loaded.document().clone();
        let state = memory
            .state
            .clone()
            .unwrap_or_else(|| SceneState::new(""))
            .resolved(&document);
        Self {
            memory_file,
            backgrounds: paths.support.join(BACKGROUNDS),
            now: Mutex::new(Now {
                file_problem: loaded.problem().map(unreadable),
                document,
                state,
                memory,
                edit_problem: None,
                stage_problem: None,
                is_document_unsaved: false,
                is_memory_unsaved: false,
                is_open: false,
                status: Status::default(),
                cameras: None,
            }),
            store,
            stage: Mutex::default(),
            window_turn: Mutex::default(),
            writing: Mutex::default(),
            save_timer: Timer::default(),
        }
    }

    /// `scene` of §5.1, before anyone starts it.
    pub fn at_rest(&self, default_camera: Option<&str>) -> Value {
        lock(&self.now).view(default_camera)
    }

    fn stage(&self) -> Option<Arc<dyn Stage>> {
        lock(&self.stage).clone()
    }
}

fn unreadable(why: &str) -> String {
    let why = why.trim_end_matches('.');
    format!("scenes.json no se pudo leer ({why}); se usan las escenas de fábrica.")
}

impl Now {
    fn active(&self) -> Option<&ScenePreset> {
        self.document
            .scene(&self.state.scene)
            .or_else(|| self.document.scenes.first())
    }

    fn view(&self, default_camera: Option<&str>) -> Value {
        let scenes: Vec<Value> = self
            .document
            .scenes
            .iter()
            .map(|scene| json!({"id": scene.id, "name": scene.name, "summary": summary(scene)}))
            .collect();
        let pip = self.active().and_then(ScenePreset::pip);
        let corner = self.state.corner(&self.document);
        let problems: Vec<&String> = [&self.file_problem, &self.edit_problem, &self.stage_problem]
            .into_iter()
            .flatten()
            .chain(&self.status.problems)
            .collect();
        json!({
            "id": self.state.scene,
            "scenes": scenes,
            "window_open": self.is_open,
            "pip": pip.map(|_| self.state.pip_visible),
            "corner": corner.map_or("bottomRight", |corner| corner.as_str()),
            "camera_on": self.status.is_camera_on,
            "camera": default_camera.map(|id| self.camera(id)),
            "layer": layer::view(&self.document, &self.state.scene),
            "mirror": layer::mirror(&self.document),
            // With a scenes.json that cannot be read nothing is written over it.
            "can_edit": self.file_problem.is_none(),
            "problems": problems,
        })
    }

    /// The camera that was chosen, connected or not.
    fn camera(&self, id: &str) -> Value {
        let found = self
            .cameras
            .iter()
            .flatten()
            .find(|camera| camera.id.eq_ignore_ascii_case(id));
        let name = found
            .map(|camera| camera.name.as_str())
            .or_else(|| self.memory.camera_name(id));
        json!({
            "id": id,
            "name": name.unwrap_or("Elegida"),
            "missing": self.cameras.is_some() && found.is_none(),
        })
    }
}

/// Its layers in one line, as `ScenesSettings.summary` of the Mac.
fn summary(scene: &ScenePreset) -> String {
    let layers: Vec<String> = scene
        .layers
        .iter()
        .map(|layer| {
            let name = match layer.source {
                SceneSourceRef::Screen { .. } => "pantalla",
                SceneSourceRef::Camera { .. } => "cámara",
                SceneSourceRef::Background { .. } => "fondo",
            };
            if layer.role == Some(Role::Pip) {
                format!("{name} (PiP)")
            } else {
                name.to_owned()
            }
        })
        .collect();
    let mut summary = layers.join(" + ");
    if scene.transition.kind == Transition::Fade {
        summary.push_str(" · fundido");
    }
    if let Some(lights) = &scene.lights {
        summary.push_str(" · luces: ");
        summary.push_str(&lights.look);
    }
    summary
}

/// Opens the stage of Windows. It stays at rest until somebody looks at it.
pub fn start_with_windows(engine: &Arc<Engine>) {
    let backgrounds = engine.scene.backgrounds.clone();
    let open: OpenStage = Box::new(move |listener| {
        let stage = stalker_stage::Stage::start(backgrounds, listener)?;
        Ok(Arc::new(stage) as Arc<dyn Stage>)
    });
    start(engine, open);
}

/// Once per engine. If it cannot open, that is one more problem of the scene, and the rest of Stalker goes on.
pub fn start(engine: &Arc<Engine>, open: OpenStage) {
    if engine.scene.stage().is_some() {
        return;
    }
    let ear = Arc::new(Ear(Arc::downgrade(engine)));
    match open(ear) {
        Ok(stage) => *lock(&engine.scene.stage) = Some(stage),
        Err(error) => lock(&engine.scene.now).stage_problem = Some(error.message),
    }
    engine.show_scene(None);
}

/// Turns the cameras off and closes the window, and then writes what was pending.
pub(crate) fn stop(engine: &Arc<Engine>) {
    let stage = lock(&engine.scene.stage).take();
    if let Some(stage) = stage {
        stage.stop();
    }
    engine.scene.save_timer.cancel();
    engine.save_scene();
}

/// Hears the stage, from its thread.
struct Ear(Weak<Engine>);

impl Ear {
    fn change(&self, change: impl FnOnce(&mut Now)) {
        if let Some(engine) = self.0.upgrade() {
            let mut now = lock(&engine.scene.now);
            change(&mut now);
            engine.publish_scene(&now);
            if now.is_memory_unsaved {
                engine.scene.save_timer.after(engine.timing.save);
            }
        }
    }
}

impl Listener for Ear {
    fn status(&self, status: Status) {
        self.change(|now| now.status = status);
    }

    fn cameras(&self, cameras: Vec<CameraInfo>) {
        let chosen = self.0.upgrade().and_then(|engine| engine.default_camera());
        self.change(|now| {
            now.cameras = Some(cameras);
            now.remember_camera(chosen.as_deref());
        });
    }

    fn placed(&self, place: Placement) {
        self.change(|now| {
            now.memory.keep_place(place);
            now.is_memory_unsaved = true;
        });
    }

    fn closed(&self) {
        self.change(|now| now.is_open = false);
    }
}

impl Now {
    /// So that its name is still known when it is not there.
    fn remember_camera(&mut self, chosen: Option<&str>) {
        let Some(id) = chosen else { return };
        let found = self
            .cameras
            .iter()
            .flatten()
            .find(|camera| camera.id.eq_ignore_ascii_case(id));
        if let Some(camera) = found
            && self.memory.keep_camera(camera)
        {
            self.is_memory_unsaved = true;
        }
    }
}

impl Engine {
    fn default_camera(&self) -> Option<String> {
        lock(&self.settings).default_camera().map(str::to_owned)
    }

    /// Puts the scene in the state. Who calls has it locked, so two changes go out in their order.
    fn publish_scene(&self, now: &Now) {
        let view = now.view(self.default_camera().as_deref());
        self.shared.try_update(|state| {
            (state.scene != view).then(|| {
                state.scene = view;
            })
        });
    }

    /// Gives the scene to the stage and to the state, as it is now.
    fn show_scene(&self, fade: Option<Duration>) {
        let now = lock(&self.scene.now);
        self.show_locked_scene(&now, fade);
    }

    fn show_locked_scene(&self, now: &Now, fade: Option<Duration>) {
        let camera = self.default_camera();
        let program = stage::program(&now.document, &now.state, camera.as_deref());
        if let (Some(stage), Some(program)) = (self.scene.stage(), program) {
            stage.show(program, fade);
        }
        self.publish_scene(now);
    }

    /// A stage that is not there: the engine closes, or it could not open.
    fn stage(&self) -> Answer<Arc<dyn Stage>> {
        self.scene.stage().ok_or_else(|| {
            if self.shared.read(|state: &State| state.is_closing) {
                return Failure::new(code::CLOSING, "Stalker se está cerrando.");
            }
            let problem = lock(&self.scene.now).stage_problem.clone();
            problem.map_or_else(
                || Failure::not_available("La ventana de escena"),
                |problem| Failure::new(code::INTERNAL, problem),
            )
        })
    }

    fn change_scene(
        self: &Arc<Self>,
        change: &SceneChange,
        source: Source,
        control: Option<&str>,
    ) -> Answer<()> {
        let (outcome, look) = {
            let mut now = lock(&self.scene.now);
            if let SceneChange::Select(id) = change
                && now.document.scene(id).is_none()
            {
                return Err(Failure::new(code::NOT_FOUND, "Esa escena ya no está."));
            }
            let Now {
                document, state, ..
            } = &mut *now;
            // The same scene again, or a scene without PiP: there is nothing to do nor to write.
            let Some(outcome) = state.apply(change, document) else {
                return Ok(());
            };
            let (mut fade, mut look) = (None, None);
            if let SceneOutcome::Scene { id, transition } = &outcome {
                fade = Some(Duration::from_secs_f64(transition.seconds()))
                    .filter(|fade| !fade.is_zero());
                let lights = document.scene(id).and_then(|scene| scene.lights.as_ref());
                look = lights.map(|lights| lights.argument());
            }
            now.memory.state = Some(now.state.clone());
            now.is_memory_unsaved = true;
            self.show_locked_scene(&now, fade);
            (outcome, look)
        };
        self.scene.save_timer.after(self.timing.save);
        self.log_scene(|t| SceneEvent::scene(&outcome, t, source, control));
        if let (Some(look), Some(action)) = (look, lights::find("select_look")) {
            // A scene with lights works the same without them. It writes its own line if there are.
            let _ = self.run_lights(action, Some(&look), source, control);
        }
        Ok(())
    }

    fn open_scene_window(&self, is_open: bool) -> Answer<()> {
        let _turn = lock(&self.scene.window_turn);
        if !is_open {
            // Without a stage it is closed already.
            if let Some(stage) = self.scene.stage() {
                stage.close_window();
                self.mark_scene_window(false);
            }
            return Ok(());
        }
        let stage = self.stage()?;
        let place = lock(&self.scene.now).memory.place();
        // Said before: whoever closes it at once is heard after.
        self.mark_scene_window(true);
        if let Err(error) = stage.open_window(place) {
            self.mark_scene_window(false);
            return Err(error.into());
        }
        Ok(())
    }

    fn mark_scene_window(&self, is_open: bool) {
        let mut now = lock(&self.scene.now);
        now.is_open = is_open;
        self.publish_scene(&now);
    }

    fn scene_cameras(&self) -> Answer {
        let stage = self.stage()?;
        let cameras: Vec<Value> = stage
            .cameras()?
            .into_iter()
            .map(|camera| json!({"id": camera.id, "name": camera.name}))
            .collect();
        let access = match stage.access() {
            CameraAccess::Allowed => "allowed",
            CameraAccess::Denied => "denied",
            CameraAccess::Unknown => "unknown",
        };
        Ok(json!({"cameras": cameras, "selected": self.default_camera(), "access": access}))
    }

    /// The setting changed, here or with `settings_set`. Who calls has nothing locked.
    pub(crate) fn follow_default_camera(&self) {
        let chosen = self.default_camera();
        let mut now = lock(&self.scene.now);
        now.remember_camera(chosen.as_deref());
        if now.is_memory_unsaved {
            self.scene.save_timer.after(self.timing.save);
        }
        self.show_locked_scene(&now, None);
    }

    fn edit_scene_layer(&self, edit: &layer::Edit) -> Answer<()> {
        let mut now = lock(&self.scene.now);
        if let Some(problem) = &now.file_problem {
            // The factory scenes must not replace a file that the person can still fix.
            return Err(Failure::new(
                stalker_scene::code::INVALID_SCENES,
                problem.clone(),
            ));
        }
        let aspect = now.active().map_or(16.0 / 9.0, layer::aspect);
        let mut edited = now.document.clone();
        edit.apply(&mut edited, aspect);
        if edited == now.document {
            return Ok(());
        }
        edited.validate().map_err(Error::from)?;
        now.document = edited;
        now.is_document_unsaved = true;
        self.scene.save_timer.after(self.timing.save);
        // It is seen at once, and written when the slider rests.
        self.show_locked_scene(&now, None);
        Ok(())
    }

    /// Writes what changed. Also what the timer runs.
    pub(crate) fn save_scene(&self) {
        let _writing = lock(&self.scene.writing);
        let (document, memory) = {
            let mut now = lock(&self.scene.now);
            let document =
                std::mem::take(&mut now.is_document_unsaved).then(|| now.document.clone());
            let memory = std::mem::take(&mut now.is_memory_unsaved).then(|| now.memory.clone());
            (document, memory)
        };
        if let Some(memory) = memory {
            memory.write(&self.scene.memory_file);
        }
        if let Some(document) = document {
            let problem = self.scene.store.save(&document).err();
            let mut now = lock(&self.scene.now);
            now.edit_problem =
                problem.map(|error| format!("No se pudo guardar scenes.json: {}", error.message));
            self.publish_scene(&now);
        }
    }

    fn scene_preview(&self) -> Answer {
        let picture = self.stage()?.preview()?;
        Ok(json!({
            "jpeg_base64": STANDARD.encode(&picture.bytes),
            "width": picture.width,
            "height": picture.height,
        }))
    }

    /// Reads `scenes.json` again, after the person edits it. An edit of the interface that was not written yet gives
    /// way to the file.
    fn reload_scenes(&self) {
        let _writing = lock(&self.scene.writing);
        let loaded = self.scene.store.load();
        let mut now = lock(&self.scene.now);
        now.document = loaded.document().clone();
        now.file_problem = loaded.problem().map(unreadable);
        now.edit_problem = None;
        now.is_document_unsaved = false;
        now.state = now.state.resolved(&now.document);
        self.show_locked_scene(&now, None);
    }

    fn scenes_file(&self) -> Answer {
        self.save_scene();
        self.scene.store.write_defaults_if_missing()?;
        Ok(json!({"path": self.scene.store.path().to_string_lossy()}))
    }

    fn backgrounds_folder(&self) -> Answer {
        let folder = &self.scene.backgrounds;
        std::fs::create_dir_all(folder).map_err(|error| {
            Failure::new(
                code::FOLDER_UNAVAILABLE,
                format!("No se pudo crear la carpeta de los fondos: {error}."),
            )
        })?;
        Ok(json!({"path": folder.to_string_lossy()}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_scene::SceneTransition;
    use stalker_scene::{SceneLayer, SceneLights};

    #[test]
    fn a_scene_is_told_by_its_layers() {
        let layer = SceneLayer::new;
        let mut pip = layer(SceneSourceRef::Camera { unique_id: None });
        pip.role = Some(Role::Pip);
        let mut scene = ScenePreset::new(
            "a",
            "A",
            vec![layer(SceneSourceRef::Screen { display: None }), pip],
        );
        assert_eq!(summary(&scene), "pantalla + cámara (PiP)");
        scene.layers[0] = layer(SceneSourceRef::Background {
            id: "black".to_owned(),
        });
        scene.transition = SceneTransition::fade(300);
        scene.lights = Some(SceneLights {
            look: "relax".to_owned(),
            transition: Some("slow".to_owned()),
        });
        assert_eq!(
            summary(&scene),
            "fondo + cámara (PiP) · fundido · luces: relax"
        );
    }

    #[test]
    fn a_chosen_camera_is_missing_only_once_it_was_looked_for() {
        let folder = tempfile::tempdir().unwrap();
        let store = SceneStore::new(folder.path());
        let mut now = Now {
            document: store.load().document().clone(),
            state: SceneState::new("pantalla"),
            memory: Memory::default(),
            file_problem: None,
            edit_problem: None,
            stage_problem: None,
            is_document_unsaved: false,
            is_memory_unsaved: false,
            is_open: false,
            status: Status::default(),
            cameras: None,
        };
        assert_eq!(now.view(None)["camera"], Value::Null);
        let unknown = json!({"id": "uno", "name": "Elegida", "missing": false});
        assert_eq!(now.view(Some("uno"))["camera"], unknown);
        now.cameras = Some(vec![CameraInfo {
            id: "UNO".to_owned(),
            name: "HD Webcam".to_owned(),
        }]);
        now.remember_camera(Some("uno"));
        assert!(now.is_memory_unsaved);
        now.cameras = Some(Vec::new());
        let gone = json!({"id": "uno", "name": "HD Webcam", "missing": true});
        assert_eq!(now.view(Some("uno"))["camera"], gone);
    }
}
