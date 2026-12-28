//! The recording signal for the other apps of the suite, always after the phase of the state.

use crate::app::Engine;
use crate::lock;
use crate::state::Phase;
use nu9ve_ipc::watch::{Wait, Watcher};
use stalker_capture::clock::{self, Epoch};
use stalker_session::{Result, Uuid};
use stalker_suite::signal::qpc_epoch;
use stalker_suite::{SignalPublisher, WallTime};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

pub(crate) struct Signal {
    publisher: SignalPublisher,
    /// What was last published, or tried: a failure is not repeated with each look.
    last: Moment,
}

#[derive(Clone, Debug, Default, PartialEq)]
enum Moment {
    #[default]
    Idle,
    Preparing(Uuid, Vec<&'static str>),
    Recording(Uuid, Epoch, Vec<&'static str>),
    Finalizing,
}

impl Signal {
    pub fn new(publisher: SignalPublisher) -> Self {
        Self {
            publisher,
            last: Moment::Idle,
        }
    }

    pub fn withdraw(&mut self) -> Result<()> {
        self.publisher.withdraw()
    }

    fn publish(&mut self, moment: Moment) -> Result<()> {
        if moment == self.last {
            return Ok(());
        }
        self.last = moment;
        match &self.last {
            Moment::Idle => self.publisher.idle(),
            Moment::Preparing(session, captures) => self.publisher.preparing(session, captures),
            Moment::Recording(session, epoch, captures) => {
                let wall_clock = wall_clock(*epoch);
                self.publisher
                    .recording(session, qpc_epoch(epoch.ticks()), wall_clock, captures)
            }
            Moment::Finalizing => self.publisher.finalizing(WallTime::now()),
        }
    }
}

/// A look at who records after this long, when someone does: one that crashed leaves its file.
const LOOK: Duration = Duration::from_secs(5);

/// Keeps in the state whether an app of the suite records, this one included.
pub(crate) fn follow_suite(engine: &Arc<Engine>, folder: PathBuf) {
    let weak = Arc::downgrade(engine);
    let thread = std::thread::Builder::new()
        .name("stalker-suite-signal".to_owned())
        .spawn(move || {
            let Ok(mut watcher) = Watcher::new(vec![folder.clone()]) else {
                return;
            };
            loop {
                let is_quiet = stalker_suite::signal::is_suite_recording(&folder);
                let Some(engine) = weak.upgrade() else {
                    return;
                };
                engine.shared.try_update(|state| {
                    (state.is_suite_recording != is_quiet)
                        .then(|| state.is_suite_recording = is_quiet)
                });
                drop(engine);
                if watcher.wait_for(is_quiet.then_some(LOOK)) == Wait::Stopped {
                    return;
                }
            }
        });
    if let Err(error) = thread {
        engine.tell(&format!(
            "No se pudo seguir quién graba en la suite: {error}."
        ));
    }
}

/// The time of day at the epoch.
pub(crate) fn wall_clock(epoch: Epoch) -> WallTime {
    let ago_ms = epoch.micros(clock::now()).max(0) / 1_000;
    WallTime::from_unix_ms(WallTime::now().unix_ms() - ago_ms)
}

impl Engine {
    /// Publishes the phase there is now. Whoever comes last publishes the last one, no matter who changed it. A
    /// failure is only told: the signal is a courtesy, and the recording goes on.
    pub(crate) fn publish_signal(&self) {
        let mut signal = lock(&self.signal);
        let moment = self.shared.read(|state| {
            let recording = &state.recording;
            let captures = || recording.captures.clone();
            match (recording.phase, &recording.pending_id) {
                (Phase::Countdown | Phase::Preparing, Some(id)) => {
                    Moment::Preparing(id.clone(), captures())
                }
                (Phase::Recording, _) => match (&recording.session_id, recording.epoch) {
                    (Some(id), Some(epoch)) => Moment::Recording(id.clone(), epoch, captures()),
                    _ => Moment::Idle,
                },
                (Phase::Stopping, _) => Moment::Finalizing,
                _ => Moment::Idle,
            }
        });
        if let Err(error) = signal.publish(moment) {
            self.shared.try_update(|state| {
                (!state.is_idle()).then(|| {
                    let issue = format!("Señal de grabación: {}", error.message);
                    state.recording.add_issue(issue);
                })
            });
        }
    }
}
