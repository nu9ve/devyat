//! Where pictures and sound go in the movie. Session time 0 is the first instant of every file.

use crate::clock::TICKS_PER_SECOND;

/// The longest a picture goes without being written again. A still screen delivers nothing; repeating its
/// picture keeps the fragments coming, so a cut loses seconds and not minutes, and the container never holds
/// sound back waiting for video.
const REPEAT: i64 = TICKS_PER_SECOND;
/// How late a real frame can arrive after a repeat was due. The repeat waits this long.
const LATE: i64 = TICKS_PER_SECOND / 4;
/// Time between key frames, as on the Mac.
const KEY_INTERVAL: i64 = 2 * TICKS_PER_SECOND;

/// Picture times, in ticks of session time.
#[derive(Debug, Default)]
pub(crate) struct VideoTimeline {
    /// Capture time of the last real frame and movie time of the last picture, repeats included.
    last: Option<(i64, i64)>,
    last_key: Option<i64>,
}

impl VideoTimeline {
    /// The movie time of a frame captured at `session`, or `None` when it is not newer than the last one.
    ///
    /// The first picture is held from 0. That includes one composed before the epoch: a screen that does not
    /// change delivers its picture only once, with the time it was last drawn.
    pub fn place(&self, session: i64) -> Option<i64> {
        match self.last {
            None => Some(0),
            Some((frame, picture)) => (session > frame && session > picture).then_some(session),
        }
    }

    pub fn accept(&mut self, session: i64, picture: i64) {
        self.last = Some((session.max(0), picture));
    }

    /// The movie time of the next repeat, and when the clock allows it.
    pub fn next_repeat(&self) -> Option<Repeat> {
        self.last.map(|(frame, picture)| {
            let picture = picture.max(frame) + REPEAT;
            Repeat {
                picture,
                not_before: picture + LATE,
            }
        })
    }

    pub fn repeated(&mut self, picture: i64) {
        if let Some((_, last)) = &mut self.last {
            *last = picture;
        }
    }

    /// Whether the picture at this time has to be a key frame. Answers yes once per interval.
    pub fn starts_group(&mut self, picture: i64) -> bool {
        let starts = self
            .last_key
            .is_none_or(|key| picture - key >= KEY_INTERVAL);
        if starts {
            self.last_key = Some(picture);
        }
        starts
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Repeat {
    pub picture: i64,
    /// Session time before which a real frame could still take its place.
    pub not_before: i64,
}

/// How a block of sound joins what is already written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Join {
    /// Frames of silence that go first.
    pub silence: i64,
    /// Frames at the start of the block that are already written.
    pub skip: usize,
}

/// Sound positions, in sample frames from the epoch. Sound always covers everything from 0 without holes.
#[derive(Debug, Default)]
pub(crate) struct AudioTimeline {
    next: i64,
}

impl AudioTimeline {
    /// Joins a block of `frames` that starts at `position` and counts it as written.
    pub fn join(&mut self, position: i64, frames: usize) -> Join {
        let silence = (position - self.next).max(0);
        let skip = usize::try_from(self.next - position)
            .unwrap_or(0)
            .min(frames);
        self.next += silence + (frames - skip) as i64;
        Join { silence, skip }
    }

    /// The silence missing to reach `position`, counted as written.
    pub fn pad_to(&mut self, position: i64) -> i64 {
        self.join(position, 0).silence
    }

    pub fn next(&self) -> i64 {
        self.next
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(timeline: &mut VideoTimeline, session: i64) -> Option<i64> {
        let picture = timeline.place(session)?;
        timeline.accept(session, picture);
        Some(picture)
    }

    #[test]
    fn the_first_picture_is_held_from_zero_and_the_rest_keep_their_time() {
        let mut timeline = VideoTimeline::default();
        assert_eq!(frame(&mut timeline, 3_000_000), Some(0));
        assert_eq!(frame(&mut timeline, 3_333_333), Some(3_333_333));
        assert_eq!(frame(&mut timeline, 3_333_333), None);
        assert_eq!(frame(&mut timeline, 3_000_000), None);
        assert_eq!(frame(&mut timeline, 9_000_000), Some(9_000_000));
    }

    #[test]
    fn a_picture_drawn_before_the_epoch_opens_the_movie() {
        let mut timeline = VideoTimeline::default();
        assert_eq!(frame(&mut timeline, -50_000_000), Some(0));
        assert_eq!(frame(&mut timeline, -40_000_000), None);
        assert_eq!(frame(&mut timeline, 10), Some(10));
    }

    #[test]
    fn a_still_screen_repeats_its_picture_every_second() {
        let mut timeline = VideoTimeline::default();
        assert_eq!(timeline.next_repeat(), None);
        frame(&mut timeline, 0);
        let first = timeline.next_repeat().unwrap();
        assert_eq!(first.picture, TICKS_PER_SECOND);
        assert_eq!(first.not_before, TICKS_PER_SECOND * 5 / 4);
        timeline.repeated(first.picture);
        assert_eq!(
            timeline.next_repeat().unwrap().picture,
            2 * TICKS_PER_SECOND
        );
        // A frame older than the repeat cannot go behind it.
        assert_eq!(frame(&mut timeline, TICKS_PER_SECOND - 1), None);
        assert_eq!(
            frame(&mut timeline, TICKS_PER_SECOND + 1),
            Some(TICKS_PER_SECOND + 1)
        );
    }

    #[test]
    fn the_first_repeat_counts_from_the_frame_and_not_from_zero() {
        let mut timeline = VideoTimeline::default();
        frame(&mut timeline, 30_000_000);
        assert_eq!(timeline.next_repeat().unwrap().picture, 40_000_000);
    }

    #[test]
    fn key_frames_are_two_seconds_apart_whatever_the_rate() {
        let mut timeline = VideoTimeline::default();
        let keys: Vec<i64> = (0..80)
            .map(|index| index * TICKS_PER_SECOND / 10)
            .filter(|picture| timeline.starts_group(*picture))
            .map(|picture| picture / TICKS_PER_SECOND)
            .collect();
        assert_eq!(keys, [0, 2, 4, 6]);
    }

    #[test]
    fn sound_fills_holes_and_drops_what_overlaps() {
        let mut timeline = AudioTimeline::default();
        let join = |silence, skip| Join { silence, skip };
        assert_eq!(timeline.join(480, 480), join(480, 0));
        assert_eq!(timeline.join(960, 480), join(0, 0));
        assert_eq!(timeline.join(1_400, 480), join(0, 40));
        assert_eq!(timeline.next(), 1_880);
        assert_eq!(timeline.join(0, 480), join(0, 480));
        assert_eq!(timeline.next(), 1_880);
        assert_eq!(timeline.pad_to(2_000), 120);
        assert_eq!(timeline.pad_to(1_000), 0);
        assert_eq!(timeline.next(), 2_000);
    }
}
