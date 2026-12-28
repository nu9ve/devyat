//! The silence at the start and the end of a note, left out of its audio with a short margin.

use std::ops::Range;

/// What each level covers, in seconds: the same 50 ms as the voice's analyzer.
pub const WINDOW_S: f64 = 0.05;
/// What is kept around the voice, so a soft consonant or a breath is not cut.
pub const MARGIN_S: f64 = 0.2;
/// Sound must be this far over the note's own noise, its 10th percentile.
const OVER_NOISE_DB: f32 = 10.0;
/// A note whose loud part, its 95th percentile, is not this far over its noise has no voice: nothing is cut.
const CONTRAST_DB: f32 = 12.0;
/// A shorter cut is not worth it.
const MINIMUM_CUT_S: f64 = 0.1;

/// Frames of one window.
pub fn window_frames(sample_rate: f64) -> u64 {
    in_frames(WINDOW_S, sample_rate).max(1)
}

/// The frames of a note to keep, from the RMS in dBFS of each of its windows. `None` keeps it whole: there is no
/// voice to find, or the silence is too short.
pub fn plan(windows_db: &[f32], sample_rate: f64, frames: u64) -> Option<Range<u64>> {
    let found = sound(windows_db)?;
    let window = in_frames(WINDOW_S, sample_rate);
    let margin = in_frames(MARGIN_S, sample_rate);
    let minimum = in_frames(MINIMUM_CUT_S, sample_rate);
    let mut start = (found.start as u64 * window).saturating_sub(margin);
    let mut end = frames.min(found.end as u64 * window + margin);
    if start < minimum {
        start = 0;
    }
    if frames - end < minimum {
        end = frames;
    }
    (end > start && (start > 0 || end < frames)).then_some(start..end)
}

/// Whether the note rose over its own noise anywhere.
pub fn activity(windows_db: &[f32]) -> bool {
    sound(windows_db).is_some()
}

/// The windows from the first to the last with sound: two in a row, so that a click is not a voice.
fn sound(db: &[f32]) -> Option<Range<usize>> {
    if db.len() < 2 {
        return None;
    }
    let mut sorted = db.to_vec();
    sorted.sort_unstable_by(f32::total_cmp);
    let noise = sorted[sorted.len() / 10];
    let loud = sorted[(sorted.len() * 95 / 100).min(sorted.len() - 1)];
    if loud - noise < CONTRAST_DB {
        return None;
    }
    let threshold = (loud - 6.0).min((noise + OVER_NOISE_DB).max(loud - 35.0));
    let is_pair = |pair: &[f32]| pair.iter().all(|level| *level >= threshold);
    let first = db.windows(2).position(is_pair)?;
    let last = db.windows(2).rposition(is_pair)?;
    Some(first..last + 2)
}

fn in_frames(seconds: f64, sample_rate: f64) -> u64 {
    (seconds * sample_rate).round() as u64
}
