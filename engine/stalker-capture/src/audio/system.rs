//! What the computer plays: everything, everything but one app, or only some apps. Always as
//! [`AudioFormat::SYSTEM`].
//!
//! Windows captures by trees of processes, on any output. «Everything» is everything but Stalker's own tree, as
//! on the Mac. It leaves out one tree per capture, so with an app left out Stalker's sounds are recorded. «Only
//! some apps» is one capture for each tree, added here; one that opens later joins, and one that closes leaves.
//!
//! In silence Windows delivers nothing, and neither does this: each buffer says when it sounds, and its reader
//! fills the rest.

use super::client::Stream;
use super::devices::{self, DeviceChange, DeviceWatcher};
use super::mixer::{Follower, Mixer, frame_of, ticks_of};
use super::processes::{self, AppFinder};
use super::worker::{Control, Worker, wait};
use super::{AudioBuffer, AudioEvent, AudioFormat, AudioSink};
use crate::clock::{self, TICKS_PER_SECOND};
use crate::com::failed;
use crate::{Error, Result, code};
use stalker_session::{RecordingPreset, SystemAudioScope};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Media::Audio::{
    IMMDeviceEnumerator, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE,
    PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
};

/// How often the apps are looked for, and a source that does not open is tried again.
const REFRESH: i64 = TICKS_PER_SECOND;
/// The rest of a source that failed.
const RETRY: i64 = TICKS_PER_SECOND / 10;
/// The same as [`REFRESH`] while there is nothing to look for.
const IDLE: i64 = 5 * TICKS_PER_SECOND;
/// What the apps are waited for before adding them: more than Windows takes to deliver a buffer.
const LATENCY: i64 = 6 * TICKS_PER_SECOND / 100;
/// How often the sum is delivered while there is one.
const FLUSH: i64 = 2 * TICKS_PER_SECOND / 100;
/// Trees captured at once. Windows waits for 64 things at most.
const TREES: usize = 32;

const NAME: &str = "Audio de la computadora";

/// What to capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SystemOptions {
    pub scope: SystemAudioScope,
    /// Ids of the apps of the scope, as in [`crate::apps::AppIdentity`].
    pub apps: Vec<String>,
}

impl From<&RecordingPreset> for SystemOptions {
    fn from(preset: &RecordingPreset) -> Self {
        Self {
            scope: preset.system_audio_scope,
            apps: preset.system_audio_bundle_ids.clone(),
        }
    }
}

/// A running capture. Dropping it stops it: no call to its sink is in progress or comes after.
pub struct SystemCapture(Worker);

impl SystemCapture {
    /// Opens the sources before returning. Apps that are not open yet are not an error: they join when they are.
    pub fn start(options: SystemOptions, sink: Arc<dyn AudioSink>) -> Result<Self> {
        if options.scope == SystemAudioScope::ExcludeApps && options.apps.len() > 1 {
            return Err(Error::new(
                code::INVALID_CONFIGURATION,
                "En Windows sólo se puede excluir el audio de una app. Deja una en la lista.",
            ));
        }
        let (ready, is_ready) = channel();
        let worker = Worker::start("stalker-system-audio", move |control| {
            Session::run(options, &*sink, control, &ready);
        })?;
        is_ready.recv().map_err(|_| {
            Error::new(
                code::CAPTURE,
                "El hilo del audio de la computadora se detuvo sin avisar.",
            )
        })??;
        Ok(Self(worker))
    }

    /// The same as dropping it.
    pub fn stop(self) {
        drop(self.0);
    }
}

/// What one stream captures.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    /// Everything but the tree of this process.
    Without(u32),
    /// Only the tree of this process.
    Only(u32),
    /// Everything an output plays, for a Windows that cannot leave a tree out.
    Output(String),
}

struct Source {
    target: Target,
    stream: Stream,
    follower: Follower,
}

/// The targets of a scope, from the trees of its apps.
fn targets(scope: SystemAudioScope, own: u32, trees: &[u32]) -> Vec<Target> {
    match scope {
        SystemAudioScope::All => vec![Target::Without(own)],
        // Until the app opens, there is nothing of it to leave out.
        SystemAudioScope::ExcludeApps => {
            vec![Target::Without(trees.first().copied().unwrap_or(own))]
        }
        SystemAudioScope::OnlyApps => trees
            .iter()
            .copied()
            .take(TREES)
            .map(Target::Only)
            .collect(),
    }
}

