//! The thread of a recording: it counts down, opens the capture, waits for the end and closes the session.

use crate::app::Engine;
use crate::devices::Session;
use crate::lock;
use crate::os::Awake;
use crate::signal::wall_clock;
use crate::state::{LastSession, Phase, State};
use crate::summary::SessionSummary;
use devyat_capture::clock;
use devyat_capture::recorder::{FinishedSession, OnEvent, RecorderEvent, RecorderOptions};
use devyat_session::{Error, RecentSession, Result, SessionProject, SessionStatus, Uuid, code};
use devyat_suite::sounds::SoundMoment;
use serde_json::json;
use std::path::Path;
use std::sync::Arc;

const INCOMPLETE_PROJECT: &str = "El proyecto necesita país; la sesión se guarda sin proyecto.";
const NO_PROJECT: &str =
    "El proyecto necesita país; la sesión se guardó sin proyecto. Puedes ponérselo después.";

impl Engine {
    /// The whole life of a recording, from the phase that [`Engine::start_recording`] left.
    pub(super) fn run_recording(self: Arc<Self>, attempt: u64, seconds: i64, has_sounded: bool) {
        let _reset = ResetOnPanic(&self);
        if seconds > 0 {
            if !self.count_down(attempt, seconds) {
                return;
            }
        } else if has_sounded {
            std::thread::sleep(self.timing.start_sound);
        }
        let _awake = Awake::new();
        let session = match self.open_session(attempt) {
            Ok(session) => session,
            Err(error) => return self.fail_to_start(&error),
        };
        for follower in self.followers() {
            follower.started(&self, &session);
        }
        self.watch(&session);
        self.close_session(&session);
        for follower in self.followers() {
            follower.ended(&self);
        }
    }

    /// `false` when it was cancelled. Otherwise it leaves the phase in `preparing`.
    fn count_down(&self, attempt: u64, seconds: i64) -> bool {
        let is_counting = |state: &State| state.recording.is(attempt, Phase::Countdown);
        for remaining in (1..=seconds).rev() {
            let shown = self.shared.try_update(|state| {
                is_counting(state).then(|| state.recording.countdown = remaining)
            });
            if shown.is_none() || !self.shared.wait_while(self.timing.second, is_counting) {
                return false;
            }
        }
        self.shared
            .try_update(|state| {
                is_counting(state).then(|| {
                    state.recording.countdown = 0;
                    state.recording.phase = Phase::Preparing;
                })
            })
            .is_some()
    }

    /// Starts the capture with what is chosen now, and leaves the phase in `recording`.
    fn open_session(self: &Arc<Self>, attempt: u64) -> Result<Arc<dyn Session>> {
        // It has the microphone, and a test may be sounding.
        self.close_monitor();
        let (preset, project, output, session_id) = self.shared.update(|state| {
            state.error = None;
            state.notice = None;
            let project = state.take_project();
            state.recording.project = project.clone();
            (
                state.recording.preset.clone(),
                project,
                state.library.output_directory.clone(),
                state.recording.pending_id.clone(),
            )
        });
        let preset = preset.ok_or_else(|| {
            Error::new(
                code::INVALID_PRESET,
                "No hay un preset elegido para grabar.",
            )
        })?;
        // A library that cannot be saved would lose where this session is.
        self.save_timer.cancel();
        self.try_save()?;
        let library = Path::new(&output);
        std::fs::create_dir_all(library).map_err(|error| {
            Error::new(
                code::STORAGE,
                format!("No se pudo crear la carpeta de las sesiones: {error}."),
            )
        })?;
        let options = RecorderOptions {
            preset,
            library: library.to_path_buf(),
            session_id: session_id.map_or_else(Uuid::random, Ok)?,
            project,
            app_version: self.app_version.clone(),
            own_hotkeys: lock(&self.own_hotkeys).clone(),
        };
        let engine = Arc::downgrade(self);
        let on_event: OnEvent = Arc::new(move |event| {
            if let Some(engine) = engine.upgrade() {
                engine.hear(attempt, event);
            }
        });
        let session = self.capture.start(options, on_event)?;
        self.show_session(&session);
        Ok(session)
    }

