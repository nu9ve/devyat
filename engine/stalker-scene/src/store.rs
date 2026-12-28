use crate::{
    Role, SceneDocument, SceneLayer, ScenePreset, SceneRect, SceneSourceRef, SceneTransition, code,
};
use nu9ve_fs::SyncMode;
use stalker_session::{Error, Result};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// Stalker's scenes, next to its presets. A missing file is the default set; one that cannot be read, or from a
/// later version, is kept as it is and never rewritten.
#[derive(Clone, Debug)]
pub struct SceneStore {
    path: PathBuf,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Loaded {
    Scenes(SceneDocument),
    /// The file exists but cannot be used: the defaults run and the file stays untouched. The text says why.
    Unusable(SceneDocument, String),
}

impl Loaded {
    pub fn document(&self) -> &SceneDocument {
        match self {
            Self::Scenes(document) | Self::Unusable(document, _) => document,
        }
    }

    pub fn problem(&self) -> Option<&str> {
        match self {
            Self::Scenes(_) => None,
            Self::Unusable(_, problem) => Some(problem),
        }
    }
}

impl SceneStore {
    pub const FILE_NAME: &'static str = "scenes.json";

    /// The store in Stalker's data folder.
    pub fn new(folder: &Path) -> Self {
        Self {
            path: folder.join(Self::FILE_NAME),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn load(&self) -> Loaded {
        let problem = match fs::read(&self.path) {
            Ok(bytes) => match SceneDocument::decode(&bytes) {
                Ok(document) => return Loaded::Scenes(document),
                Err(problem) => problem.to_string(),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                return Loaded::Scenes(Self::defaults());
            }
            Err(error) => format!("No se pudo leer {}: {error}.", Self::FILE_NAME),
        };
        Loaded::Unusable(Self::defaults(), problem)
    }

    /// Writes the defaults once, so the person has a file to edit, and says whether it did. Never over an
    /// existing file.
    pub fn write_defaults_if_missing(&self) -> Result<bool> {
        match fs::symlink_metadata(&self.path) {
            Ok(_) => Ok(false),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                self.replace(&Self::defaults())?;
                Ok(true)
            }
            Err(error) => Err(storage("leer", &error)),
        }
    }

    /// Writes the scenes edited in Settings. A file that cannot be read is not replaced.
    pub fn save(&self, document: &SceneDocument) -> Result<()> {
        document.validate()?;
        if let Loaded::Unusable(_, problem) = self.load() {
            return Err(Error::new(
                code::INVALID_SCENES,
                format!("Las escenas no se guardaron para no perder el archivo. {problem}"),
            ));
        }
        self.replace(document)
    }

    fn replace(&self, document: &SceneDocument) -> Result<()> {
        nu9ve_fs::atomic_write_with(&self.path, &document.encode(), SyncMode::Plain)
            .map_err(|error| storage("escribir", &io::Error::from(error)))
    }

    /// Screen alone, screen with the default camera as PiP, and the camera alone.
    pub fn defaults() -> SceneDocument {
        let screen = || SceneLayer::new(SceneSourceRef::Screen { display: None });
        let camera = || SceneLayer {
            mirror: true,
            ..SceneLayer::new(SceneSourceRef::Camera { unique_id: None })
        };
        let pip = SceneLayer {
            rect: SceneRect::new(0.72, 0.70, 0.25, 0.25),
            role: Some(Role::Pip),
            radius: 0.08,
            ..camera()
        };
        let black = SceneLayer::new(SceneSourceRef::Background {
            id: "black".to_owned(),
        });
        let faded = |id: &str, name: &str, layers| ScenePreset {
            transition: SceneTransition::fade(250),
            ..ScenePreset::new(id, name, layers)
        };
        SceneDocument::new(vec![
            ScenePreset::new("pantalla", "Pantalla", vec![screen()]),
            faded("pantalla-pip", "Pantalla + PiP", vec![screen(), pip]),
            faded("camara", "Cámara", vec![black, camera()]),
        ])
    }
}

fn storage(action: &str, error: &io::Error) -> Error {
    Error::new(
        stalker_session::code::STORAGE,
        format!("No se pudo {action} {}: {error}.", SceneStore::FILE_NAME),
    )
}
