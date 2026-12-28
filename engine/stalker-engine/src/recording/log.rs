//! What goes into the session besides picture and sound: markers, the camera guide, the scene and raw MIDI.

use crate::app::Engine;
use crate::devices::Session;
use crate::error::{Answer, Failure};
use crate::lock;
use crate::state::Phase;
use serde_json::Value;
use stalker_capture::clock;
use stalker_scene::{CameraGuide, MidiMessage, SceneEvent, Size, Source};
use stalker_suite::sounds::SoundMoment;
use std::sync::Arc;

impl Engine {
    /// The session, only while the phase is `recording`.
    pub(crate) fn recording_session(&self) -> Option<Arc<dyn Session>> {
        if self.phase() != Phase::Recording {
            return None;
        }
        lock(&self.session).clone()
    }

    /// A line of `scene.ndjson` at this instant, which `make` gets in µs of the session. `false` when nothing
    /// records or it could not be written; that is told among the problems of the session.
    pub fn log_scene(&self, make: impl FnOnce(i64) -> SceneEvent) -> bool {
        let Some(session) = self.recording_session() else {
            return false;
        };
        let now = session.epoch().micros(clock::now()).max(0);
        let written = session.append_scene(make(now));
        self.note_problem("Evento de escena no guardado", written)
    }

    /// A raw message of a controller, with the instant it arrived in ticks of [`clock`]. Only while it records.
    pub fn log_midi(
        &self,
        message: MidiMessage,
        ticks: i64,
        device: &str,
        profile: Option<&str>,
    ) -> bool {
        let Some(session) = self.recording_session() else {
            return false;
        };
        let written = session.record_midi(message, ticks, device, profile);
        self.note_problem("MIDI no guardado", written)
    }

    fn note_problem(&self, what: &str, written: stalker_session::Result<()>) -> bool {
        let Err(error) = written else {
            return true;
        };
        self.shared.update(|state| {
            let issue = format!("{what}: {}", error.message);
            state.recording.add_issue(issue);
        });
        false
    }

    pub fn add_marker(&self, source: Source, control: Option<&str>) -> bool {
        let is_written =
            self.log_scene(|t| SceneEvent::new(t, "marker", source).with_control(control));
        if is_written {
            self.shared.update(|state| {
                state.recording.markers += 1;
                state.sound(SoundMoment::Marker);
            });
        }
        is_written
    }

    /// Keeps the guide and, while it records, writes where it landed `settled_ms_ago`. The first line of a session
    /// is its state at the start; one that says the same as the last is not written.
    pub(super) fn set_camera_guide(&self, value: &Value, settled_ms_ago: u64) -> Answer {
        let guide: CameraGuide = serde_json::from_value(value.clone())
            .map_err(|_| Failure::invalid("guide no es una guía de cámara."))?;
        let answer = self.set_setting("camera_guide", value)?;
        let line = self.shared.try_update(|state| {
            let recording = &mut state.recording;
            if recording.phase != Phase::Recording || recording.guide == Some(guide) {
                return None;
            }
            let source = if recording.guide.is_none() {
                Source::Recording
            } else {
                Source::Overlay
            };
            let screen = recording.screen.as_ref()?;
            let size = Size::new(f64::from(screen.width), f64::from(screen.height));
            recording.guide = Some(guide);
            Some((size, source))
        });
        if let Some((size, source)) = line {
            let ago = i64::try_from(settled_ms_ago.saturating_mul(1_000)).unwrap_or(i64::MAX);
            self.log_scene(|t| guide.event(t.saturating_sub(ago), size, source));
        }
        Ok(answer)
    }
}
