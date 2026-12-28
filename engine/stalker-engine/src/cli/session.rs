//! The orders that read a session. None changes it.

use super::arguments::Recovery;
use serde::Serialize;
use stalker_capture::media_info::{StreamInfo, describe};
use stalker_capture::remux::remux;
use stalker_events::write_highlights;
use stalker_session::{
    Error, MANIFEST, MediaTime, Result, SessionManifest, TrackKind, TrackManifest, code, layout,
    recovery,
};
use stalker_voice::{WavReader, render_voice};
use std::fmt::Write;
use std::path::{Path, PathBuf};

/// What to print.
pub(super) fn run(session: &Path, what: &Recovery) -> Result<String> {
    let manifest = read(session)?;
    match what {
        Recovery::Info => Ok(info(&manifest)),
        Recovery::Inspect => Ok(info(&manifest) + &inspect(session, &manifest)?),
        Recovery::Backup(output) => backup(session, &manifest, output),
        Recovery::Voice(output) => voice(session, manifest, output),
        Recovery::Highlights(output) => highlights(session, &manifest, output),
    }
}

fn read(session: &Path) -> Result<SessionManifest> {
    let path = session.join(MANIFEST);
    let bytes = std::fs::read(&path)
        .map_err(|error| failed(format!("No se pudo leer {}: {error}", path.display())))?;
    let manifest = SessionManifest::from_json(&bytes)?;
    manifest.validate()?;
    Ok(manifest)
}

fn failed(message: impl Into<String>) -> Error {
    Error::new(code::STORAGE, message)
}

/// The tracks of a kind that have a file.
fn recorded(manifest: &SessionManifest, kind: TrackKind) -> impl Iterator<Item = &TrackManifest> {
    manifest
        .tracks_of(kind)
        .filter(|track| track.accepted_samples > 0)
}

/// Checks the format that the name asks for, and that the file can be created.
fn new_output(path: &Path, extension: &str) -> Result<PathBuf> {
    let has_it = path
        .extension()
        .is_some_and(|found| found.eq_ignore_ascii_case(extension));
    if !has_it {
        return Err(failed(format!(
            "En Windows la salida debe terminar en .{extension}."
        )));
    }
    recovery::new_output(path)
}

/// The sound of the computer is already inside the movie: this only leaves it as a common MP4, which every
/// editor opens. It also works on one that was cut before it was closed.
fn backup(session: &Path, manifest: &SessionManifest, output: &Path) -> Result<String> {
    let output = new_output(output, "mp4")?;
    let screen = manifest
        .tracks_of(TrackKind::Screen)
        .next()
        .filter(|track| track.accepted_samples > 0);
    let has_system = recorded(manifest, TrackKind::SystemAudio).next().is_some();
    let Some(screen) = screen.filter(|_| has_system) else {
        return Err(failed(
            "La sesión no tiene pantalla y audio de la computadora válidos. El micrófono no se usa como \
             sustituto.",
        ));
    };
    remux(
        &recovery::contained(session, &screen.relative_path)?,
        &output,
    )?;
    Ok(format!("Respaldo guardado: {}\n", output.display()))
}

fn voice(session: &Path, mut manifest: SessionManifest, output: &Path) -> Result<String> {
    let output = new_output(output, "wav")?;
    let mut last: Option<MediaTime> = None;
    let mut has_voice = false;
    for track in recorded(&manifest, TrackKind::Microphone) {
        has_voice = true;
        recovery::contained(session, &track.relative_path)?;
        last = [last, track.last_end_pts]
            .into_iter()
            .flatten()
            .max_by(|a, b| a.seconds().total_cmp(&b.seconds()));
    }
    if !has_voice {
        return Err(failed("La sesión no tiene audio de micrófono."));
    }
    // A session that was cut has no duration.
    manifest.duration = manifest.duration.or(last);
    let rendering = render_voice(session, &manifest, &output)?;
    let speech = rendering
        .measured_speech_db
        .map(|db| format!(" · habla a {:.1} dBFS antes de ganancia", db.0))
        .unwrap_or_default();
    Ok(format!(
        "Voz guardada: {} · {} canal(es) · ganancia {:+.1} dB{speech}\n",
        output.display(),
        rendering.channels,
        rendering.applied_gain_db.0
    ))
}

fn highlights(session: &Path, manifest: &SessionManifest, output: &Path) -> Result<String> {
    let output = recovery::new_output(output)?;
    let events = manifest
        .outputs
        .as_ref()
        .and_then(|outputs| outputs.events.as_deref())
        .unwrap_or(layout::EVENTS);
    let events = recovery::contained(session, events)?;
    let derived = write_highlights(&events, &output, manifest.duration)?;
    Ok(format!(
        "Highlights guardados: {} ({} eventos, {} líneas ilegibles)\n",
        output.display(),
        derived.events,
        derived.skipped_lines
    ))
}

