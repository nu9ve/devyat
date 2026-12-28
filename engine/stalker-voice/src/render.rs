//! `mic.wav`: the voice of a whole session, made from the microphone's sources once every file is closed.

use crate::monitor::channel_of;
use crate::{
    Resampler, SampleFormat, VoiceLevelAnalyzer, VoiceProcessor, WavReader, WavWriter, WaveFormat,
    code, mono, storage,
};
use stalker_session::{
    Error, MediaTime, Real, Result, SessionManifest, TrackKind, TrackManifest, Uuid,
    VoiceLevelMode, VoiceProcessing, VoiceRendering, recovery,
};
use std::fs;
use std::path::{Path, PathBuf};

/// Frames read at a time.
const CHUNK: usize = 48_000;

/// The microphone's files that have audio, in order. Without any there is no voice to make.
pub fn voice_sources(manifest: &SessionManifest) -> impl Iterator<Item = &TrackManifest> {
    manifest
        .tracks_of(TrackKind::Microphone)
        .filter(|track| track.accepted_samples > 0)
}

/// Makes the voice of `bundle` in `destination`, normally its [`stalker_session::layout::VOICE_WAV`], replacing
/// the one there may be. The sources are WAV and are only read.
///
/// Frame 0 is the session's epoch, what no segment covers is silence, and the length is exactly the session's.
/// Later segments are converted to the rate of the first one. With voice processing the file is mono, the
/// chosen input or the mix of all, with one constant gain and the limiter; without it, it keeps the channels of
/// the first segment. The files are read by parts, twice when the level is automatic, and an error leaves
/// nothing behind.
pub fn render_voice(
    bundle: &Path,
    manifest: &SessionManifest,
    destination: &Path,
) -> Result<VoiceRendering> {
    let take = Take::new(bundle, manifest)?;
    let folder = destination.parent().unwrap_or(Path::new("."));
    let temporary = folder.join(format!(".voice-{}.wav", Uuid::random()?));
    let rendering = take.render(&temporary).and_then(|rendering| {
        nu9ve_fs::replace(&temporary, destination)
            .map_err(|error| storage("reemplazar", destination, &error))?;
        Ok(rendering)
    });
    if rendering.is_err() {
        // Only what this call made; the first error is the one that matters.
        let _ = fs::remove_file(&temporary);
    }
    rendering
}

/// The microphone of a session on its timeline.
struct Take {
    sources: Vec<Source>,
    /// Of the first segment, and so of the voice.
    format: WaveFormat,
    total: u64,
    voice: VoiceProcessing,
}

struct Source {
    path: PathBuf,
    /// Frame of the voice where the file starts: 0 in v3.
    origin: u64,
}

impl Take {
    fn new(bundle: &Path, manifest: &SessionManifest) -> Result<Self> {
        let missing = |message: &str| Error::new(code::NO_AUDIO, message);
        let tracks: Vec<_> = voice_sources(manifest).collect();
        let mut sources = Vec::with_capacity(tracks.len());
        for track in &tracks {
            sources.push(Source {
                path: recovery::contained(bundle, &track.relative_path)?,
                origin: 0,
            });
        }
        let first = sources
            .first()
            .ok_or_else(|| missing("La sesión no tiene audio del micrófono."))?;
        let format = WavReader::open(&first.path)?.format();
        for (source, track) in sources.iter_mut().zip(tracks) {
            let origin = manifest.file_origin(track).unwrap_or(MediaTime::ZERO);
            source.origin = frames_of(origin, format.sample_rate).unwrap_or(0);
        }
        let total = manifest
            .duration
            .and_then(|duration| frames_of(duration, format.sample_rate))
            .ok_or_else(|| missing("La sesión no tiene duración."))?;
        Ok(Self {
            sources,
            format,
            total,
            voice: manifest.preset.voice,
        })
    }

    fn render(&self, path: &Path) -> Result<VoiceRendering> {
        let voice = &self.voice;
        let rate = f64::from(self.format.sample_rate);
        // The gain of automatic level needs the whole take first: one for all of it, so nothing pumps.
        let gain_db = if voice.level == VoiceLevelMode::Auto {
            VoiceLevelAnalyzer::gain(self.measure()?, voice.target_db.0)
        } else {
            voice.live_gain_db()
        };
        let mut processor = voice
            .is_active()
            .then(|| VoiceProcessor::new(voice, rate, gain_db));
        let format = WaveFormat {
            channels: if processor.is_some() {
                1
            } else {
                self.format.channels
            },
            sample: SampleFormat::Pcm16,
            ..self.format
        };
        let mut file = WavWriter::create(path, format)?;
        let mut analyzer = VoiceLevelAnalyzer::new(rate);
        let mut pcm = Vec::new();
        self.for_each_block(|position, samples, channels| {
            file.pad_to(position)?;
            let block = if let Some(processor) = &mut processor {
                let mut voice = mono(samples, channels, channel_of(voice));
                analyzer.add(&voice);
                processor.process(&mut voice);
                voice
            } else {
                analyzer.add(&mono(samples, channels, None));
                with_channels(samples, channels, usize::from(format.channels))
            };
            pcm.clear();
            pcm.extend(block.iter().map(|sample| quantize(*sample)));
            file.write_i16(&pcm)
        })?;
        file.pad_to(self.total)?;
        file.finish()?;

        let is_auto = voice.level == VoiceLevelMode::Auto;
        let is_active = processor.is_some();
        Ok(VoiceRendering {
            channel: voice.channel,
            channels: i64::from(format.channels),
            level: voice.level,
            applied_gain_db: Real(if is_active { gain_db } else { 0.0 }),
            target_db: is_auto.then_some(voice.target_db),
            measured_speech_db: analyzer.speech_db().map(Real),
            limiter_ceiling_db: (is_active && voice.limiter)
                .then_some(Real(VoiceProcessing::CEILING_DB)),
            limited_samples: processor.map_or(0, |processor| processor.limited_samples() as i64),
        })
    }

