//! The meters of Configuración: levels, a short test and listening to oneself. Only while that page is in sight,
//! and never while recording.
//!
//! The voice goes through the same processor as `mic.wav`, in [`stalker_voice::MonitorMeter`], so what is heard
//! is what will be recorded.

use super::devices::{AudioInputs, InputChoice};
use super::microphone::MicrophoneCapture;
use super::permission::{self, MicrophoneAccess};
use super::playback::Playback;
use super::system::{SystemCapture, SystemOptions};
use super::{AudioBuffer, AudioEvent, AudioFormat, AudioSink, code};
use crate::Error;
use crate::clock::{self, TICKS_PER_SECOND};
use stalker_session::{RecordingPreset, SystemAudioScope, VoiceProcessing};
use stalker_voice::{Levels, MonitorMeter, TestResult};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// How long the test of Configuración records.
pub const TEST: Duration = Duration::from_secs(3);
/// How often the end of a playback is looked for.
const LOOK: Duration = Duration::from_millis(50);
/// An output that failed is not opened again before this.
const REST: i64 = TICKS_PER_SECOND;

/// Listens to the sources of a preset. Dropping it closes the devices.
pub struct AudioMonitor {
    // The captures go first: nothing calls the rest after them.
    _microphone: Option<MicrophoneCapture>,
    _system: Option<SystemCapture>,
    shared: Arc<Shared>,
}

struct Shared {
    meter: Mutex<MonitorMeter>,
    listener: Mutex<Listener>,
    notes: Mutex<Vec<String>>,
    test: Mutex<Test>,
    woken: Condvar,
}

#[derive(Default)]
struct Listener {
    is_on: bool,
    playback: Option<Playback>,
    opened: i64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Test {
    #[default]
    None,
    Running,
    Cancelled,
}

impl AudioMonitor {
    /// Opens the sources that the preset has on. It takes the time that the devices take, so call it away from the
    /// window's thread. A source that does not open leaves its reason in [`Self::take_notes`], and no level.
    pub fn start(preset: &RecordingPreset) -> Self {
        let meter = |microphone, system| MonitorMeter::new(preset.voice, microphone, system);
        let shared = Arc::new(Shared {
            meter: Mutex::new(meter(true, true)),
            listener: Mutex::default(),
            notes: Mutex::default(),
            test: Mutex::default(),
            woken: Condvar::new(),
        });
        let microphone = preset
            .microphone_enabled
            .then(|| open_microphone(preset, &shared))
            .and_then(|opened| shared.keep(opened));
        let system = preset
            .system_audio_enabled
            .then(|| open_system(preset, &shared))
            .and_then(|opened| shared.keep(opened));
        *lock(&shared.meter) = meter(microphone.is_some(), system.is_some());
        Self {
            _microphone: microphone,
            _system: system,
            shared,
        }
    }

    /// What the person should know since the last call: sources that did not open, or that were lost later.
    pub fn take_notes(&self) -> Vec<String> {
        std::mem::take(&mut lock(&self.shared.notes))
    }

    /// Another channel, gain or limiter, without opening anything again.
    pub fn update(&self, voice: VoiceProcessing) {
        lock(&self.shared.meter).update(voice);
    }

    /// The peaks since the last call, `None` for a source that is not on. Ask at 15 Hz or less.
    pub fn take_levels(&self) -> Levels {
        lock(&self.shared.meter).take_levels()
    }

    /// Plays the processed voice as it arrives. With speakers it feeds back: the switch has to ask for headphones.
    pub fn set_listening(&self, is_on: bool) {
        let closed = {
            let mut listener = lock(&self.shared.listener);
            listener.is_on = is_on;
            listener.opened = 0;
            if is_on {
                None
            } else {
                listener.playback.take()
            }
        };
        // It waits for its thread, without holding the capture back.
        drop(closed);
    }

    /// Records `length` of what is on, in memory, and then plays the processed voice followed by the computer's
    /// audio. It returns when both were heard. `None` when [`Self::cancel_test`] cut it, or with another one running.
    pub fn test(&self, length: Duration) -> Option<TestResult> {
        let shared = &*self.shared;
        {
            let mut test = lock(&shared.test);
            if *test != Test::None {
                return None;
            }
            *test = Test::Running;
        }
        lock(&shared.meter).start_test();
        shared.rest(length);
        let take = lock(&shared.meter).finish_test();
        let result = take.map(|take| {
            let voice = AudioFormat {
                sample_rate: take.voice_rate,
                channels: 1,
            };
            let system = AudioFormat {
                sample_rate: take.system_rate,
                channels: take.system_channels as u16,
            };
            shared.play(voice, take.voice);
            shared.play(system, take.system);
            take.result
        });
        let ended = std::mem::take(&mut *lock(&shared.test));
        result.filter(|_| ended == Test::Running)
    }

