//! The microphone of a voice note, into the raw capture of its folder.
//!
//! While a session records, its microphone also feeds the note: [`NoteTaker`] is one more [`AudioSink`] for its
//! buffers, and no device is opened twice. Otherwise [`NoteMicrophone`] opens the one of the preset. A note that
//! outlives its session goes from one to the other without a gap: [`NoteMicrophone::take_over`]. Either way,
//! [`super::m4a::render_note`] turns the capture into the note's audio.

use super::devices::{self, AudioInputs, InputChoice};
use super::microphone::MicrophoneCapture;
use super::permission::{self, MicrophoneAccess};
use super::queue::{self, Block, BlockQueue, Work};
use super::{AudioBuffer, AudioEvent, AudioFormat, AudioSink};
use crate::clock::{self, TICKS_PER_SECOND};
use crate::{Error, Result, code};
use devyat_session::VoiceProcessing;
use devyat_voice::notes::{self, MicProblem, MicProblemKind};
use devyat_voice::{NoteCapture, Resampler, SILENCE_DB};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const PATIENCE: Duration = Duration::from_secs(5);
/// How long a session goes on feeding its note until the note's own microphone meets it.
const MEETING: Duration = Duration::from_secs(2);
/// The most silence written between the two. A longer hole is of a microphone that was gone, and those are skipped.
const LONGEST_GAP: i64 = 5 * TICKS_PER_SECOND;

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
    sides: Mutex<Sides>,
    /// The note's own microphone took over.
    met: Condvar,
}

/// Which microphone the note hears: the first one it had, and the one of its own that takes over.
#[derive(Default)]
struct Sides {
    /// Where the sound of the first one ends. `None` before any.
    until: Option<i64>,
    own: Own,
}

#[derive(Default)]
enum Own {
    #[default]
    None,
    /// It is opening or open, and the first one still feeds the note: what both hear is kept once.
    Waiting {
        heard: Vec<Block>,
        /// It does not wait for the other any more.
        is_forced: bool,
    },
    /// Only it is heard.
    Alone,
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
            .name("devyat-note".to_owned())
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
        self.shared.force();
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

    /// Another microphone is going to take over.
    fn expect_own(&self) {
        lock(&self.shared.sides).own = Own::Waiting {
            heard: Vec::new(),
            is_forced: false,
        };
    }

    /// It did not open: the first one goes on.
    fn forget_own(&self) {
        lock(&self.shared.sides).own = Own::None;
    }

    /// Returns once it is alone. After `patience` it is, as soon as it hears something.
    fn meet_own(&self, patience: Duration) {
        let sides = lock(&self.shared.sides);
        let (sides, waited) = self
            .shared
            .met
            .wait_timeout_while(sides, patience, |sides| {
                matches!(sides.own, Own::Waiting { .. })
            })
            .unwrap_or_else(PoisonError::into_inner);
        drop(sides);
        if waited.timed_out() {
            self.shared.force();
        }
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

/// The microphone it began with.
impl AudioSink for NoteTaker {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        self.shared.first(buffer);
    }

    fn event(&self, event: AudioEvent) {
        self.shared.first_event(&event);
    }

    fn ended(&self, error: Error) {
        self.shared.first_ended(error);
    }
}

/// The microphone that takes over.
struct OwnFeed(Arc<NoteTaker>);

impl AudioSink for OwnFeed {
    fn buffer(&self, buffer: AudioBuffer<'_>) {
        self.0.shared.own(buffer);
    }

    fn event(&self, event: AudioEvent) {
        self.0.shared.event(&event);
    }

    fn ended(&self, error: Error) {
        self.0.shared.ended(error);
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
            note.first(buffer);
        }
    }

    pub fn event(&self, event: &AudioEvent) {
        if let Some(note) = self.0.upgrade() {
            note.first_event(event);
        }
    }

    pub fn ended(&self, error: Error) {
        if let Some(note) = self.0.upgrade() {
            note.first_ended(error);
        }
    }
}

impl Shared {
    /// A buffer of the microphone it began with.
    fn first(&self, buffer: AudioBuffer<'_>) {
        let mut sides = lock(&self.sides);
        if matches!(sides.own, Own::Alone) {
            return;
        }
        // In order, so with the lock.
        self.queue.push(buffer);
        sides.until = Some(buffer.end());
        self.meet(&mut sides);
    }

