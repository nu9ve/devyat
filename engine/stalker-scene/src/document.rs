use crate::fields::{Fields, merge};
use crate::{SceneLayer, SceneSourceRef, Size, Transition, code};
use serde_json::{Map, Value};
use std::collections::HashSet;
use std::fmt;

/// How a scene comes in, and for how long a fade lasts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SceneTransition {
    pub kind: Transition,
    pub ms: i64,
}

impl SceneTransition {
    pub const CUT: Self = Self {
        kind: Transition::Cut,
        ms: 0,
    };

    pub const fn fade(ms: i64) -> Self {
        Self {
            kind: Transition::Fade,
            ms,
        }
    }

    /// 0 for a cut, and 5 at most.
    pub fn seconds(self) -> f64 {
        match self.kind {
            Transition::Cut => 0.0,
            Transition::Fade => self.ms.clamp(0, 5_000) as f64 / 1000.0,
        }
    }
}

/// The look a scene asks for when it is chosen (nu9ve-lights-v1 §4). The app puts it through the suite's agent;
/// a scene with lights works the same without them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SceneLights {
    pub look: String,
    /// `cut`, `fast`, `slow`, another one, or milliseconds as text.
    pub transition: Option<String>,
}

impl SceneLights {
    /// The argument of a look action: `look` or `look/transition`.
    pub fn argument(&self) -> String {
        match &self.transition {
            Some(transition) => format!("{}/{transition}", self.look),
            None => self.look.clone(),
        }
    }

    fn is_valid(&self) -> bool {
        is_id(&self.look) && self.transition.as_deref().is_none_or(is_id)
    }
}

/// One scene: a fixed canvas and its layers, back to front.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePreset {
    pub id: String,
    pub name: String,
    /// `[width, height]` in pixels.
    pub size: Vec<i64>,
    pub layers: Vec<SceneLayer>,
    pub transition: SceneTransition,
    pub lights: Option<SceneLights>,
    /// Fields of the file this version does not know. They are written back.
    pub extra: Map<String, Value>,
}

impl ScenePreset {
    /// 1920 × 1080, with a cut and without lights.
    pub fn new(id: &str, name: &str, layers: Vec<SceneLayer>) -> Self {
        Self {
            id: id.to_owned(),
            name: name.to_owned(),
            size: vec![1920, 1080],
            layers,
            transition: SceneTransition::CUT,
            lights: None,
            extra: Map::new(),
        }
    }

    pub fn canvas(&self) -> Size {
        let side = |index: usize, default: i64| *self.size.get(index).unwrap_or(&default) as f64;
        Size::new(side(0, 1920), side(1, 1080))
    }

    pub fn pip(&self) -> Option<&SceneLayer> {
        self.layers.iter().find(|layer| layer.is_pip())
    }

    pub fn sources(&self) -> HashSet<SceneSourceRef> {
        self.layers
            .iter()
            .map(|layer| layer.source.clone())
            .collect()
    }

    fn read(value: Value, place: &str) -> Result<Self, Problem> {
        let mut fields = Fields::new(value, place)?;
        let id: String = fields.required("id")?;
        let name: String = fields.required("name")?;
        let layers = fields
            .required::<Vec<Value>>("layers")?
            .into_iter()
            .enumerate()
            .map(|(index, layer)| SceneLayer::read(layer, &format!("{place}.layers[{index}]")))
            .collect::<Result<_, _>>()?;
        let mut scene = Self::new(&id, &name, layers);
        scene.size = fields.optional("size")?.unwrap_or(scene.size);
        if let Some(mut transition) = fields.nested("transition")? {
            scene.transition = SceneTransition {
                kind: transition.required("kind")?,
                ms: transition.optional("ms")?.unwrap_or(0),
            };
            fields.keep("transition", transition);
        }
        if let Some(mut lights) = fields.nested("lights")? {
            scene.lights = Some(SceneLights {
                look: lights.required("look")?,
                transition: lights.optional("transition")?,
            });
            fields.keep("lights", lights);
        }
        scene.extra = fields.rest();
        Ok(scene)
    }

    pub fn json(&self) -> Value {
        let mut known = Map::new();
        let mut put = |name: &str, value: Value| {
            known.insert(name.to_owned(), value);
        };
        put("id", Value::from(self.id.as_str()));
        put("name", Value::from(self.name.as_str()));
        put("size", Value::from(self.size.clone()));
        put("layers", self.layers.iter().map(SceneLayer::json).collect());
        put(
            "transition",
            serde_json::json!({"kind": self.transition.kind.as_str(), "ms": self.transition.ms}),
        );
        let mut extra = self.extra.clone();
        match &self.lights {
            Some(lights) => {
                let mut value = serde_json::json!({"look": lights.look});
                if let Some(transition) = &lights.transition {
                    value["transition"] = Value::from(transition.as_str());
                }
                put("lights", value);
            }
            None => {
                extra.remove("lights");
            }
        }
        merge(extra, known)
    }

