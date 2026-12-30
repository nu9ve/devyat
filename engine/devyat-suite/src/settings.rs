//! `settings.json`: what the person chooses that does not fit in a preset (`docs/windows-engine-api.md` §5.1).
//! On the Mac these live in the app's defaults.
//!
//! A key that is missing, or whose value cannot be, has its default. The keys devyat does not know are kept,
//! and a file that does not read is never replaced.

use crate::router::NoteVocabulary;
use crate::sounds::WhileRecording;
use crate::{files, json};
use devyat_scene::CameraGuide;
use devyat_session::{Error, Result};
use serde_json::{Map, Value};
use std::path::PathBuf;

/// A bigger file is not devyat's.
const MAX_BYTES: u64 = 1 << 20;
const MAX_TOPICS: usize = 256;

/// The `code` of the errors of this module.
pub mod code {
    pub const UNKNOWN_SETTING: &str = "unknown_setting";
    pub const INVALID_SETTING: &str = "invalid_setting";
    /// `settings.json` does not read. It stays as it is, and nothing is saved.
    pub const INVALID_FILE: &str = "invalid_settings";
}

/// The settings that are on or off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    NotesBubble,
    NotesBlur,
    NotesLiveBackground,
    NotesBubbleInVideo,
    NotesSweepInVideo,
    NotesTrim,
    AgentsNotesText,
}

/// The one that both `…InVideo` were. Who had chosen it keeps it in both until they choose again.
const NOTES_IN_VIDEO: &str = "notes_in_video";

impl Flag {
    const ALL: [Self; 7] = [
        Self::NotesBubble,
        Self::NotesBlur,
        Self::NotesLiveBackground,
        Self::NotesBubbleInVideo,
        Self::NotesSweepInVideo,
        Self::NotesTrim,
        Self::AgentsNotesText,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Self::NotesBubble => "notes_bubble",
            Self::NotesBlur => "notes_blur",
            Self::NotesLiveBackground => "notes_live_background",
            Self::NotesBubbleInVideo => "notes_bubble_in_video",
            Self::NotesSweepInVideo => "notes_sweep_in_video",
            Self::NotesTrim => "notes_trim",
            Self::AgentsNotesText => "agents_notes_text",
        }
    }

    /// The key it had.
    fn former_key(self) -> Option<&'static str> {
        matches!(self, Self::NotesBubbleInVideo | Self::NotesSweepInVideo).then_some(NOTES_IN_VIDEO)
    }

    fn default(self) -> bool {
        self != Self::AgentsNotesText
    }
}

/// What is drawn over the screen while it records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Overlay {
    #[default]
    Camera,
    Clock,
    None,
}

impl Overlay {
    pub fn name(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Clock => "clock",
            Self::None => "none",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        [Self::Camera, Self::Clock, Self::None]
            .into_iter()
            .find(|overlay| overlay.name() == name)
    }
}

const OVERLAY: &str = "overlay";
const CAMERA_GUIDE: &str = "camera_guide";
const NOTES_TOPICS: &str = "notes_topics";
const SOUNDS: &str = "sounds_while_recording";
const ON_AIR_LOOK: &str = "on_air_look";
const DEFAULT_CAMERA: &str = "default_camera";

#[derive(Clone, Debug)]
pub struct Settings {
    file: PathBuf,
    stored: Map<String, Value>,
    problem: Option<Error>,
}

impl Settings {
    /// Reads [`crate::paths::Paths::settings`]. It always gives something to work with: see [`Self::problem`].
    pub fn open(file: PathBuf) -> Self {
        let mut settings = Self {
            file,
            stored: Map::new(),
            problem: None,
        };
        settings.reload();
        settings
    }

    /// Reads the file again, for a change made by another process.
    pub fn reload(&mut self) {
        match self.read() {
            Ok(stored) => {
                self.stored = stored;
                self.problem = None;
            }
            Err(error) => {
                self.stored = Map::new();
                self.problem = Some(error);
            }
        }
    }

    fn read(&self) -> Result<Map<String, Value>> {
        let unusable = |reason: String| {
            Error::new(
                code::INVALID_FILE,
                format!(
                    "{} no se pudo leer y se deja como está: {reason}. devyat usa los ajustes de fábrica.",
                    files::name(&self.file)
                ),
            )
        };
        let bytes = files::read_capped(&self.file, MAX_BYTES)
            .map_err(|error| unusable(error.to_string()))?;
        let Some(bytes) = bytes else {
            return Ok(Map::new());
        };
        if bytes.len() as u64 > MAX_BYTES {
            return Err(unusable("pasa de 1 MiB".into()));
        }
        serde_json::from_slice(&bytes).map_err(|error| unusable(error.to_string()))
    }

    /// Why the file is not used, to show. Until the person fixes or deletes it, nothing is saved.
    pub fn problem(&self) -> Option<&Error> {
        self.problem.as_ref()
    }

