//! The end of a session: every file closed, what is derived from them, and the last write of its manifest.

use super::ending::{Ending, settle};
use super::local_time::utc_offset;
use super::session::{Session, lock};
use super::{FinishedSession, Parts};
use crate::clock;
use crate::geometry::PixelRect;
use crate::remux::attach_sound;
use crate::video::WriterStats;
use crate::{Error, Result, code};
use stalker_events::{EventsSummary, write_highlights};
use stalker_session::{
    MANIFEST, SessionManifest, SessionOutputs, SessionStatus, Timestamp, TrackKind, complete,
    layout, recovery, save,
};
use stalker_voice::render_voice;
use std::path::{Path, PathBuf};
use std::thread::{ScopedJoinHandle, scope};
use std::time::Duration;

/// An antivirus or the indexer may hold a file that was just closed. They let go in tenths of a second.
const PATIENCE: [u64; 5] = [50, 100, 250, 500, 1_000];

/// Closes everything and leaves the session `completed`, or `interrupted` when it is not whole.
pub(super) fn close(
    session: &Session,
    mut parts: Parts,
    trim: Option<PixelRect>,
) -> Result<FinishedSession> {
    let end = session.end();
    // Until the last write.
    let _kept = (parts.awake.take(), parts.ahead.take());
    // First: no event may ask for another end, and the manifest has one writer.
    session.reporter.over();
    drop(parts.health.take());
    for source in session.sources() {
        source.seal(end);
    }
    let events = close_captures(session, parts, end, trim);

    {
        let mut manifest = lock(&session.manifest);
        manifest.status = SessionStatus::Finalizing;
        manifest.ended_at = Some(Timestamp::now());
        manifest.duration = Some(clock::media_time(session.epoch.session(end).max(0)));
    }
    let mut failure = session.reporter.failure().map(|error| error.message);
    if let Err(error) = patiently(|| session.save()) {
        failure.get_or_insert(error.message);
    }
    let movies = close_files(session, end);
    session.close_logs();

    let mut has_sound_inside = false;
    let mut lost = None;
    for (index, (movie, result)) in session.movies.iter().zip(movies).enumerate() {
        let stats = movie.writer.stats();
        for issue in issues_of(&stats) {
            session.reporter.issue(issue);
        }
        match result {
            Ok(_) if index == 0 => {
                has_sound_inside = stats.accepted > 0 && stats.audio_frames > 0;
                lost = lost_sound(&movie.track, &stats);
            }
            Ok(_) => {}
            Err(error) => {
                failure.get_or_insert(error.message);
            }
        }
    }
    if let Some(problem) = events.as_ref().and_then(|events| events.problem.as_ref()) {
        session.reporter.issue(problem.message.clone());
    }

    let mut manifest = session.manifest();
    // After a failure, often a full disk, a copy of the whole movie could make things worse.
    let is_whole = has_sound_inside && lost.is_none();
    let rebuilt = (failure.is_none() && !is_whole)
        .then(|| rebuild_sound(&session.folder, &manifest))
        .flatten();
    if let (Some(lost), false) = (lost, matches!(rebuilt, Some(Ok(())))) {
        session.reporter.issue(lost);
    }
    let failure = settle(
        &mut manifest,
        Ending {
            failure,
            issues: session.reporter.issues(),
            events,
            has_sound_inside,
            rebuilt: rebuilt.map(|done| done.map_err(|error| error.message)),
        },
    );
    let derived = derive(&session.folder, &mut manifest);
    finish(&session.folder, manifest, failure, &derived)
}

