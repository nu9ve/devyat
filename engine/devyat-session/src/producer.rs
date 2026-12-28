//! Which capture makes a session: what the manifest says of it, and what a recorder fills in and warns about.

use crate::{
    Container, Real, RecordingPreset, SessionManifest, TrackKind, TrackManifest, VoiceProcessing,
};

/// The capture that writes a session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Producer<'a> {
    /// `producerVersion`: the app's version.
    pub version: &'a str,
    /// `clock`: what `epoch` is read from.
    pub clock: &'a str,
    pub container: Container,
}

impl Producer<'static> {
    /// What the Mac writes today.
    pub const MAC: Self = Self {
        version: "0.5.0",
        clock: "coremedia-host-clock",
        container: Container::QuickTime,
    };
}

impl<'a> Producer<'a> {
    /// `QueryPerformanceCounter`, in units of 100 ns.
    pub const QPC: &'static str = "qpc";

    pub const fn windows(version: &'a str) -> Self {
        Self {
            version,
            clock: Self::QPC,
            container: Container::Windows,
        }
    }
}

impl RecordingPreset {
    /// The kinds of source the recording signal announces (nu9ve-recording-v1), never which ones.
    pub fn signal_captures(&self) -> Vec<&'static str> {
        let mut captures = vec!["screen"];
        if self.system_audio_enabled {
            captures.push("system_audio");
        }
        if self.microphone_enabled {
            captures.push("microphone");
        }
        captures
    }

    /// The device input the microphone's backup keeps, from 0. `None` keeps every input as delivered.
    pub fn microphone_backup_input(&self) -> Option<i64> {
        if self.backup_all_inputs {
            None
        } else {
            self.voice.channel
        }
    }

    /// [`Self::microphone_backup_input`] on a device that delivers `device_channels`: the last one it has when
    /// the chosen input is not there, and `None` when there is nothing to split.
    pub fn backup_input_of(&self, device_channels: u32) -> Option<u32> {
        let chosen = u32::try_from(self.microphone_backup_input()?).ok()?;
        (device_channels > 1).then(|| chosen.min(device_channels - 1))
    }
}

impl TrackManifest {
    /// What an audio file holds. With `kept`, only that input of the device, so the file is mono and `inputs`
    /// and `deviceChannels` say where it comes from; otherwise every channel, and both are absent.
    pub fn set_audio_format(&mut self, sample_rate: f64, device_channels: u32, kept: Option<u32>) {
        self.sample_rate = Some(Real(sample_rate));
        self.channels = Some(kept.map_or(device_channels, |_| 1));
        self.inputs = kept.map(|input| vec![i64::from(input)]);
        self.device_channels = kept.map(|_| device_channels);
    }
}

impl SessionManifest {
    /// The files this session is made of, from the names of its tracks. `None` when a name is not of the
    /// contract or two tracks disagree.
    pub fn container(&self) -> Option<Container> {
        let mut tracks = self.tracks.iter();
        let of = |track: &TrackManifest| Container::of(&track.relative_path, track.kind);
        let container = of(tracks.next()?)?;
        tracks
            .all(|track| of(track) == Some(container))
            .then_some(container)
    }

    /// Adds what a finished capture has to say about its own tracks, then the `issues` it reported while it
    /// ran. Call it once, when the statistics of every track are final.
    pub fn add_capture_warnings(&mut self, issues: &[String]) {
        let accepted = |kind| self.tracks_of(kind).any(|track| track.accepted_samples > 0);
        let mut found: Vec<String> = self
            .tracks_of(TrackKind::Screen)
            .skip(1)
            .filter(|track| track.accepted_samples == 0)
            .map(|track| {
                format!(
                    "{} no recibió cuadros; no se creó el archivo.",
                    track.relative_path
                )
            })
            .collect();
        if self.preset.microphone_enabled && !accepted(TrackKind::Microphone) {
            found.push(
                "No se recibió audio del micrófono; no hay referencia de voz ni de sync.".into(),
            );
        }
        if self.preset.system_audio_enabled && !accepted(TrackKind::SystemAudio) {
            found.push(
                "No se recibió audio de la computadora; el track no tiene archivo. No se fabricó silencio."
                    .into(),
            );
        }
        if self
            .tracks_of(TrackKind::Screen)
            .any(|track| track.dropped_samples > 0)
        {
            found.push(
                "Se descartaron cuadros por saturación del codificador; consulta droppedSamples."
                    .into(),
            );
        }
        self.warnings.append(&mut found);
        for issue in issues {
            if !self.warnings.contains(issue) {
                self.warnings.push(issue.clone());
            }
        }
    }
}

impl VoiceProcessing {
    /// The gain a live meter or a manual take applies; automatic level is only known at the end.
    pub fn live_gain_db(&self) -> f64 {
        if self.level == crate::VoiceLevelMode::Manual {
            self.gain_db.0
        } else {
            0.0
        }
    }
}
