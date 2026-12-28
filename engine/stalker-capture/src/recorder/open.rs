//! The start of a session. What may take long, or ask the person, goes before the epoch.

use super::feeds::{MicrophoneFeed, NoteSlot, ScreenFeed, SystemFeed};
use super::health::{Health, TO_START, require_space};
use super::local_time::{utc_offset, wall_clock, zone};
use super::power::{Ahead, Awake, SuspendWatch};
use super::reporter::{Gate, Reporter};
use super::session::{Logs, Movie, Session};
use super::{OnEvent, Parts, RecordedScreen, Recorder, RecorderOptions, close};
use crate::audio::devices::{AudioInputs, InputChoice};
use crate::audio::microphone::MicrophoneCapture;
use crate::audio::permission::{self, MicrophoneAccess};
use crate::audio::source::{SourceOptions, SourceWriter};
use crate::audio::system::{SystemCapture, SystemOptions};
use crate::clicks::{ClickView, ClickWatch};
use crate::clock::{self, Epoch};
use crate::d3d::Device;
use crate::input::{InputCapture, InputOptions, input_screen};
use crate::screen::{ScreenCapture, ScreenOptions, ask_for_no_border};
use crate::sources::{CaptureTarget, Display, Sources};
use crate::video::{ScreenWriter, WriterOptions};
use crate::{Error, Result};
use stalker_scene::{MidiSessionLog, SceneEventLog};
use stalker_session::{
    Platform, Producer, RecordingPreset, SessionManifest, SessionStatus, TrackKind, create, layout,
};
use std::path::Path;
use std::sync::{Arc, Mutex, OnceLock};

/// What the captures need, already decided.
struct Plan {
    options: RecorderOptions,
    targets: Vec<CaptureTarget>,
    displays: Vec<Display>,
    device: Device,
}

pub(super) fn open(options: RecorderOptions, on_event: OnEvent) -> Result<Recorder> {
    let preset = &options.preset;
    preset.can_record(Platform::Windows)?;
    if let Some(project) = &options.project {
        project.validate()?;
    }
    let sources = Sources::for_preset(preset);
    let resolution = sources.resolve(preset, false)?;
    if preset.microphone_enabled {
        check_microphone(preset)?;
    }
    require_space(&options.library, TO_START)?;
    // It may wait for the person.
    ask_for_no_border();
    let ahead = Ahead::start();
    let device = Device::new()?;

    let screens: Vec<_> = resolution
        .screens
        .iter()
        .map(|target| target.screen.clone())
        .collect();
    let mut manifest = SessionManifest::for_capture(
        preset.clone(),
        &screens,
        &resolution.label,
        &Producer::windows(&options.app_version),
    )?;
    manifest.session_id = options.session_id.clone();
    manifest.project.clone_from(&options.project);
    manifest.capture_time_zone = zone();
    let offset = utc_offset(manifest.created_at);
    let folder = create(&options.library, &manifest, offset)?;

    let plan = Plan {
        options,
        targets: resolution.screens,
        displays: sources.displays,
        device,
    };
    let reporter = Arc::new(Reporter::new(on_event));
    match prepare(&plan, manifest, &folder, &reporter) {
        Ok((session, clicks)) => record(plan, session, clicks, ahead),
        Err(error) => {
            remove(&folder);
            Err(error)
        }
    }
}

fn check_microphone(preset: &RecordingPreset) -> Result<()> {
    if permission::microphone_access() == MicrophoneAccess::Blocked {
        return Err(permission::blocked());
    }
    AudioInputs::current()?
        .for_recording(preset.microphone_device_id.as_deref())
        .map(|_| ())
}

/// The clicks to draw: who sees them, and one view for each screen.
type Clicks = (Option<ClickWatch>, Vec<Option<ClickView>>);

