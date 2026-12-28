//! Wall-clock times with thousandths, as the suite's contracts write them.

use stalker_session::Timestamp;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since 1970 in UTC, shown as `2026-12-23T18:04:05.123Z`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WallTime(i64);

impl WallTime {
    pub fn now() -> Self {
        Self(
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as i64),
        )
    }

    pub const fn from_unix_ms(ms: i64) -> Self {
        Self(ms)
    }

    pub const fn unix_ms(self) -> i64 {
        self.0
    }

    /// Any RFC 3339 instant of the item contract.
    pub fn parse(text: &str) -> Option<Self> {
        let (seconds, nanos) = nu9ve_items::instant(text)?;
        Some(Self(
            seconds
                .checked_mul(1000)?
                .checked_add(i64::from(nanos / 1_000_000))?,
        ))
    }

    /// Without its thousandths.
    pub fn timestamp(self) -> Timestamp {
        Timestamp::from_unix(self.0.div_euclid(1000)).unwrap_or_else(Timestamp::now)
    }
}

impl fmt::Display for WallTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = self.timestamp().to_string();
        write!(
            f,
            "{}.{:03}Z",
            seconds.trim_end_matches('Z'),
            self.0.rem_euclid(1000)
        )
    }
}
