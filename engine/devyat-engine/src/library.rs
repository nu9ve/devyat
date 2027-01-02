//! The presets, the folder where sessions go, the project of the next one and the settings
//! (`docs/windows-engine-api.md` §5.3).

use crate::app::Engine;
use crate::devices::Microphone;
use crate::error::{Answer, Failure, code};
use crate::lock;
use crate::params::Params;
use crate::state::{State, display};
use devyat_session::{
    AudioSpace, Container, LibraryPointer, LibrarySpace, Platform, PresetLibrary, PresetStore,
    RecentSession, RecordingPreset, Result, Timestamp, Uuid, recovery, volume_folder,
};
use devyat_suite::Paths;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub const METHODS: &[&str] = &[
    "preset_update",
    "preset_select",
    "preset_duplicate",
    "preset_remove",
    "library_set_output",
    "library_set_reveal",
    "library_reset_presets",
    "project_set",
    "settings_set",
    "message_dismiss",
    "recovery_refresh",
];

/// `presets.json` admits no more ([`PresetLibrary::validate`]).
const MAX_PRESETS: usize = 100;
/// Characters of a name that a copy keeps, so « copia» fits.
const COPIED_NAME: usize = 90;

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "preset_update" => engine.update_preset(params.required("preset")?),
        "preset_select" => engine.select_preset(&params.id("id")?),
        "preset_duplicate" => engine.duplicate_preset(),
        "preset_remove" => engine.remove_preset(),
        "library_set_output" => engine.set_output(params.text("path")?),
        "library_set_reveal" => {
            let is_on = params.flag("on")?;
            engine.change_library(|state| state.library.reveal_after_recording = is_on);
            engine.done()
        }
        "library_reset_presets" => engine.reset_presets(),
        "project_set" => engine.set_project(params.text("name")?, params.text("country")?),
        "settings_set" => engine.set_setting(params.text("key")?, params.required("value")?),
        "message_dismiss" => engine.dismiss_message(params.text("which")?),
        "recovery_refresh" => {
            // While it records, its own session would look like one that a crash left.
            if engine.shared.read(State::is_idle) {
                engine.refresh_recovery();
                engine.measure_space();
            }
            engine.done()
        }
        _ => Err(crate::dispatch::unknown(method)),
    }
}

/// The state of what `presets.json` has. A file that does not read stays as it is, and the engine works with the
/// presets of a new library, without saving them.
pub(crate) fn initial_state(
    store: &PresetStore,
    paths: &Paths,
    home: Option<PathBuf>,
) -> Result<State> {
    let output = paths.default_library.to_string_lossy();
    let (library, problem) = match store.load(
        &output,
        &[paths.former_library.to_string_lossy().into_owned()],
        Platform::Windows,
    ) {
        Ok(library) => (library, None),
        Err(error) => (
            PresetLibrary::new(&output, Platform::Windows)?,
            Some(error.message),
        ),
    };
    let mut state = State::new(library, home);
    if let Some(problem) = problem {
        state.is_available = false;
        state.error = Some(format!(
            "No se pudieron leer los presets. El archivo original se conserva. {problem}"
        ));
        state.library_problem = Some(problem);
    }
    let library = &state.library;
    state.project_name = library.draft_project_name.clone().unwrap_or_default();
    state.project_country = library
        .draft_project_country
        .clone()
        .or_else(|| library.last_country.clone())
        .unwrap_or_default();
    if let Some(moved) = &library.moved_from_output {
        state.notice = Some(format!(
            "Las sesiones nuevas se guardan en {}. Las anteriores siguen en {}.",
            display(&library.output_directory, state.home.as_deref()),
            display(moved, state.home.as_deref()),
        ));
        state.is_unsaved = true;
    }
    if paths.is_qa() {
        state.notice = Some("Modo QA: los datos de devyat están en la carpeta de QA.".to_owned());
    }
    Ok(state)
}

