//! The frame rate cap. Windows 11 before 24H2 delivers every change of the screen, up to its refresh rate.

use crate::clock::TICKS_PER_SECOND;

/// Decides which frames go on, by their own times in ticks.
///
/// A frame that comes too soon is not lost at once: if nothing newer replaces it, it goes out at
/// [`Pacer::flush_at`]. Without that, the last change before the screen goes still could be the one dropped, and
/// the video would show an old picture until the next change.
#[derive(Debug)]
pub(crate) struct Pacer {
    interval: i64,
    due: Option<i64>,
}

impl Pacer {
    pub fn new(frames_per_second: i64) -> Self {
        Self {
            interval: TICKS_PER_SECOND / frames_per_second.max(1),
            due: None,
        }
    }

    /// Whether the frame can go now. A quarter of an interval early still counts: refreshes jitter.
    pub fn is_due(&self, ticks: i64) -> bool {
        self.due.is_none_or(|due| ticks >= due - self.interval / 4)
    }

    /// When a frame that came too soon goes out anyway.
    pub fn flush_at(&self) -> i64 {
        self.due.map_or(0, |due| due + self.interval / 4)
    }

    /// Counts a frame that went on. The next one is due on a steady grid, so the average keeps the cap; after a
    /// pause the grid starts again.
    pub fn accept(&mut self, ticks: i64) {
        self.due = Some(match self.due {
            Some(due) if ticks < due + self.interval => due + self.interval,
            _ => ticks + self.interval,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many frames of a display at `refresh` Hz go on in ten seconds.
    fn accepted(refresh: i64, cap: i64) -> usize {
        let mut pacer = Pacer::new(cap);
        (0..refresh * 10)
            .map(|frame| {
                let jitter = if frame % 2 == 0 { 4_000 } else { -4_000 };
                1_000_000 + frame * TICKS_PER_SECOND / refresh + jitter
            })
            .filter(|ticks| {
                let due = pacer.is_due(*ticks);
                if due {
                    pacer.accept(*ticks);
                }
                due
            })
            .count()
    }

    #[test]
    fn the_average_keeps_the_cap() {
        assert!((299..=301).contains(&accepted(60, 30)));
        assert!((599..=601).contains(&accepted(60, 60)));
        assert!((598..=602).contains(&accepted(144, 60)));
        assert!((239..=241).contains(&accepted(60, 24)));
        // A display slower than the cap loses nothing.
        assert_eq!(accepted(30, 60), 300);
    }

    #[test]
    fn a_frame_after_a_pause_goes_at_once() {
        let mut pacer = Pacer::new(30);
        assert!(pacer.is_due(5));
        pacer.accept(5);
        assert!(!pacer.is_due(100_000));
        assert!(pacer.flush_at() > 333_333);
        assert!(pacer.is_due(TICKS_PER_SECOND));
        pacer.accept(TICKS_PER_SECOND);
        assert!(!pacer.is_due(TICKS_PER_SECOND + 100_000));
    }
}
