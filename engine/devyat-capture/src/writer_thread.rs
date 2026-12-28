//! The thread of a [`crate::video::ScreenWriter`]: it takes what is queued, gives it its time and hands it to the
//! movie.

use crate::Result;
use crate::aac::{PACKET, encoder_delay, to_pcm};
use crate::clock::{self, Epoch, TICKS_PER_SECOND};
use crate::d3d::Device;
use crate::encoder::{Movie, MovieFormat};
use crate::media_types::{CHANNELS, SAMPLE_RATE};
use crate::screen::CapturedFrame;
use crate::timeline::{AudioTimeline, VideoTimeline};
use crate::video::{End, Shared, SoundBlock, Work};
use std::sync::mpsc::Sender;
use windows::Win32::Media::MediaFoundation::IMFSample;

/// Time between requests to put the file on the disk.
const FLUSH: i64 = 5 * TICKS_PER_SECOND;
/// Sound this far behind the picture means that its producer stopped, and silence takes its place up to
/// [`SOUND_MARGIN`]. The container holds back pictures while it waits for sound.
const SOUND_LATE: i64 = 4 * TICKS_PER_SECOND;
const SOUND_MARGIN: i64 = 2 * TICKS_PER_SECOND;
/// While the circle of a click fades over a still screen: time between its pictures, and how long each one waits
/// for a real frame that could still come before it.
const CLICK_STEP: i64 = TICKS_PER_SECOND / 30;
const CLICK_LATE: i64 = TICKS_PER_SECOND / 10;
/// The longest silence written at once, in frames.
const SILENCE: i64 = SAMPLE_RATE;

/// Writes one movie from beginning to end. `ready` learns whether it could be created.
pub(crate) fn run(
    device: &Device,
    format: &MovieFormat,
    shared: &Shared,
    ready: &Sender<Result<()>>,
) -> Result<()> {
    let movie = match Movie::create(device, format) {
        Ok(movie) => movie,
        Err(error) => {
            // `create` returns it, so it is not a failure of a movie in progress.
            let _ = ready.send(Err(error));
            return Ok(());
        }
    };
    // Measured now, while nothing is being recorded yet.
    let delay = if format.has_audio { encoder_delay() } else { 0 };
    let _ = ready.send(Ok(()));
    let mut recording = Recording {
        shared,
        movie,
        epoch: Epoch::at(0),
        frame: TICKS_PER_SECOND / i64::from(format.video.frames_per_second),
        times: VideoTimeline::default(),
        shown: None,
        sound: format.has_audio.then(|| Sound {
            times: AudioTimeline::default(),
            delay,
        }),
    };
    let end = match shared.wait_for_epoch() {
        Ok(epoch) => {
            recording.epoch = epoch;
            recording.record()
        }
        Err(end) => Ok(end),
    };
    let result = end.and_then(|end| recording.close(end, format));
    if let Err(error) = &result {
        shared.update(|stats| stats.failure = Some(error.clone()));
    }
    result
}

/// A picture already converted, whose duration is known when the next one comes.
struct Shown {
    sample: IMFSample,
    time: i64,
}

struct Sound {
    times: AudioTimeline,
    /// Frames the encoder answers late.
    delay: i64,
}

struct Recording<'a> {
    shared: &'a Shared,
    movie: Movie,
    epoch: Epoch,
    /// Duration of a frame, in ticks.
    frame: i64,
    times: VideoTimeline,
    shown: Option<Shown>,
    sound: Option<Sound>,
}

