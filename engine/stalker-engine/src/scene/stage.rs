//! What draws the scene: `stalker-stage` in the app, and an invented one in the tests.

use stalker_scene::{SceneDocument, SceneState};
use stalker_session::Result;
pub use stalker_stage::{CameraAccess, CameraInfo, Jpeg, Listener, Placement, Program, Status};
use std::sync::Arc;
use std::time::Duration;

/// Its calls come from any thread and with nothing locked, but for [`Self::show`], which only leaves an order.
pub trait Stage: Send + Sync {
    /// Puts a scene on stage. It fades over the one there was if the window is open.
    fn show(&self, program: Program, fade: Option<Duration>);

    /// Returns when the window is open, or in front if it already was.
    fn open_window(&self, place: Option<Placement>) -> Result<()>;

    fn close_window(&self);

    /// The scene as it is now. It keeps the camera on for a while.
    fn preview(&self) -> Result<Jpeg>;

    /// The connected cameras, asked for now.
    fn cameras(&self) -> Result<Vec<CameraInfo>>;

    fn access(&self) -> CameraAccess;

    /// Returns with the cameras off and the window closed.
    fn stop(&self);
}

/// Makes the stage, which tells the listener what happens on it.
pub type OpenStage = Box<dyn FnOnce(Arc<dyn Listener>) -> Result<Arc<dyn Stage>>>;

impl Stage for stalker_stage::Stage {
    fn show(&self, program: Program, fade: Option<Duration>) {
        self.show(program, fade);
    }

    fn open_window(&self, place: Option<Placement>) -> Result<()> {
        self.open_window(place)
    }

    fn close_window(&self) {
        self.close_window();
    }

    fn preview(&self) -> Result<Jpeg> {
        self.preview()
    }

    fn cameras(&self) -> Result<Vec<CameraInfo>> {
        self.cameras()
    }

    fn access(&self) -> CameraAccess {
        stalker_stage::access()
    }

    fn stop(&self) {
        self.stop();
    }
}

/// The active scene, or the first when it is gone. `None` for a document without any, which none valid is.
pub(super) fn program(
    document: &SceneDocument,
    state: &SceneState,
    default_camera: Option<&str>,
) -> Option<Program> {
    let scene = document
        .scene(&state.scene)
        .or_else(|| document.scenes.first())?;
    Some(Program {
        scene: scene.clone(),
        state: state.clone(),
        default_camera: default_camera.map(str::to_owned),
    })
}
