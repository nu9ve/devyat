//! Recording (`docs/windows-engine-api.md` §5.2): `idle → countdown → preparing → recording → stopping`, with the
//! rules of `AppModel.swift`.
//!
//! A method only decides and changes the phase. The rest is work of one thread per recording ([`run`]), from the
//! countdown to the closed session: it looks at the state after each wait, so whoever changes the phase is obeyed.

mod log;
mod run;
mod text;

use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::params::Params;
use crate::state::{Phase, Recording, State, display};
use devyat_capture::geometry::PixelRect;
use devyat_events::{HotKey, Modifiers};
use devyat_scene::Source;
use devyat_session::{CaptureMode, LibrarySpace, Platform, RecordingPreset, Uuid, volume_folder};
use devyat_suite::sounds::SoundMoment;
use serde_json::Value;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

pub const METHODS: &[&str] = &[
    "recording_start",
    "recording_cancel_countdown",
    "recording_stop",
    "recording_toggle",
    "marker_add",
    "camera_guide_set",
    "hotkeys_set",
];

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "recording_start" => {
            let is_confirmed = params.optional_flag("low_space_confirmed")?;
            engine.start_recording(is_confirmed.unwrap_or(false))?;
        }
        "recording_cancel_countdown" => {
            engine.cancel_countdown();
        }
        "recording_stop" => {
            let trim = params.get("trim").map(rectangle).transpose()?;
            match engine.phase() {
                Phase::Idle => return Err(not_recording()),
                Phase::Countdown => engine.cancel_countdown(),
                _ => engine.request_stop(trim),
            };
        }
        "recording_toggle" => {
            engine.toggle_recording(source(params)?);
        }
        "marker_add" => {
            let source = source(params)?;
            if !engine.add_marker(source, params.optional_text("control")?) {
                return Err(not_recording());
            }
        }
        "camera_guide_set" => {
            let settled_ms_ago = params.count("settled_ms_ago", 0)?;
            return engine.set_camera_guide(params.required("guide")?, settled_ms_ago);
        }
        "hotkeys_set" => {
            let keys = params.required("keys")?;
            let keys = keys
                .as_array()
                .and_then(|keys| keys.iter().map(hotkey).collect::<Option<Vec<_>>>())
                .ok_or_else(|| Failure::invalid("keys tiene que ser una lista de {code, mods}."))?;
            *crate::lock(&engine.own_hotkeys) = keys;
        }
        _ => return Err(crate::dispatch::unknown(method)),
    }
    engine.done()
}

fn not_recording() -> Failure {
    Failure::new(code::NOT_RECORDING, "No hay una grabación en curso.")
}

/// Who asked. Without it, the panel.
pub(crate) fn source(params: &Params) -> Answer<Source> {
    match params.optional_text("source")? {
        None => Ok(Source::Panel),
        // The recording itself is not someone who asks.
        Some(name) => Source::parse(name)
            .filter(|source| *source != Source::Recording)
            .ok_or_else(|| {
                Failure::invalid("source tiene que ser keyboard, menu, panel, overlay o midi.")
            }),
    }
}

/// `{x, y, width, height}` in pixels of the desktop.
fn rectangle(value: &Value) -> Answer<PixelRect> {
    let side = |name: &str| {
        value
            .get(name)
            .and_then(Value::as_f64)
            .map(|side| side.round() as i32)
    };
    match (side("x"), side("y"), side("width"), side("height")) {
        (Some(x), Some(y), Some(width), Some(height)) if width > 0 && height > 0 => {
            Ok(PixelRect::new(x, y, width, height))
        }
        _ => Err(Failure::invalid(
            "trim tiene que ser {x, y, width, height} en píxeles.",
        )),
    }
}

/// `{"code": 57, "mods": ["ctrl", "shift"]}`: a virtual key of Windows, and the names of `events.ndjson`.
fn hotkey(value: &Value) -> Option<HotKey> {
    let names: Option<Vec<&str>> = value
        .get("mods")?
        .as_array()?
        .iter()
        .map(Value::as_str)
        .collect();
    Some(HotKey {
        code: value.get("code")?.as_i64()?,
        mods: Modifiers::from_names(&names?),
    })
}

