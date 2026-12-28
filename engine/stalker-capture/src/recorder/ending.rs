//! What the manifest says when a session ends. Nothing here opens a file.

use stalker_events::EventsSummary;
use stalker_session::{
    ScreenAudioAttachment, ScreenAudioMethod, ScreenAudioState, SessionManifest, TrackKind,
};

/// How the recording ended, once every file of the capture is closed.
#[derive(Debug, Default)]
pub(super) struct Ending {
    /// Why it is not a whole recording.
    pub failure: Option<String>,
    /// What was said while it recorded and closed.
    pub issues: Vec<String>,
    pub events: Option<EventsSummary>,
    /// `screen.mp4` was closed, and it has sound.
    pub has_sound_inside: bool,
    /// The sound of `screen.mp4` was not whole and was put in again from the computer's own file, or why it could
    /// not be.
    pub rebuilt: Option<Result<(), String>>,
}

/// Completes a manifest whose tracks are final, with the warnings in the order of the Mac. Answers why the
/// session is interrupted, if it is.
pub(super) fn settle(manifest: &mut SessionManifest, ending: Ending) -> Option<String> {
    let has = |kind| {
        manifest
            .tracks_of(kind)
            .any(|track| track.accepted_samples > 0)
    };
    let has_system = has(TrackKind::SystemAudio);
    // Only the main screen makes a recording: without another one there is a warning.
    let has_screen = manifest
        .tracks_of(TrackKind::Screen)
        .next()
        .is_some_and(|track| track.accepted_samples > 0);
    let failure = ending
        .failure
        .or_else(|| (!has_screen).then(|| "La captura no recibió cuadros de pantalla.".to_owned()));

    manifest.add_capture_warnings(&ending.issues);
    let is_rebuilt = matches!(ending.rebuilt, Some(Ok(())));
    let (state, warning) = if !manifest.preset.system_audio_enabled {
        (ScreenAudioState::NotRequested, None)
    } else if !has_system {
        (ScreenAudioState::NoSamples, None)
    } else if let Some(Err(error)) = &ending.rebuilt {
        let warning = format!(
            "No se pudo reconstruir el audio de screen.mp4; sources/system.wav está intacto. {error}"
        );
        (ScreenAudioState::Failed, Some(warning))
    } else if is_rebuilt || ending.has_sound_inside {
        (ScreenAudioState::Embedded, None)
    } else {
        let warning = if failure.is_some() {
            "La sesión se interrumpió: screen.mp4 conserva el audio que alcanzó a escribirse y \
             sources/system.wav lo tiene aparte."
        } else {
            "screen.mp4 quedó sin el audio de la computadora; sources/system.wav está intacto."
        };
        (ScreenAudioState::Failed, Some(warning.to_owned()))
    };
    let method = (state == ScreenAudioState::Embedded).then_some(match is_rebuilt {
        true => ScreenAudioMethod::Remux,
        false => ScreenAudioMethod::Live,
    });
    manifest.screen_audio = Some(ScreenAudioAttachment::new(state, method));
    manifest.warnings.extend(warning);

    if let Some(events) = ending.events {
        let outputs = manifest.outputs.get_or_insert_default();
        outputs.events = Some(events.relative_path);
        outputs.event_count = Some(events.count);
    }
    manifest.failure.clone_from(&failure);
    failure
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_session::{Producer, Real, RecordingPreset, ScreenGeometry, ScreenTarget};

    fn screen(label: &str) -> ScreenTarget {
        ScreenTarget {
            label: label.to_owned(),
            width: 64,
            height: 64,
            geometry: ScreenGeometry {
                display_uuid: None,
                x: Real(0.0),
                y: Real(0.0),
                width: Real(64.0),
                height: Real(64.0),
                point_pixel_scale: Real(1.0),
            },
        }
    }

    /// A manifest whose tracks accepted these samples, in their order: screens, computer, microphone.
    fn recorded(screens: usize, has_system: bool, samples: &[i64]) -> SessionManifest {
        let mut preset = RecordingPreset::new("Prueba").unwrap();
        preset.system_audio_enabled = has_system;
        preset.microphone_enabled = true;
        let screens: Vec<_> = (0..screens).map(|_| screen("Prueba")).collect();
        let producer = Producer::windows("0.1.0");
        let mut manifest =
            SessionManifest::for_capture(preset, &screens, "display:prueba", &producer).unwrap();
        assert_eq!(manifest.tracks.len(), samples.len());
        for (track, samples) in manifest.tracks.iter_mut().zip(samples) {
            track.accepted_samples = *samples;
        }
        manifest
    }

    fn state(manifest: &SessionManifest) -> ScreenAudioState {
        manifest.screen_audio.as_ref().unwrap().state
    }

    #[test]
    fn a_whole_recording_has_nothing_to_say() {
        let mut manifest = recorded(1, true, &[90, 48_000, 48_000]);
        let ending = Ending {
            has_sound_inside: true,
            events: Some(EventsSummary {
                relative_path: "events.ndjson".to_owned(),
                count: 0,
                problem: None,
            }),
            ..Ending::default()
        };
        assert_eq!(settle(&mut manifest, ending), None);
        assert!(manifest.warnings.is_empty(), "{:?}", manifest.warnings);
        assert_eq!(state(&manifest), ScreenAudioState::Embedded);
        let outputs = manifest.outputs.as_ref().unwrap();
        assert_eq!(outputs.events.as_deref(), Some("events.ndjson"));
        assert_eq!(outputs.event_count, Some(0));
        assert_eq!(manifest.failure, None);
    }

    #[test]
    fn without_pictures_it_is_not_a_recording() {
        let mut manifest = recorded(1, false, &[0, 48_000]);
        let failure = settle(&mut manifest, Ending::default());
        assert_eq!(
            failure.as_deref(),
            Some("La captura no recibió cuadros de pantalla.")
        );
        assert_eq!(manifest.failure, failure);
        assert_eq!(state(&manifest), ScreenAudioState::NotRequested);
    }

    #[test]
    fn the_first_reason_is_the_one_that_stays() {
        let mut manifest = recorded(1, false, &[0, 0]);
        let ending = Ending {
            failure: Some("La ventana que se grababa se cerró.".to_owned()),
            ..Ending::default()
        };
        let failure = settle(&mut manifest, ending);
        assert_eq!(
            failure.as_deref(),
            Some("La ventana que se grababa se cerró.")
        );
    }

    #[test]
    fn warnings_go_in_the_order_of_the_mac() {
        // Main screen, second screen, computer and microphone.
        let mut manifest = recorded(2, true, &[90, 0, 48_000, 0]);
        manifest.tracks[0].dropped_samples = 2;
        let ending = Ending {
            issues: vec!["Un aviso de la grabación.".to_owned()],
            ..Ending::default()
        };
        assert_eq!(settle(&mut manifest, ending), None);
        let starts = [
            "screen-2.mp4 no recibió cuadros",
            "No se recibió audio del micrófono",
            "Se descartaron cuadros",
            "Un aviso de la grabación.",
            "screen.mp4 quedó sin el audio",
        ];
        assert_eq!(
            manifest.warnings.len(),
            starts.len(),
            "{:?}",
            manifest.warnings
        );
        for (warning, start) in manifest.warnings.iter().zip(starts) {
            assert!(warning.starts_with(start), "{warning}");
        }
        assert_eq!(state(&manifest), ScreenAudioState::Failed);
    }

    #[test]
    fn the_sound_that_was_put_in_again_says_how() {
        let settled = |rebuilt| {
            let mut manifest = recorded(1, true, &[90, 48_000, 48_000]);
            let ending = Ending {
                has_sound_inside: true,
                rebuilt: Some(rebuilt),
                ..Ending::default()
            };
            assert_eq!(settle(&mut manifest, ending), None);
            let method = manifest.screen_audio.as_ref().unwrap().method;
            (state(&manifest), method, manifest.warnings)
        };
        let remux = Some(ScreenAudioMethod::Remux);
        assert_eq!(
            settled(Ok(())),
            (ScreenAudioState::Embedded, remux, Vec::new())
        );
        let (state, method, warnings) = settled(Err("No cabe.".to_owned()));
        assert_eq!((state, method), (ScreenAudioState::Failed, None));
        assert!(
            warnings[0].ends_with("está intacto. No cabe."),
            "{warnings:?}"
        );
    }

    #[test]
    fn a_computer_that_played_nothing_is_not_a_failure() {
        let mut manifest = recorded(1, true, &[90, 0, 48_000]);
        let ending = Ending {
            // The movie has a track of silence.
            has_sound_inside: true,
            ..Ending::default()
        };
        assert_eq!(settle(&mut manifest, ending), None);
        assert_eq!(state(&manifest), ScreenAudioState::NoSamples);
        assert_eq!(manifest.warnings.len(), 1);
    }
}
