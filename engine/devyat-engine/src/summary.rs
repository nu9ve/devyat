//! A saved session as the panel tells it: how long it is and what each file holds. The rules are those of
//! `SessionSummary.swift`.

use devyat_scene::SceneEventLog;
use devyat_session::{ScreenAudioState, SessionManifest, TrackKind};
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SessionSummary {
    pub seconds: f64,
    pub files: Vec<SummaryFile>,
    pub warnings: Vec<String>,
    pub failure: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct SummaryFile {
    /// `screen`, `voice`, `input` or `scene`.
    pub kind: &'static str,
    /// What it holds, in the person's words.
    pub title: String,
    /// Its name in the folder.
    pub name: String,
}

impl SessionSummary {
    /// Nothing is promised that is not there: a log without lines is not one of its files.
    pub fn new(manifest: &SessionManifest, markers: u64) -> Self {
        let mut files = Vec::new();
        let mut add = |kind, title: String, name: &str| {
            files.push(SummaryFile {
                kind,
                title,
                name: name.to_owned(),
            });
        };
        let has_sound = manifest
            .screen_audio
            .as_ref()
            .is_some_and(|audio| audio.state == ScreenAudioState::Embedded);
        for (index, track) in manifest.tracks_of(TrackKind::Screen).enumerate() {
            let title = match index {
                0 if has_sound => "Pantalla y sonido".to_owned(),
                0 => "Pantalla".to_owned(),
                _ => format!("Pantalla {}", index + 1),
            };
            add("screen", title, &track.relative_path);
        }
        if let Some(outputs) = &manifest.outputs {
            if let Some(voice) = &outputs.voice {
                add("voice", "Voz".to_owned(), voice);
            }
            if let Some(events) = &outputs.events
                && outputs.event_count.unwrap_or(0) > 0
            {
                add("input", "Teclas y clics".to_owned(), events);
            }
        }
        if markers > 0 {
            let title = if markers == 1 {
                "1 marcador".to_owned()
            } else {
                format!("{markers} marcadores")
            };
            add("scene", title, SceneEventLog::FILE_NAME);
        }
        let seconds = manifest.duration.map_or(0.0, |time| time.seconds());
        Self {
            // JSON has no NaN, which is what a time that is not valid gives.
            seconds: if seconds.is_finite() { seconds } else { 0.0 },
            files,
            warnings: manifest.warnings.clone(),
            failure: manifest.failure.clone(),
        }
    }

    /// The line of the notification: «4:12 · Pantalla y sonido, voz».
    pub fn line(&self) -> String {
        let titles: Vec<_> = self
            .files
            .iter()
            .enumerate()
            .map(|(index, file)| match index {
                0 => file.title.clone(),
                _ => file.title.to_lowercase(),
            })
            .collect();
        let clock = clock(self.seconds);
        if titles.is_empty() {
            clock
        } else {
            format!("{clock} · {}", titles.join(", "))
        }
    }
}

/// `4:12`, or `1:02:05` from an hour on.
fn clock(seconds: f64) -> String {
    let value = seconds.max(0.0) as u64;
    let (hours, minutes, seconds) = (value / 3_600, value / 60 % 60, value % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devyat_session::{
        MediaTime, Producer, RecordingPreset, ScreenAudioAttachment, ScreenGeometry, ScreenTarget,
        SessionOutputs,
    };

    fn manifest(screens: usize, sound: ScreenAudioState) -> SessionManifest {
        let screens: Vec<_> = (1..=screens)
            .map(|index| ScreenTarget {
                label: format!("Demo {index}"),
                width: 1920,
                height: 1080,
                geometry: ScreenGeometry {
                    display_uuid: None,
                    x: 0.0.into(),
                    y: 0.0.into(),
                    width: 1920.0.into(),
                    height: 1080.0.into(),
                    point_pixel_scale: 1.0.into(),
                },
            })
            .collect();
        let preset = RecordingPreset::new("Clean").unwrap();
        let mut manifest =
            SessionManifest::for_capture(preset, &screens, "test", &Producer::MAC).unwrap();
        manifest.screen_audio = Some(ScreenAudioAttachment::new(sound, None));
        manifest.duration = Some(MediaTime::new(252, 1));
        manifest
    }

    #[test]
    fn each_file_says_what_it_holds() {
        let mut session = manifest(1, ScreenAudioState::Embedded);
        session.outputs = Some(SessionOutputs {
            voice: Some("mic.wav".to_owned()),
            events: Some("events.ndjson".to_owned()),
            event_count: Some(9),
            ..SessionOutputs::default()
        });
        let summary = SessionSummary::new(&session, 1);
        let titles: Vec<_> = summary.files.iter().map(|file| &*file.title).collect();
        assert_eq!(
            titles,
            ["Pantalla y sonido", "Voz", "Teclas y clics", "1 marcador"]
        );
        let names: Vec<_> = summary.files.iter().map(|file| &*file.name).collect();
        assert_eq!(
            names,
            ["screen.mov", "mic.wav", "events.ndjson", "scene.ndjson"]
        );
        assert_eq!(
            summary.line(),
            "4:12 · Pantalla y sonido, voz, teclas y clics, 1 marcador"
        );
    }

    #[test]
    fn nothing_is_promised_that_is_not_there() {
        let mut session = manifest(2, ScreenAudioState::NotRequested);
        session.outputs = Some(SessionOutputs {
            events: Some("events.ndjson".to_owned()),
            event_count: Some(0),
            ..SessionOutputs::default()
        });
        let summary = SessionSummary::new(&session, 0);
        let titles: Vec<_> = summary.files.iter().map(|file| &*file.title).collect();
        assert_eq!(titles, ["Pantalla", "Pantalla 2"]);
    }

    #[test]
    fn an_hour_has_hours_and_a_broken_time_is_nothing() {
        assert_eq!(clock(3_725.0), "1:02:05");
        let mut session = manifest(1, ScreenAudioState::Failed);
        session.duration = Some(MediaTime::new(5, 0));
        assert_eq!(SessionSummary::new(&session, 0).seconds, 0.0);
    }
}
