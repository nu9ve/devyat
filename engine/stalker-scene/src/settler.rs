use crate::{CameraGuide, Source};

/// A guide that held still, ready to be written with [`CameraGuide::event`].
#[derive(Clone, Debug, PartialEq)]
pub struct SettledGuide {
    pub guide: CameraGuide,
    /// When it landed, in seconds of the caller's clock.
    pub at: f64,
    pub source: Source,
}

/// One `pip_layout` line per gesture (stalker-clipper 1.7): a change is written once the guide has held still
/// for [`CameraGuideSettler::DELAY`], with the time it landed, so no stretch is shorter than that. The first
/// line, the state at the start, waits the same: a change in its first moments replaces it and keeps its time.
///
/// Every time is a parameter, in seconds of one monotonic clock of the caller's.
#[derive(Clone, Debug, Default)]
pub struct CameraGuideSettler {
    logged: Option<CameraGuide>,
    pending: Option<SettledGuide>,
    active: bool,
    /// The last time the guide moved.
    moved: f64,
}

impl CameraGuideSettler {
    pub const DELAY: f64 = 0.3;

    /// The recording starts with this guide.
    pub fn begin(&mut self, guide: CameraGuide, at: f64) {
        self.active = true;
        self.logged = None;
        self.moved = at;
        self.pending = Some(SettledGuide {
            guide,
            at,
            source: Source::Recording,
        });
    }

    /// The recording is over: what has not settled is dropped.
    pub fn end(&mut self) {
        self.active = false;
        self.logged = None;
        self.pending = None;
    }

    /// The guide lands somewhere at `at`. Nothing is written yet.
    pub fn propose(&mut self, guide: CameraGuide, at: f64) {
        if !self.active {
            return;
        }
        self.moved = at;
        match &mut self.pending {
            Some(first) if first.source == Source::Recording => first.guide = guide,
            _ => {
                self.pending = (self.logged.as_ref() != Some(&guide)).then_some(SettledGuide {
                    guide,
                    at,
                    source: Source::Overlay,
                });
            }
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn pending(&self) -> Option<&SettledGuide> {
        self.pending.as_ref()
    }

    /// The last guide given to be written in this recording.
    pub fn logged(&self) -> Option<&CameraGuide> {
        self.logged.as_ref()
    }

    /// When the pending line is due.
    pub fn due(&self) -> Option<f64> {
        self.pending.as_ref().map(|_| self.moved + Self::DELAY)
    }

    /// The line to write at `now`, if the guide has held still for the delay.
    pub fn settle(&mut self, now: f64) -> Option<SettledGuide> {
        // The tolerance is for a timer that fires a hair early.
        if now - self.moved < Self::DELAY - 0.000_1 {
            return None;
        }
        let line = self.pending.take()?;
        if self.logged.as_ref() == Some(&line.guide) {
            return None;
        }
        self.logged = Some(line.guide);
        Some(line)
    }
}
