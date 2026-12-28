//! Levels and channels of interleaved samples.

/// What silence measures, in dBFS.
pub const SILENCE_DB: f32 = -120.0;

/// One lane of interleaved samples. `channels` is at least 1 and `channel` below it.
fn lane(samples: &[f32], channels: usize, channel: usize) -> impl Iterator<Item = f32> {
    samples
        .chunks_exact(channels)
        .map(move |frame| frame[channel])
}

/// The voice of a buffer: the chosen input, or the last one when the device has fewer, or without a choice the
/// average of every channel.
pub fn mono(samples: &[f32], channels: usize, channel: Option<usize>) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    match channel {
        Some(channel) => lane(samples, channels, channel.min(channels - 1)).collect(),
        None => {
            let scale = 1.0 / channels as f32;
            samples
                .chunks_exact(channels)
                .map(|frame| frame.iter().sum::<f32>() * scale)
                .collect()
        }
    }
}

/// Peak magnitude, 0 to 1, of every channel or of the chosen one (the last one when the device has fewer).
pub fn peak(samples: &[f32], channels: usize, channel: Option<usize>) -> f32 {
    let highest = |peak: f32, sample: f32| peak.max(sample.abs());
    let peak = match channel {
        Some(channel) if channels > 1 => {
            lane(samples, channels, channel.min(channels - 1)).fold(0.0, highest)
        }
        _ => samples.iter().copied().fold(0.0, highest),
    };
    peak.min(1.0)
}

/// A magnitude in dBFS, not under [`SILENCE_DB`].
pub fn decibels(magnitude: f32) -> f32 {
    if magnitude > 0.0 {
        (20.0 * magnitude.log10()).max(SILENCE_DB)
    } else {
        SILENCE_DB
    }
}

/// RMS of the samples in dBFS.
pub fn rms_db(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return SILENCE_DB;
    }
    let sum: f32 = samples.iter().map(|sample| sample * sample).sum();
    decibels((sum / samples.len() as f32).sqrt())
}

/// A gain in dB as a factor.
pub(crate) fn factor(db: f64) -> f32 {
    10f64.powf(db / 20.0) as f32
}
