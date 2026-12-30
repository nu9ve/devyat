//! What waits between a capture and the thread that writes it. The capture never waits.

use super::{AudioBuffer, AudioFormat};
use crate::clock::TICKS_PER_SECOND;
use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

/// Sound that can wait. It is long for the start of a segment late in a session, when the thread first writes
/// all the silence before it.
const LONGEST: i64 = 60 * TICKS_PER_SECOND;
/// And its samples at most, for devices with many channels: 128 MB.
const SAMPLES: usize = 32 * 1_024 * 1_024;
/// Empty buffers kept to be used again.
const SPARE: usize = 8;

/// A copy of a buffer.
#[derive(Debug, PartialEq)]
pub(super) struct Block {
    pub samples: Vec<f32>,
    pub format: AudioFormat,
    pub ticks: i64,
}

impl Block {
    pub fn duration(&self) -> i64 {
        self.format.duration(self.format.frames(self.samples.len()))
    }

    pub fn as_buffer(&self) -> AudioBuffer<'_> {
        AudioBuffer {
            samples: &self.samples,
            format: self.format,
            ticks: self.ticks,
            is_discontinuous: false,
        }
    }
}

/// The next thing for the thread to do.
#[derive(Debug, PartialEq)]
pub(super) enum Work {
    Block(Block),
    /// Nothing arrived in time.
    Wait,
    /// Everything was taken and nothing else comes. The instant where it ends.
    End(i64),
}

#[derive(Default)]
struct State {
    blocks: VecDeque<Block>,
    waiting: i64,
    waiting_samples: usize,
    spare: Vec<Vec<f32>>,
    /// Nothing that sounds from here on is taken.
    limit: Option<i64>,
    end: Option<i64>,
    lost: i64,
}

#[derive(Default)]
pub(super) struct BlockQueue {
    state: Mutex<State>,
    wake: Condvar,
}

impl BlockQueue {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Copies a buffer and returns at once. When the queue is full it is lost and counted; the ones that wait
    /// stay, so what is written has one hole instead of many. After the end nothing is taken.
    pub fn push(&self, buffer: AudioBuffer<'_>) {
        {
            let mut state = self.lock();
            if state.end.is_some() {
                return;
            }
            let buffer = state.limit.map_or(buffer, |limit| before(buffer, limit));
            if buffer.samples.is_empty() {
                return;
            }
            let duration = buffer.end() - buffer.ticks;
            if state.waiting + duration > LONGEST
                || state.waiting_samples + buffer.samples.len() > SAMPLES
            {
                state.lost += 1;
                return;
            }
            let mut samples = state.spare.pop().unwrap_or_default();
            samples.extend_from_slice(buffer.samples);
            state.waiting += duration;
            state.waiting_samples += samples.len();
            state.blocks.push_back(Block {
                samples,
                format: buffer.format,
                ticks: buffer.ticks,
            });
        }
        self.wake.notify_one();
    }