    fn validate(&self) -> Result<(), Problem> {
        let id = || self.id.clone();
        let check = |valid: bool, problem: fn(String) -> Problem| {
            if valid { Ok(()) } else { Err(problem(id())) }
        };
        check(is_id(&self.id), Problem::BadId)?;
        let has_name = !self.name.trim().is_empty() && self.name.chars().count() <= 64;
        check(has_name, Problem::BadName)?;
        let has_size =
            self.size.len() == 2 && self.size.iter().all(|side| (320..=7680).contains(side));
        check(has_size, Problem::BadSize)?;
        check((1..=16).contains(&self.layers.len()), Problem::NoLayers)?;
        let has_rects = self.layers.iter().all(|layer| layer.rect.is_valid());
        check(has_rects, Problem::BadRect)?;
        let has_values = self.layers.iter().all(SceneLayer::has_valid_values);
        check(has_values, Problem::BadValue)?;
        let pips = self.layers.iter().filter(|layer| layer.is_pip()).count();
        check(pips <= 1, Problem::TwoPips)?;
        let has_lights = self.lights.as_ref().is_none_or(SceneLights::is_valid);
        check(has_lights, Problem::BadLights)
    }
}

/// `scenes.json`: the person's scenes. An unknown version is kept as it is and never rewritten.
#[derive(Clone, Debug, PartialEq)]
pub struct SceneDocument {
    pub schema_version: i64,
    pub scenes: Vec<ScenePreset>,
    /// Fields of the file this version does not know. They are written back.
    pub extra: Map<String, Value>,
}

impl SceneDocument {
    pub const SCHEMA_VERSION: i64 = 1;

    pub fn new(scenes: Vec<ScenePreset>) -> Self {
        Self {
            schema_version: Self::SCHEMA_VERSION,
            scenes,
            extra: Map::new(),
        }
    }

    pub fn scene(&self, id: &str) -> Option<&ScenePreset> {
        self.scenes.iter().find(|scene| scene.id == id)
    }

    /// Reads and validates.
    pub fn decode(bytes: &[u8]) -> Result<Self, Problem> {
        let value: Value = serde_json::from_slice(bytes)
            .map_err(|error| Problem::Unreadable(format!("no es JSON: {error}")))?;
        let mut fields = Fields::new(value, "scenes.json")?;
        // The version first: the rest of a later one may have another shape.
        let version: i64 = fields.required("schemaVersion")?;
        if version != Self::SCHEMA_VERSION {
            return Err(Problem::UnsupportedVersion(version));
        }
        let scenes = fields
            .required::<Vec<Value>>("scenes")?
            .into_iter()
            .enumerate()
            .map(|(index, scene)| ScenePreset::read(scene, &format!("scenes[{index}]")))
            .collect::<Result<_, _>>()?;
        let document = Self {
            schema_version: version,
            scenes,
            extra: fields.rest(),
        };
        document.validate()?;
        Ok(document)
    }

    /// The bytes of `scenes.json`, in the form the Mac writes.
    pub fn encode(&self) -> Vec<u8> {
        let known = Map::from_iter([
            ("schemaVersion".to_owned(), Value::from(self.schema_version)),
            (
                "scenes".to_owned(),
                self.scenes.iter().map(ScenePreset::json).collect(),
            ),
        ]);
        stalker_session::json::pretty(&merge(self.extra.clone(), known))
    }

    pub fn validate(&self) -> Result<(), Problem> {
        if self.schema_version != Self::SCHEMA_VERSION {
            return Err(Problem::UnsupportedVersion(self.schema_version));
        }
        if !(1..=64).contains(&self.scenes.len()) {
            return Err(Problem::Empty);
        }
        let mut seen = HashSet::new();
        for scene in &self.scenes {
            if is_id(&scene.id) && !seen.insert(&scene.id) {
                return Err(Problem::DuplicateId(scene.id.clone()));
            }
            scene.validate()?;
        }
        Ok(())
    }
}

/// Lowercase letters, digits and hyphens, up to 48, starting with a letter or a digit.
fn is_id(text: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit();
    text.len() <= 48
        && text.bytes().next().is_some_and(is_plain)
        && text.bytes().all(|byte| is_plain(byte) || byte == b'-')
}

/// Why a [`SceneDocument`] cannot be used. The text inside is the scene's id.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    UnsupportedVersion(i64),
    /// Not JSON, or a field that is missing or has another type.
    Unreadable(String),
    Empty,
    BadId(String),
    DuplicateId(String),
    BadName(String),
    BadSize(String),
    NoLayers(String),
    BadRect(String),
    BadValue(String),
    TwoPips(String),
    BadLights(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(version) => {
                write!(f, "Versión de escenas {version} no admitida.")
            }
            Self::Unreadable(detail) => write!(f, "No se pudieron leer las escenas: {detail}."),
            Self::Empty => write!(f, "No hay escenas."),
            Self::BadId(id) => write!(
                f,
                "Id de escena inválido: «{id}» (minúsculas, números y guiones)."
            ),
            Self::DuplicateId(id) => write!(f, "Id de escena repetido: {id}."),
            Self::BadName(id) => write!(f, "La escena {id} no tiene nombre."),
            Self::BadSize(id) => write!(f, "Tamaño inválido en {id} (entre 320 y 7680 px)."),
            Self::NoLayers(id) => write!(f, "La escena {id} no tiene capas."),
            Self::BadRect(id) => write!(f, "Un rectángulo de {id} sale de 0…1."),
            Self::BadValue(id) => write!(
                f,
                "Radio, opacidad, borde suave o sombra fuera de rango en {id}."
            ),
            Self::TwoPips(id) => write!(f, "La escena {id} tiene más de una capa pip."),
            Self::BadLights(id) => write!(
                f,
                "El look de {id} no es un id válido (minúsculas, números y guiones)."
            ),
        }
    }
}

impl std::error::Error for Problem {}

impl From<Problem> for stalker_session::Error {
    fn from(problem: Problem) -> Self {
        Self::new(code::INVALID_SCENES, problem.to_string())
    }
}
