//! One audio track of a session, `sources/mic.wav` or `sources/system.wav`, written while it records.
//!
//! [`SourceWriter`] never blocks who feeds it: buffers go to a queue with an end, and one thread of its own puts
//! them in their place, starts another file when the format changes, and watches that sound keeps coming.

pub use super::segments::{SourceOptions, SourceReport, SourceSegment};

use super::queue::{Block, BlockQueue, Work};
use super::segments::{Segments, closed, label};
use super::silence::SilenceWatch;
use super::{AudioBuffer, AudioEvent, AudioSink};
use crate::clock::{self, TICKS_PER_SECOND};
use crate::{Error, Result, code};
use stalker_session::TrackKind;
use stalker_voice::{metered_peak, peak};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// How often the silence is checked and the report renewed.
const LOOK: i64 = TICKS_PER_SECOND;
const PATIENCE: Duration = Duration::from_millis(500);
/// `lost` while the capture has its device.
const NEVER: i64 = i64::MIN;

/// A track being written. Its methods take `&self`, so a capture can have it in an `Arc` as its [`AudioSink`],
/// alone or behind another sink that also feeds the movie or a voice note. Dropping it closes its files.
pub struct SourceWriter {
    shared: Arc<Shared>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    options: SourceOptions,
    queue: BlockQueue,
    /// When the last buffer ended, or the epoch.
    last: AtomicI64,
    /// Since when the capture has no device, or [`NEVER`].
    lost: AtomicI64,
    has_received: AtomicBool,
    peak: Mutex<f32>,
    report: Mutex<SourceReport>,
    /// Why the capture ended by itself.
    ended: Mutex<Option<String>>,
    on_issue: Box<dyn Fn(String) + Send + Sync>,
}

impl SourceWriter {
    /// Starts the thread. The files are created with their first sound.
    ///
    /// `on_issue` gets, from the threads of the writer and of the capture, what the person should know; nothing
    /// of it stops the session. They are the `issues` of `SessionManifest::add_capture_warnings`.
    pub fn create(
        options: SourceOptions,
        on_issue: impl Fn(String) + Send + Sync + 'static,
    ) -> Result<Self> {
        let segments = Segments::new(options.clone());
        let shared = Arc::new(Shared {
            last: AtomicI64::new(options.epoch.ticks()),
            options,
            queue: BlockQueue::default(),
            lost: AtomicI64::new(NEVER),
            has_received: AtomicBool::new(false),
            peak: Mutex::new(0.0),
            report: Mutex::new(segments.report()),
            ended: Mutex::new(None),
            on_issue: Box::new(on_issue),
        });
        let worker = Arc::clone(&shared);
        let thread = std::thread::Builder::new()
            .name("stalker-source".to_owned())
            .spawn(move || worker.run(segments))
            .map_err(|error| {
                Error::new(
                    code::WRITER,
                    format!("No se pudo iniciar el hilo de los respaldos de audio: {error}."),
                )
            })?;
        Ok(Self {
            shared,
            thread: Mutex::new(Some(thread)),
        })
    }

    /// Queues a buffer and returns at once.
    pub fn write(&self, buffer: AudioBuffer<'_>) {
        let shared = &self.shared;
        if buffer.samples.is_empty() || buffer.ticks < shared.options.epoch.ticks() {
            return;
        }
        shared.last.store(buffer.end(), Ordering::Relaxed);
        shared.has_received.store(true, Ordering::Relaxed);
        shared.queue.push(buffer);
    }

    /// Whether any sound arrived.
    pub fn has_received(&self) -> bool {
        self.shared.has_received.load(Ordering::Relaxed)
    }

    /// The peak, 0 to 1, since the last call. The microphone's is what `mic.wav` will have: its input, with the
    /// manual gain and the limiter.
    pub fn take_peak(&self) -> f32 {
        let peak = std::mem::take(&mut *lock(&self.shared.peak));
        if self.shared.options.kind == TrackKind::Microphone {
            metered_peak(peak, &self.shared.options.preset.voice)
        } else {
            peak
        }
    }

    /// The files so far, at most a second old, for the manifest of a session in progress.
    pub fn report(&self) -> SourceReport {
        lock(&self.shared.report).clone()
    }

    /// Cuts at `end` whatever arrives from now on. Call it at the instant the session stops, before dropping
    /// the capture, so its last buffer still gets in up to there.
    pub fn seal(&self, end: i64) {
        self.shared.queue.seal(end);
    }

    /// Writes what waits, closes the files and says what they have. Stop the capture first.
    pub fn finish(&self, end: i64) -> SourceReport {
        self.shared.queue.seal(end);
        self.shared.queue.finish(end);
        let thread = lock(&self.thread).take();
        // `on_issue` runs in that thread, which cannot wait for itself.
        if let Some(thread) = thread
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
        self.report()
    }
}

impl Drop for SourceWriter {
    fn drop(&mut self) {
        self.finish(clock::now());
    }
}

impl AudioSink for SourceWriter {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        self.write(buffer);
    }

    fn event(&self, event: AudioEvent) {
        let lost = &self.shared.lost;
        match event {
            AudioEvent::Opened { .. } => lost.store(NEVER, Ordering::Relaxed),
            AudioEvent::Lost(_) => lost.store(clock::now(), Ordering::Relaxed),
            AudioEvent::Notice(message) => (self.shared.on_issue)(message),
        }
    }

    fn ended(&self, error: Error) {
        let notice = closed(self.shared.options.kind, &error.message);
        *lock(&self.shared.ended) = Some(error.message);
        (self.shared.on_issue)(notice);
    }
}

impl Shared {
    /// The body of the thread.
    fn run(&self, mut segments: Segments) {
        let mut silence = SilenceWatch::new(self.options.kind);
        let mut next_look = clock::now() + LOOK;
        let mut is_slow = false;
        let tell = &mut |message| (self.on_issue)(message);
        loop {
            match self.queue.next(PATIENCE) {
                Work::Block(block) => {
                    self.measure(&block);
                    segments.add(&block.samples, block.format, block.ticks, tell);
                    self.queue.recycle(block);
                }
                Work::Wait => {}
                Work::End(_) => break,
            }
            let lost = self.queue.take_lost();
            if lost > 0 {
                segments.lose(lost);
                if !std::mem::replace(&mut is_slow, true) {
                    tell(format!(
                        "El disco no guardó a tiempo {}: le falta una parte.",
                        label(self.options.kind)
                    ));
                }
            }
            let now = clock::now();
            if now >= next_look {
                next_look = now + LOOK;
                *lock(&self.report) = segments.report();
                if lock(&self.ended).is_none()
                    && let Some(message) = silence.check(now, self.last(), self.lost_since())
                {
                    tell(message.to_owned());
                }
            }
        }
        segments.lose(self.queue.take_lost());
        let reason = lock(&self.ended).clone();
        segments.close(reason, tell);
        *lock(&self.report) = segments.report();
    }

    fn measure(&self, block: &Block) {
        let channels = usize::from(block.format.channels);
        let level = peak(&block.samples, channels, self.options.voice());
        let mut highest = lock(&self.peak);
        *highest = highest.max(level);
    }

    fn last(&self) -> i64 {
        self.last.load(Ordering::Relaxed)
    }

    fn lost_since(&self) -> Option<i64> {
        Some(self.lost.load(Ordering::Relaxed)).filter(|lost| *lost != NEVER)
    }
}

fn lock<T>(value: &Mutex<T>) -> MutexGuard<'_, T> {
    value.lock().unwrap_or_else(PoisonError::into_inner)
}
