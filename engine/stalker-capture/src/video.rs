//! The movie of one screen: `screen.mp4`, with the system audio inside when the preset records it.
//!
//! [`ScreenWriter`] never blocks who feeds it. Pictures and sound go to short queues, and one thread of its own
//! converts, encodes and writes. Every file starts at the epoch: the first picture is held from 0 and the last
//! one until the end, so second X of the file is second X of the session.
//!
//! Sound arrives placed by its producer, as interleaved stereo at 48 kHz counted from the epoch, with its
//! silences in it. How the delay of the AAC encoder is taken out is explained in `aac.rs`.

use crate::clicks::ClickView;
use crate::clock::{self, Epoch, TICKS_PER_SECOND};
use crate::d3d::Device;
use crate::encoder::MovieFormat;
use crate::geometry::PixelRect;
use crate::media_types::{CHANNELS, SAMPLE_RATE, VideoFormat};
use crate::screen::CapturedFrame;
use crate::sources::CaptureTarget;
use crate::writer_thread;
use crate::{Error, Result, code};
use stalker_session::{MediaTime, RecordingPreset, TrackManifest, VideoCodec};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::Duration;

/// Pictures waiting for the encoder. More would take textures from the capture, which has six.
const WAITING_PICTURES: usize = 3;
/// Sound waiting for the encoder, in frames: ten seconds.
const WAITING_SOUND: usize = 10 * SAMPLE_RATE as usize;
/// The longest that closing the file is waited for.
const CLOSING: Duration = Duration::from_secs(30);

/// How to write one movie.
#[derive(Clone, Debug, PartialEq)]
pub struct WriterOptions {
    /// Where to create the file. It must not exist.
    pub path: PathBuf,
    /// Size of the video, even on both sides.
    pub width: i64,
    pub height: i64,
    /// The part of each picture to record.
    pub crop: Option<PixelRect>,
    pub codec: VideoCodec,
    pub frames_per_second: i64,
    pub bitrate_mbps: i64,
    /// Adds an AAC track, fed with [`ScreenWriter::write_audio`].
    pub has_audio: bool,
}

impl WriterOptions {
    pub fn new(
        path: &Path,
        preset: &RecordingPreset,
        target: &CaptureTarget,
        has_audio: bool,
    ) -> Self {
        Self {
            path: path.to_owned(),
            width: target.screen.width,
            height: target.screen.height,
            crop: target.crop,
            codec: preset.codec,
            frames_per_second: preset.frames_per_second,
            bitrate_mbps: preset.video_bitrate_mbps,
            has_audio,
        }
    }

    fn format(&self) -> Result<MovieFormat> {
        let number = |value: i64, low: i64, high: i64| {
            u32::try_from(value)
                .ok()
                .filter(|_| (low..=high).contains(&value))
                .ok_or_else(|| {
                    Error::new(
                        code::INVALID_CONFIGURATION,
                        "Resolución, cuadros por segundo o bitrate fuera del rango permitido.",
                    )
                })
        };
        // Color covers two pixels each way: an odd side does not exist in NV12.
        let side = |value: i64| number(value & !1, 2, 16_384);
        Ok(MovieFormat {
            path: self.path.clone(),
            video: VideoFormat {
                codec: self.codec,
                width: side(self.width)?,
                height: side(self.height)?,
                frames_per_second: number(self.frames_per_second, 1, 240)?,
                bits_per_second: number(self.bitrate_mbps, 1, 1_000)? * 1_000_000,
            },
            crop: self.crop,
            has_audio: self.has_audio,
            clicks: None,
        })
    }
}

/// What a movie holds. Times are session time in ticks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WriterStats {
    /// Pictures from the capture that are in the movie. Those repeated over a still screen do not count.
    pub accepted: i64,
    /// Pictures lost because the encoder was behind. Those over the frame rate do not count.
    pub dropped: i64,
    /// When the first picture was composed. In the file it is held from 0.
    pub first: Option<i64>,
    pub last_end: Option<i64>,
    /// Sound written, in frames from the epoch.
    pub audio_frames: i64,
    /// Sound that did not fit in the queue and is silence in the file, in frames.
    pub audio_lost: i64,
    /// Why it stopped before being asked to.
    pub failure: Option<Error>,
    /// Why the clicks are missing from the picture, all of them or from some moment on.
    pub unpainted: Option<Error>,
}

