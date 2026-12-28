//! `presets.json` and `library.json`: the person's presets, and where Stalker records.

use crate::preset::or_default;
use crate::{
    ClipboardCapture, Error, InputCaptureSettings, KeyboardCapture, MicrophonePurpose, Platform,
    RecordingPreset, Result, SessionManifest, SessionProject, Timestamp, Uuid, code, files, json,
};
use nu9ve_fs::SyncMode;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// The content of `presets.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PresetLibrary {
    pub schema_version: i64,
    #[serde(rename = "selectedPresetID")]
    pub selected_preset_id: Uuid,
    pub presets: Vec<RecordingPreset>,
    pub output_directory: String,
    /// Show the session's folder as soon as it is saved.
    #[serde(default, deserialize_with = "or_default")]
    pub reveal_after_recording: bool,
    /// True once the person picked the folder; a default folder may move with a new default.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output_directory_is_custom: Option<bool>,
    /// Offered for the next session, never applied without the person choosing it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_project: Option<SessionProject>,
    /// Default country for a new project.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_country: Option<String>,
    /// Typed for the next capture, and there again after a restart.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_project_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub draft_project_country: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_session_path: Option<String>,
    /// nüün's engine chosen by hand, used to learn which sessions are archived.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub archiver_script: Option<String>,
    /// Not stored: the default folder this library left when it was loaded, to say it once.
    #[serde(skip)]
    pub moved_from_output: Option<String>,
}

impl PresetLibrary {
    pub const CURRENT_SCHEMA_VERSION: i64 = 2;

    /// A new library with the presets Stalker brings: Clean, Multicam and Tutorial.
    pub fn new(output_directory: &str, platform: Platform) -> Result<Self> {
        let clean = RecordingPreset::for_platform("Clean", platform)?;
        let mut multicam = RecordingPreset::for_platform("Multicam", platform)?;
        multicam.microphone_purpose = MicrophonePurpose::SyncReference;
        let mut tutorial = RecordingPreset::for_platform("Tutorial", platform)?;
        tutorial.input = InputCaptureSettings {
            keyboard: KeyboardCapture::Shortcuts,
            clicks: true,
            scroll: true,
            cursor: true,
            clipboard: ClipboardCapture::Names,
            ..InputCaptureSettings::new(platform)
        };
        Ok(Self {
            schema_version: Self::CURRENT_SCHEMA_VERSION,
            selected_preset_id: clean.id.clone(),
            presets: vec![clean, multicam, tutorial],
            output_directory: output_directory.to_owned(),
            reveal_after_recording: false,
            output_directory_is_custom: None,
            last_project: None,
            last_country: None,
            draft_project_name: None,
            draft_project_country: None,
            last_session_path: None,
            archiver_script: None,
            moved_from_output: None,
        })
    }

    pub fn selected_preset(&self) -> Option<&RecordingPreset> {
        self.presets
            .iter()
            .find(|preset| preset.id == self.selected_preset_id)
    }

    pub fn validate(&self) -> Result<()> {
        let absolute = |path: &str| Path::new(path).is_absolute();
        let mut ids = HashSet::new();
        let valid = self.schema_version == Self::CURRENT_SCHEMA_VERSION
            && (1..=100).contains(&self.presets.len())
            && self.presets.iter().all(|preset| ids.insert(&preset.id))
            && self.selected_preset().is_some()
            && absolute(&self.output_directory)
            && self.archiver_script.as_deref().is_none_or(absolute);
        if !valid {
            return Err(invalid(
                "La biblioteca de presets no es válida o pertenece a una versión más reciente.",
            ));
        }
        for preset in &self.presets {
            preset.validate(false)?;
        }
        self.last_project
            .as_ref()
            .map_or(Ok(()), SessionProject::validate)
    }
}

/// `presets.json` on disk. A file that is damaged or of a later version is never overwritten: it blocks
/// [`Self::load`] and [`Self::save`] until the person asks for [`Self::reset`], which keeps a copy.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PresetStore {
    path: PathBuf,
}