    fn first_event(&self, event: &AudioEvent) {
        if !self.is_alone() {
            self.event(event);
        }
    }

    fn first_ended(&self, error: Error) {
        if !self.is_alone() {
            self.ended(error);
        }
    }

    /// A buffer of the one that takes over.
    fn own(&self, buffer: AudioBuffer<'_>) {
        let mut sides = lock(&self.sides);
        let until = sides.until.unwrap_or(i64::MIN);
        match &mut sides.own {
            Own::None => return,
            Own::Alone => return self.queue.push(queue::after(buffer, until)),
            Own::Waiting { heard, .. } => heard.push(Block {
                samples: buffer.samples.to_vec(),
                format: buffer.format,
                ticks: buffer.ticks,
            }),
        }
        self.meet(&mut sides);
    }

    /// Goes to the own microphone once it reaches back to where the other one is, or when it was forced: then what
    /// nobody heard is silence, so the note lasts what it lasted.
    fn meet(&self, sides: &mut Sides) {
        let Own::Waiting { heard, is_forced } = &mut sides.own else {
            return;
        };
        let Some(first) = heard.first() else {
            return;
        };
        let until = sides.until.unwrap_or(first.ticks);
        if first.ticks > until && !*is_forced {
            return;
        }
        let gap = first.ticks - until;
        if gap > 0 {
            self.queue.push(AudioBuffer {
                samples: &silence(first.format, gap.min(LONGEST_GAP)),
                format: first.format,
                ticks: until,
                is_discontinuous: true,
            });
        }
        for block in std::mem::take(heard) {
            self.queue.push(queue::after(block.as_buffer(), until));
        }
        sides.own = Own::Alone;
        self.met.notify_all();
    }

    /// The own microphone does not wait for the other any more.
    fn force(&self) {
        let mut sides = lock(&self.sides);
        if let Own::Waiting { is_forced, .. } = &mut sides.own {
            *is_forced = true;
        }
        self.meet(&mut sides);
    }

    fn is_alone(&self) -> bool {
        matches!(lock(&self.sides).own, Own::Alone)
    }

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
        let mut writer = Writer {
            folder: folder.to_owned(),
            voice,
            capture: None,
            matched: None,
        };
        let mut is_broken = false;
        loop {
            let block = match self.queue.next(PATIENCE) {
                Work::Block(block) => block,
                Work::Wait => continue,
                Work::End(_) => {
                    if !is_broken && let Err(error) = self.flush(&mut writer) {
                        self.fail(error.message);
                    }
                    return;
                }
            };
            if !is_broken {
                match self.keep(&mut writer, &block) {
                    Ok((voice, rate)) => on_voice(&voice, rate),
                    Err(error) => {
                        is_broken = true;
                        self.fail(error.message);
                    }
                }
            }
            self.queue.recycle(block);
        }
    }

    /// Writes a block, creating the capture with the first one, and returns its voice and the rate of it.
    ///
    /// A capture has one rate, so a microphone does not change its own halfway. The one that takes over is another
    /// device, maybe: it goes to the rate there is.
    fn keep(&self, writer: &mut Writer, block: &Block) -> Result<(Vec<f32>, u32)> {
        let rate = lock(&self.taken).sample_rate;
        let rate = match rate {
            Some(rate) => rate,
            None => {
                let rate = block.format.sample_rate;
                writer.capture = Some(NoteCapture::create(&writer.folder, rate, writer.voice)?);
                let mut taken = lock(&self.taken);
                taken.sample_rate = Some(rate);
                taken.first_ticks = Some(block.ticks);
                rate
            }
        };
        if writer.is_matched(block.format) {
            let mut samples = Vec::new();
            if let Some(matched) = &mut writer.matched {
                matched.resampler.process(&block.samples, &mut samples);
            }
            return Ok((
                self.write(writer, &samples, block.format.channels, rate)?,
                rate,
            ));
        }
        self.flush(writer)?;
        if block.format.sample_rate != rate && self.is_alone() {
            writer.matched = Some(Matched::new(block.format, rate));
            return self.keep(writer, block);
        }
        let format = block.format;
        let voice = self.write(writer, &block.samples, format.channels, format.sample_rate)?;
        Ok((voice, rate))
    }

    /// The last frames of a microphone that was brought to the rate of the capture.
    fn flush(&self, writer: &mut Writer) -> Result<()> {
        let Some(mut matched) = writer.matched.take() else {
            return Ok(());
        };
        let mut samples = Vec::new();
        matched.resampler.finish(&mut samples);
        self.write(writer, &samples, matched.from.channels, matched.rate)?;
        Ok(())
    }

    fn write(
        &self,
        writer: &mut Writer,
        samples: &[f32],
        channels: u16,
        rate: u32,
    ) -> Result<Vec<f32>> {
        let Some(capture) = writer.capture.as_mut().filter(|_| !samples.is_empty()) else {
            return Ok(Vec::new());
        };
        let voice = capture.write(samples, usize::from(channels), rate)?;
        let mut taken = lock(&self.taken);
        taken.duration_s = capture.duration_s();
        taken.level_db = capture.level_db();
        taken.peak_db = capture.peak_db();
        Ok(voice)
    }
}

