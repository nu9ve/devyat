//! The change of rate: level, length, instant and what must not come through.

mod common;

use common::*;
use stalker_voice::*;

fn convert(samples: &[f32], input: u32, output: u32, channels: usize, block: usize) -> Vec<f32> {
    let mut resampler = Resampler::new(input, output, channels);
    let mut out = Vec::new();
    for part in samples.chunks(block * channels) {
        resampler.process(part, &mut out);
    }
    resampler.finish(&mut out);
    out
}

/// The largest difference between two signals, without the ends, where one has silence next to it.
fn difference(a: &[f32], b: &[f32], margin: usize) -> f32 {
    assert_eq!(a.len(), b.len());
    let middle = margin..a.len() - margin;
    a[middle.clone()]
        .iter()
        .zip(&b[middle])
        .fold(0.0, |most, (a, b)| most.max((a - b).abs()))
}

#[test]
fn a_tone_keeps_its_level_its_instant_and_its_length() {
    for (input, output) in [
        (44_100, 48_000),
        (48_000, 44_100),
        (96_000, 48_000),
        (16_000, 48_000),
        (192_000, 48_000),
    ] {
        let tone = [(1_000.0, 0.5)];
        let converted = convert(&tones(input as usize, input, &tone), input, output, 1, 480);
        let expected = tones(output as usize, output, &tone);
        let error = difference(&converted, &expected, 1_000);
        assert!(dbfs(error) < -80.0, "{input} → {output}: {error}");
    }
}

#[test]
fn the_buffers_do_not_change_the_result() {
    let samples = tones(4_410, 44_100, &[(440.0, 0.5), (3_000.0, 0.2)]);
    let whole = convert(&samples, 44_100, 48_000, 2, 4_410);
    assert_eq!(whole.len(), 4_800 * 2);
    for block in [1, 7, 441] {
        let parts = convert(&samples, 44_100, 48_000, 2, block);
        assert!(difference(&whole, &parts, 0) < 1e-6);
    }
    // Each channel is on its own.
    let left = mono(&samples, 2, Some(0));
    let alone = convert(&left, 44_100, 48_000, 1, 441);
    assert!(difference(&mono(&whole, 2, Some(0)), &alone, 0) < 1e-6);
    // The length rounds up: no input is lost.
    assert_eq!(convert(&[0.0; 100], 44_100, 48_000, 1, 100).len(), 109);
    assert!(convert(&[], 44_100, 48_000, 1, 100).is_empty());
}

#[test]
fn what_does_not_fit_in_the_new_rate_does_not_come_back_as_something_else() {
    // 30 kHz in a 96 kHz device would be 18 kHz at 48 kHz.
    let samples = tones(96_000, 96_000, &[(30_000.0, 0.5)]);
    let converted = convert(&samples, 96_000, 48_000, 1, 960);
    assert!(dbfs(highest(&converted[1_000..47_000])) < -80.0);
}
