//! The levels and the 3 s test of Settings, without devices: whoever captures hands over each buffer.

use crate::{VoiceLevelAnalyzer, VoiceProcessor, mono, peak};
use stalker_session::{VoiceLevelMode, VoiceProcessing};

/// Peaks, 0 to 1, since the last time they were taken. `None` for a source that is not on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    pub microphone: Option<f32>,
    pub system: Option<f32>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TestResult {
    /// Peak of the processed voice that is played back.
    pub microphone_peak: Option<f32>,
    pub system_peak: Option<f32>,
    /// Speech level of the chosen input, before the gain.
    pub speech_db: Option<f64>,
    /// The gain that takes that voice to the preset's target.
    pub suggested_gain_db: Option<f64>,
    /// The gain of what is played back: the manual one or, in automatic, the suggested one.
    pub applied_gain_db: f64,
}

/// What a test recorded: its result, and what to play back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TestTake {
    pub result: TestResult,
    /// The voice as `mic.wav` would have it, mono.
    pub voice: Vec<f32>,
    pub voice_rate: u32,
    /// The computer's audio, interleaved.
    pub system: Vec<f32>,
    pub system_rate: u32,
    pub system_channels: usize,
}

/// A test in progress: the voice before its processing.
#[derive(Clone, Debug, Default)]
struct Recording {
    voice: Vec<f32>,
    voice_rate: u32,
    system: Vec<f32>,
    system_rate: u32,
    system_channels: usize,
    system_peak: f32,
}

/// Measures both sources while Settings is in sight. The voice goes through the same processor as `mic.wav`.
#[derive(Clone, Debug)]
pub struct MonitorMeter {
    settings: VoiceProcessing,
    /// With the rate it was made for.
    processor: Option<(u32, VoiceProcessor)>,
    microphone_on: bool,
    system_on: bool,
    microphone: f32,
    system: f32,
    test: Option<Recording>,
}

impl MonitorMeter {
    pub fn new(settings: VoiceProcessing, microphone_on: bool, system_on: bool) -> Self {
        Self {
            settings,
            processor: None,
            microphone_on,
            system_on,
            microphone: 0.0,
            system: 0.0,
            test: None,
        }
    }

    /// Another channel, gain or limiter, without opening the device again: the meter follows the slider.
    pub fn update(&mut self, settings: VoiceProcessing) {
        self.settings = settings;
        self.processor = None;
    }

    /// Takes a buffer of the microphone, interleaved, and returns the processed voice, mono, to listen to it.
    /// Automatic level is only known at the end, so here it is heard without gain.
    pub fn microphone(&mut self, samples: &[f32], channels: usize, sample_rate: u32) -> Vec<f32> {
        let channel = channel_of(&self.settings);
        let mut voice = mono(samples, channels, channel);
        if let Some(test) = &mut self.test {
            test.voice.extend_from_slice(&voice);
            test.voice_rate = sample_rate;
        }
        if self.settings.is_active() {
            if self
                .processor
                .as_ref()
                .is_none_or(|(rate, _)| *rate != sample_rate)
            {
                let gain = self.settings.live_gain_db();
                let made = VoiceProcessor::new(&self.settings, f64::from(sample_rate), gain);
                self.processor = Some((sample_rate, made));
            }
            if let Some((_, processor)) = &mut self.processor {
                processor.process(&mut voice);
            }
        }
        self.microphone = self.microphone.max(peak(&voice, 1, None));
        voice
    }

    /// Takes a buffer of the computer's audio, interleaved.
    pub fn system(&mut self, samples: &[f32], channels: usize, sample_rate: u32) {
        let level = peak(samples, channels, None);
        self.system = self.system.max(level);
        if let Some(test) = &mut self.test {
            // A change of format in the middle of 3 s: what came first is what is heard.
            if test.system.is_empty() {
                (test.system_rate, test.system_channels) = (sample_rate, channels);
            }
            if (test.system_rate, test.system_channels) == (sample_rate, channels) {
                test.system.extend_from_slice(samples);
            }
            test.system_peak = test.system_peak.max(level);
        }
    }

    /// The peaks since the last call. Ask at 15 Hz or less.
    pub fn take_levels(&mut self) -> Levels {
        let (microphone, system) = (self.microphone, self.system);
        (self.microphone, self.system) = (0.0, 0.0);
        Levels {
            microphone: self.microphone_on.then_some(microphone),
            system: self.system_on.then_some(system),
        }
    }

    /// Starts to keep what arrives, for [`Self::finish_test`].
    pub fn start_test(&mut self) {
        self.test = Some(Recording::default());
    }

    /// Ends the test, with its voice processed. `None` when none was running.
    pub fn finish_test(&mut self) -> Option<TestTake> {
        let test = self.test.take()?;
        let rate = f64::from(test.voice_rate);
        let mut analyzer = VoiceLevelAnalyzer::new(rate);
        analyzer.add(&test.voice);
        let speech_db = analyzer.speech_db();
        let suggested_gain_db =
            speech_db.map(|_| VoiceLevelAnalyzer::gain(speech_db, self.settings.target_db.0));
        let applied_gain_db = if self.settings.level == VoiceLevelMode::Auto {
            suggested_gain_db.unwrap_or(0.0)
        } else {
            self.settings.live_gain_db()
        };
        let mut voice = test.voice;
        if self.settings.is_active() {
            VoiceProcessor::new(&self.settings, rate, applied_gain_db).process(&mut voice);
        }
        Some(TestTake {
            result: TestResult {
                microphone_peak: self.microphone_on.then(|| peak(&voice, 1, None)),
                system_peak: self.system_on.then_some(test.system_peak),
                speech_db,
                suggested_gain_db,
                applied_gain_db,
            },
            voice,
            voice_rate: test.voice_rate,
            system: test.system,
            system_rate: test.system_rate,
            system_channels: test.system_channels,
        })
    }
}

/// The preset's input, from 0.
pub(crate) fn channel_of(settings: &VoiceProcessing) -> Option<usize> {
    settings
        .channel
        .map(|channel| usize::try_from(channel).unwrap_or(0))
}
