//! Changing the rate of a stream, with a windowed sinc.

use std::f64::consts::PI;

/// Zero crossings of the sinc on each side of its centre.
const CROSSINGS: usize = 32;
/// Points of the table between two crossings; what falls between two is interpolated.
const STEPS: usize = 512;
/// Kaiser window: about 90 dB of rejection.
const BETA: f64 = 9.0;
/// The middle of the filter's slope, over the lower Nyquist, so that the slope ends there.
const CUTOFF: f64 = 0.91;

/// A stream from one rate to another, without delay: output frame `n` sounds at the same instant as input frame
/// `n × input / output`. What is before the start and after the end is silence. The state goes on between calls,
/// so the cuts between buffers leave no trace.
#[derive(Clone, Debug)]
pub struct Resampler {
    input_rate: u64,
    output_rate: u64,
    channels: usize,
    /// One side of the kernel, from its centre.
    table: Vec<f32>,
    /// Points of the table per input frame.
    scale: f64,
    /// Input frames the kernel reaches on each side.
    reach: usize,
    /// Input still needed, interleaved, and the frame it starts at.
    pending: Vec<f32>,
    pending_start: u64,
    produced: u64,
}

impl Resampler {
    /// Rates and channels are at least 1.
    pub fn new(input_rate: u32, output_rate: u32, channels: usize) -> Self {
        let (input_rate, output_rate) = (input_rate.max(1), output_rate.max(1));
        // Going down, the filter closes to what fits in the output.
        let ratio = (f64::from(output_rate) / f64::from(input_rate)).min(1.0);
        let cutoff = CUTOFF * ratio;
        let points = CROSSINGS * STEPS;
        let mut table: Vec<_> = (0..=points)
            .map(|index| {
                let crossing = index as f64 / STEPS as f64;
                let edge = crossing / CROSSINGS as f64;
                let window = bessel(BETA * (1.0 - edge * edge).max(0.0).sqrt()) / bessel(BETA);
                (cutoff * sinc(crossing) * window) as f32
            })
            .collect();
        // One more, so the interpolation of the last point has a neighbour.
        table.push(0.0);
        Self {
            input_rate: u64::from(input_rate),
            output_rate: u64::from(output_rate),
            channels: channels.max(1),
            table,
            scale: cutoff * STEPS as f64,
            reach: (CROSSINGS as f64 / cutoff).ceil() as usize,
            pending: Vec::new(),
            pending_start: 0,
            produced: 0,
        }
    }

    /// Input frames that a frame of the output needs on each side of its instant.
    pub fn reach(&self) -> usize {
        self.reach
    }

    /// Takes interleaved input and adds to `output` the frames that can already be known.
    pub fn process(&mut self, input: &[f32], output: &mut Vec<f32>) {
        self.pending.extend_from_slice(input);
        self.produce(false, output);
    }

    /// Adds the last frames. In total there are `input frames × output / input`, rounded up.
    pub fn finish(&mut self, output: &mut Vec<f32>) {
        self.produce(true, output);
    }

    fn produce(&mut self, last: bool, output: &mut Vec<f32>) {
        let received = self.pending_start + (self.pending.len() / self.channels) as u64;
        let reach = self.reach as u64;
        let mut frame = vec![0.0_f32; self.channels];
        loop {
            let position = self.produced * self.input_rate;
            let whole = position / self.output_rate;
            let needed = if last { whole } else { whole + reach };
            if needed >= received {
                break;
            }
            let fraction = (position % self.output_rate) as f64 / self.output_rate as f64;
            self.interpolate(whole, fraction, received, &mut frame);
            output.extend_from_slice(&frame);
            self.produced += 1;
        }
        let next = self.produced * self.input_rate / self.output_rate;
        let keep = next.saturating_sub(reach).min(received);
        if keep > self.pending_start {
            let used = (keep - self.pending_start) as usize * self.channels;
            self.pending.drain(..used);
            self.pending_start = keep;
        }
    }

    /// The input at `whole + fraction`, one value per channel.
    fn interpolate(&self, whole: u64, fraction: f64, received: u64, frame: &mut [f32]) {
        frame.fill(0.0);
        let first = (whole + 1)
            .saturating_sub(self.reach as u64)
            .max(self.pending_start);
        let end = (whole + self.reach as u64 + 1).min(received);
        let from = (first - self.pending_start) as usize * self.channels;
        let to = (end - self.pending_start) as usize * self.channels;
        // Where the first input frame is, seen from the output's instant.
        let mut distance = first as f64 - whole as f64 - fraction;
        for input in self.pending[from..to].chunks_exact(self.channels) {
            let weight = self.weight(distance.abs());
            for (sum, sample) in frame.iter_mut().zip(input) {
                *sum += weight * sample;
            }
            distance += 1.0;
        }
    }

    fn weight(&self, distance: f64) -> f32 {
        let point = distance * self.scale;
        let index = point as usize;
        if index + 1 >= self.table.len() {
            return 0.0;
        }
        let (low, high) = (self.table[index], self.table[index + 1]);
        low + (high - low) * (point - index as f64) as f32
    }
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        (PI * x).sin() / (PI * x)
    }
}

/// Modified Bessel function of the first kind, order 0.
fn bessel(x: f64) -> f64 {
    let quarter = x * x / 4.0;
    let (mut sum, mut term, mut k) = (1.0, 1.0, 1.0);
    while term > sum * 1e-12 {
        term *= quarter / (k * k);
        sum += term;
        k += 1.0;
    }
    sum
}