impl PresetStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The stored library, or a new one when there is no file. Version 1 migrates in memory and the file changes
    /// on the next save. A library still on an earlier default folder, one the person never picked, moves to the
    /// current default; the sessions already recorded stay where they are.
    pub fn load(
        &self,
        default_output: &str,
        legacy_default_outputs: &[String],
        platform: Platform,
    ) -> Result<PresetLibrary> {
        let Some(mut library) = self.read()? else {
            return PresetLibrary::new(default_output, platform);
        };
        if library.output_directory_is_custom != Some(true)
            && library.output_directory != default_output
            && legacy_default_outputs.contains(&library.output_directory)
        {
            library.moved_from_output = Some(std::mem::replace(
                &mut library.output_directory,
                default_output.to_owned(),
            ));
            library.validate()?;
        }
        Ok(library)
    }

    pub fn save(&self, library: &PresetLibrary) -> Result<()> {
        let bytes = Self::encode(library)?;
        self.read()?;
        self.write(&bytes)
    }

    /// Replaces a library that cannot be read with `library`. The copy of the old file, next to it, is made
    /// first; without it nothing is replaced. `None` when there was no file to keep.
    pub fn reset(&self, library: &PresetLibrary) -> Result<Option<PathBuf>> {
        let bytes = Self::encode(library)?;
        let backup = self
            .path
            .with_file_name(format!("presets-unreadable-{}.json", Uuid::random()?));
        let kept = match fs::copy(&self.path, &backup) {
            Ok(_) => Some(backup),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(files::storage("respaldar", &self.path, &error)),
        };
        self.write(&bytes)?;
        Ok(kept)
    }

    /// The valid library of the file, already in the current version. `None` when there is no file.
    fn read(&self) -> Result<Option<PresetLibrary>> {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(files::storage("leer", &self.path, &error)),
        };
        let mut library: PresetLibrary = serde_json::from_slice(&bytes)
            .map_err(|error| invalid(&format!("Los presets no se pudieron leer: {error}.")))?;
        if library.schema_version == 1 {
            library.schema_version = PresetLibrary::CURRENT_SCHEMA_VERSION;
        }
        library.validate()?;
        Ok(Some(library))
    }

    fn encode(library: &PresetLibrary) -> Result<Vec<u8>> {
        library.validate()?;
        json::encode(library).map_err(|error| invalid(&error.message))
    }

    /// `Plain`: a save may land while a capture writes to the same drive.
    fn write(&self, bytes: &[u8]) -> Result<()> {
        files::replace(&self.path, bytes, SyncMode::Plain)
    }
}

/// `library.json`: where Stalker records new sessions, for other apps to read. Stalker is its only writer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryPointer {
    pub schema: String,
    /// Folder that receives new sessions.
    pub path: String,
    /// Earlier folders that may still hold sessions, newest first. Stalker never moves them.
    pub previous: Vec<String>,
    pub updated_at: Timestamp,
    /// Latest completed session with a project: nüün may suggest it for a card imported soon after.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub recent_session: Option<RecentSession>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentSession {
    #[serde(rename = "sessionID")]
    pub session_id: Uuid,
    pub path: String,
    pub project: String,
    pub country: String,
    pub created_at: Timestamp,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<Timestamp>,
}

impl RecentSession {
    /// `None` when the session has no project.
    pub fn new(manifest: &SessionManifest, bundle: &Path) -> Option<Self> {
        let project = manifest.project.as_ref()?;
        Some(Self {
            session_id: manifest.session_id.clone(),
            path: bundle.to_string_lossy().into_owned(),
            project: project.name.clone(),
            country: project.country.clone(),
            created_at: manifest.created_at,
            ended_at: manifest.ended_at,
        })
    }
}

impl LibraryPointer {
    pub const SCHEMA: &str = "stalker-library/1";
    const MAX_PREVIOUS: usize = 20;

    /// `None` when there is no pointer or it cannot be read: publishing makes it again.
    pub fn read(file: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(file).ok()?).ok()
    }

    /// Writes the pointer to `file` only when something changed. The folder it leaves goes to `previous`, after
    /// `also_previous`, and without a `recent` session the known one stays.
    pub fn publish(
        file: &Path,
        path: &str,
        also_previous: &[String],
        recent: Option<RecentSession>,
        now: Timestamp,
    ) -> Result<Self> {
        let mut lock = OsString::from(file);
        lock.push(".lock");
        let _exclusion = files::lock_file(Path::new(&lock))?;
        let current = Self::read(file);
        let mut previous = also_previous.to_vec();
        if let Some(current) = &current {
            previous.push(current.path.clone());
            previous.extend(current.previous.iter().cloned());
        }
        let mut seen = HashSet::from([path.to_owned()]);
        previous.retain(|folder| seen.insert(folder.clone()));
        previous.truncate(Self::MAX_PREVIOUS);
        let known = current
            .as_ref()
            .and_then(|current| current.recent_session.clone());
        let pointer = Self {
            schema: Self::SCHEMA.to_owned(),
            path: path.to_owned(),
            previous,
            updated_at: now,
            recent_session: recent.or(known),
        };
        if let Some(current) = current
            && current.path == pointer.path
            && current.previous == pointer.previous
            && current.recent_session == pointer.recent_session
        {
            return Ok(current);
        }
        let bytes = json::encode(&pointer).map_err(|error| invalid(&error.message))?;
        files::replace(file, &bytes, SyncMode::Full)?;
        Ok(pointer)
    }
}

fn invalid(message: &str) -> Error {
    Error::new(code::INVALID_LIBRARY, message)
}
