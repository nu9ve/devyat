//! The meters of Configuración and the test of the sound (`docs/windows-engine-api.md` §5.3), and `levels`.
//!
//! The interface asks for them while it shows them. They close by themselves while Stalker records, and come back
//! after.

use crate::app::Engine;
use crate::devices::{Decibels, Monitor};
use crate::error::{Answer, Failure, code};
use crate::lock;
use crate::params::Params;
use crate::state::{MonitorView, State};
use serde_json::json;
use stalker_session::VoiceProcessing;
use stalker_voice::TestResult;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const METHODS: &[&str] = &[
    "monitor_start",
    "monitor_stop",
    "monitor_listen",
    "audio_test",
    "levels",
];

/// Notes that are shown; a device that comes and goes could leave many.
const MAX_NOTES: usize = 10;
/// How long a test that was cut may take to be quiet before a recording starts.
const SILENCE: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(crate) struct Control {
    /// Held while the devices open or close, so they never do both.
    turn: Mutex<()>,
    asked: Mutex<Asked>,
}

#[derive(Default)]
struct Asked {
    /// The interface shows the meters.
    is_wanted: bool,
    running: Option<Arc<dyn Monitor>>,
}

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "monitor_start" => {
            let is_running = {
                let mut asked = lock(&engine.monitor.asked);
                asked.is_wanted = true;
                asked.running.is_some()
            };
            if !is_running {
                engine.monitor_timer.after(Duration::ZERO);
            }
            engine.done()
        }
        "monitor_stop" => {
            engine.stop_monitor();
            engine.done()
        }
        "monitor_listen" => {
            let is_on = params.flag("on")?;
            engine.running_monitor()?.set_listening(is_on);
            engine
                .shared
                .update(|state| state.monitor.is_listening = is_on);
            engine.done()
        }
        "audio_test" => engine.start_test(),
        "levels" => Ok(engine.levels()),
        _ => Err(crate::dispatch::unknown(method)),
    }
}

impl Engine {
    fn running_monitor(&self) -> Answer<Arc<dyn Monitor>> {
        lock(&self.monitor.asked)
            .running
            .clone()
            .ok_or_else(|| Failure::new(code::NOT_RUNNING, "Los medidores no están encendidos."))
    }

    /// Opens the sources of the preset, if someone looks and nothing records. The timer's thread runs it: devices
    /// take what they take.
    pub(crate) fn open_monitor(&self) {
        let _turn = lock(&self.monitor.turn);
        self.drop_monitor();
        if !lock(&self.monitor.asked).is_wanted {
            return;
        }
        let preset = self
            .shared
            .read(|state| state.is_idle().then(|| state.preset().cloned()).flatten());
        let Some(preset) = preset else {
            return;
        };
        let monitor = self.devices.monitor(&preset);
        let mut asked = lock(&self.monitor.asked);
        // It was turned off meanwhile. A recording that starts now waits for its turn, and closes it.
        if !asked.is_wanted {
            return;
        }
        let notes = monitor.take_notes();
        asked.running = Some(monitor);
        self.shared.update(|state| {
            state.monitor = MonitorView {
                is_running: true,
                notes,
                // What the last test measured is still true.
                test_result: state.monitor.test_result.take(),
                suggested_gain_db: state.monitor.suggested_gain_db,
                ..MonitorView::default()
            };
        });
    }

    /// Soon, once: a slider moves many times.
    pub(crate) fn restart_monitor(&self) {
        if lock(&self.monitor.asked).is_wanted {
            self.monitor_timer.after(self.timing.monitor);
        }
    }

    pub(crate) fn update_monitor(&self, voice: VoiceProcessing) {
        let running = lock(&self.monitor.asked).running.clone();
        if let Some(monitor) = running {
            monitor.update(voice);
        }
    }

    /// Nobody looks any more.
    pub(crate) fn stop_monitor(&self) {
        lock(&self.monitor.asked).is_wanted = false;
        self.close_monitor();
    }

    /// Frees the devices for a recording. [`Self::restart_monitor`] brings them back.
    pub(crate) fn close_monitor(&self) {
        self.monitor_timer.cancel();
        let _turn = lock(&self.monitor.turn);
        self.drop_monitor();
    }

    /// With the turn.
    fn drop_monitor(&self) {
        let Some(monitor) = lock(&self.monitor.asked).running.take() else {
            return;
        };
        monitor.cancel_test();
        self.shared.update(|state| {
            state.monitor.is_running = false;
            state.monitor.is_listening = false;
            state.monitor.notes.clear();
        });
        drop(monitor);
        // A test holds the devices too, until it sees that it was cut.
        self.shared
            .wait_while(SILENCE, |state| state.monitor.is_testing);
    }