    /// How loud the chosen voice speaks.
    fn measure(&self) -> Result<Option<f64>> {
        let mut analyzer = VoiceLevelAnalyzer::new(f64::from(self.format.sample_rate));
        self.for_each_block(|_, samples, channels| {
            analyzer.add(&mono(samples, channels, channel_of(&self.voice)));
            Ok(())
        })?;
        Ok(analyzer.speech_db())
    }

    /// Walks the take in order at the voice's rate: the frame where each block goes, its interleaved samples and
    /// its channels. No instant comes twice, and none after the session's end; the ones that do not come are
    /// silence.
    fn for_each_block(&self, mut body: impl FnMut(u64, &[f32], usize) -> Result<()>) -> Result<()> {
        let (mut samples, mut converted) = (Vec::new(), Vec::new());
        let mut done = 0_u64;
        for source in &self.sources {
            let mut reader = WavReader::open(&source.path)?;
            let input = reader.format();
            let channels = usize::from(input.channels);
            let rate = self.format.sample_rate;
            let mut resampler = (input.sample_rate != rate)
                .then(|| Resampler::new(input.sample_rate, rate, channels));
            // A segment starts with silence up to where the previous one ended: no need to read it.
            let reach = resampler.as_ref().map_or(0, Resampler::reach) as u64;
            let covered = done.max(source.origin) - source.origin;
            let (from, to) = aligned(covered, input.sample_rate, rate, reach);
            reader.seek(from)?;
            let mut position = source.origin + to;
            while position < self.total {
                let read = reader.read(CHUNK, &mut samples)?;
                let block = match &mut resampler {
                    None => &samples,
                    Some(resampler) => {
                        converted.clear();
                        resampler.process(&samples, &mut converted);
                        if read == 0 {
                            resampler.finish(&mut converted);
                        }
                        &converted
                    }
                };
                let frames = (block.len() / channels) as u64;
                let first = done.max(position);
                let end = (position + frames).min(self.total);
                if first < end {
                    let low = (first - position) as usize * channels;
                    let high = (end - position) as usize * channels;
                    body(first, &block[low..high], channels)?;
                    done = end;
                }
                position += frames;
                if read == 0 {
                    break;
                }
            }
        }
        Ok(())
    }
}

/// The last pair of input and output frames that are the same instant, `reach` input frames or more before output
/// frame `covered`.
fn aligned(covered: u64, input_rate: u32, output_rate: u32, reach: u64) -> (u64, u64) {
    let divisor = greatest_common_divisor(input_rate, output_rate);
    let input = u64::from(input_rate / divisor);
    let output = u64::from(output_rate / divisor);
    let margin = if reach == 0 {
        0
    } else {
        reach.div_ceil(input) + 1
    };
    let steps = (covered / output).saturating_sub(margin);
    (steps * input, steps * output)
}

fn greatest_common_divisor(mut a: u32, mut b: u32) -> u32 {
    while b > 0 {
        (a, b) = (b, a % b);
    }
    a
}

/// A time as frames, to the nearest one. `None` when it is not valid or is negative.
fn frames_of(time: MediaTime, sample_rate: u32) -> Option<u64> {
    if !time.is_valid() {
        return None;
    }
    let scale = i128::from(time.timescale);
    let scaled = i128::from(time.value) * i128::from(sample_rate);
    u64::try_from((scaled + scale / 2).div_euclid(scale)).ok()
}

/// The same frames with another number of channels, repeating the last one when there are fewer.
fn with_channels(samples: &[f32], input: usize, output: usize) -> Vec<f32> {
    if input == output {
        return samples.to_vec();
    }
    samples
        .chunks_exact(input)
        .flat_map(|frame| (0..output).map(move |channel| frame[channel.min(input - 1)]))
        .collect()
}

fn quantize(sample: f32) -> i16 {
    (sample * 32_767.0)
        .round_ties_even()
        .clamp(-32_768.0, 32_767.0) as i16
}