impl Recording<'_> {
    /// Works until it is asked to end.
    fn record(&mut self) -> Result<End> {
        let mut next_flush = clock::now() + FLUSH;
        loop {
            match self.shared.next(self.deadline(next_flush)) {
                Work::Picture(frame) => self.picture(&frame)?,
                Work::Sound(block) => self.sound(&block)?,
                Work::Wait => {}
                Work::End(end) => return Ok(end),
            }
            self.hold_picture()?;
            self.cover_sound()?;
            if clock::now() >= next_flush {
                self.movie.flush();
                next_flush = clock::now() + FLUSH;
            }
        }
    }

    fn deadline(&self, next_flush: i64) -> i64 {
        let repeat = self.times.next_repeat().map(|repeat| repeat.not_before);
        let click = self.next_click().map(|time| time + CLICK_LATE);
        [repeat, click]
            .into_iter()
            .flatten()
            .fold(next_flush, |deadline, time| {
                deadline.min(self.epoch.ticks() + time)
            })
    }

    /// The movie time of the next picture that only a click asks for.
    fn next_click(&self) -> Option<i64> {
        let last = self.shown.as_ref()?.time;
        // What waits in the queue may be older than the picture that would be made here.
        if self.shared.has_pictures() {
            return None;
        }
        let next = self
            .movie
            .next_click(self.epoch.ticks() + last, self.frame.max(CLICK_STEP))?;
        Some(self.epoch.session(next))
    }

    fn tell_unpainted(&mut self) {
        if let Some(error) = self.movie.take_unpainted() {
            self.shared.update(|stats| stats.unpainted = Some(error));
        }
    }

    fn picture(&mut self, frame: &CapturedFrame) -> Result<()> {
        let session = self.epoch.session(frame.ticks());
        let Some(time) = self.times.place(session) else {
            // One more from before the epoch is not a loss: 0 already has its picture.
            if session > 0 {
                self.shared.update(|stats| stats.dropped += 1);
            }
            return Ok(());
        };
        let converted = self.movie.convert(frame)?;
        self.tell_unpainted();
        let Some(sample) = converted else {
            self.shared.update(|stats| stats.dropped += 1);
            return Ok(());
        };
        self.show(Some(Shown { sample, time }), time)?;
        self.times.accept(session, time);
        let taken = session.max(0);
        let end = taken + self.frame;
        self.shared.update(|stats| {
            stats.accepted += 1;
            stats.first.get_or_insert(taken);
            stats.last_end = Some(end);
        });
        Ok(())
    }

    /// Writes the picture that was shown, which lasts until `until`, and puts another in its place.
    fn show(&mut self, next: Option<Shown>, until: i64) -> Result<()> {
        let Some(shown) = std::mem::replace(&mut self.shown, next) else {
            return Ok(());
        };
        let is_key = self.times.starts_group(shown.time);
        self.movie
            .write_picture(&shown.sample, shown.time, until - shown.time, is_key)
    }

    /// Repeats the picture of a still screen, or draws it again while a click fades over it.
    fn hold_picture(&mut self) -> Result<()> {
        let now = self.epoch.session(clock::now());
        while let Some(repeat) = self.times.next_repeat()
            && let Some(shown) = &self.shown
        {
            // Whichever goes first in the movie.
            let click = self.next_click().filter(|time| *time < repeat.picture);
            let (time, not_before) = match click {
                Some(time) => (time, time + CLICK_LATE),
                None => (repeat.picture, repeat.not_before),
            };
            if now < not_before {
                break;
            }
            let sample = if click.is_some() {
                self.movie.refresh(self.epoch.ticks() + time)?
            } else {
                self.movie.repeat(&shown.sample)?
            };
            self.tell_unpainted();
            let Some(sample) = sample else {
                break;
            };
            self.show(Some(Shown { sample, time }), time)?;
            self.times.repeated(time);
        }
        Ok(())
    }

    fn sound(&mut self, block: &SoundBlock) -> Result<()> {
        let Some(sound) = &mut self.sound else {
            return Ok(());
        };
        let start = sound.times.next();
        let frames = block.samples.len() / CHANNELS;
        let join = sound.times.join(block.position, frames);
        silence(&self.movie, sound.delay, start, join.silence)?;
        let samples = to_pcm(&block.samples[join.skip * CHANNELS..]);
        encode(&self.movie, sound.delay, start + join.silence, &samples)?;
        self.count_sound();
        Ok(())
    }

    /// Fills with silence when the producer of sound stopped.
    fn cover_sound(&mut self) -> Result<()> {
        let Some(shown) = &self.shown else {
            return Ok(());
        };
        let picture = shown.time;
        let is_late = self
            .sound
            .as_ref()
            .is_some_and(|sound| sound.times.next() < frames_of(picture - SOUND_LATE));
        if is_late {
            self.pad_sound(frames_of(picture - SOUND_MARGIN))?;
        }
        Ok(())
    }

    fn pad_sound(&mut self, end: i64) -> Result<()> {
        if let Some(sound) = &mut self.sound {
            let start = sound.times.next();
            let missing = sound.times.pad_to(end);
            silence(&self.movie, sound.delay, start, missing)?;
        }
        self.count_sound();
        Ok(())
    }

    fn count_sound(&self) {
        if let Some(sound) = &self.sound {
            let frames = sound.times.next();
            self.shared.update(|stats| stats.audio_frames = frames);
        }
    }

    fn close(mut self, end: End, format: &MovieFormat) -> Result<()> {
        let delete = |movie: Movie| {
            movie.abandon();
            // Its folder is discarded with the recording; a file that stays there does no harm.
            let _ = std::fs::remove_file(&format.path);
        };
        let instant = match end {
            End::At(instant) => instant,
            End::Abandon => {
                self.movie.abandon();
                return Ok(());
            }
            End::Delete => {
                delete(self.movie);
                return Ok(());
            }
        };
        let Some(last) = self.shown.as_ref().map(|shown| shown.time) else {
            delete(self.movie);
            return Ok(());
        };
        let end = self.epoch.session(instant).max(last + self.frame);
        self.show(None, end)?;
        let frames = frames_of(end);
        self.pad_sound(frames)?;
        if let Some(sound) = &self.sound {
            // The encoder still owes `delay` frames, and only whole packets come out of it.
            let written = sound.times.next();
            let tail = (written + PACKET - 1) / PACKET * PACKET + sound.delay - written;
            silence(&self.movie, sound.delay, written, tail)?;
        }
        self.shared.update(|stats| stats.last_end = Some(end));
        self.movie.finish()
    }
}