/// What the thread of a note has open.
struct Writer {
    folder: PathBuf,
    voice: VoiceProcessing,
    capture: Option<NoteCapture>,
    matched: Option<Matched>,
}

/// A microphone with another rate than the capture.
struct Matched {
    from: AudioFormat,
    rate: u32,
    resampler: Resampler,
}

impl Matched {
    fn new(from: AudioFormat, rate: u32) -> Self {
        let channels = usize::from(from.channels);
        Self {
            from,
            rate,
            resampler: Resampler::new(from.sample_rate, rate, channels),
        }
    }
}

impl Writer {
    fn is_matched(&self, format: AudioFormat) -> bool {
        self.matched
            .as_ref()
            .is_some_and(|matched| matched.from == format)
    }
}

fn silence(format: AudioFormat, ticks: i64) -> Vec<f32> {
    let frames = ticks * i64::from(format.sample_rate) / TICKS_PER_SECOND;
    vec![0.0; frames as usize * usize::from(format.channels)]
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

    /// Opens a microphone for a note that has the one of a session, before the session closes it. Both are heard
    /// until they meet, and what both heard is kept once: the note has neither a hole nor a word twice. It returns
    /// once this one is alone, or after two seconds; then what is missing between them is silence.
    ///
    /// When it cannot be opened the note stays as it was, with the microphone of the session.
    pub fn take_over(taker: Arc<NoteTaker>, device_id: Option<&str>) -> Result<Self> {
        if permission::microphone_access() == MicrophoneAccess::Blocked {
            return Err(permission::blocked());
        }
        let inputs = AudioInputs::current()?;
        let chosen = inputs.or_default(device_id).ok_or_else(devices::none)?;
        let choice = InputChoice::Device(chosen.input.id.clone());
        taker.expect_own();
        let sink = Arc::new(OwnFeed(Arc::clone(&taker)));
        let capture = match MicrophoneCapture::start(choice, sink) {
            Ok(capture) => capture,
            Err(error) => {
                taker.forget_own();
                return Err(error);
            }
        };
        taker.meet_own(MEETING);
        Ok(Self {
            capture,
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

#[cfg(test)]
mod tests {
    use super::*;
    use devyat_voice::NoteAnalysis;

    const RATE: u32 = 48_000;

    /// A block of 10 ms, numbered from the start of the note, whose samples say their instant in seconds.
    fn block(number: i64, sample_rate: u32) -> Block {
        let frames = i64::from(sample_rate / 100);
        let start = number * frames;
        Block {
            samples: (start..start + frames)
                .map(|frame| frame as f32 / sample_rate as f32)
                .collect(),
            format: AudioFormat {
                sample_rate,
                channels: 1,
            },
            ticks: 7 * TICKS_PER_SECOND + number * TICKS_PER_SECOND / 100,
        }
    }

    fn taker(folder: &Path) -> (NoteTaker, Arc<Mutex<Vec<f32>>>) {
        let heard = Arc::new(Mutex::new(Vec::new()));
        let list = Arc::clone(&heard);
        let taker = NoteTaker::start(folder, VoiceProcessing::default(), move |voice, rate| {
            assert_eq!(rate, RATE);
            lock(&list).extend_from_slice(voice);
        });
        (taker.unwrap(), heard)
    }

    impl NoteTaker {
        fn first(&self, numbers: std::ops::Range<i64>) {
            for number in numbers {
                self.shared.first(block(number, RATE).as_buffer());
            }
        }

        fn own(&self, numbers: std::ops::Range<i64>, rate: u32) {
            for number in numbers {
                self.shared.own(block(number, rate).as_buffer());
            }
        }
    }

    /// Every sample once and in its place.
    fn is_whole(heard: &[f32], seconds: f64) {
        assert_eq!(heard.len(), (seconds * f64::from(RATE)).round() as usize);
        for (frame, sample) in heard.iter().enumerate() {
            let time = frame as f32 / RATE as f32;
            assert!((sample - time).abs() < 1e-5, "{frame}: {sample}");
        }
    }

    #[test]
    fn two_microphones_meet_without_a_hole_or_a_repetition() {
        let folder = tempfile::tempdir().unwrap();
        let (taker, heard) = taker(folder.path());
        taker.first(0..20);
        taker.expect_own();
        // The new one opens later than the other is: it waits for it.
        taker.own(22..24, RATE);
        assert!(!taker.shared.is_alone());
        taker.first(20..23);
        assert!(taker.shared.is_alone());
        // The session has not closed yet, and is not heard any more.
        taker.first(23..30);
        taker.own(24..50, RATE);
        let taken = taker.finish();
        assert_eq!((taken.failure, taken.duration_s), (None, 0.5));
        is_whole(&lock(&heard), 0.5);
        assert_eq!(NoteAnalysis::read(folder.path()).unwrap().frames, 24_000);
    }

    #[test]
    fn one_that_was_open_before_is_cut_where_the_other_ends() {
        let folder = tempfile::tempdir().unwrap();
        let (taker, heard) = taker(folder.path());
        taker.first(0..10);
        taker.expect_own();
        taker.own(4..30, RATE);
        taker.finish();
        is_whole(&lock(&heard), 0.3);
    }

    #[test]
    fn what_nobody_heard_is_silence() {
        let folder = tempfile::tempdir().unwrap();
        let (taker, heard) = taker(folder.path());
        taker.first(0..10);
        taker.expect_own();
        taker.own(15..16, RATE);
        taker.meet_own(Duration::from_millis(1));
        assert!(taker.shared.is_alone());
        taker.own(16..20, RATE);
        let taken = taker.finish();
        assert_eq!(taken.duration_s, 0.2);
        let heard = lock(&heard);
        assert!(heard[4_800..7_200].iter().all(|sample| *sample == 0.0));
        assert!((heard[7_200] - 0.15).abs() < 1e-5);
    }

    #[test]
    fn a_note_that_ends_while_they_meet_has_what_both_heard() {
        let folder = tempfile::tempdir().unwrap();
        let (taker, _) = taker(folder.path());
        taker.first(0..10);
        taker.expect_own();
        taker.own(12..20, RATE);
        assert_eq!(taker.finish().duration_s, 0.2);
    }

    #[test]
    fn one_that_does_not_open_leaves_the_note_as_it_was() {
        let folder = tempfile::tempdir().unwrap();
        let (taker, heard) = taker(folder.path());
        taker.first(0..10);
        taker.expect_own();
        taker.first(10..20);
        taker.forget_own();
        taker.own(15..40, RATE);
        taker.first(20..30);
        taker.finish();
        is_whole(&lock(&heard), 0.3);
    }

    #[test]
    fn another_rate_goes_to_the_one_of_the_note() {
        let folder = tempfile::tempdir().unwrap();
        let (taker, heard) = taker(folder.path());
        taker.first(0..50);
        taker.expect_own();
        taker.own(40..100, 44_100);
        let taken = taker.finish();
        assert_eq!((taken.failure, taken.sample_rate), (None, Some(RATE)));
        assert!(
            (taken.duration_s - 1.0).abs() < 0.001,
            "{}",
            taken.duration_s
        );
        let heard = lock(&heard);
        // Away from the ends of the second one, which has silence around.
        for frame in 25_000..46_000 {
            let time = frame as f32 / RATE as f32;
            assert!(
                (heard[frame] - time).abs() < 1e-3,
                "{frame}: {}",
                heard[frame]
            );
        }
    }
}
