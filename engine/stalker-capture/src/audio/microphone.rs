//! One input of the machine, with the rate it has in Windows and every channel, without processing.

use super::client::Stream;
use super::devices::{self, AudioInput, DeviceChange, DeviceWatcher, InputChoice};
use super::permission::microphone_error;
use super::worker::{Control, Worker, wait};
use super::{AudioBuffer, AudioEvent, AudioSink, code as sound};
use crate::{Error, Result, code};
use std::sync::Arc;
use std::sync::mpsc::{Sender, channel};
use windows::Win32::Media::Audio::IMMDeviceEnumerator;

/// How often a lost device is looked for when nobody tells that it is back, in milliseconds.
const RETRY: u32 = 1_000;
/// The wait while everything goes well: the device or a change ends it before.
const IDLE: u32 = 5_000;

/// A running microphone. Dropping it stops it: no call to its sink is in progress or comes after.
///
/// With [`InputChoice::Default`] it moves to the new input when the person changes it in Windows. In both cases,
/// a device that goes away is opened again as soon as it is there; its sink learns it by [`AudioEvent`].
pub struct MicrophoneCapture {
    input: AudioInput,
    _worker: Worker,
}

impl MicrophoneCapture {
    /// Opens the input before returning. It fails with [`sound::MICROPHONE_BLOCKED`] when Windows does not let
    /// anyone hear it, and with [`sound::NO_MICROPHONE`] when it is not connected.
    pub fn start(choice: InputChoice, sink: Arc<dyn AudioSink>) -> Result<Self> {
        let (ready, is_ready) = channel();
        let worker = Worker::start("stalker-mic", move |control| {
            Session::run(&choice, &*sink, control, &ready);
        })?;
        let input = is_ready.recv().map_err(|_| {
            Error::new(code::CAPTURE, "El hilo del micrófono se detuvo sin avisar.")
        })??;
        Ok(Self {
            input,
            _worker: worker,
        })
    }

    /// The input it started with. [`AudioEvent::Opened`] tells the next ones.
    pub fn input(&self) -> &AudioInput {
        &self.input
    }

    /// The same as dropping it.
    pub fn stop(self) {}
}

/// An open input.
struct Open {
    stream: Stream,
    input: AudioInput,
}

/// Why an open input was left.
enum Left {
    Stopped,
    /// The device failed or another one took its place.
    Moved,
}

struct Session<'a> {
    choice: &'a InputChoice,
    sink: &'a dyn AudioSink,
    control: &'a Control,
    enumerator: IMMDeviceEnumerator,
}

impl Session<'_> {
    /// The body of the thread.
    fn run(
        choice: &InputChoice,
        sink: &dyn AudioSink,
        control: &Arc<Control>,
        ready: &Sender<Result<AudioInput>>,
    ) {
        let opened = devices::enumerator().and_then(|enumerator| {
            let session = Session {
                choice,
                sink,
                control,
                enumerator,
            };
            let open = session.open()?;
            Ok((session, open))
        });
        let (session, open) = match opened {
            Ok(opened) => opened,
            Err(error) => {
                let _ = ready.send(Err(error));
                return;
            }
        };
        // Without the notices of Windows, the retries still find the device.
        let woken = Arc::clone(control);
        let _watcher = DeviceWatcher::start(move |change| {
            if !matches!(change, DeviceChange::DefaultOutput(_)) {
                woken.change();
            }
        });
        // What changed before the notices began.
        control.change();
        // The sink learns the format before the first buffer.
        sink.event(open.opened());
        let _ = ready.send(Ok(open.input.clone()));
        session.record(open);
    }

    fn open(&self) -> Result<Open> {
        let what = "No se pudo abrir el micrófono";
        let device = devices::find_input(&self.enumerator, self.choice)
            .map_err(|error| microphone_error(what, &error))?
            .ok_or_else(|| match self.choice {
                InputChoice::Default => devices::none(),
                InputChoice::Device(_) => devices::missing(),
            })?;
        let mut input =
            devices::describe(&device).map_err(|error| microphone_error(what, &error))?;
        let stream = Stream::microphone(&device).map_err(|error| microphone_error(what, &error))?;
        input.format = Some(stream.format());
        Ok(Open { stream, input })
    }

    /// Delivers one input after another until it is stopped.
    fn record(&self, mut open: Open) {
        loop {
            if let Left::Stopped = self.deliver(&mut open) {
                return;
            }
            // Closed first: some drivers do not open twice.
            drop(open);
            open = match self.open_again() {
                Some(next) => next,
                None => return,
            };
            self.sink.event(open.opened());
        }
    }

    fn deliver(&self, open: &mut Open) -> Left {
        let format = open.stream.format();
        let mut is_mute = true;
        loop {
            if self.control.is_stopped() {
                return Left::Stopped;
            }
            if self.control.take_change() && self.is_other(&open.input.id) {
                return Left::Moved;
            }
            wait(&[self.control.wake.raw(), open.stream.ready()], IDLE);
            let read = open.stream.read(|packet| {
                is_mute = false;
                self.sink.buffer(AudioBuffer {
                    samples: packet.samples,
                    format,
                    ticks: packet.ticks,
                    is_discontinuous: packet.is_discontinuous,
                });
            });
            if read.is_err() {
                if is_mute {
                    // One that opens and fails at once is not asked again without rest.
                    wait(&[self.control.wake.raw()], RETRY);
                }
                return Left::Moved;
            }
        }
    }

    /// Whether the choice means another device now, or this one is gone.
    fn is_other(&self, id: &str) -> bool {
        match devices::find_input(&self.enumerator, self.choice) {
            Ok(Some(device)) => devices::id_of(&device).is_ok_and(|now| now != id),
            Ok(None) => true,
            // What the open device says next is what counts.
            Err(_) => false,
        }
    }

    /// Waits for the input to be there. `None` when there is nothing else to wait for.
    fn open_again(&self) -> Option<Open> {
        let mut is_told = false;
        while !self.control.is_stopped() {
            match self.open() {
                Ok(open) => return Some(open),
                Err(error) if error.code == sound::MICROPHONE_BLOCKED => {
                    self.sink.ended(error);
                    return None;
                }
                Err(error) => {
                    if !is_told {
                        is_told = true;
                        self.sink.event(AudioEvent::Lost(error));
                    }
                }
            }
            wait(&[self.control.wake.raw()], RETRY);
            self.control.take_change();
        }
        None
    }
}

impl Open {
    fn opened(&self) -> AudioEvent {
        AudioEvent::Opened {
            name: self.input.name.clone(),
            format: self.stream.format(),
        }
    }
}