/// Stops the captures, and with them the threads that feed the files. The input log takes up to a second, so
/// it goes at the same time.
fn close_captures(
    session: &Session,
    parts: Parts,
    end: i64,
    trim: Option<PixelRect>,
) -> Option<EventsSummary> {
    let Parts {
        screens,
        system,
        microphone,
        input,
        clicks,
        ..
    } = parts;
    scope(|scope| {
        let input = input.map(|input| scope.spawn(move || input.stop(end, trim)));
        drop(screens);
        drop(system);
        drop(microphone);
        drop(clicks);
        match input?.join() {
            Ok(events) => Some(events),
            Err(_) => {
                session
                    .reporter
                    .issue("El registro de teclado y mouse no terminó de cerrarse.".to_owned());
                None
            }
        }
    })
}

/// Closes the movies and the sources at the same time: each one waits for its own encoder or disk.
fn close_files(session: &Session, end: i64) -> Vec<Result<WriterStats>> {
    scope(|scope| {
        let movies: Vec<_> = session
            .movies
            .iter()
            .map(|movie| scope.spawn(move || movie.writer.finish(end)))
            .collect();
        for source in session.sources() {
            scope.spawn(move || source.finish(end));
        }
        movies.into_iter().map(joined).collect()
    })
}

fn joined(movie: ScopedJoinHandle<'_, Result<WriterStats>>) -> Result<WriterStats> {
    movie.join().unwrap_or_else(|_| {
        Err(Error::new(
            code::WRITER,
            "El video no terminó de cerrarse. Lo ya escrito se conserva.",
        ))
    })
}

/// What only the movie knows of itself.
fn issues_of(stats: &WriterStats) -> Vec<String> {
    let mut issues = Vec::new();
    if let Some(error) = &stats.unpainted {
        issues.push(error.message.clone());
    }
    issues
}

fn lost_sound(track: &str, stats: &WriterStats) -> Option<String> {
    let seconds = stats.audio_lost as f64 / 48_000.0;
    (stats.audio_lost > 0).then(|| {
        format!(
            "El codificador se atrasó: al audio dentro de {track} le faltan {seconds:.1} s. \
             sources/system.wav lo tiene aparte."
        )
    })
}