/// A value of the manifest as its JSON says it.
fn word(value: &impl Serialize) -> String {
    serde_json::to_value(value)
        .ok()
        .and_then(|value| value.as_str().map(str::to_owned))
        .unwrap_or_default()
}

/// Writing to a `String` does not fail.
macro_rules! say {
    ($text:expr, $($part:tt)*) => {{
        let _ = writeln!($text, $($part)*);
    }};
}

fn info(manifest: &SessionManifest) -> String {
    let mut text = String::new();
    say!(
        text,
        "Sesión {} · v{} · {} · {:.2} s",
        manifest.session_id,
        manifest.schema_version,
        word(&manifest.status),
        manifest.duration.map_or(0.0, |time| time.seconds())
    );
    let origin = if manifest.uses_session_origin() {
        "t=0 de cada archivo = epoch de la sesión"
    } else {
        "por archivo (firstPTS)"
    };
    say!(text, "Origen: {origin}");
    if let Some(project) = &manifest.project {
        say!(text, "Proyecto: {} · {}", project.country, project.name);
    }
    for track in &manifest.tracks {
        let rate = track
            .sample_rate
            .map(|rate| format!(" · {} Hz × {}", rate.0 as i64, track.channels.unwrap_or(0)))
            .unwrap_or_default();
        let issue = track
            .issue
            .as_ref()
            .map(|issue| format!(" · ⚠︎ {issue}"))
            .unwrap_or_default();
        say!(
            text,
            "  {}: {} · {} muestras{rate}{issue}",
            track.id,
            track.relative_path,
            track.accepted_samples
        );
    }
    if let Some(audio) = &manifest.screen_audio {
        let movie = manifest
            .tracks_of(TrackKind::Screen)
            .next()
            .map_or("", |track| track.relative_path.as_str());
        let method = audio
            .method
            .as_ref()
            .map(|method| format!(" ({})", word(method)))
            .unwrap_or_default();
        say!(text, "Audio en {movie}: {}{method}", word(&audio.state));
    }
    if let Some(outputs) = &manifest.outputs {
        let name = |name: &Option<String>| name.clone().unwrap_or_else(|| "—".to_owned());
        say!(
            text,
            "Derivados: voz={} eventos={} highlights={}",
            name(&outputs.voice),
            name(&outputs.events),
            name(&outputs.highlights)
        );
    }
    for warning in &manifest.warnings {
        say!(text, "Aviso: {warning}");
    }
    if let Some(failure) = &manifest.failure {
        say!(text, "Fallo: {failure}");
    }
    text
}

/// What the files really have, whatever the manifest says.
fn inspect(session: &Path, manifest: &SessionManifest) -> Result<String> {
    let mut text = String::new();
    let tracks = manifest
        .tracks
        .iter()
        .filter(|track| track.accepted_samples > 0)
        .map(|track| track.relative_path.as_str());
    let voice = manifest
        .outputs
        .as_ref()
        .and_then(|outputs| outputs.voice.as_deref());
    for name in tracks.chain(voice) {
        let path = recovery::contained(session, name)?;
        let bytes = std::fs::metadata(&path)
            .map_err(|error| failed(format!("No se pudo leer {name}: {error}")))?
            .len();
        let extension = path
            .extension()
            .map(|extension| extension.to_string_lossy().into_owned())
            .unwrap_or_default();
        let (duration, streams) = if extension.eq_ignore_ascii_case("wav") {
            wave(&path)?
        } else {
            let found = describe(&path)?;
            (found.duration_s.unwrap_or(0.0), found.streams)
        };
        let mbps = if duration > 0.0 {
            bytes as f64 * 8.0 / duration / 1_000_000.0
        } else {
            0.0
        };
        say!(
            text,
            "{name}: {bytes} bytes · {duration:.3} s · {mbps:.3} Mbps · {extension}"
        );
        for stream in &streams {
            say!(text, "  {}", stream_line(stream));
        }
    }
    Ok(text)
}

/// The sources are read here: they may be RF64, or have a header from before the end.
fn wave(path: &Path) -> Result<(f64, Vec<StreamInfo>)> {
    let reader = WavReader::open(path)?;
    let format = reader.format();
    let stream = StreamInfo::Audio {
        codec: "lpcm".to_owned(),
        sample_rate: format.sample_rate,
        channels: u32::from(format.channels),
        bits_per_sample: format.sample.bytes() as u32 * 8,
    };
    let duration = reader.frames() as f64 / f64::from(format.sample_rate);
    Ok((duration, vec![stream]))
}

fn stream_line(stream: &StreamInfo) -> String {
    match stream {
        StreamInfo::Video {
            codec,
            width,
            height,
        } => format!("video {codec} · {width} × {height}"),
        StreamInfo::Audio {
            codec,
            sample_rate,
            channels,
            bits_per_sample,
        } => format!(
            "audio {codec} · {sample_rate} Hz × {channels} · bits/sample {bits_per_sample} (0 = consultar codec)"
        ),
    }
}
