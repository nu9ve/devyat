//! What a recorder notes of an audio track from each of its buffers: when it had signal, where nothing came,
//! and from when to when it goes.

use crate::level::factor;
use crate::{TICKS_PER_SECOND, code};
use stalker_session::{Error, MediaTime, Real, Result, TimeGap, TrackManifest};

/// A close microphone's voice is over this; the noise of the room is not.
pub const MICROPHONE_THRESHOLD_DB: f64 = -45.0;
/// Anything clearly over digital silence.
pub const SYSTEM_THRESHOLD_DB: f64 = -50.0;

/// From one instant to another, in ticks from the epoch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Span {
    pub start: i64,
    pub end: i64,
}

/// The spans where a track has signal, from the raw peak of each buffer. One closes after 300 ms under the
/// threshold, and those under 50 ms are dropped.
#[derive(Clone, Debug)]
pub struct ActivityTracker {
    threshold_db: f64,
    threshold: f32,
    closed: Vec<Span>,
    open: Option<Span>,
}

impl ActivityTracker {
    const HANGOVER: i64 = TICKS_PER_SECOND * 3 / 10;
    const MINIMUM: i64 = TICKS_PER_SECOND / 20;
    /// So a strange session cannot grow its manifest without end.
    const MAXIMUM_SPANS: usize = 20_000;

    pub fn new(threshold_db: f64) -> Self {
        Self {
            threshold_db,
            threshold: factor(threshold_db),
            closed: Vec::new(),
            open: None,
        }
    }

    pub fn threshold_db(&self) -> f64 {
        self.threshold_db
    }

    pub fn add(&mut self, buffer: Span, peak: f32) {
        if self
            .open
            .is_some_and(|open| buffer.start - open.end > Self::HANGOVER)
        {
            self.close();
        }
        if peak >= self.threshold {
            self.open.get_or_insert(buffer).end = buffer.end;
        }
    }

    pub fn close(&mut self) {
        if let Some(open) = self.open.take()
            && Self::counts(open)
            && self.closed.len() < Self::MAXIMUM_SPANS
        {
            self.closed.push(open);
        }
    }

    /// The spans so far, with the one still open.
    pub fn spans(&self) -> Vec<Span> {
        let open = self.open.filter(|open| Self::counts(*open));
        self.closed.iter().copied().chain(open).collect()
    }

    fn counts(span: Span) -> bool {
        span.end - span.start >= Self::MINIMUM
    }
}

/// The statistics of one audio file while it is written.
#[derive(Clone, Debug)]
pub struct AudioTrackStats {
    accepted: i64,
    first: i64,
    last: Option<Span>,
    gaps: Vec<Span>,
    activity: ActivityTracker,
}

impl AudioTrackStats {
    /// Less than this between two buffers is jitter, not missing audio.
    pub const GAP: i64 = TICKS_PER_SECOND / 10;

    pub fn new(threshold_db: f64) -> Self {
        Self {
            accepted: 0,
            first: 0,
            last: None,
            gaps: Vec::new(),
            activity: ActivityTracker::new(threshold_db),
        }
    }

    /// Counts a buffer, with its raw peak. One that does not come after the previous one is an error: its track
    /// cannot go on.
    pub fn add(&mut self, buffer: Span, peak: f32) -> Result<()> {
        if let Some(last) = self.last {
            if buffer.start <= last.start {
                return Err(Error::new(
                    code::OUT_OF_ORDER,
                    "Timestamps de audio fuera de orden.",
                ));
            }
            if buffer.start - last.end > Self::GAP {
                self.gaps.push(Span {
                    start: last.end,
                    end: buffer.start,
                });
            }
        } else {
            self.first = buffer.start;
        }
        self.accepted += 1;
        let end = buffer.end.max(buffer.start);
        self.last = Some(Span { end, ..buffer });
        self.activity.add(Span { end, ..buffer }, peak);
        Ok(())
    }

    /// Buffers accepted.
    pub fn accepted(&self) -> i64 {
        self.accepted
    }

    /// Where the last buffer ends. `None` before the first one.
    pub fn end(&self) -> Option<i64> {
        self.last.map(|last| last.end)
    }

    /// Writes the statistics in the track's manifest. `activity` is in milliseconds, as always.
    pub fn describe(&self, track: &mut TrackManifest) {
        let exact = |ticks| MediaTime::new(ticks, TICKS_PER_SECOND as i32);
        let milliseconds = |ticks: i64| {
            let one = TICKS_PER_SECOND / 1000;
            MediaTime::new((ticks + one / 2).div_euclid(one), 1000)
        };
        track.accepted_samples = self.accepted;
        if let Some(last) = self.last {
            track.first_pts = Some(exact(self.first));
            track.last_end_pts = Some(exact(last.end));
        }
        let gaps: Vec<_> = self
            .gaps
            .iter()
            .map(|gap| TimeGap {
                start: exact(gap.start),
                end: exact(gap.end),
            })
            .collect();
        track.gaps = (!gaps.is_empty()).then_some(gaps);
        track.activity = Some(
            self.activity
                .spans()
                .into_iter()
                .map(|span| TimeGap {
                    start: milliseconds(span.start),
                    end: milliseconds(span.end),
                })
                .filter(|span| span.end.value > span.start.value)
                .collect(),
        );
        track.activity_threshold_db = Some(Real(self.activity.threshold_db()));
    }
}
