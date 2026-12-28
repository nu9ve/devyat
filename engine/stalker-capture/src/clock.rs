//! The session clock: `QueryPerformanceCounter` in units of 100 ns, called ticks here.
//!
//! `SystemRelativeTime` of Windows.Graphics.Capture and the QPC position of WASAPI already use this scale, so
//! pictures, sound and input share one clock without conversions between sources.

use stalker_session::MediaTime;
use std::sync::OnceLock;
use windows::Foundation::TimeSpan;
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

pub const TICKS_PER_SECOND: i64 = 10_000_000;

/// The clock now, in ticks.
pub fn now() -> i64 {
    let mut counter = 0;
    // SAFETY: `counter` outlives the call. It cannot fail since Windows XP.
    let _ = unsafe { QueryPerformanceCounter(&mut counter) };
    from_counter(counter)
}

/// A raw `QueryPerformanceCounter` value in ticks.
pub fn from_counter(counter: i64) -> i64 {
    static FREQUENCY: OnceLock<i64> = OnceLock::new();
    let frequency = *FREQUENCY.get_or_init(|| {
        let mut frequency = 0;
        // SAFETY: `frequency` outlives the call. It cannot fail since Windows XP.
        let _ = unsafe { QueryPerformanceFrequency(&mut frequency) };
        frequency.max(1)
    });
    scale(counter, frequency)
}

/// The time of a captured frame, in ticks.
pub fn from_system_relative(time: TimeSpan) -> i64 {
    time.Duration
}

fn scale(counter: i64, frequency: i64) -> i64 {
    let ticks = i128::from(counter) * i128::from(TICKS_PER_SECOND) / i128::from(frequency);
    ticks as i64
}

/// A span of ticks as exact media time.
pub fn media_time(ticks: i64) -> MediaTime {
    MediaTime::new(ticks, TICKS_PER_SECOND as i32)
}

/// The instant that is 0 in every file of a session. It is fixed before any source opens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Epoch(i64);

impl Epoch {
    pub fn now() -> Self {
        Self(now())
    }

    pub const fn at(ticks: i64) -> Self {
        Self(ticks)
    }

    /// The epoch in the clock's own ticks.
    pub const fn ticks(self) -> i64 {
        self.0
    }

    /// The epoch as the manifest writes it, with `clock: "qpc"`.
    pub fn media_time(self) -> MediaTime {
        media_time(self.0)
    }

    /// Session time of an instant, in ticks. Negative before the epoch.
    pub const fn session(self, ticks: i64) -> i64 {
        ticks - self.0
    }

    /// Session time of an instant in whole µs, the `t` of events, scene and MIDI.
    pub const fn micros(self, ticks: i64) -> i64 {
        self.session(ticks).div_euclid(10)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counter_becomes_ticks_without_overflow() {
        assert_eq!(scale(10_000_000, 10_000_000), TICKS_PER_SECOND);
        assert_eq!(scale(3_579_545, 3_579_545), TICKS_PER_SECOND);
        // A year of uptime at 3 GHz does not fit in i64 once multiplied.
        let year = 365 * 86_400;
        assert_eq!(
            scale(year * 3_000_000_000, 3_000_000_000),
            year * TICKS_PER_SECOND
        );
    }

    #[test]
    fn session_time_counts_from_the_epoch() {
        let epoch = Epoch::at(1_000);
        assert_eq!(epoch.session(1_250), 250);
        assert_eq!(epoch.micros(1_259), 25);
        assert_eq!(epoch.micros(999), -1);
        assert_eq!(epoch.media_time(), MediaTime::new(1_000, 10_000_000));
    }

    #[test]
    fn the_clock_moves_forward() {
        let first = now();
        assert!(first > 0);
        assert!(now() >= first);
    }
}