impl State {
    /// Why a recording cannot start now, or what it starts with.
    fn check_start(&self) -> Answer<RecordingPreset> {
        if self.is_closing {
            return Err(Failure::new(code::CLOSING, "devyat se está cerrando."));
        }
        if !self.is_available {
            return Err(Failure::new(
                code::PRESETS_UNREADABLE,
                "Los presets no se pudieron leer. Restablécelos para grabar.",
            ));
        }
        if !self.is_idle() {
            return Err(Failure::new(code::BUSY, "Ya hay una grabación en curso."));
        }
        if let Some(project) = self.typed_project() {
            project.validate()?;
        }
        let preset = self
            .preset()
            .ok_or_else(|| Failure::new(code::NOT_FOUND, "No hay un preset elegido."))?;
        if preset.capture_mode == CaptureMode::Window
            && (preset.window_application_bundle_id.is_none() || preset.window_title.is_none())
        {
            return Err(Failure::new(
                code::SOURCE_MISSING,
                "Elige qué ventana grabar.",
            ));
        }
        preset.can_record(Platform::Windows)?;
        Ok(preset.clone())
    }
}

impl Engine {
    /// Starts, or says why not. It returns with the countdown or the sources still opening: how that goes is in the
    /// state.
    pub fn start_recording(self: &Arc<Self>, is_confirmed: bool) -> Answer<()> {
        let preset = self.shared.read(State::check_start)?;
        self.check_microphone(&preset)?;
        self.check_space(is_confirmed)?;
        let pending_id = Uuid::random()?;
        let (attempt, seconds, has_sounded) = self.shared.update(|state| {
            // Again: someone else may have started while the disk answered.
            let preset = state.check_start()?;
            // Before the phase, whose rules would silence it.
            let has_sounded = state.sound(SoundMoment::RecordingStarts);
            let seconds = preset.countdown_seconds;
            let attempt = state.recording.attempt + 1;
            state.error = None;
            state.notice = None;
            state.recording = Recording {
                attempt,
                phase: if seconds > 0 {
                    Phase::Countdown
                } else {
                    Phase::Preparing
                },
                countdown: seconds,
                pending_id: Some(pending_id),
                captures: preset.signal_captures(),
                preset: Some(preset),
                ..Recording::default()
            };
            Ok::<_, Failure>((attempt, seconds, has_sounded))
        })?;
        self.publish_signal();
        let engine = Arc::clone(self);
        let thread = std::thread::Builder::new()
            .name("devyat-recording".to_owned())
            .spawn(move || engine.run_recording(attempt, seconds, has_sounded));
        thread.map(|_| ()).map_err(|error| {
            self.shared
                .update(|state| state.recording = state.recording.ended());
            self.publish_signal();
            Failure::new(code::INTERNAL, format!("No se pudo grabar: {error}."))
        })
    }

    /// Before the countdown, what would stop it after: the microphone that Windows blocks, or that is not there.
    /// If Windows does not list them, opening it is what tells.
    fn check_microphone(&self, preset: &RecordingPreset) -> Answer<()> {
        if !preset.microphone_enabled {
            return Ok(());
        }
        if self.devices.is_microphone_blocked() {
            return Err(Failure::new(
                code::MICROPHONE_BLOCKED,
                "Windows no deja que devyat use el micrófono.",
            ));
        }
        let Ok(found) = self.devices.microphones() else {
            return Ok(());
        };
        if found.is_empty() {
            return Err(Failure::new(
                code::NO_MICROPHONE,
                "No hay micrófono conectado.",
            ));
        }
        match &preset.microphone_device_id {
            Some(chosen) if found.iter().all(|one| one.id != *chosen) => Err(Failure::new(
                code::MICROPHONE_MISSING,
                "El micrófono elegido no está conectado.",
            )),
            _ => Ok(()),
        }
    }

    /// With the volume away there is nothing to measure, and nowhere to record.
    fn check_space(&self, is_confirmed: bool) -> Answer<()> {
        let output = self
            .shared
            .read(|state| state.library.output_directory.clone());
        if volume_folder(Path::new(&output)).is_none() {
            let folder = self
                .shared
                .read(|state| display(&output, state.home.as_deref()));
            return Err(Failure::new(
                devyat_session::code::VOLUME_UNAVAILABLE,
                format!("El disco de {folder} no está conectado."),
            ));
        }
        match self.measure_space() {
            Some(space) if space.is_low() && !is_confirmed => Err(low_space(&space)),
            _ => Ok(()),
        }
    }