impl WriterStats {
    /// Writes the picture's counters and times in its track.
    pub fn apply(&self, track: &mut TrackManifest) {
        track.accepted_samples = self.accepted;
        track.dropped_samples = self.dropped;
        track.first_pts = self.first.map(clock::media_time);
        track.last_end_pts = self.last_end.map(clock::media_time);
        track.first_frame_held = self.first.map(|_| true);
    }

    /// End of the last picture, for the duration of the session.
    pub fn end(&self) -> Option<MediaTime> {
        self.last_end.map(clock::media_time)
    }
}

/// The movie being written. Its methods take `&self`, so a capture and an audio thread can share it in an
/// `Arc`. Dropping it without [`ScreenWriter::finish`] leaves on disk the fragments already written.
pub struct ScreenWriter {
    shared: Arc<Shared>,
    outcome: Mutex<Receiver<Result<()>>>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// How the thread must end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum End {
    /// Write everything up to this instant and close the file.
    At(i64),
    /// Stop now and leave the file as it is.
    Abandon,
    /// Stop now and delete the file.
    Delete,
}

/// The next thing for the thread to do.
pub(crate) enum Work {
    Picture(CapturedFrame),
    Sound(SoundBlock),
    /// Nothing arrived before the deadline.
    Wait,
    End(End),
}

/// Interleaved stereo and the session frame it starts at.
pub(crate) struct SoundBlock {
    pub samples: Vec<f32>,
    pub position: i64,
}

#[derive(Default)]
struct Queue {
    epoch: Option<Epoch>,
    pictures: VecDeque<CapturedFrame>,
    sound: VecDeque<SoundBlock>,
    sound_frames: usize,
    end: Option<End>,
    /// The thread is gone; nothing else is taken.
    closed: bool,
}

#[derive(Default)]
pub(crate) struct Shared {
    queue: Mutex<Queue>,
    wake: Condvar,
    stats: Mutex<WriterStats>,
}

impl ScreenWriter {
    /// Creates the file and checks that the card can encode it, before anything is recorded.
    ///
    /// `on_failure` is called at most once, from the writer's thread, if the movie stops by itself.
    pub fn create(
        device: &Device,
        options: &WriterOptions,
        on_failure: impl FnOnce(Error) + Send + 'static,
    ) -> Result<Self> {
        Self::create_showing(device, options, None, on_failure)
    }

    /// [`Self::create`] with the clicks drawn over the picture.
    pub(crate) fn create_showing(
        device: &Device,
        options: &WriterOptions,
        clicks: Option<ClickView>,
        on_failure: impl FnOnce(Error) + Send + 'static,
    ) -> Result<Self> {
        crate::com::join_apartment()?;
        let format = MovieFormat {
            clicks,
            ..options.format()?
        };
        let shared = Arc::new(Shared::default());
        let (ready, is_ready) = channel();
        let (done, outcome) = channel();
        let (device, queue) = (device.clone(), Arc::clone(&shared));
        let thread = std::thread::Builder::new()
            .name("stalker-video".to_owned())
            .spawn(move || {
                let result = writer_thread::run(&device, &format, &queue, &ready);
                queue.close();
                let failure = result.as_ref().err().cloned();
                // Whoever waits in `finish` gets it first, so `on_failure` may call it.
                let _ = done.send(result);
                if let Some(error) = failure {
                    on_failure(error);
                }
            })
            .map_err(|error| {
                Error::new(
                    code::WRITER,
                    format!("No se pudo iniciar el hilo del video: {error}."),
                )
            })?;
        let writer = Self {
            shared,
            outcome: Mutex::new(outcome),
            thread: Mutex::new(Some(thread)),
        };
        is_ready.recv().map_err(|_| vanished())??;
        Ok(writer)
    }

    /// Fixes the instant that is 0 in the file. Pictures that came before wait for it, and only the newest one
    /// stays.
    pub fn begin(&self, epoch: Epoch) {
        self.shared.lock().epoch = Some(epoch);
        self.shared.wake.notify_all();
    }

