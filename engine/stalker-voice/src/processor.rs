//! Channel, gain and peak limiter of the voice, and the measure of how loud someone speaks.

use crate::level::factor;
use stalker_session::VoiceProcessing;

/// Gain and peak limiter for the mono voice (see [`crate::mono`]). `mic.wav`, the test in Settings and the live
/// meters use the same one, so what is seen and heard is what is saved. It keeps the limiter's envelope: one
/// per stream.
#[derive(Clone, Debug)]
pub struct VoiceProcessor {
    gain: f32,
    /// `None` without a limiter.
    ceiling: Option<f32>,
    release: f32,
    reduction: f32,
    limited_samples: u64,
}

impl VoiceProcessor {
    /// `gain_db` is the gain to apply: [`VoiceProcessing::live_gain_db`] while something runs, or the one
    /// measured for automatic level.
    pub fn new(settings: &VoiceProcessing, sample_rate: f64, gain_db: f64) -> Self {
        Self {
            gain: factor(gain_db),
            ceiling: settings
                .limiter
                .then(|| factor(VoiceProcessing::CEILING_DB)),
            // About 80 ms: recovers between syllables without pumping.
            release: (1.0 - (-1.0 / (0.08 * sample_rate.max(1.0))).exp()) as f32,
            reduction: 1.0,
            limited_samples: 0,
        }
    }

    /// Samples over the ceiling so far.
    pub fn limited_samples(&self) -> u64 {
        self.limited_samples
    }

    /// The gain, then a limiter with instant attack: no sample leaves over the ceiling.
    pub fn process(&mut self, samples: &mut [f32]) {
        for sample in samples.iter_mut() {
            *sample *= self.gain;
        }
        let Some(ceiling) = self.ceiling else {
            return;
        };
        for sample in samples {
            let magnitude = sample.abs();
            let target = if magnitude > ceiling {
                self.limited_samples += 1;
                ceiling / magnitude
            } else {
                1.0
            };
            if target < self.reduction {
                self.reduction = target;
            } else {
                self.reduction += (target - self.reduction) * self.release;
            }
            *sample = if magnitude * self.reduction > ceiling {
                ceiling.copysign(*sample)
            } else {
                *sample * self.reduction
            };
        }
    }
}

/// What a peak of the chosen input reads on the meter: with a manual gain and the limiter, as in `mic.wav`.
pub fn metered_peak(peak: f32, settings: &VoiceProcessing) -> f32 {
    let value = peak * factor(settings.live_gain_db());
    if settings.limiter {
        value.min(factor(VoiceProcessing::CEILING_DB))
    } else {
        value
    }
}

/// How loud the voice is: the 90th percentile of the peaks of 50 ms windows over −45 dBFS. The silence between
/// phrases and a few loud plosives do not move it.
#[derive(Clone, Debug)]
pub struct VoiceLevelAnalyzer {
    window: usize,
    position: usize,
    current: f32,
    floor: f32,
    peaks: Vec<f32>,
}

impl VoiceLevelAnalyzer {
    const FLOOR_DB: f64 = -45.0;
    /// One second of speech.
    const MINIMUM_WINDOWS: usize = 20;

    pub fn new(sample_rate: f64) -> Self {
        Self {
            window: ((sample_rate * 0.05) as usize).max(1),
            position: 0,
            current: 0.0,
            floor: factor(Self::FLOOR_DB),
            peaks: Vec::new(),
        }
    }

    /// Adds mono samples, before the gain.
    pub fn add(&mut self, samples: &[f32]) {
        for sample in samples {
            self.current = self.current.max(sample.abs());
            self.position += 1;
            if self.position == self.window {
                if self.current > self.floor {
                    self.peaks.push(self.current);
                }
                self.position = 0;
                self.current = 0.0;
            }
        }
    }

    /// `None` with less than one second of speech.
    pub fn speech_db(&self) -> Option<f64> {
        if self.peaks.len() < Self::MINIMUM_WINDOWS {
            return None;
        }
        let mut peaks = self.peaks.clone();
        peaks.sort_unstable_by(f32::total_cmp);
        let index = (peaks.len() as f64 * 0.9) as usize;
        let value = peaks[index.min(peaks.len() - 1)];
        Some(20.0 * f64::from(value).log10())
    }

    /// The gain that takes the voice to `target_db`, inside the range of a preset. Without a voice, none.
    pub fn gain(speech_db: Option<f64>, target_db: f64) -> f64 {
        let range = VoiceProcessing::GAIN_RANGE;
        speech_db.map_or(0.0, |speech| {
            (target_db - speech).clamp(*range.start(), *range.end())
        })
    }
}