    /// The oldest block, waiting for one `patience` at most. What waits goes before the end.
    pub fn next(&self, patience: Duration) -> Work {
        let mut state = self.lock();
        if state.blocks.is_empty() && state.end.is_none() {
            state = self
                .wake
                .wait_timeout_while(state, patience, |state| {
                    state.blocks.is_empty() && state.end.is_none()
                })
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
        if let Some(block) = state.blocks.pop_front() {
            state.waiting -= block.duration();
            state.waiting_samples -= block.samples.len();
            return Work::Block(block);
        }
        state.end.map_or(Work::Wait, Work::End)
    }

    /// Gives back the memory of a block that is already written.
    pub fn recycle(&self, block: Block) {
        let mut samples = block.samples;
        samples.clear();
        let mut state = self.lock();
        if state.spare.len() < SPARE {
            state.spare.push(samples);
        }
    }

    /// From now on, buffers are cut at `limit`.
    pub fn seal(&self, limit: i64) {
        self.lock().limit.get_or_insert(limit);
    }

    /// Nothing else comes. The first end asked stays.
    pub fn finish(&self, end: i64) {
        self.lock().end.get_or_insert(end);
        self.wake.notify_all();
    }

    /// Buffers that did not fit since this was last asked.
    pub fn take_lost(&self) -> i64 {
        std::mem::take(&mut self.lock().lost)
    }
}

/// The part of a buffer that sounds before an instant.
pub(super) fn before(buffer: AudioBuffer<'_>, limit: i64) -> AudioBuffer<'_> {
    if buffer.end() <= limit {
        return buffer;
    }
    let left = (limit - buffer.ticks).max(0);
    let frames = left * i64::from(buffer.format.sample_rate) / TICKS_PER_SECOND;
    let samples = frames as usize * usize::from(buffer.format.channels);
    AudioBuffer {
        samples: &buffer.samples[..samples.min(buffer.samples.len())],
        ..buffer
    }
}

/// The part of a buffer that sounds from an instant on.
pub(super) fn after(buffer: AudioBuffer<'_>, start: i64) -> AudioBuffer<'_> {
    if buffer.ticks >= start {
        return buffer;
    }
    let rate = i64::from(buffer.format.sample_rate);
    // To the nearest frame: the ticks of two captures of one sound differ by less than one.
    let skipped = (start - buffer.ticks).saturating_mul(rate) + TICKS_PER_SECOND / 2;
    let frames = usize::try_from(skipped / TICKS_PER_SECOND)
        .unwrap_or(usize::MAX)
        .min(buffer.frames());
    AudioBuffer {
        samples: &buffer.samples[frames * usize::from(buffer.format.channels)..],
        ticks: buffer.ticks + buffer.format.duration(frames),
        ..buffer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: Duration = Duration::ZERO;

    fn push(queue: &BlockQueue, ticks: i64, samples: &[f32]) {
        queue.push(AudioBuffer {
            samples,
            format: AudioFormat::SYSTEM,
            ticks,
            is_discontinuous: false,
        });
    }

    fn ticks(work: Work) -> Option<i64> {
        match work {
            Work::Block(block) => Some(block.ticks),
            _ => None,
        }
    }

    #[test]
    fn a_buffer_is_cut_at_its_start_by_whole_frames() {
        let buffer = AudioBuffer {
            samples: &[0.1, 0.2, 0.3, 0.4, 0.5, 0.6],
            format: AudioFormat {
                sample_rate: 1_000,
                channels: 2,
            },
            ticks: 50_000,
            is_discontinuous: false,
        };
        assert_eq!(after(buffer, 50_000), buffer);
        let cut = after(buffer, 60_001);
        assert_eq!((cut.samples, cut.ticks), (&buffer.samples[2..], 60_000));
        let nothing = after(buffer, i64::MAX / 10_000);
        assert_eq!((nothing.samples.len(), nothing.end()), (0, buffer.end()));
    }

    #[test]
    fn blocks_come_out_in_order_and_before_the_end() {
        let queue = BlockQueue::default();
        assert_eq!(queue.next(NOW), Work::Wait);
        push(&queue, 10, &[0.1, 0.2]);
        push(&queue, 20, &[0.3, 0.4]);
        push(&queue, 30, &[]);
        queue.finish(99);
        queue.finish(5);
        push(&queue, 40, &[0.5, 0.6]);
        let Work::Block(first) = queue.next(NOW) else {
            panic!("falta el primer bloque");
        };
        assert_eq!(
            (first.ticks, first.samples.as_slice()),
            (10, &[0.1, 0.2][..])
        );
        queue.recycle(first);
        assert_eq!(ticks(queue.next(NOW)), Some(20));
        assert_eq!(queue.next(NOW), Work::End(99));
        assert_eq!(queue.next(NOW), Work::End(99));
        assert_eq!(queue.take_lost(), 0);
    }

    #[test]
    fn a_full_queue_counts_what_it_loses_and_keeps_the_rest() {
        let queue = BlockQueue::default();
        let second = vec![0.5; 96_000];
        for index in 0..63 {
            push(&queue, index, &second);
        }
        assert_eq!(queue.take_lost(), 3);
        assert_eq!(queue.take_lost(), 0);
        assert_eq!(ticks(queue.next(NOW)), Some(0));
        // There is room again.
        push(&queue, 100, &second);
        assert_eq!(queue.take_lost(), 0);
        let taken = std::iter::from_fn(|| ticks(queue.next(NOW)));
        assert_eq!(taken.last(), Some(100));
    }

    #[test]
    fn a_sealed_queue_takes_only_what_sounds_before() {
        let queue = BlockQueue::default();
        let block = vec![0.5; 960];
        let hundredth = TICKS_PER_SECOND / 100;
        queue.seal(hundredth * 3 / 2);
        push(&queue, 0, &block);
        push(&queue, hundredth, &block);
        push(&queue, 2 * hundredth, &block);
        queue.finish(hundredth * 3 / 2);
        let taken = std::iter::from_fn(|| match queue.next(NOW) {
            Work::Block(block) => Some(block.samples.len()),
            _ => None,
        });
        assert_eq!(taken.collect::<Vec<_>>(), [960, 480]);
    }

    #[test]
    fn a_block_wakes_who_waits() {
        let queue = BlockQueue::default();
        std::thread::scope(|scope| {
            let waiting = scope.spawn(|| queue.next(Duration::from_secs(10)));
            push(&queue, 7, &[0.0, 0.0]);
            assert_eq!(ticks(waiting.join().unwrap()), Some(7));
        });
    }
}
