//! This machine, through `devyat-capture`.

use super::{
    App, Capture, Decibels, Devices, Microphone, Monitor, Picture, Session, SessionScreen, Source,
    SourceLists,
};
use crate::os;
use devyat_capture::audio::devices::AudioInputs;
use devyat_capture::audio::monitor::{AudioMonitor, TEST};
use devyat_capture::audio::note::NoteTaker;
use devyat_capture::audio::permission::{MicrophoneAccess, microphone_access};
use devyat_capture::clock::Epoch;
use devyat_capture::d3d::Device;
use devyat_capture::geometry::PixelRect;
use devyat_capture::preview::Preview;
use devyat_capture::recorder::{FinishedSession, NoteVoice, OnEvent, Recorder, RecorderOptions};
use devyat_capture::sources::Sources;
use devyat_scene::{MidiMessage, SceneEvent};
use devyat_session::{CaptureMode, RecordingPreset, Result, SessionProject, Uuid, VoiceProcessing};
use devyat_voice::{TestResult, decibels};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The real [`Capture`] and [`Devices`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Machine;

impl Capture for Machine {
    fn start(&self, options: RecorderOptions, on_event: OnEvent) -> Result<Arc<dyn Session>> {
        Ok(Arc::new(Recorder::start(options, on_event)?))
    }
}

/// Only names change here: the interface of the recorder is `docs/windows-engine-api.md` §3.1.
impl Session for Recorder {
    fn session_id(&self) -> Uuid {
        Recorder::session_id(self)
    }

    fn folder(&self) -> PathBuf {
        Recorder::folder(self).to_path_buf()
    }

    fn epoch(&self) -> Epoch {
        Recorder::epoch(self)
    }

    fn screen(&self) -> SessionScreen {
        let screen = Recorder::screen(self);
        SessionScreen {
            display_id: json!(screen.display_id),
            x: screen.bounds.x,
            y: screen.bounds.y,
            width: screen.bounds.width,
            height: screen.bounds.height,
            scale: screen.scale,
        }
    }

    fn captures(&self) -> Vec<&'static str> {
        Recorder::captures(self).to_vec()
    }

    fn issues(&self) -> Vec<String> {
        Recorder::issues(self)
    }

    fn take_levels(&self) -> Decibels {
        let levels = Recorder::take_levels(self);
        Decibels {
            microphone_db: levels.microphone_db,
            system_db: levels.system_db,
        }
    }

    fn append_scene(&self, event: SceneEvent) -> Result<()> {
        Recorder::append_scene(self, event)
    }

    fn record_midi(
        &self,
        message: MidiMessage,
        ticks: i64,
        device: &str,
        profile: Option<&str>,
    ) -> Result<()> {
        Recorder::record_midi(self, message, ticks, device, profile)
    }

    fn start_note(&self, folder: &Path, on_voice: NoteVoice) -> Result<NoteTaker> {
        Recorder::start_note(self, folder, on_voice)
    }

    fn set_project(&self, project: Option<SessionProject>) -> Result<()> {
        Recorder::set_project(self, project)
    }

    fn seal(&self) {
        Recorder::seal(self);
    }

    fn stop(&self, trim: Option<PixelRect>) -> Result<FinishedSession> {
        Recorder::stop(self, trim)
    }
}

impl Devices for Machine {
    fn sources(&self, mode: CaptureMode) -> Result<SourceLists> {
        // The windows are looked at in every mode: the apps come from them.
        let now = Sources::current();
        let displays: Vec<Source> = now
            .displays
            .iter()
            .map(|display| Source {
                id: format!("display:{}", display.id),
                label: display.label(),
                display_id: Some(display.id.clone()),
                screen: Some(SessionScreen {
                    display_id: json!(display.id),
                    x: display.pixels.x,
                    y: display.pixels.y,
                    width: display.pixels.width,
                    height: display.pixels.height,
                    scale: display.scale,
                }),
                ..Source::default()
            })
            .collect();
        let sources = if mode == CaptureMode::Window {
            now.windows
                .iter()
                .map(|window| Source {
                    id: format!("window:{}", window.handle),
                    label: window.label(),
                    app_id: Some(window.app.id.clone()),
                    window_title: Some(window.title.clone()),
                    ..Source::default()
                })
                .collect()
        } else {
            displays.clone()
        };
        Ok(SourceLists {
            sources,
            displays,
            microphones: self.microphones()?,
            apps: now
                .apps()
                .into_iter()
                .map(|app| App {
                    id: app.id,
                    name: app.name,
                })
                .collect(),
        })
    }

    fn microphones(&self) -> Result<Vec<Microphone>> {
        let inputs = AudioInputs::current()?;
        Ok(inputs
            .list
            .into_iter()
            .map(|input| Microphone {
                id: input.id,
                name: input.name,
                input_channels: input.format.map_or(0, |format| u32::from(format.channels)),
                sample_rate: input.format.map_or(0, |format| format.sample_rate),
            })
            .collect())
    }

    fn is_microphone_blocked(&self) -> bool {
        microphone_access() == MicrophoneAccess::Blocked
    }

    fn preview(&self, preset: &RecordingPreset) -> Result<Picture> {
        let preview = Preview::capture(&Device::new()?, preset)?;
        Ok(Picture {
            jpeg: preview.jpeg,
            width: preview.width,
            height: preview.height,
            highlight: preview.highlight,
        })
    }

    fn monitor(&self, preset: &RecordingPreset) -> Arc<dyn Monitor> {
        Arc::new(AudioMonitor::start(preset))
    }

    fn free_bytes(&self, folder: &Path) -> Option<i64> {
        os::free_bytes(folder)
    }
}

impl Monitor for AudioMonitor {
    fn take_notes(&self) -> Vec<String> {
        AudioMonitor::take_notes(self)
    }

    fn update(&self, voice: VoiceProcessing) {
        AudioMonitor::update(self, voice);
    }

    fn take_levels(&self) -> Decibels {
        let levels = AudioMonitor::take_levels(self);
        let db = |peak: Option<f32>| peak.map(|peak| f64::from(decibels(peak)));
        Decibels {
            microphone_db: db(levels.microphone),
            system_db: db(levels.system),
        }
    }

    fn set_listening(&self, is_on: bool) {
        AudioMonitor::set_listening(self, is_on);
    }

    fn test(&self) -> Option<TestResult> {
        AudioMonitor::test(self, TEST)
    }

    fn cancel_test(&self) {
        AudioMonitor::cancel_test(self);
    }
}
