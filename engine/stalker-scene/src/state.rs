use crate::{SceneCorner, SceneDocument, SceneLayout, SceneTransition};
use serde::{Deserialize, Serialize};

/// What the scene is at one instant: data, changed only by [`SceneState::apply`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneState {
    /// Id of the active scene.
    pub scene: String,
    /// The PiP layer of the active scene is shown.
    pub pip_visible: bool,
    /// Where the PiP sits; `None` keeps the corner of the scene's layer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pip_corner: Option<SceneCorner>,
}

/// What can change a scene. The app maps its menu, keys and controller onto these.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneChange {
    Select(String),
    TogglePip,
    NextCorner,
}

/// What a change did, for the line of [`crate::SceneEvent::scene`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SceneOutcome {
    Scene {
        id: String,
        transition: SceneTransition,
    },
    Pip {
        visible: bool,
        corner: SceneCorner,
    },
}

impl SceneState {
    pub fn new(scene: &str) -> Self {
        Self {
            scene: scene.to_owned(),
            pip_visible: true,
            pip_corner: None,
        }
    }

    /// Applies a change against the document. `None` when nothing changed: the scene is the same or does not
    /// exist, or it has no PiP.
    pub fn apply(
        &mut self,
        change: &SceneChange,
        document: &SceneDocument,
    ) -> Option<SceneOutcome> {
        match change {
            SceneChange::Select(id) => {
                let target = document.scene(id).filter(|scene| scene.id != self.scene)?;
                self.scene.clone_from(&target.id);
                Some(SceneOutcome::Scene {
                    id: target.id.clone(),
                    transition: target.transition,
                })
            }
            SceneChange::TogglePip => {
                let corner = self.corner(document)?;
                self.pip_visible = !self.pip_visible;
                Some(SceneOutcome::Pip {
                    visible: self.pip_visible,
                    corner,
                })
            }
            SceneChange::NextCorner => {
                let corner = self.corner(document)?.clockwise();
                self.pip_corner = Some(corner);
                self.pip_visible = true;
                Some(SceneOutcome::Pip {
                    visible: true,
                    corner,
                })
            }
        }
    }

    /// Where the PiP of the active scene is; `None` if it has none.
    pub fn corner(&self, document: &SceneDocument) -> Option<SceneCorner> {
        let layer = document.scene(&self.scene)?.pip()?;
        Some(
            self.pip_corner
                .unwrap_or_else(|| SceneLayout::corner_of(layer.rect)),
        )
    }

    /// A state that still fits the document: a scene that was removed falls back to the first.
    pub fn resolved(&self, document: &SceneDocument) -> Self {
        let mut state = self.clone();
        if document.scene(&self.scene).is_none()
            && let Some(first) = document.scenes.first()
        {
            state.scene.clone_from(&first.id);
        }
        state
    }
}