    fn start_test(self: &Arc<Self>) -> Answer {
        let monitor = self.running_monitor()?;
        let target = self.shared.update(|state| {
            if state.monitor.is_testing || !state.is_idle() {
                return Err(Failure::new(code::BUSY, "Ya hay una prueba en curso."));
            }
            let target = state
                .preset()
                .map_or(0.0, |preset| preset.voice.target_db.0);
            state.monitor.is_testing = true;
            state.monitor.suggested_gain_db = None;
            state.monitor.test_result =
                Some("Grabando 3 s… habla normal y reproduce algo en la computadora.".to_owned());
            Ok(target)
        })?;
        let engine = Arc::clone(self);
        let thread = std::thread::Builder::new()
            .name("stalker-audio-test".to_owned())
            .spawn(move || {
                let result = monitor.test();
                drop(monitor);
                engine.shared.update(|state| state.end_test(result, target));
            });
        if let Err(error) = thread {
            self.shared.update(|state| state.end_test(None, target));
            return Err(Failure::new(
                code::INTERNAL,
                format!("No se pudo probar el sonido: {error}."),
            ));
        }
        self.done()
    }

    /// Nothing here waits: it is asked 15 times a second.
    fn levels(&self) -> serde_json::Value {
        let running = lock(&self.monitor.asked).running.clone();
        let monitor = running.map_or_else(Decibels::default, |monitor| {
            let notes = monitor.take_notes();
            if !notes.is_empty() {
                self.shared.update(|state| state.add_monitor_notes(notes));
            }
            monitor.take_levels()
        });
        let session = self
            .recording_session()
            .map_or_else(Decibels::default, |session| session.take_levels());
        json!({
            "microphone_db": session.microphone_db,
            "system_db": session.system_db,
            "note_db": self.notes.level_db(),
            "monitor": monitor,
        })
    }
}

impl State {
    fn add_monitor_notes(&mut self, notes: Vec<String>) {
        let shown = &mut self.monitor.notes;
        for note in notes {
            if shown.len() < MAX_NOTES && !shown.contains(&note) {
                shown.push(note);
            }
        }
    }

    /// `None` when it was cut.
    fn end_test(&mut self, result: Option<TestResult>, target_db: f64) {
        self.monitor.is_testing = false;
        self.monitor.test_result = result.map(|result| describe(&result, target_db));
        self.monitor.suggested_gain_db = result.and_then(|result| result.suggested_gain_db);
    }
}

fn describe(result: &TestResult, target_db: f64) -> String {
    let mut text = format!(
        "Voz procesada: {} · Computadora: {}.",
        peak(result.microphone_peak),
        peak(result.system_peak)
    );
    match (result.speech_db, result.suggested_gain_db) {
        (Some(speech), Some(gain)) => text.push_str(&format!(
            "\nTu voz llega a {speech:.0} dBFS; para {target_db:.0} dB hacen falta {gain:+.0} dB \
             (aplicados en la prueba: {:+.0} dB).",
            result.applied_gain_db
        )),
        _ if result.microphone_peak.is_some() => {
            text.push_str("\nNo hubo voz suficiente para medir; habla al menos 1 s.");
        }
        _ => {}
    }
    text
}

fn peak(peak: Option<f32>) -> String {
    match peak {
        None => "apagado".to_owned(),
        Some(peak) if peak <= 0.000_5 => "silencio".to_owned(),
        Some(peak) => {
            let db = 20.0 * f64::from(peak).log10();
            let clips = if db > -1.0 { " (¡satura!)" } else { "" };
            format!("pico {db:.0} dBFS{clips}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_test_says_what_the_voice_needs() {
        let result = TestResult {
            microphone_peak: Some(0.5),
            system_peak: Some(0.0),
            speech_db: Some(-30.2),
            suggested_gain_db: Some(12.4),
            applied_gain_db: 0.0,
        };
        assert_eq!(
            describe(&result, -18.0),
            "Voz procesada: pico -6 dBFS · Computadora: silencio.\n\
             Tu voz llega a -30 dBFS; para -18 dB hacen falta +12 dB (aplicados en la prueba: +0 dB)."
        );
        let quiet = TestResult {
            microphone_peak: Some(1.0),
            ..TestResult::default()
        };
        assert_eq!(
            describe(&quiet, -18.0),
            "Voz procesada: pico 0 dBFS (¡satura!) · Computadora: apagado.\n\
             No hubo voz suficiente para medir; habla al menos 1 s."
        );
    }
}
