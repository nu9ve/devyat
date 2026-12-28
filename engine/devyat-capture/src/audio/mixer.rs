//! The computer's audio on one clock: 48 kHz frames counted from the origin of [`crate::clock`].

use super::AudioFormat;
use std::collections::VecDeque;

const CHANNELS: usize = AudioFormat::SYSTEM.channels as usize;

/// The frame that sounds at an instant.
pub(super) fn frame_of(ticks: i64) -> i64 {
    // 48,000 frames in 10,000,000 ticks.
    (i128::from(ticks) * 3 + 312).div_euclid(625) as i64
}

/// The instant of a frame. [`frame_of`] gives the frame back.
pub(super) fn ticks_of(frame: i64) -> i64 {
    (i128::from(frame) * 625 + 1).div_euclid(3) as i64
}

/// Joins the buffers of one stream, so that those that touch have positions that touch.
///
/// The clock of an output and the session's drift apart. Up to 2 ms is left alone, as in the files of a session;
/// past that, a buffer gains or loses at most one frame in 256. A short hole is filled with silence, and a long
/// one is left, since silence delivers nothing.
#[derive(Debug, Default)]
pub(super) struct Follower {
    next: Option<i64>,
    /// The last buffer, joined.
    joined: Vec<f32>,
}

impl Follower {
    const CLOSE: i64 = 96;
    /// 20 ms: more than the clocks can drift between two buffers, so something is missing.
    const HOLE: i64 = 960;
    /// 100 ms: from here on it is a pause.
    const PAUSE: i64 = 4_800;

    /// The first frame of a buffer that sounded at `ticks`, and its samples in place. `None` when all of it is
    /// from before the end of the last one.
    pub fn join(&mut self, ticks: i64, samples: &[f32]) -> Option<(i64, &[f32])> {
        let frames = samples.len() / CHANNELS;
        let samples = &samples[..frames * CHANNELS];
        let asked = frame_of(ticks);
        let next = self.next.unwrap_or(asked);
        let distance = asked - next;
        self.joined.clear();
        let start = if distance >= Self::PAUSE {
            self.joined.extend_from_slice(samples);
            asked
        } else if distance >= Self::HOLE {
            self.joined.resize(distance as usize * CHANNELS, 0.0);
            self.joined.extend_from_slice(samples);
            next
        } else if distance <= -Self::PAUSE {
            let skipped = usize::try_from(-distance).unwrap_or(frames).min(frames);
            self.joined
                .extend_from_slice(&samples[skipped * CHANNELS..]);
            next
        } else {
            if distance.abs() <= Self::CLOSE || frames < 2 {
                self.joined.extend_from_slice(samples);
            } else {
                let change = distance.abs().min((frames as i64 / 256).max(1));
                let target = (frames as i64 + change * distance.signum()).max(1);
                stretch(samples, target as usize, &mut self.joined);
            }
            next
        };
        self.next = Some(start + (self.joined.len() / CHANNELS) as i64);
        (!self.joined.is_empty()).then_some((start, self.joined.as_slice()))
    }
}

/// `samples` in `target` frames, with straight lines between them. The first and the last stay.
fn stretch(samples: &[f32], target: usize, out: &mut Vec<f32>) {
    let frames = samples.as_chunks::<CHANNELS>().0;
    let last = frames.len() - 1;
    let step = last as f64 / (target - 1).max(1) as f64;
    for frame in 0..target {
        let position = frame as f64 * step;
        let whole = (position as usize).min(last);
        let fraction = (position - whole as f64) as f32;
        let (low, high) = (frames[whole], frames[(whole + 1).min(last)]);
        out.extend(
            low.iter()
                .zip(high)
                .map(|(low, high)| low + (high - low) * fraction),
        );
    }
}

/// Adds the sound of several apps. What is asked for with [`Self::take`] is what all of them already gave.
#[derive(Debug, Default)]
pub(super) struct Mixer {
    /// Interleaved, from `start` on.
    sum: VecDeque<f32>,
    start: i64,
    /// Everything before this frame is already out.
    taken: Option<i64>,
    /// Frames that came after their time was out.
    late: u64,
}

impl Mixer {
    /// The most that waits, in frames: 10 s. A buffer further ahead than that has a wrong time.
    const LONGEST: i64 = 480_000;

    pub fn is_empty(&self) -> bool {
        self.sum.is_empty()
    }

    /// Frames lost because their app delivered them too late.
    pub fn late(&self) -> u64 {
        self.late
    }

    pub fn add(&mut self, start: i64, samples: &[f32]) {
        let frames = (samples.len() / CHANNELS) as i64;
        let floor = self.taken.unwrap_or(i64::MIN);
        let skipped = floor.saturating_sub(start).clamp(0, frames);
        self.late += skipped as u64;
        let samples = &samples[skipped as usize * CHANNELS..];
        let start = start + skipped;
        if samples.is_empty() {
            return;
        }
        if self.sum.is_empty() {
            self.start = start;
        }
        if start - self.start > Self::LONGEST {
            self.late += (samples.len() / CHANNELS) as u64;
            return;
        }
        for _ in start..self.start {
            for _ in 0..CHANNELS {
                self.sum.push_front(0.0);
            }
        }
        self.start = self.start.min(start);
        let from = (start - self.start) as usize * CHANNELS;
        let needed = from + samples.len();
        if self.sum.len() < needed {
            self.sum.resize(needed, 0.0);
        }
        for (sum, sample) in self.sum.range_mut(from..needed).zip(samples) {
            *sum += sample;
        }
    }