    /// The recorder calls it from its own threads: it only writes the state down. A failure wakes the thread of the
    /// recording, also if it came before the start returned.
    fn hear(&self, attempt: u64, event: RecorderEvent) {
        self.shared.try_update(|state| {
            let recording = &mut state.recording;
            if recording.attempt != attempt || recording.phase == Phase::Idle {
                return None;
            }
            match event {
                RecorderEvent::MicrophoneReceived => recording.microphone_received = true,
                RecorderEvent::SystemAudioReceived => recording.system_audio_received = true,
                RecorderEvent::Issue(issue) => recording.add_issue(issue),
                RecorderEvent::Failed(error) => {
                    recording.failure.get_or_insert(error.message);
                }
            }
            Some(())
        });
    }

    fn show_session(&self, session: &Arc<dyn Session>) {
        let folder = session.folder();
        let (session_id, epoch) = (session.session_id(), session.epoch());
        let started = wall_clock(epoch);
        let (screen, captures, issues) = (session.screen(), session.captures(), session.issues());
        *lock(&self.session) = Some(Arc::clone(session));
        self.change_library(|state| {
            state.library.last_session_path = Some(folder.to_string_lossy().into_owned());
            state.last_session = Some(LastSession {
                path: folder.clone(),
                is_completed: false,
                project: state.recording.project.clone(),
                can_retitle: false,
                summary: None,
            });
            let recording = &mut state.recording;
            recording.phase = Phase::Recording;
            recording.session_id = Some(session_id);
            recording.session_path = Some(folder);
            recording.epoch = Some(epoch);
            recording.started = Some(started);
            recording.screen = Some(screen);
            recording.captures = captures;
            for issue in issues {
                recording.add_issue(issue);
            }
        });
        self.publish_signal();
    }

    /// Returns when someone stops it, the capture fails or the engine closes.
    fn watch(&self, session: &Arc<dyn Session>) {
        let epoch = session.epoch();
        while self.shared.wait_while(self.timing.second, |state| {
            state.recording.phase == Phase::Recording
                && state.recording.failure.is_none()
                && !state.is_closing
        }) {
            let issues = session.issues();
            self.shared.update(|state| {
                state.recording.elapsed_s = epoch.micros(clock::now()).max(0) as f64 / 1e6;
                for issue in issues {
                    state.recording.add_issue(issue);
                }
            });
        }
    }

    fn close_session(self: &Arc<Self>, session: &Arc<dyn Session>) {
        // It ends when it was asked to, however long the followers take.
        session.seal();
        for follower in self.followers() {
            follower.ending(self, session);
        }
        let (trim, project, is_incomplete) = self.shared.update(|state| {
            state.recording.phase = Phase::Stopping;
            let (project, is_incomplete) = state.close_project();
            (state.recording.trim, project, is_incomplete)
        });
        // From here on nothing is written to its scene.
        *lock(&self.session) = None;
        self.publish_signal();
        if let Err(error) = session.set_project(project) {
            self.shared
                .update(|state| state.recording.add_issue(error.message));
        }
        let ending = match session.stop(trim) {
            Ok(finished) => Some(self.keep(finished)),
            Err(error) => {
                let problem = format!(
                    "No se pudo finalizar la sesión. Se conservaron los archivos parciales. {}",
                    error.message
                );
                self.shared.update(|state| state.error = Some(problem));
                None
            }
        };
        let has_failed = ending.as_ref().is_none_or(|ending| ending.has_failed);
        if is_incomplete {
            self.shared.update(|state| {
                let notice = state.notice.get_or_insert_default();
                if !notice.is_empty() {
                    notice.push('\n');
                }
                notice.push_str(NO_PROJECT);
            });
        }
        // Everything on disk is done before the phase says it is over: the engine may be waiting for it to close.
        self.save_timer.cancel();
        self.save();
        self.refresh_recovery();
        self.measure_space();
        self.shared.update(|state| {
            state.recording = state.recording.ended();
            if let Some(ending) = ending {
                state.emit(
                    "saved",
                    json!({
                        "path": ending.path,
                        "failed": ending.has_failed,
                        "detail": ending.detail,
                        "reveal": state.library.reveal_after_recording,
                    }),
                );
            }
        });
        self.publish_signal();
        // With the capture closed and the signal at rest: the end never lands in the video. Nor in a note that goes
        // on: its microphone would hear it.
        if !self.is_taking_note() {
            self.shared
                .update(|state| state.sound(SoundMoment::saved(has_failed)));
        }
        self.restart_monitor();
    }

