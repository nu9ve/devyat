//! The language a note is heard in: `speech.language` of nu9ve-settings-v1. Stalker runs without a person's
//! profile, so its layers are `apps/stalker.json` and `machine.json`, and then the catalog's default.

use super::{APP, code};
use nu9ve_settings::{Layer, WriteError};
use serde_json::{Map, Value};
use stalker_session::{Error, Result};
use std::path::PathBuf;

const KEY: &str = "speech.language";
const DEFAULT: &str = "es";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SpeechLanguage {
    root: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedLanguage {
    /// A BCP 47 tag, or `auto`.
    pub value: String,
    pub layer: Layer,
    /// What is wrong in the files read, to show.
    pub problems: Vec<String>,
}

impl ResolvedLanguage {
    /// Set for Stalker itself, and not inherited.
    pub fn is_own(&self) -> bool {
        matches!(self.layer, Layer::App | Layer::ProfileApp)
    }
}

impl SpeechLanguage {
    /// `root` is [`crate::paths::SuitePaths::settings`].
    pub fn new(root: Option<PathBuf>) -> Self {
        Self { root }
    }

    pub fn resolve(&self) -> ResolvedLanguage {
        let read = self
            .root
            .as_deref()
            .map(|root| nu9ve_settings::read_layers(root, APP, None))
            .unwrap_or_default();
        let mut problems = Vec::new();
        for (_, path, layer) in &read {
            let name = crate::files::name(path);
            problems.extend(layer.problem.map(|problem| format!("{name}: {problem}")));
            problems.extend(
                layer
                    .problems
                    .iter()
                    .filter(|entry| entry.key == KEY)
                    .map(|entry| format!("{name} · {KEY}: {}", entry.problem)),
            );
        }
        let layers: Vec<_> = read
            .iter()
            .map(|(layer, _, read)| (*layer, &read.entries))
            .collect();
        let resolved = nu9ve_settings::resolve(&layers, KEY, &[])
            .and_then(|found| Some((found.layer, found.value.as_str()?.to_owned())));
        let (layer, value) = resolved.unwrap_or_else(|| (Layer::Default, DEFAULT.into()));
        ResolvedLanguage {
            value,
            layer,
            problems,
        }
    }

    /// Sets Stalker's own value; `None` goes back to what it inherits. A file that does not read is not
    /// overwritten.
    pub fn set(&self, value: Option<&str>) -> Result<()> {
        let root = self.root.as_deref();
        let file = nu9ve_settings::layer_file(Layer::App, APP, None);
        let (Some(root), Some(file)) = (root, file) else {
            return Err(Error::new(
                code::WRITE_FAILED,
                "No hay carpeta de ajustes de la suite (NU9VE_SETTINGS_DIR no es absoluta).",
            ));
        };
        let changes = Map::from_iter([(KEY.to_owned(), Value::from(value))]);
        nu9ve_settings::write(root, &file, &changes).map_err(|error| match error {
            WriteError::Entry { .. } => Error::new(
                code::INVALID_LANGUAGE,
                "Ese idioma no es una etiqueta BCP 47 (es, en, pt-BR) ni «auto».",
            ),
            error => Error::new(
                code::WRITE_FAILED,
                format!("No se pudo guardar el idioma de las notas: {error}."),
            ),
        })
    }
}

/// Where a value comes from, as Settings says it.
pub fn origin(layer: Layer) -> &'static str {
    match layer {
        Layer::App | Layer::ProfileApp => "de Stalker",
        Layer::Profile => "del perfil",
        Layer::Machine => "de esta computadora",
        Layer::Default => "de la suite",
        Layer::Clip | Layer::Project => "del proyecto",
    }
}