struct Session<'a> {
    scope: SystemAudioScope,
    finder: AppFinder,
    own: u32,
    sink: &'a dyn AudioSink,
    control: &'a Control,
    enumerator: IMMDeviceEnumerator,
    /// Trees cannot be left out in this Windows.
    uses_output: bool,
    sources: Vec<Source>,
    /// Joins what is delivered without adding, also when its source is opened again.
    follower: Follower,
    mixer: Mixer,
    mixed: Vec<f32>,
    /// The sink knows that nothing arrives.
    is_lost: bool,
}

impl Session<'_> {
    /// The body of the thread.
    fn run(
        options: SystemOptions,
        sink: &dyn AudioSink,
        control: &Arc<Control>,
        ready: &Sender<Result<()>>,
    ) {
        let enumerator = match devices::enumerator() {
            Ok(enumerator) => enumerator,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        let mut session = Session {
            scope: options.scope,
            finder: AppFinder::new(options.apps),
            own: processes::own_root(&processes::running()),
            sink,
            control,
            enumerator,
            uses_output: false,
            sources: Vec::new(),
            follower: Follower::default(),
            mixer: Mixer::default(),
            mixed: Vec::new(),
            is_lost: false,
        };
        if let Err(error) = session.open_first() {
            let _ = ready.send(Err(error));
            return;
        }
        // Without the notices of Windows, the periodic check still finds the new output.
        let woken = Arc::clone(control);
        let _watcher = DeviceWatcher::start(move |change| {
            if matches!(change, DeviceChange::DefaultOutput(_)) {
                woken.change();
            }
        });
        sink.event(opened());
        if session.sources.is_empty() {
            sink.event(AudioEvent::Notice(
                "Ninguna de las apps elegidas está abierta. Su audio se graba en cuanto se abran."
                    .into(),
            ));
        }
        let _ = ready.send(Ok(()));
        session.record();
    }

    fn open_first(&mut self) -> Result<()> {
        let Err(error) = self.refresh() else {
            return Ok(());
        };
        if self.scope != SystemAudioScope::All {
            return Err(error);
        }
        self.uses_output = true;
        self.refresh()?;
        self.sink.event(AudioEvent::Notice(
            "Este Windows no permite dejar fuera los sonidos de Stalker: se graban con el resto."
                .into(),
        ));
        Ok(())
    }

    fn wanted(&mut self) -> Result<Vec<Target>> {
        if self.uses_output {
            let output = devices::default_output(&self.enumerator)
                .and_then(|device| device.map(|device| devices::id_of(&device)).transpose())
                .map_err(|error| wrong(&error))?
                .ok_or_else(|| Error::new(code::CAPTURE, "No hay ninguna salida de audio."))?;
            return Ok(vec![Target::Output(output)]);
        }
        let trees = if self.scope == SystemAudioScope::All {
            Vec::new()
        } else {
            self.finder.roots(&processes::running())
        };
        Ok(targets(self.scope, self.own, &trees))
    }

    /// Closes what is not wanted any more and opens what is missing. An error means that nothing is captured.
    fn refresh(&mut self) -> Result<()> {
        let wanted = self.wanted()?;
        self.sources
            .retain(|source| wanted.contains(&source.target));
        let mut failure = None;
        for target in &wanted {
            if self.sources.iter().any(|source| source.target == *target) {
                continue;
            }
            match self.open(target) {
                Ok(stream) => self.sources.push(Source {
                    target: target.clone(),
                    stream,
                    follower: Follower::default(),
                }),
                Err(error) => failure = Some(error),
            }
        }
        match failure {
            // One app that does not open, maybe because it is closing, does not take the others away.
            Some(error) if self.sources.is_empty() => Err(wrong(&error)),
            _ => Ok(()),
        }
    }

    fn open(&self, target: &Target) -> windows::core::Result<Stream> {
        match target {
            Target::Without(process) => {
                Stream::process(*process, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)
            }
            Target::Only(process) => {
                Stream::process(*process, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)
            }
            Target::Output(_) => devices::default_output(&self.enumerator)?
                .ok_or_else(windows::core::Error::empty)
                .and_then(|device| Stream::output(&device)),
        }
    }

    /// Captures until it is stopped.
    fn record(&mut self) {
        let mut next_refresh = clock::now() + self.period();
        while !self.control.is_stopped() {
            self.wait(next_refresh);
            if !self.read() {
                next_refresh = next_refresh.min(clock::now() + RETRY);
            }
            self.deliver_mix(clock::now() - LATENCY);
            if self.control.take_change() || clock::now() >= next_refresh {
                match self.refresh() {
                    Ok(()) if self.is_lost => {
                        self.is_lost = false;
                        self.sink.event(opened());
                    }
                    Ok(()) => {}
                    Err(error) if !self.is_lost => {
                        self.is_lost = true;
                        self.sink.event(AudioEvent::Lost(error));
                    }
                    Err(_) => {}
                }
                next_refresh = clock::now() + self.period();
            }
        }
        self.deliver_mix(i64::MAX);
        let late = self.mixer.late() / u64::from(AudioFormat::SYSTEM.sample_rate);
        if late > 0 {
            self.sink.event(AudioEvent::Notice(format!(
                "Faltan {late} s del audio de las apps: Windows los entregó tarde."
            )));
        }
    }

    fn period(&self) -> i64 {
        if self.scope == SystemAudioScope::All && !self.is_lost {
            IDLE
        } else {
            REFRESH
        }
    }

    fn wait(&self, next_refresh: i64) {
        let mut events = vec![self.control.wake.raw()];
        events.extend(self.sources.iter().map(|source| source.stream.ready()));
        let left = next_refresh - clock::now();
        let left = if self.mixer.is_empty() {
            left
        } else {
            left.min(FLUSH)
        };
        let milliseconds = left.max(0) / (TICKS_PER_SECOND / 1_000) + 1;
        wait(&events, milliseconds as u32);
    }

    /// Takes what every source has. False when one stopped working, and it is closed.
    fn read(&mut self) -> bool {
        let adds = self.scope == SystemAudioScope::OnlyApps;
        let (sink, mixer, joined) = (self.sink, &mut self.mixer, &mut self.follower);
        let before = self.sources.len();
        self.sources.retain_mut(|source| {
            let follower = &mut source.follower;
            source
                .stream
                .read(|packet| {
                    if adds {
                        if let Some((start, samples)) = follower.join(packet.ticks, packet.samples)
                        {
                            mixer.add(start, samples);
                        }
                    } else if let Some((start, samples)) = joined.join(packet.ticks, packet.samples)
                    {
                        sink.buffer(AudioBuffer {
                            is_discontinuous: packet.is_discontinuous,
                            ..buffer(start, samples)
                        });
                    }
                })
                .is_ok()
        });
        self.sources.len() == before
    }

    /// Delivers what sounded before `instant`, when every app already gave it.
    fn deliver_mix(&mut self, instant: i64) {
        let until = if instant == i64::MAX {
            i64::MAX
        } else {
            frame_of(instant)
        };
        if let Some(start) = self.mixer.take(until, &mut self.mixed) {
            self.sink.buffer(buffer(start, &self.mixed));
        }
    }
}