    /// Writes down a session that closed: where it is, what it has and what went wrong.
    fn keep(&self, finished: FinishedSession) -> Ending {
        let FinishedSession {
            folder,
            manifest,
            problem,
        } = finished;
        if let Some(recent) = RecentSession::new(&manifest, &folder) {
            self.publish_library(Some(recent));
        }
        let path = folder.to_string_lossy().into_owned();
        let is_completed = manifest.status == SessionStatus::Completed;
        let can_retitle = is_completed && self.can_retitle();
        self.shared.update(|state| {
            // What a whole session could not derive is one of its warnings, and the summary has them.
            let failure = manifest
                .failure
                .clone()
                .or(problem.filter(|_| !is_completed))
                .or_else(|| state.recording.failure.clone());
            let mut summary = SessionSummary::new(&manifest, state.recording.markers);
            summary.failure.clone_from(&failure);
            let detail = failure.clone().unwrap_or_else(|| summary.line());
            state.library.last_session_path = Some(path.clone());
            state.is_unsaved = true;
            state.last_session = Some(LastSession {
                path: folder,
                is_completed,
                project: manifest.project.clone(),
                can_retitle,
                summary: Some(summary),
            });
            state.error = failure.clone();
            Ending {
                path,
                has_failed: failure.is_some(),
                detail,
            }
        })
    }

    fn fail_to_start(&self, error: &Error) {
        self.refresh_recovery();
        self.shared.update(|state| {
            state.recording = state.recording.ended();
            state.fail(&error.code, error.message.clone());
        });
        self.publish_signal();
        self.restart_monitor();
    }
}

struct Ending {
    path: String,
    has_failed: bool,
    detail: String,
}

impl State {
    /// The project for the session that starts, remembered to offer it again. One that is not complete is left out:
    /// it was fine when the countdown began.
    fn take_project(&mut self) -> Option<SessionProject> {
        let project = self.typed_project()?;
        if project.validate().is_err() {
            self.recording.add_issue(INCOMPLETE_PROJECT);
            return None;
        }
        self.library.last_project = Some(project.clone());
        self.library.last_country = Some(project.country.clone());
        self.is_unsaved = true;
        Some(project)
    }

    /// Whatever is typed when it stops is the session's project, and the next one starts without: the last one is
    /// only offered. The flag says that there was one, but not complete.
    fn close_project(&mut self) -> (Option<SessionProject>, bool) {
        let typed = self.typed_project();
        let project = typed.clone().filter(|project| project.validate().is_ok());
        if let Some(project) = &project {
            self.library.last_project = Some(project.clone());
            self.library.last_country = Some(project.country.clone());
        }
        let country = self.project_country.clone();
        self.set_typed_project("", &country);
        self.is_unsaved = true;
        let is_incomplete = typed.is_some() && project.is_none();
        self.recording.project.clone_from(&project);
        (project, is_incomplete)
    }
}

/// A defect in the capture must not leave the engine recording nothing for ever.
struct ResetOnPanic<'a>(&'a Arc<Engine>);

impl Drop for ResetOnPanic<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            return;
        }
        *lock(&self.0.session) = None;
        self.0.shared.update(|state| {
            state.recording = state.recording.ended();
            state.error = Some(
                "La grabación terminó por un error interno. Se conservaron los archivos parciales."
                    .to_owned(),
            );
        });
        self.0.publish_signal();
    }
}