/// Makes the files, and fixes the epoch once they are ready. After an error every file is closed.
fn prepare(
    plan: &Plan,
    mut manifest: SessionManifest,
    folder: &Path,
    reporter: &Arc<Reporter>,
) -> Result<(Arc<Session>, Clicks)> {
    let preset = &plan.options.preset;
    let watch = watch_clicks(preset, reporter);
    let views: Vec<_> = plan
        .targets
        .iter()
        .map(|target| watch.as_ref().map(|watch| watch.view(target)))
        .collect();
    let movies = create_movies(plan, folder, &views, reporter)?;
    let begun = begin(plan, &mut manifest, folder, &movies, reporter);
    let (epoch, system, microphone) = match begun {
        Ok(begun) => begun,
        Err(error) => {
            discard(&movies);
            return Err(error);
        }
    };
    let session = Session {
        folder: folder.to_owned(),
        epoch,
        manifest: Mutex::new(manifest),
        movies,
        system,
        microphone,
        note: Arc::new(NoteSlot::default()),
        logs: Mutex::new(Some(Logs {
            scene: SceneEventLog::new(folder),
            midi: MidiSessionLog::new(folder),
        })),
        reporter: Arc::clone(reporter),
        gate: Arc::new(Gate::new()),
    };
    Ok((Arc::new(session), (watch, views)))
}

/// Without the hook the picture has no circles, and that is all.
fn watch_clicks(preset: &RecordingPreset, reporter: &Reporter) -> Option<ClickWatch> {
    if !preset.shows_mouse_clicks {
        return None;
    }
    ClickWatch::start()
        .inspect_err(|error| {
            reporter.issue(format!(
                "Los clics no se verán en el video: {}",
                error.message
            ));
        })
        .ok()
}

fn create_movies(
    plan: &Plan,
    folder: &Path,
    views: &[Option<ClickView>],
    reporter: &Arc<Reporter>,
) -> Result<Vec<Movie>> {
    let preset = &plan.options.preset;
    let mut movies: Vec<Movie> = Vec::new();
    for (index, (target, clicks)) in plan.targets.iter().zip(views).enumerate() {
        let track = layout::track_id(TrackKind::Screen, index + 1);
        let has_audio = index == 0 && preset.system_audio_enabled;
        let path = folder.join(format!("{track}.mp4"));
        let failed = Arc::clone(reporter);
        let writer = ScreenWriter::create_showing(
            &plan.device,
            &WriterOptions::new(&path, preset, target, has_audio),
            clicks.clone(),
            move |error| failed.fail(error),
        );
        match writer {
            Ok(writer) => movies.push(Movie {
                track,
                writer: Arc::new(writer),
            }),
            Err(error) => {
                discard(&movies);
                return Err(error);
            }
        }
    }
    Ok(movies)
}

type Source = Option<Arc<SourceWriter>>;

/// From here on time counts.
fn begin(
    plan: &Plan,
    manifest: &mut SessionManifest,
    folder: &Path,
    movies: &[Movie],
    reporter: &Arc<Reporter>,
) -> Result<(Epoch, Source, Source)> {
    let preset = &plan.options.preset;
    let epoch = Epoch::now();
    manifest.epoch_wall_clock = Some(wall_clock());
    manifest.epoch = Some(epoch.media_time());
    manifest.status = SessionStatus::Recording;
    for movie in movies {
        movie.writer.begin(epoch);
    }
    let source = |is_on: bool, kind| -> Result<Source> {
        if !is_on {
            return Ok(None);
        }
        let reporter = Arc::clone(reporter);
        let options = SourceOptions::new(kind, folder, epoch, preset);
        let writer = SourceWriter::create(options, move |issue| reporter.issue(issue))?;
        Ok(Some(Arc::new(writer)))
    };
    let system = source(preset.system_audio_enabled, TrackKind::SystemAudio)?;
    let microphone = source(preset.microphone_enabled, TrackKind::Microphone)?;
    stalker_session::save(folder, manifest)?;
    Ok((epoch, system, microphone))
}

fn record(
    plan: Plan,
    session: Arc<Session>,
    clicks: Clicks,
    ahead: Option<Ahead>,
) -> Result<Recorder> {
    let mut parts = Parts {
        ahead,
        ..Parts::default()
    };
    let started =
        start(&plan, &session, clicks, &mut parts).and_then(|()| session.reporter.began());
    if let Err(error) = started {
        give_up(&session, parts, &error);
        return Err(error);
    }
    let (session_id, created_at) = {
        let manifest = super::session::lock(&session.manifest);
        (manifest.session_id.clone(), manifest.created_at)
    };
    let preset = plan.options.preset;
    let first = &plan.targets[0];
    let geometry = &first.screen.geometry;
    Ok(Recorder {
        session_id,
        created_at,
        screen: RecordedScreen {
            display_id: geometry.display_uuid.clone(),
            bounds: first.bounds,
            scale: geometry.point_pixel_scale.0,
        },
        captures: preset.signal_captures(),
        voice: preset.voice,
        parts: Mutex::new(parts),
        finished: Mutex::new(None),
        session,
    })
}