    /// Ends the test at once, from another thread.
    pub fn cancel_test(&self) {
        let mut test = lock(&self.shared.test);
        if *test == Test::Running {
            *test = Test::Cancelled;
            self.shared.woken.notify_all();
        }
    }
}

fn open_microphone(
    preset: &RecordingPreset,
    shared: &Arc<Shared>,
) -> Result<MicrophoneCapture, String> {
    if permission::microphone_access() == MicrophoneAccess::Blocked {
        return Err(permission::blocked().message);
    }
    let told = |error: Error| {
        if error.code == code::NO_MICROPHONE {
            "El micrófono elegido no está conectado.".to_owned()
        } else {
            error.message
        }
    };
    let inputs = AudioInputs::current().map_err(told)?;
    let asked = preset.microphone_device_id.as_deref();
    // As on the Mac, what is measured without the chosen one is the system's.
    let choice = match inputs.or_default(asked) {
        Some(chosen) if !chosen.fell_back => InputChoice::from(asked),
        _ => InputChoice::Default,
    };
    let sink = Arc::new(Microphone(Arc::clone(shared)));
    MicrophoneCapture::start(choice, sink).map_err(told)
}

fn open_system(preset: &RecordingPreset, shared: &Arc<Shared>) -> Result<SystemCapture, String> {
    let sink = Arc::new(System(Arc::clone(shared)));
    SystemCapture::start(SystemOptions::from(preset), sink).map_err(|error| {
        let what = if preset.system_audio_scope == SystemAudioScope::All {
            "Audio de la computadora"
        } else {
            "Audio por app"
        };
        format!("{what}: {}", error.message)
    })
}

struct Microphone(Arc<Shared>);

impl AudioSink for Microphone {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        let AudioFormat {
            sample_rate,
            channels,
        } = buffer.format;
        let voice =
            lock(&self.0.meter).microphone(buffer.samples, usize::from(channels), sample_rate);
        self.0.hear(&voice, sample_rate);
    }

    fn event(&self, event: AudioEvent) {
        self.0.note(event);
    }

    fn ended(&self, error: Error) {
        self.0.tell(error.message);
    }
}

struct System(Arc<Shared>);

impl AudioSink for System {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        let AudioFormat {
            sample_rate,
            channels,
        } = buffer.format;
        lock(&self.0.meter).system(buffer.samples, usize::from(channels), sample_rate);
    }

    fn event(&self, event: AudioEvent) {
        self.0.note(event);
    }

    fn ended(&self, error: Error) {
        self.0.tell(error.message);
    }
}

impl Shared {
    fn keep<T>(&self, opened: Result<T, String>) -> Option<T> {
        opened.map_err(|note| self.tell(note)).ok()
    }

    fn note(&self, event: AudioEvent) {
        match event {
            AudioEvent::Opened { .. } => {}
            AudioEvent::Lost(error) => self.tell(error.message),
            AudioEvent::Notice(message) => self.tell(message),
        }
    }

    fn tell(&self, note: String) {
        lock(&self.notes).push(note);
    }

    /// Plays the live voice, when it is on.
    fn hear(&self, voice: &[f32], sample_rate: u32) {
        let mut listener = lock(&self.listener);
        if !listener.is_on {
            return;
        }
        let format = AudioFormat {
            sample_rate,
            channels: 1,
        };
        let is_usable = listener
            .playback
            .as_ref()
            .is_some_and(|playback| playback.format() == format && !playback.is_over());
        if !is_usable {
            let now = clock::now();
            if now - listener.opened < REST {
                return;
            }
            listener.opened = now;
            listener.playback = Playback::live(format).ok();
        }
        if let Some(playback) = &listener.playback {
            playback.push(voice);
        }
    }

    /// Plays a part of the test to its end, or until it is cancelled.
    fn play(&self, format: AudioFormat, samples: Vec<f32>) {
        if samples.is_empty() || format.sample_rate == 0 || format.channels == 0 {
            return;
        }
        if let Ok(playback) = Playback::of(format, samples) {
            while !playback.is_over() && !self.rest(LOOK) {}
        }
    }

    /// Waits. True, at once, when the test was cancelled.
    fn rest(&self, length: Duration) -> bool {
        let test = lock(&self.test);
        let waited = self
            .woken
            .wait_timeout_while(test, length, |test| *test == Test::Running)
            .unwrap_or_else(PoisonError::into_inner);
        *waited.0 != Test::Running
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silent() -> RecordingPreset {
        let mut preset = RecordingPreset::new("Prueba").unwrap();
        preset.microphone_enabled = false;
        preset.system_audio_enabled = false;
        preset
    }

    #[test]
    fn without_sources_there_is_nothing_to_measure() {
        let monitor = AudioMonitor::start(&silent());
        assert_eq!(monitor.take_levels(), Levels::default());
        assert_eq!(monitor.take_notes(), Vec::<String>::new());
        let result = monitor.test(Duration::ZERO).unwrap();
        assert_eq!(result.microphone_peak, None);
        assert_eq!(result.speech_db, None);
        // And another one can follow.
        assert!(monitor.test(Duration::ZERO).is_some());
    }

    #[test]
    fn a_test_can_be_cancelled() {
        let monitor = AudioMonitor::start(&silent());
        monitor.cancel_test();
        std::thread::scope(|scope| {
            let test = scope.spawn(|| monitor.test(Duration::from_secs(60)));
            while !test.is_finished() {
                monitor.cancel_test();
                std::thread::yield_now();
            }
            assert_eq!(test.join().unwrap(), None);
        });
    }

    /// Listens to this machine for three seconds, and plays them.
    #[test]
    #[ignore = "usa el micrófono y la salida de audio"]
    fn a_test_with_the_devices_of_this_machine() {
        let mut preset = silent();
        preset.microphone_enabled = true;
        preset.system_audio_enabled = true;
        let monitor = AudioMonitor::start(&preset);
        println!("{:?}", monitor.take_notes());
        println!("{:?}", monitor.test(TEST));
        println!("{:?}", monitor.take_levels());
    }
}