fn buffer(start: i64, samples: &[f32]) -> AudioBuffer<'_> {
    AudioBuffer {
        samples,
        format: AudioFormat::SYSTEM,
        ticks: ticks_of(start),
        is_discontinuous: false,
    }
}

fn opened() -> AudioEvent {
    AudioEvent::Opened {
        name: NAME.to_owned(),
        format: AudioFormat::SYSTEM,
    }
}

fn wrong(error: &windows::core::Error) -> Error {
    failed(
        code::CAPTURE,
        "No se pudo capturar el audio de la computadora",
        error,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_scope_knows_what_to_capture() {
        use SystemAudioScope::{All, ExcludeApps, OnlyApps};
        assert_eq!(targets(All, 7, &[]), [Target::Without(7)]);
        assert_eq!(targets(ExcludeApps, 7, &[20, 30]), [Target::Without(20)]);
        // The app is not open: only Stalker is left out.
        assert_eq!(targets(ExcludeApps, 7, &[]), [Target::Without(7)]);
        assert!(targets(OnlyApps, 7, &[]).is_empty());
        assert_eq!(
            targets(OnlyApps, 7, &[20, 30]),
            [Target::Only(20), Target::Only(30)]
        );
        let many: Vec<u32> = (1..100).collect();
        assert_eq!(targets(OnlyApps, 7, &many).len(), TREES);
    }

    #[test]
    fn two_apps_cannot_be_left_out() {
        struct Nobody;
        impl AudioSink for Nobody {
            fn buffer(&self, _: AudioBuffer<'_>) {}
            fn ended(&self, _: Error) {}
        }
        let options = SystemOptions {
            scope: SystemAudioScope::ExcludeApps,
            apps: vec!["uno.exe".into(), "dos.exe".into()],
        };
        let error = SystemCapture::start(options, Arc::new(Nobody))
            .err()
            .unwrap();
        assert_eq!(error.code, code::INVALID_CONFIGURATION);
    }
}