    /// Every setting with its value, for the engine's state.
    pub fn values(&self) -> Map<String, Value> {
        let mut values: Map<String, Value> = Flag::ALL
            .into_iter()
            .map(|flag| (flag.key().to_owned(), self.is_on(flag).into()))
            .collect();
        let guide = serde_json::to_value(self.camera_guide()).unwrap_or_default();
        for (key, value) in [
            (OVERLAY, self.overlay().name().into()),
            (CAMERA_GUIDE, guide),
            (NOTES_TOPICS, self.notes_topics().into()),
            (SOUNDS, self.sounds_while_recording().name().into()),
            (ON_AIR_LOOK, self.on_air_look().into()),
            (DEFAULT_CAMERA, self.default_camera().into()),
        ] {
            values.insert(key.into(), value);
        }
        values
    }

    pub fn is_on(&self, flag: Flag) -> bool {
        let stored = |key| self.stored.get(key).and_then(Value::as_bool);
        stored(flag.key())
            .or_else(|| flag.former_key().and_then(stored))
            .unwrap_or_else(|| flag.default())
    }

    pub fn overlay(&self) -> Overlay {
        self.text(OVERLAY)
            .and_then(Overlay::from_name)
            .unwrap_or_default()
    }

    pub fn camera_guide(&self) -> CameraGuide {
        self.stored
            .get(CAMERA_GUIDE)
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default()
    }

    /// The person's words for the router, a line of [`NoteVocabulary::custom`] each.
    pub fn notes_topics(&self) -> Vec<String> {
        self.stored
            .get(NOTES_TOPICS)
            .map(crate::notes::strings)
            .unwrap_or_default()
    }

    pub fn sounds_while_recording(&self) -> WhileRecording {
        self.text(SOUNDS)
            .and_then(WhileRecording::from_name)
            .unwrap_or_default()
    }

    /// The look of the suite's lights while it records.
    pub fn on_air_look(&self) -> Option<&str> {
        self.text(ON_AIR_LOOK)
    }

    /// The id of the camera to use when a scene names none.
    pub fn default_camera(&self) -> Option<&str> {
        self.text(DEFAULT_CAMERA)
    }

    fn text(&self, key: &str) -> Option<&str> {
        self.stored.get(key).and_then(Value::as_str)
    }

    /// Saves one setting; `null` goes back to its default. What the file has now is read first, so a change of
    /// another process is not lost.
    pub fn set(&mut self, key: &str, value: &Value) -> Result<()> {
        let checked = checked(key, value)?;
        self.reload();
        if let Some(problem) = &self.problem {
            return Err(problem.clone());
        }
        let mut stored = self.stored.clone();
        match checked {
            Value::Null => stored.remove(key),
            value => stored.insert(key.to_owned(), value),
        };
        if stored != self.stored {
            files::replace(&self.file, &json::pretty(&Value::Object(stored.clone())))?;
            self.stored = stored;
        }
        Ok(())
    }
}

/// The value as it is kept, or why it cannot be.
fn checked(key: &str, value: &Value) -> Result<Value> {
    let invalid = |reason: &str| Error::new(code::INVALID_SETTING, format!("{key}: {reason}."));
    let is_flag = Flag::ALL.iter().any(|flag| flag.key() == key);
    let is_known = is_flag
        || [
            OVERLAY,
            CAMERA_GUIDE,
            NOTES_TOPICS,
            SOUNDS,
            ON_AIR_LOOK,
            DEFAULT_CAMERA,
        ]
        .contains(&key);
    if !is_known {
        return Err(Error::new(
            code::UNKNOWN_SETTING,
            format!("devyat no tiene el ajuste «{key}»."),
        ));
    }
    if value.is_null() {
        return Ok(Value::Null);
    }
    let text = value.as_str().unwrap_or_default();
    match key {
        _ if is_flag => value
            .is_boolean()
            .then(|| value.clone())
            .ok_or_else(|| invalid("tiene que ser sí o no")),
        OVERLAY => Overlay::from_name(text)
            .map(|overlay| overlay.name().into())
            .ok_or_else(|| invalid("tiene que ser camera, clock o none")),
        SOUNDS => WhileRecording::from_name(text)
            .map(|policy| policy.name().into())
            .ok_or_else(|| invalid("tiene que ser keep_playing, quiet_interface o quiet_all")),
        CAMERA_GUIDE => serde_json::from_value::<CameraGuide>(value.clone())
            .and_then(serde_json::to_value)
            .map_err(|_| invalid("no es una guía de cámara")),
        NOTES_TOPICS => topics(value).map_err(|reason| invalid(&reason)),
        _ if (1..=1024).contains(&text.chars().count()) => Ok(text.into()),
        _ => Err(invalid("tiene que ser un identificador")),
    }
}

/// The person's words, without the empty ones. A line the router would not read is an error, so they see it.
fn topics(value: &Value) -> std::result::Result<Value, String> {
    let list = value
        .as_array()
        .filter(|list| list.len() <= MAX_TOPICS)
        .ok_or_else(|| format!("tiene que ser una lista de hasta {MAX_TOPICS} líneas"))?;
    let mut kept = Vec::new();
    for line in list {
        let line = line
            .as_str()
            .ok_or("cada línea tiene que ser texto")?
            .trim();
        if let Some(problem) = NoteVocabulary::custom(line).1.first() {
            return Err(format!("no se entiende la línea «{problem}»"));
        }
        if !line.is_empty() {
            kept.push(line);
        }
    }
    Ok(kept.into())
}