/// Puts the sound of the computer in the main movie again, from its own file, as the Mac does. `None` when there is
/// nothing to put. The movie only changes once the new one is whole.
fn rebuild_sound(folder: &Path, manifest: &SessionManifest) -> Option<Result<()>> {
    let path = |kind| {
        let track = manifest.tracks_of(kind).next()?;
        (track.accepted_samples > 0).then(|| folder.join(&track.relative_path))
    };
    let (screen, sound) = (path(TrackKind::Screen)?, path(TrackKind::SystemAudio)?);
    let temporary = folder.join(".screen-mux.mp4");
    let _ = std::fs::remove_file(&temporary);
    let done = attach_sound(&screen, &sound, &temporary).and_then(|()| {
        patiently(|| {
            std::fs::rename(&temporary, &screen).map_err(|error| {
                let message = format!("No se pudo sustituir screen.mp4: {error}.");
                Error::new(stalker_session::code::STORAGE, message)
            })
        })
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    Some(done)
}

/// Makes what comes from the files of the capture. Each of these can be made again, so none stops the session:
/// what failed is a warning, and it is also the answer.
pub(super) fn derive(folder: &Path, manifest: &mut SessionManifest) -> Vec<String> {
    let mut problems = Vec::new();
    let mut outputs = manifest.outputs.take().unwrap_or_default();
    derive_voice(folder, manifest, &mut outputs, &mut problems);
    derive_highlights(folder, manifest, &mut outputs, &mut problems);
    manifest.outputs = Some(outputs);
    manifest.warnings.extend(problems.iter().cloned());
    problems
}

fn derive_voice(
    folder: &Path,
    manifest: &SessionManifest,
    outputs: &mut SessionOutputs,
    problems: &mut Vec<String>,
) {
    let has_voice = manifest
        .tracks_of(TrackKind::Microphone)
        .any(|track| track.accepted_samples > 0);
    if !has_voice {
        return;
    }
    match render_voice(folder, manifest, &folder.join(layout::VOICE_WAV)) {
        Ok(rendering) => {
            outputs.voice = Some(layout::VOICE_WAV.to_owned());
            outputs.voice_rendering = Some(rendering);
        }
        Err(error) => problems.push(format!(
            "No se generó el archivo de voz; las fuentes de sources/ siguen intactas. {}",
            error.message
        )),
    }
}

fn derive_highlights(
    folder: &Path,
    manifest: &SessionManifest,
    outputs: &mut SessionOutputs,
    problems: &mut Vec<String>,
) {
    let Some(events) = &outputs.events else {
        return;
    };
    let output = folder.join(layout::HIGHLIGHTS);
    match write_highlights(&folder.join(events), &output, manifest.duration) {
        Ok(derived) => {
            outputs.highlights = Some(layout::HIGHLIGHTS.to_owned());
            if derived.skipped_lines > 0 {
                problems.push(format!(
                    "events.ndjson tenía {} líneas ilegibles; se ignoraron.",
                    derived.skipped_lines
                ));
            }
        }
        Err(error) => problems.push(format!("No se generó highlights.json: {}", error.message)),
    }
}

/// The last write. A whole session gets its final name and `completed`; the rest keep the name they have, with
/// why. Whatever happens, what was recorded stays.
fn finish(
    folder: &Path,
    mut manifest: SessionManifest,
    failure: Option<String>,
    derived: &[String],
) -> Result<FinishedSession> {
    let failure = match failure {
        Some(failure) => failure,
        None => match complete_patiently(folder, &manifest) {
            Ok(done) => {
                return Ok(FinishedSession {
                    problem: (!derived.is_empty()).then(|| derived.join(" ")),
                    ..done
                });
            }
            Err(error) => error.message,
        },
    };
    let folder = located(folder, &manifest);
    if !folder.is_dir() {
        return Err(Error::new(
            stalker_session::code::STORAGE,
            format!("La carpeta de la sesión ya no está: {failure}"),
        ));
    }
    manifest.status = SessionStatus::Interrupted;
    manifest.failure = Some(failure.clone());
    let mut problem = failure;
    // An invalid one is written too: it says more to whoever recovers it than the one from before.
    let written = manifest
        .validate()
        .and(patiently(|| save(&folder, &manifest)));
    if let Err(error) = written {
        problem = format!("{problem} {}", error.message);
    }
    Ok(FinishedSession {
        folder,
        manifest,
        problem: Some(problem),
    })
}

fn complete_patiently(folder: &Path, manifest: &SessionManifest) -> Result<FinishedSession> {
    let offset = utc_offset(manifest.created_at);
    // An attempt may leave the folder with its new name and without the last write.
    let done = patiently(|| complete(&located(folder, manifest), manifest, offset))?;
    Ok(FinishedSession {
        folder: done.path,
        manifest: done.manifest,
        problem: None,
    })
}

/// Where the session is now.
fn located(folder: &Path, manifest: &SessionManifest) -> PathBuf {
    if folder.is_dir() {
        return folder.to_owned();
    }
    let is_it = |bundle: &PathBuf| {
        std::fs::read(bundle.join(MANIFEST))
            .ok()
            .and_then(|bytes| SessionManifest::from_json(&bytes).ok())
            .is_some_and(|found| found.session_id == manifest.session_id)
    };
    folder
        .parent()
        .and_then(|library| recovery::unfinished(library).ok())
        .and_then(|sessions| sessions.into_iter().find(is_it))
        .unwrap_or_else(|| folder.to_owned())
}

/// Tries again what the disk refused. Any other error is an answer.
fn patiently<T>(mut work: impl FnMut() -> Result<T>) -> Result<T> {
    for wait in PATIENCE {
        match work() {
            Err(error) if error.code == stalker_session::code::STORAGE => {
                std::thread::sleep(Duration::from_millis(wait));
            }
            other => return other,
        }
    }
    work()
}

#[cfg(test)]
#[path = "close_tests.rs"]
mod tests;