    pub fn cancel_countdown(&self) -> bool {
        let is_cancelled = self
            .shared
            .try_update(|state| {
                (state.recording.phase == Phase::Countdown)
                    .then(|| state.recording = state.recording.ended())
            })
            .is_some();
        if is_cancelled {
            self.publish_signal();
            self.shared
                .update(|state| state.sound(SoundMoment::CountdownCancelled));
            self.restart_monitor();
        }
        is_cancelled
    }

    /// Starts to close the session that records. In any other phase it does nothing: a second press joins the
    /// first.
    pub fn request_stop(&self, trim: Option<PixelRect>) -> bool {
        self.shared
            .try_update(|state| {
                (state.recording.phase == Phase::Recording).then(|| {
                    state.recording.phase = Phase::Stopping;
                    state.recording.trim = trim;
                })
            })
            .is_some()
    }

    /// The one action of the shortcut, the menu and a controller. Nobody waits for its answer, so what fails is
    /// told in the state; and with little space nobody asks, so a second press records.
    pub fn toggle_recording(self: &Arc<Self>, source: Source) {
        let (phase, is_confirmed) = self.shared.read(|state| {
            let recording = &state.recording;
            let is_confirmed = recording
                .confirming
                .is_some_and(|until| Instant::now() < until);
            (recording.phase, is_confirmed)
        });
        match phase {
            Phase::Idle => {
                if let Err(failure) = self.start_recording(is_confirmed) {
                    self.tell_start_failed(failure, source);
                }
            }
            Phase::Countdown => {
                self.cancel_countdown();
            }
            Phase::Recording => {
                self.request_stop(None);
            }
            Phase::Preparing | Phase::Stopping => {}
        }
    }

    fn tell_start_failed(&self, failure: Failure, source: Source) {
        let wait = self.timing.low_space;
        let is_waiting = self.shared.update(|state| {
            if failure.code == code::LOW_SPACE && state.is_idle() {
                state.recording.confirming = Some(Instant::now() + wait);
                state.recording.asked_by = Some(source);
                state.notice = Some(format!("{} Pulsa otra vez para grabar.", failure.message));
                return true;
            }
            // Pressed twice at once: the first one is already recording.
            if failure.code != code::BUSY {
                state.fail(&failure.code, failure.message);
            }
            false
        });
        if is_waiting {
            self.low_space_timer.after(wait);
        }
    }

    /// The second press did not come.
    pub(crate) fn forget_low_space(&self) {
        self.shared.try_update(|state| {
            let until = state.recording.confirming?;
            if Instant::now() < until {
                return None;
            }
            state.recording.confirming = None;
            if state.notice.as_deref().is_some_and(text::is_low_space) {
                state.notice = None;
            }
            Some(())
        });
    }
}

fn low_space(space: &LibrarySpace) -> Failure {
    Failure::new(code::LOW_SPACE, text::low_space(space))
        .with("available_bytes", space.available_bytes)
        .with("estimated_minutes", space.estimated_minutes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_hotkey_needs_its_code_and_its_modifiers() {
        let key = hotkey(&json!({"code": 57, "mods": ["ctrl", "shift"]})).unwrap();
        assert_eq!(key.code, 57);
        assert!(key.mods.ctrl && key.mods.shift && !key.mods.cmd);
        assert!(hotkey(&json!({"code": 57})).is_none());
        assert!(hotkey(&json!({"code": "9", "mods": []})).is_none());
        assert!(hotkey(&json!({"code": 57, "mods": [1]})).is_none());
    }

    #[test]
    fn a_rectangle_has_four_sides_and_an_area() {
        let rect = rectangle(&json!({"x": -8.4, "y": 3, "width": 24, "height": 23.6})).unwrap();
        assert_eq!(rect, PixelRect::new(-8, 3, 24, 24));
        assert!(rectangle(&json!({"x": 1, "y": 1, "width": 0, "height": 5})).is_err());
        assert!(rectangle(&json!([1, 2, 3, 4])).is_err());
    }
}
