//! What the scene remembers and nobody writes by hand: which one was on, where its window was and the name of the
//! camera that was chosen. On the Mac it is in the preferences of the app.

use super::stage::{CameraInfo, Placement};
use nu9ve_fs::SyncMode;
use serde::{Deserialize, Serialize};
use stalker_scene::SceneState;
use std::path::Path;

pub(super) const FILE_NAME: &str = "scene-state.json";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub(super) struct Memory {
    pub state: Option<SceneState>,
    window: Option<Window>,
    camera: Option<Camera>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Window {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Camera {
    id: String,
    name: String,
}

impl Memory {
    /// One that cannot be read is an empty one: nothing in it is the person's work.
    pub fn read(file: &Path) -> Self {
        std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// If it is not written, the next time opens as if it were the first.
    pub fn write(&self, file: &Path) {
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            let _ = nu9ve_fs::atomic_write_with(file, &bytes, SyncMode::Plain);
        }
    }

    pub fn place(&self) -> Option<Placement> {
        self.window.map(|window| Placement {
            x: window.x,
            y: window.y,
            width: window.width,
            height: window.height,
        })
    }

    pub fn keep_place(&mut self, place: Placement) {
        self.window = Some(Window {
            x: place.x,
            y: place.y,
            width: place.width,
            height: place.height,
        });
    }

    /// The name a camera had when it was last seen.
    pub fn camera_name(&self, id: &str) -> Option<&str> {
        self.camera
            .as_ref()
            .filter(|camera| camera.id.eq_ignore_ascii_case(id))
            .map(|camera| camera.name.as_str())
    }

    /// `true` when it did not know it.
    pub fn keep_camera(&mut self, info: &CameraInfo) -> bool {
        let camera = Some(Camera {
            id: info.id.clone(),
            name: info.name.clone(),
        });
        let is_new = self.camera != camera;
        self.camera = camera;
        is_new
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_comes_back_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join(FILE_NAME);
        assert_eq!(Memory::read(&file), Memory::default());
        let place = Placement {
            x: -8,
            y: 40,
            width: 960,
            height: 540,
        };
        let camera = CameraInfo {
            id: "Uno".to_owned(),
            name: "HD Webcam".to_owned(),
        };
        let mut memory = Memory {
            state: Some(SceneState::new("camara")),
            ..Memory::default()
        };
        memory.keep_place(place);
        assert!(memory.keep_camera(&camera));
        assert!(!memory.keep_camera(&camera));
        memory.write(&file);
        let read = Memory::read(&file);
        assert_eq!(read, memory);
        assert_eq!(read.place(), Some(place));
        assert_eq!(read.camera_name("uno"), Some("HD Webcam"));
        assert_eq!(read.camera_name("dos"), None);
        std::fs::write(&file, b"{").unwrap();
        assert_eq!(Memory::read(&file), Memory::default());
    }
}