/// Session time in frames of sound.
fn frames_of(ticks: i64) -> i64 {
    ticks * SAMPLE_RATE / TICKS_PER_SECOND
}

/// Gives the encoder the sound that starts at session frame `start`, `delay` frames ahead.
fn encode(movie: &Movie, delay: i64, start: i64, samples: &[i16]) -> Result<()> {
    let (skip, position) = ahead(delay, start, samples.len() / CHANNELS);
    movie.write_sound(&samples[skip * CHANNELS..], position)
}

/// How many frames of a block are left out because they fall before the encoder's delay, and where the rest goes
/// in the encoder's own count.
fn ahead(delay: i64, start: i64, frames: usize) -> (usize, i64) {
    let skip = usize::try_from(delay - start).unwrap_or(0).min(frames);
    (skip, (start - delay).max(0))
}

fn silence(movie: &Movie, delay: i64, start: i64, frames: i64) -> Result<()> {
    let zeros = vec![0i16; frames.clamp(0, SILENCE) as usize * CHANNELS];
    let mut written = 0;
    while written < frames {
        let count = (frames - written).min(SILENCE);
        encode(
            movie,
            delay,
            start + written,
            &zeros[..count as usize * CHANNELS],
        )?;
        written += count;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_goes_in_ahead_by_the_delay_of_the_encoder() {
        // The first 1024 frames cannot sound: they are what the encoder takes to answer.
        assert_eq!(ahead(1_024, 0, 480), (480, 0));
        assert_eq!(ahead(1_024, 960, 480), (64, 0));
        assert_eq!(ahead(1_024, 1_440, 480), (0, 416));
        assert_eq!(ahead(0, 480, 480), (0, 480));
        // Nothing is left between one block and the next.
        let mut next = 0;
        for block in 0..100 {
            let (skip, position) = ahead(2_112, block * 480, 480);
            let count = 480 - skip as i64;
            if count > 0 {
                assert_eq!(position, next);
                next += count;
            }
        }
        assert_eq!(next, 100 * 480 - 2_112);
    }

    #[test]
    fn ticks_become_frames() {
        assert_eq!(frames_of(TICKS_PER_SECOND), 48_000);
        assert_eq!(frames_of(TICKS_PER_SECOND * 3_600 * 24), 48_000 * 86_400);
    }
}