    /// Queues a picture and returns at once. When the encoder is behind, the oldest one waiting is dropped and
    /// counted.
    pub fn write_frame(&self, frame: CapturedFrame) {
        let (evicted, counts) = {
            let mut queue = self.shared.lock();
            if queue.closed || queue.end.is_some() {
                return;
            }
            let has_begun = queue.epoch.is_some();
            let limit = if has_begun { WAITING_PICTURES } else { 1 };
            let evicted = if queue.pictures.len() >= limit {
                queue.pictures.pop_front()
            } else {
                None
            };
            queue.pictures.push_back(frame);
            let counts = has_begun && evicted.is_some();
            (evicted, counts)
        };
        self.shared.wake.notify_all();
        // Outside the lock: it gives a texture back to Windows.
        drop(evicted);
        if counts {
            self.shared.update(|stats| stats.dropped += 1);
        }
    }

    /// Queues interleaved stereo at 48 kHz whose first frame is `position`, counted from the epoch. Holes
    /// between blocks become silence and overlaps are written once.
    pub fn write_audio(&self, samples: &[f32], position: i64) {
        let frames = samples.len() / CHANNELS;
        if frames == 0 {
            return;
        }
        let fits = {
            let mut queue = self.shared.lock();
            if queue.closed || queue.end.is_some() {
                return;
            }
            let fits = queue.sound_frames + frames <= WAITING_SOUND;
            if fits {
                queue.sound_frames += frames;
                queue.sound.push_back(SoundBlock {
                    samples: samples[..frames * CHANNELS].to_vec(),
                    position,
                });
            }
            fits
        };
        if fits {
            self.shared.wake.notify_all();
        } else {
            self.shared
                .update(|stats| stats.audio_lost += frames as i64);
        }
    }

    /// What the movie holds so far.
    pub fn stats(&self) -> WriterStats {
        self.shared.stats().clone()
    }

    /// Writes what is queued, holds the last picture until `end` (an instant of [`clock`]) and closes the file.
    /// Stop the capture first.
    ///
    /// Without a single picture there is no movie: the file is deleted and `accepted` is 0. After an error,
    /// [`ScreenWriter::stats`] says how much was written.
    pub fn finish(&self, end: i64) -> Result<WriterStats> {
        self.shared.ask(End::At(end));
        let outcome = self
            .outcome
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .recv_timeout(CLOSING);
        match outcome {
            Ok(result) => {
                self.join();
                result.map(|()| self.stats())
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.join();
                Err(self.stats().failure.unwrap_or_else(vanished))
            }
            Err(RecvTimeoutError::Timeout) => {
                // The driver does not answer. The thread is left behind: waiting for it would hang the app.
                drop(self.take_thread());
                Err(Error::new(
                    code::WRITER,
                    "El codificador no terminó de cerrar el video. Lo ya escrito se conserva.",
                ))
            }
        }
    }

    /// Stops at once and deletes the file, for a recording that never started.
    pub fn cancel(self) {
        self.discard();
    }

    /// [`Self::cancel`] for a movie that its capture also has.
    pub(crate) fn discard(&self) {
        self.shared.ask(End::Delete);
        self.join();
    }

    /// Asks for the end without waiting for it. [`Self::finish`] then says how it went, with this same `end`.
    pub(crate) fn seal(&self, end: i64) {
        self.shared.ask(End::At(end));
    }

    fn take_thread(&self) -> Option<JoinHandle<()>> {
        self.thread
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take()
    }

    fn join(&self) {
        // `on_failure` runs in that thread, which cannot wait for itself.
        if let Some(thread) = self.take_thread()
            && thread.thread().id() != std::thread::current().id()
        {
            let _ = thread.join();
        }
    }
}