/// Starts what records, the screens first. What already runs is in `parts` when something fails.
fn start(
    plan: &Plan,
    session: &Arc<Session>,
    (watch, views): Clicks,
    parts: &mut Parts,
) -> Result<()> {
    let preset = &plan.options.preset;
    parts.awake = Awake::start();
    parts.clicks = watch;
    let tracker = Arc::new(OnceLock::new());
    for ((movie, target), clicks) in session.movies.iter().zip(&plan.targets).zip(views) {
        let feed = ScreenFeed {
            track: movie.track.clone(),
            writer: Arc::clone(&movie.writer),
            reporter: Arc::clone(&session.reporter),
            gate: Arc::clone(&session.gate),
            clicks,
            tracker: Arc::clone(&tracker),
            is_window: target.screen.geometry.display_uuid.is_none(),
        };
        let options = ScreenOptions::from(preset);
        let capture = ScreenCapture::start(&plan.device, target, options, Arc::new(feed))?;
        parts.screens.push(capture);
    }
    if let (Some(source), Some(movie)) = (&session.system, session.movies.first()) {
        let feed = SystemFeed {
            source: Arc::clone(source),
            movie: Arc::clone(&movie.writer),
            epoch: session.epoch,
            reporter: Arc::clone(&session.reporter),
            gate: Arc::clone(&session.gate),
        };
        let capture = SystemCapture::start(SystemOptions::from(preset), Arc::new(feed))?;
        parts.system = Some(capture);
    }
    if let Some(source) = &session.microphone {
        let feed = MicrophoneFeed {
            source: Arc::clone(source),
            note: Arc::clone(&session.note),
            reporter: Arc::clone(&session.reporter),
        };
        let choice = InputChoice::from(preset.microphone_device_id.as_deref());
        parts.microphone = Some(MicrophoneCapture::start(choice, Arc::new(feed))?);
    }
    parts.input = start_input(plan, session);
    if let Some(input) = &parts.input {
        let _ = tracker.set(input.tracker());
    }
    let sleeping = Arc::downgrade(session);
    parts._suspend = SuspendWatch::start(move || {
        if let Some(session) = sleeping.upgrade() {
            session.suspended(clock::now());
        }
    });
    parts.health = Some(Health::start(Arc::clone(session))?);
    Ok(())
}

/// The log of keyboard and mouse. A session is worth recording without it.
fn start_input(plan: &Plan, session: &Session) -> Option<InputCapture> {
    let session_id = super::session::lock(&session.manifest).session_id.clone();
    let screens = session
        .movies
        .iter()
        .zip(&plan.targets)
        .map(|(movie, target)| input_screen(&movie.track, target))
        .collect();
    let input = InputCapture::start(InputOptions {
        session: &session.folder,
        session_id,
        settings: plan.options.preset.input.clone(),
        epoch: session.epoch,
        displays: plan.displays.clone(),
        screens,
        own_hotkeys: plan.options.own_hotkeys.clone(),
    });
    input.unwrap_or_else(|error| {
        session.reporter.issue(error.message);
        None
    })
}

/// Closes a session that did not get to start. What it recorded meanwhile stays, as on the Mac; without
/// anything, neither does its folder.
fn give_up(session: &Session, mut parts: Parts, error: &Error) {
    session.reporter.fail(error.clone());
    if session.has_media() {
        let _ = close::close(session, parts, None);
        return;
    }
    let end = session.end();
    session.reporter.over();
    drop(parts.health.take());
    drop(parts);
    discard(&session.movies);
    for source in session.sources() {
        source.finish(end);
    }
    session.close_logs();
    remove(&session.folder);
}

fn discard(movies: &[Movie]) {
    for movie in movies {
        movie.writer.discard();
    }
}

/// Removes the folder that this start created, which has nothing recorded.
fn remove(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}
