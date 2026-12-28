//! The microphone of a voice note, into the raw capture of its folder.
//!
//! While a session records, its microphone also feeds the note: [`NoteTaker`] is one more [`AudioSink`] for its
//! buffers, and no device is opened twice. Otherwise [`NoteMicrophone`] opens the one of the preset. Either way,
//! [`super::m4a::render_note`] turns the capture into the note's audio.

use super::devices::{self, AudioInputs, InputChoice};
use super::microphone::MicrophoneCapture;
use super::permission::{self, MicrophoneAccess};
use super::queue::{Block, BlockQueue, Work};
use super::{AudioBuffer, AudioEvent, AudioSink};
use crate::clock;
use crate::{Error, Result, code};
use stalker_session::VoiceProcessing;
use stalker_voice::notes::{self, MicProblem, MicProblemKind};
use stalker_voice::{NoteCapture, SILENCE_DB};
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(5);

/// What a note has so far, or what it took once it is finished.
#[derive(Clone, Debug, PartialEq)]
pub struct NoteTaken {
    pub duration_s: f64,
    /// `None` before the first buffer.
    pub sample_rate: Option<u32>,
    /// When its first sample sounded, in the ticks of [`crate::clock`].
    pub first_ticks: Option<i64>,
    /// RMS of the last buffer, before the gain, for the wave of the bubble.
    pub level_db: f32,
    /// RMS of the loudest buffer.
    pub peak_db: f32,
    /// Why it stopped keeping sound. What it had until then stays.
    pub failure: Option<String>,
}

impl Default for NoteTaken {
    fn default() -> Self {
        Self {
            duration_s: 0.0,
            sample_rate: None,
            first_ticks: None,
            level_db: SILENCE_DB,
            peak_db: SILENCE_DB,
            failure: None,
        }
    }
}

/// Keeps the voice of one note, on a thread of its own. Dropping it closes the capture.
pub struct NoteTaker {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Default)]
struct Shared {
    queue: BlockQueue,
    taken: Mutex<NoteTaken>,
    /// The microphone is gone, for now.
    is_lost: Mutex<bool>,
}