impl Drop for ScreenWriter {
    fn drop(&mut self) {
        self.shared.ask(End::Abandon);
        self.join();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stats(&self) -> MutexGuard<'_, WriterStats> {
        self.stats.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn update(&self, change: impl FnOnce(&mut WriterStats)) {
        change(&mut self.stats());
    }

    /// The first way to end that is asked wins.
    fn ask(&self, end: End) {
        self.lock().end.get_or_insert(end);
        self.wake.notify_all();
    }

    /// Whether some picture waits for its turn.
    pub fn has_pictures(&self) -> bool {
        !self.lock().pictures.is_empty()
    }

    /// Waits for the epoch. Without one there is nothing to write, only a way to end.
    pub fn wait_for_epoch(&self) -> std::result::Result<Epoch, End> {
        let mut queue = self.lock();
        loop {
            match (queue.epoch, queue.end) {
                (_, Some(end)) if queue.epoch.is_none() || end == End::Delete => return Err(end),
                (Some(epoch), _) => return Ok(epoch),
                _ => {}
            }
            queue = self
                .wake
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// The next work, waiting until `deadline` at most. What is queued goes before an orderly end.
    pub fn next(&self, deadline: i64) -> Work {
        let mut queue = self.lock();
        loop {
            if let Some(end) = queue.end
                && !matches!(end, End::At(_))
            {
                return Work::End(end);
            }
            if let Some(block) = queue.sound.pop_front() {
                queue.sound_frames -= block.samples.len() / CHANNELS;
                return Work::Sound(block);
            }
            if let Some(frame) = queue.pictures.pop_front() {
                return Work::Picture(frame);
            }
            if let Some(end) = queue.end {
                return Work::End(end);
            }
            let left = deadline - clock::now();
            if left <= 0 {
                return Work::Wait;
            }
            let wait = Duration::from_nanos(left.min(TICKS_PER_SECOND) as u64 * 100);
            queue = self
                .wake
                .wait_timeout(queue, wait)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Takes nothing else, and gives back what was waiting.
    fn close(&self) {
        let left = {
            let mut queue = self.lock();
            queue.closed = true;
            queue.sound.clear();
            std::mem::take(&mut queue.pictures)
        };
        drop(left);
    }
}

fn vanished() -> Error {
    Error::new(code::WRITER, "El hilo del video se detuvo sin avisar.")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> WriterOptions {
        WriterOptions {
            path: PathBuf::from("screen.mp4"),
            width: 1_920,
            height: 1_080,
            crop: None,
            codec: VideoCodec::H264,
            frames_per_second: 30,
            bitrate_mbps: 12,
            has_audio: true,
        }
    }

    fn block(position: i64, frames: usize) -> SoundBlock {
        SoundBlock {
            samples: vec![0.0; frames * CHANNELS],
            position,
        }
    }

    #[test]
    fn the_preset_becomes_the_format_of_the_movie() {
        let format = options().format().unwrap();
        assert_eq!(format.video.bits_per_second, 12_000_000);
        assert_eq!((format.video.width, format.video.height), (1_920, 1_080));
        let odd = WriterOptions {
            width: 801,
            ..options()
        };
        assert_eq!(odd.format().unwrap().video.width, 800);
        let wrong = [
            WriterOptions {
                frames_per_second: 0,
                ..options()
            },
            WriterOptions {
                bitrate_mbps: -1,
                ..options()
            },
            WriterOptions {
                width: 0,
                ..options()
            },
        ];
        for options in wrong {
            let error = options.format().err().unwrap();
            assert_eq!(error.code, code::INVALID_CONFIGURATION);
        }
    }

    #[test]
    fn an_orderly_end_waits_for_what_is_queued_and_a_cancel_does_not() {
        let shared = Shared::default();
        shared.lock().epoch = Some(Epoch::at(5));
        shared.lock().sound.push_back(block(0, 480));
        shared.lock().sound_frames = 480;
        shared.ask(End::At(9));
        assert_eq!(shared.wait_for_epoch(), Ok(Epoch::at(5)));
        assert!(matches!(shared.next(0), Work::Sound(_)));
        assert_eq!(shared.lock().sound_frames, 0);
        assert!(matches!(shared.next(0), Work::End(End::At(9))));
        // The first request wins.
        shared.ask(End::Delete);
        assert!(matches!(shared.next(0), Work::End(End::At(9))));

        let cancelled = Shared::default();
        cancelled.lock().sound.push_back(block(0, 480));
        cancelled.ask(End::Delete);
        assert_eq!(cancelled.wait_for_epoch(), Err(End::Delete));
        assert!(matches!(cancelled.next(0), Work::End(End::Delete)));
    }

    #[test]
    fn without_work_the_wait_ends_at_its_deadline() {
        let shared = Shared::default();
        assert!(matches!(shared.next(clock::now() + 10_000), Work::Wait));
    }

    #[test]
    fn the_end_of_a_movie_is_exact_time() {
        let stats = WriterStats {
            accepted: 90,
            dropped: 2,
            first: Some(120_000),
            last_end: Some(30_000_000),
            ..WriterStats::default()
        };
        assert_eq!(stats.end(), Some(MediaTime::new(30_000_000, 10_000_000)));
        assert_eq!(WriterStats::default().end(), None);
    }
}
