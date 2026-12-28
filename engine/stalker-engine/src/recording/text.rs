//! What the person reads about a recording.

use stalker_scene::SceneEventLog;
use stalker_session::{LibrarySpace, ScreenAudioState, SessionManifest, TrackKind};

const LOW_SPACE: &str = "Queda poco espacio";

pub(super) fn low_space(space: &LibrarySpace) -> String {
    let minutes = space
        .estimated_minutes
        .map(|minutes| format!(" (≈ {minutes} min)"))
        .unwrap_or_default();
    format!(
        "{LOW_SPACE}: {} libres{minutes}.",
        bytes(space.available_bytes)
    )
}

pub(super) fn is_low_space(notice: &str) -> bool {
    notice.starts_with(LOW_SPACE)
}

/// As Explorer says it: units of 1024.
fn bytes(count: i64) -> String {
    const MIB: f64 = 1_048_576.0;
    let count = count as f64;
    if count >= 1_024.0 * MIB {
        format!("{:.1} GB", count / (1_024.0 * MIB))
    } else {
        format!("{:.0} MB", count / MIB)
    }
}

/// The file of the first screen.
fn screen(manifest: &SessionManifest) -> &str {
    manifest
        .tracks_of(TrackKind::Screen)
        .next()
        .map_or("screen.mp4", |track| track.relative_path.as_str())
}

/// What was saved, a line for each thing.
pub(super) fn summary(manifest: &SessionManifest, markers: u64) -> String {
    let screen = screen(manifest);
    let outputs = manifest.outputs.as_ref();
    let mut lines = Vec::new();
    match manifest.screen_audio.as_ref().map(|audio| audio.state) {
        Some(ScreenAudioState::Embedded) => {
            lines.push(format!("{screen}: pantalla + audio de la computadora."));
        }
        Some(ScreenAudioState::NotRequested) => lines.push(format!(
            "{screen}: sólo pantalla (audio de la computadora apagado)."
        )),
        _ => {}
    }
    if let Some(voice) = outputs.and_then(|outputs| outputs.voice.as_ref()) {
        lines.push(format!("{voice}: voz alineada al t=0 de {screen}."));
    }
    if let Some(count) = outputs.and_then(|outputs| outputs.event_count) {
        lines.push(format!("events.ndjson: {count} eventos de teclado/mouse."));
    }
    let screens = manifest.tracks_of(TrackKind::Screen).count();
    if screens > 1 {
        lines.push(format!("{screens} pantallas grabadas."));
    }
    lines.extend(manifest.warnings.iter().cloned());
    if lines.is_empty() {
        lines.push("Sesión guardada.".to_owned());
    }
    if markers > 0 {
        let plural = if markers == 1 { "" } else { "es" };
        lines.push(format!(
            "{}: {markers} marcador{plural}.",
            SceneEventLog::FILE_NAME
        ));
    }
    lines.join("\n")
}

/// The line of the notification: the length and the files.
pub(super) fn detail(manifest: &SessionManifest) -> String {
    let seconds = manifest.duration.map_or(0.0, |time| time.seconds()) as u64;
    let voice = manifest
        .outputs
        .as_ref()
        .and_then(|outputs| outputs.voice.as_ref())
        .map(|voice| format!(" + {voice}"))
        .unwrap_or_default();
    format!(
        "{}:{:02} · {}{voice}",
        seconds / 60,
        seconds % 60,
        screen(manifest)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn low_space_says_how_much_and_how_long() {
        let mut space = LibrarySpace {
            available_bytes: 1_610_612_736,
            estimated_minutes: Some(12),
        };
        assert_eq!(
            low_space(&space),
            "Queda poco espacio: 1.5 GB libres (≈ 12 min)."
        );
        space.available_bytes = 209_715_200;
        space.estimated_minutes = None;
        assert_eq!(low_space(&space), "Queda poco espacio: 200 MB libres.");
        assert!(is_low_space(&low_space(&space)));
    }
}