impl NoteTaker {
    /// `folder` is the note's and exists. Nothing is written before the first buffer.
    ///
    /// `on_voice` gets each piece of the voice, mono and before the gain, with its rate: it is what the live
    /// transcription listens to. It runs on the thread of the note, after the piece reached the file.
    pub fn start(
        folder: &Path,
        voice: VoiceProcessing,
        on_voice: impl FnMut(&[f32], u32) + Send + 'static,
    ) -> Result<Self> {
        let shared = Arc::new(Shared::default());
        let worker = Arc::clone(&shared);
        let folder = folder.to_owned();
        let thread = std::thread::Builder::new()
            .name("stalker-note".to_owned())
            .spawn(move || worker.run(&folder, voice, on_voice))
            .map_err(|error| {
                Error::new(
                    code::CAPTURE,
                    format!("No se pudo iniciar el hilo de la nota: {error}."),
                )
            })?;
        Ok(Self {
            shared,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// What there is now.
    pub fn taken(&self) -> NoteTaken {
        lock(&self.shared.taken).clone()
    }

    /// The way into this note for a microphone that somebody else has open.
    pub(crate) fn feed(&self) -> NoteFeed {
        NoteFeed(Arc::downgrade(&self.shared))
    }

    /// Writes what waits and closes the capture. Stop feeding it first.
    pub fn finish(&self) -> NoteTaken {
        self.shared.queue.finish(clock::now());
        let thread = lock(&self.thread).take();
        // `on_voice` runs in that thread, which cannot wait for itself.
        if let Some(thread) = thread
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
        self.taken()
    }

    /// What is wrong with the microphone, `elapsed` after the note began.
    fn problem(&self, elapsed: Duration) -> Option<MicProblemKind> {
        if *lock(&self.shared.is_lost) {
            return Some(MicProblemKind::NoDevice);
        }
        let peak_db = lock(&self.shared.taken).peak_db;
        notes::check(peak_db, elapsed.as_secs_f64())
    }
}

impl Drop for NoteTaker {
    fn drop(&mut self) {
        self.finish();
    }
}

impl AudioSink for NoteTaker {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        self.shared.queue.push(buffer);
    }

    fn event(&self, event: AudioEvent) {
        self.shared.event(&event);
    }

    fn ended(&self, error: Error) {
        self.shared.ended(error);
    }
}

/// A note that takes the microphone of a session. It does not keep the note alive: once the [`NoteTaker`] is
/// gone, what arrives here goes nowhere.
pub(crate) struct NoteFeed(Weak<Shared>);

impl NoteFeed {
    pub fn is_open(&self) -> bool {
        self.0.strong_count() > 0
    }

    pub fn buffer(&self, buffer: AudioBuffer<'_>) {
        if let Some(note) = self.0.upgrade() {
            note.queue.push(buffer);
        }
    }

    pub fn event(&self, event: &AudioEvent) {
        if let Some(note) = self.0.upgrade() {
            note.event(event);
        }
    }

    pub fn ended(&self, error: Error) {
        if let Some(note) = self.0.upgrade() {
            note.ended(error);
        }
    }
}

impl Shared {
    fn event(&self, event: &AudioEvent) {
        let is_lost = match event {
            AudioEvent::Opened { .. } => false,
            AudioEvent::Lost(_) => true,
            AudioEvent::Notice(_) => return,
        };
        *lock(&self.is_lost) = is_lost;
    }

    fn ended(&self, error: Error) {
        *lock(&self.is_lost) = true;
        self.fail(error.message);
    }

    fn fail(&self, message: String) {
        lock(&self.taken).failure.get_or_insert(message);
    }

    /// The body of the thread.
    fn run(&self, folder: &Path, voice: VoiceProcessing, mut on_voice: impl FnMut(&[f32], u32)) {
        let mut capture = None;
        let mut is_broken = false;
        loop {
            let block = match self.queue.next(PATIENCE) {
                Work::Block(block) => block,
                Work::Wait => continue,
                Work::End(_) => return,
            };
            if !is_broken {
                match self.keep(&mut capture, &block, folder, voice) {
                    Ok(voice) => on_voice(&voice, block.format.sample_rate),
                    Err(error) => {
                        is_broken = true;
                        self.fail(error.message);
                    }
                }
            }
            self.queue.recycle(block);
        }
    }

    /// Writes a block, creating the capture with the first one, and returns its voice.
    fn keep(
        &self,
        capture: &mut Option<NoteCapture>,
        block: &Block,
        folder: &Path,
        voice: VoiceProcessing,
    ) -> Result<Vec<f32>> {
        let rate = block.format.sample_rate;
        if capture.is_none() {
            *capture = Some(NoteCapture::create(folder, rate, voice)?);
            let mut taken = lock(&self.taken);
            taken.sample_rate = Some(rate);
            taken.first_ticks = Some(block.ticks);
        }
        let Some(capture) = capture else {
            return Ok(Vec::new());
        };
        let voice = capture.write(&block.samples, usize::from(block.format.channels), rate)?;
        let mut taken = lock(&self.taken);
        taken.duration_s = capture.duration_s();
        taken.level_db = capture.level_db();
        taken.peak_db = capture.peak_db();
        Ok(voice)
    }
}

/// A note with a microphone of its own.
pub struct NoteMicrophone {
    // The capture goes first, so the taker gets no more buffers.
    capture: MicrophoneCapture,
    taker: Arc<NoteTaker>,
    fell_back: bool,
    began: Instant,
}

impl NoteMicrophone {
    /// Opens the preset's input or, when it is not connected, the system's. It keeps that one for the whole note:
    /// a capture has one rate. `on_voice` is that of [`NoteTaker::start`].
    ///
    /// It fails with [`super::code::MICROPHONE_BLOCKED`] when Windows does not give permission, and with
    /// [`super::code::NO_MICROPHONE`] when there is no input.
    pub fn start(
        folder: &Path,
        voice: VoiceProcessing,
        device_id: Option<&str>,
        on_voice: impl FnMut(&[f32], u32) + Send + 'static,
    ) -> Result<Self> {
        if permission::microphone_access() == MicrophoneAccess::Blocked {
            return Err(permission::blocked());
        }
        let inputs = AudioInputs::current()?;
        let chosen = inputs.or_default(device_id).ok_or_else(devices::none)?;
        let choice = InputChoice::Device(chosen.input.id.clone());
        let taker = Arc::new(NoteTaker::start(folder, voice, on_voice)?);
        let sink = Arc::clone(&taker);
        Ok(Self {
            capture: MicrophoneCapture::start(choice, sink)?,
            taker,
            fell_back: chosen.fell_back,
            began: Instant::now(),
        })
    }

    /// The name of the input it records with.
    pub fn input_name(&self) -> &str {
        &self.capture.input().name
    }

    /// The preset's input is not connected, and this is the system's.
    pub fn fell_back(&self) -> bool {
        self.fell_back
    }

    pub fn taken(&self) -> NoteTaken {
        self.taker.taken()
    }

    /// What to say about the microphone now, if anything. Ask a few times per second.
    pub fn problem(&self) -> Option<MicProblem> {
        let found = self.taker.problem(self.began.elapsed());
        let kind = found.or(self.fell_back.then_some(MicProblemKind::MissingChosen))?;
        Some(MicProblem {
            kind,
            input: Some(self.input_name().to_owned()),
        })
    }

    /// Closes the microphone and the capture.
    pub fn finish(self) -> NoteTaken {
        let Self { capture, taker, .. } = self;
        capture.stop();
        taker.finish()
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}