impl Engine {
    /// Changes the library and saves it soon.
    pub(crate) fn change_library<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let result = self.shared.update(|state| {
            state.is_unsaved = true;
            change(state)
        });
        self.save_timer.after(self.timing.save);
        result
    }

    /// Like [`Self::change_library`], for a change that a recording would not see: refused while there is one.
    fn change_presets<T>(&self, change: impl FnOnce(&mut State) -> Answer<T>) -> Answer<T> {
        let result = self
            .shared
            .try_update(|state| {
                if !state.is_idle() {
                    return None;
                }
                let result = change(state);
                state.is_unsaved |= result.is_ok();
                if result.is_ok() && state.shown_obstacle().is_some() {
                    // It is fixed, or the next start says it again.
                    state.error = None;
                }
                state.estimate_space();
                Some(result)
            })
            .unwrap_or_else(|| {
                Err(Failure::new(
                    code::BUSY,
                    "Los presets se cambian cuando termine la grabación.",
                ))
            })?;
        self.save_timer.after(self.timing.save);
        Ok(result)
    }

    /// Writes `presets.json` if something changed. A failure is shown.
    pub(crate) fn save(&self) {
        if let Err(error) = self.try_save() {
            self.shared.update(|state| {
                state.error = Some(format!("No se pudo guardar el preset: {}", error.message));
            });
        }
    }

    pub(crate) fn try_save(&self) -> Result<()> {
        let _order = lock(&self.saving);
        let library = self
            .shared
            .read(|state| (state.is_unsaved && state.is_available).then(|| state.library.clone()));
        let Some(library) = library else {
            return Ok(());
        };
        self.store.save(&library)?;
        // What changed meanwhile has its own turn: it is not marked as saved.
        self.shared
            .try_update(|state| (state.library == library).then(|| state.is_unsaved = false));
        Ok(())
    }

    fn update_preset(&self, preset: &Value) -> Answer {
        let preset: RecordingPreset = serde_json::from_value(preset.clone())
            .map_err(|error| Failure::invalid(format!("El preset no se entiende: {error}.")))?;
        preset.validate(false)?;
        let voice = preset.voice;
        let change = self.change_presets(|state| {
            let is_selected = state.library.selected_preset_id == preset.id;
            let stored = state
                .library
                .presets
                .iter_mut()
                .find(|stored| stored.id == preset.id)
                .ok_or_else(no_preset)?;
            let old = std::mem::replace(stored, preset.clone());
            Ok(is_selected.then_some(old))
        })?;
        if let Some(old) = change {
            if has_other_sound(&old, &preset) {
                self.restart_monitor();
            } else if old.voice != voice {
                self.update_monitor(voice);
            }
        }
        self.done()
    }

    pub(crate) fn select_preset(&self, id: &Uuid) -> Answer {
        self.change_presets(|state| {
            if !state.library.presets.iter().any(|preset| preset.id == *id) {
                return Err(no_preset());
            }
            state.library.selected_preset_id = id.clone();
            Ok(())
        })?;
        self.restart_monitor();
        self.done()
    }

    fn duplicate_preset(&self) -> Answer {
        let id = Uuid::random()?;
        self.change_presets(|state| {
            if state.library.presets.len() >= MAX_PRESETS {
                return Err(Failure::invalid(format!(
                    "devyat guarda hasta {MAX_PRESETS} presets."
                )));
            }
            let mut copy = state.preset().ok_or_else(no_preset)?.clone();
            let name: String = copy.name.chars().take(COPIED_NAME).collect();
            copy.name = format!("{name} copia");
            copy.id = id.clone();
            state.library.presets.push(copy);
            state.library.selected_preset_id = id;
            Ok(())
        })?;
        self.done()
    }

    fn remove_preset(&self) -> Answer {
        self.change_presets(|state| {
            let library = &mut state.library;
            if library.presets.len() < 2 {
                return Err(Failure::new(
                    code::LAST_PRESET,
                    "Tiene que quedar al menos un preset.",
                ));
            }
            let selected = library.selected_preset_id.clone();
            library.presets.retain(|preset| preset.id != selected);
            library.selected_preset_id = library.presets[0].id.clone();
            Ok(())
        })?;
        self.restart_monitor();
        self.done()
    }

    fn set_output(&self, path: &str) -> Answer {
        self.require_idle("La carpeta se cambia")?;
        let folder = Path::new(path);
        if !folder.is_absolute() {
            return Err(Failure::invalid(
                "La carpeta tiene que ser una ruta completa.",
            ));
        }
        if !folder.is_dir() {
            return Err(Failure::new(
                code::FOLDER_UNAVAILABLE,
                "Esa carpeta no existe o su disco no está conectado.",
            ));
        }
        if self
            .shared
            .read(|state| state.library.output_directory == path)
        {
            return self.done();
        }
        self.change_library(|state| {
            state.library.output_directory = path.to_owned();
            state.library.output_directory_is_custom = Some(true);
            state.notice = Some(format!(
                "Las sesiones nuevas se guardan en {}. Las existentes no se movieron.",
                display(path, state.home.as_deref())
            ));
        });
        self.publish_library(None);
        self.refresh_recovery();
        self.measure_space();
        self.done()
    }

    /// Only for a file that does not read: its copy stays next to it.
    fn reset_presets(&self) -> Answer {
        let _order = lock(&self.saving);
        let library = self
            .shared
            .read(|state| (!state.is_available).then(|| state.library.clone()));
        if let Some(library) = library {
            self.store.reset(&library)?;
            self.shared.update(|state| {
                state.is_available = true;
                state.library_problem = None;
                state.error = None;
                state.notice = Some(
                    "Presets restablecidos. Se conservó una copia del archivo anterior.".to_owned(),
                );
            });
        }
        self.done()
    }

    /// Typed, not checked: it may be half written. It is there again after a restart.
    fn set_project(&self, name: &str, country: &str) -> Answer {
        self.change_library(|state| state.set_typed_project(name, country));
        self.done()
    }

    pub(crate) fn set_setting(&self, key: &str, value: &Value) -> Answer {
        let mut settings = lock(&self.settings);
        settings.set(key, value)?;
        let values = settings.values();
        self.shared.try_update(|state| {
            (state.settings != values).then(|| {
                // The lights show it too.
                state.lights["on_air_look"] = values["on_air_look"].clone();
                state.settings = values;
            })
        });
        drop(settings);
        if key == crate::scene::DEFAULT_CAMERA {
            self.follow_default_camera();
        }
        self.done()
    }

    fn dismiss_message(&self, which: &str) -> Answer {
        self.shared.update(|state| match which {
            "error" => {
                state.error = None;
                Ok(())
            }
            "notice" => {
                state.notice = None;
                Ok(())
            }
            _ => Err(Failure::invalid("which tiene que ser error o notice.")),
        })?;
        self.done()
    }

    /// Tells other apps where new sessions go, and the last one with a project (`library.json`).
    pub(crate) fn publish_library(&self, recent: Option<RecentSession>) {
        let (output, moved) = self.shared.read(|state| {
            let library = &state.library;
            (
                library.output_directory.clone(),
                library.moved_from_output.clone(),
            )
        });
        let previous: Vec<String> = moved.into_iter().collect();
        let file = self.paths.library_pointer();
        if let Err(error) =
            LibraryPointer::publish(&file, &output, &previous, recent, Timestamp::now())
        {
            self.shared.update(|state| {
                state.error = Some(format!(
                    "No se pudo publicar la ruta de la biblioteca: {}",
                    error.message
                ));
            });
        }
    }

    /// Looks for sessions that did not end, here and in the folders used before. One of those that is away is left
    /// out.
    pub(crate) fn refresh_recovery(&self) {
        let output = self
            .shared
            .read(|state| state.library.output_directory.clone());
        let previous = LibraryPointer::read(&self.paths.library_pointer())
            .map(|pointer| pointer.previous)
            .unwrap_or_default();
        match recovery::unfinished(Path::new(&output)) {
            Ok(mut found) => {
                for folder in previous.iter().filter(|folder| **folder != output) {
                    found.extend(recovery::unfinished(Path::new(folder)).unwrap_or_default());
                }
                self.shared.try_update(|state| {
                    (state.unfinished != found).then(|| state.unfinished = found)
                });
            }
            Err(error) => {
                self.shared.update(|state| {
                    state.error = Some(format!("No se pudo revisar el destino: {}", error.message));
                });
            }
        }
    }

    /// Asks the disk what is left, and the microphones for the size of their sound. `None` when the volume is away.
    pub(crate) fn measure_space(&self) -> Option<LibrarySpace> {
        let (output, preset) = self.shared.read(|state| {
            (
                state.library.output_directory.clone(),
                state.preset().cloned(),
            )
        });
        let preset = preset?;
        let microphones = self.devices.microphones().unwrap_or_default();
        let audio = audio_space(&microphones, preset.microphone_device_id.as_deref());
        let space = volume_folder(Path::new(&output))
            .and_then(|folder| self.devices.free_bytes(&folder))
            .map(|bytes| LibrarySpace::new(bytes, &preset, &audio));
        self.shared.update(|state| {
            state.audio = audio;
            state.space = space;
        });
        space
    }
}