    /// Moves to `out` what sounds before `frame`, and returns where it starts. `None` when there is nothing.
    pub fn take(&mut self, frame: i64, out: &mut Vec<f32>) -> Option<i64> {
        out.clear();
        let ready = frame
            .saturating_sub(self.start)
            .clamp(0, (self.sum.len() / CHANNELS) as i64);
        if ready == 0 {
            return None;
        }
        out.extend(self.sum.drain(..ready as usize * CHANNELS));
        let start = self.start;
        self.start += ready;
        self.taken = Some(self.start);
        Some(start)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stereo(frames: usize, value: f32) -> Vec<f32> {
        vec![value; frames * CHANNELS]
    }

    #[test]
    fn a_frame_keeps_its_place_in_ticks() {
        for frame in [
            0,
            1,
            2,
            3,
            47_999,
            48_000,
            1_000_000_007,
            48_000 * 86_400 * 365,
        ] {
            assert_eq!(frame_of(ticks_of(frame)), frame);
        }
        assert_eq!(frame_of(10_000_000), 48_000);
        assert_eq!(ticks_of(48_000), 10_000_000);
    }

    #[test]
    fn jitter_does_not_move_the_buffers() {
        let mut follower = Follower::default();
        let mut expected = 1_000_000;
        for jitter in [0, 40, -60, 90, 0] {
            let (start, samples) = follower
                .join(ticks_of(expected + jitter), &stereo(480, 0.5))
                .unwrap();
            assert_eq!((start, samples.len()), (expected, 960));
            expected += 480;
        }
    }

    #[test]
    fn a_clock_that_drifts_is_followed_little_by_little() {
        let mut follower = Follower::default();
        follower.join(ticks_of(0), &stereo(480, 0.5));
        // 3 ms ahead: one frame more, and its sound does not change.
        let (start, samples) = follower
            .join(ticks_of(480 + 144), &stereo(480, 0.5))
            .unwrap();
        assert_eq!((start, samples.len()), (480, 481 * CHANNELS));
        assert!(samples.iter().all(|sample| *sample == 0.5));
        // And behind.
        let (start, samples) = follower
            .join(ticks_of(961 - 144), &stereo(480, 0.5))
            .unwrap();
        assert_eq!((start, samples.len()), (961, 479 * CHANNELS));
    }

    #[test]
    fn a_short_hole_is_silence_and_a_long_one_is_left() {
        let mut follower = Follower::default();
        follower.join(ticks_of(0), &stereo(480, 0.5));
        let (start, samples) = follower.join(ticks_of(1_480), &stereo(480, 0.5)).unwrap();
        assert_eq!((start, samples.len()), (480, 1_480 * CHANNELS));
        assert_eq!((samples[1_999], samples[2_000]), (0.0, 0.5));
        let (start, samples) = follower.join(ticks_of(50_000), &stereo(480, 0.5)).unwrap();
        assert_eq!((start, samples.len()), (50_000, 480 * CHANNELS));
        // From long before: it was already heard.
        assert_eq!(follower.join(ticks_of(10_000), &stereo(480, 0.5)), None);
        let (start, _) = follower.join(ticks_of(50_480), &stereo(480, 0.5)).unwrap();
        assert_eq!(start, 50_480);
    }

    #[test]
    fn apps_are_added_where_they_sound() {
        let mut mixer = Mixer::default();
        let mut out = Vec::new();
        mixer.add(100, &stereo(4, 0.25));
        // It starts before, and ends in the middle of the other.
        mixer.add(98, &stereo(4, 0.5));
        assert_eq!(mixer.take(101, &mut out), Some(98));
        assert_eq!(out, [0.5, 0.5, 0.5, 0.5, 0.75, 0.75]);
        assert_eq!(mixer.take(i64::MAX, &mut out), Some(101));
        assert_eq!(out, [0.75, 0.75, 0.25, 0.25, 0.25, 0.25]);
        assert!(mixer.is_empty());
        assert_eq!(mixer.take(i64::MAX, &mut out), None);
    }

    #[test]
    fn what_comes_late_is_counted_and_never_goes_back() {
        let mut mixer = Mixer::default();
        let mut out = Vec::new();
        mixer.add(0, &stereo(10, 0.5));
        mixer.take(10, &mut out);
        mixer.add(6, &stereo(8, 0.5));
        assert_eq!(mixer.late(), 4);
        assert_eq!(mixer.take(i64::MAX, &mut out), Some(10));
        assert_eq!(out.len(), 4 * CHANNELS);
        // After a pause the sound goes on in its place, without silence in between.
        mixer.add(90_000, &stereo(2, 0.5));
        assert_eq!(mixer.take(i64::MAX, &mut out), Some(90_000));
    }
}