impl State {
    pub(crate) fn set_typed_project(&mut self, name: &str, country: &str) {
        self.project_name = name.to_owned();
        self.project_country = country.to_owned();
        self.library.draft_project_name = Some(name.to_owned());
        self.library.draft_project_country = Some(country.to_owned());
    }
}

fn no_preset() -> Failure {
    Failure::new(code::NOT_FOUND, "Ese preset ya no existe.")
}

/// What the monitor has to open again for. Another gain or channel it takes as it runs.
fn has_other_sound(old: &RecordingPreset, new: &RecordingPreset) -> bool {
    old.microphone_enabled != new.microphone_enabled
        || old.microphone_device_id != new.microphone_device_id
        || old.system_audio_enabled != new.system_audio_enabled
        || old.system_audio_scope != new.system_audio_scope
        || old.system_audio_bundle_ids != new.system_audio_bundle_ids
}

/// The microphone that is chosen or, if Windows does not say or it is another day's, the biggest there is. Never
/// under stereo at 48 kHz, so the estimate falls short instead of long.
fn audio_space(microphones: &[Microphone], chosen: Option<&str>) -> AudioSpace {
    let selected = microphones
        .iter()
        .find(|microphone| Some(microphone.id.as_str()) == chosen);
    let candidates = || {
        microphones
            .iter()
            .filter(move |microphone| selected.is_none_or(|selected| selected.id == microphone.id))
    };
    let channels = candidates()
        .map(|microphone| microphone.input_channels)
        .max();
    let rate = candidates().map(|microphone| microphone.sample_rate).max();
    AudioSpace {
        microphone_channels: channels.unwrap_or(2).max(2).into(),
        microphone_sample_rate: rate.unwrap_or(48_000).max(48_000).into(),
        container: Container::Windows,
        // The copies in `sources/` have 16 bits (`devyat_capture`'s `SourceOptions`).
        backup_sample_bytes: 2,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn microphone(id: &str, input_channels: u32, sample_rate: u32) -> Microphone {
        Microphone {
            id: id.into(),
            name: id.into(),
            input_channels,
            sample_rate,
        }
    }

    #[test]
    fn the_space_counts_the_chosen_microphone_or_the_biggest() {
        let list = [
            microphone("mono", 1, 16_000),
            microphone("komplete", 6, 96_000),
        ];
        let space = audio_space(&list, Some("mono"));
        assert_eq!(space.microphone_channels, 2);
        assert_eq!(space.microphone_sample_rate, 48_000.0);
        let space = audio_space(&list, Some("otro"));
        assert_eq!(space.microphone_channels, 6);
        assert_eq!(space.microphone_sample_rate, 96_000.0);
        assert_eq!(audio_space(&[], None).microphone_channels, 2);
    }
}
