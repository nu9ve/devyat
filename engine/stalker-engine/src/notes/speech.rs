//! From voice to text (nu9ve-speech-v1), after a note is saved: the agent of the suite hears it with a model of this
//! computer. The notes that were left without text go too, newest first, as soon as there is a model.
//!
//! One thread does it, one note at a time and never while it records: the model wants half of the processor. At rest it
//! sleeps until a note, the agent or the person wakes it. Without [`start`] nothing looks for an agent.

use super::view::{Phase, SpeechView};
use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::lock;
use serde_json::{Value, json};
use stalker_session::Result;
use stalker_suite::lights::AgentError;
use stalker_suite::notes::VoiceNote;
use stalker_suite::speech::{
    self, Agent, LOOK, Model, ModelState, Progress, Registry, Speech, code as speech_code,
};
use stalker_suite::{Paths, VoiceNotes};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex, PoisonError, Weak};
use std::time::Duration;

/// The projects of nüün that sort a note are not older than this, as on the Mac.
const PROJECTS_AGE: Duration = Duration::from_secs(600);
/// After an agent that is there fails in what should not.
const RETRY: Duration = Duration::from_secs(60);

/// The voice of an engine.
#[derive(Default)]
pub(crate) struct Voice {
    agent: Mutex<Option<Arc<dyn Agent>>>,
    wake: Arc<Wake>,
    kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
    /// The installation the person asked for, until it is known how it ended.
    installing: Option<String>,
    problem: Option<String>,
    /// The notes of this run: their text is told when it comes, and where each begins in its session.
    fresh: HashMap<String, Option<i64>>,
    /// The ones that cannot be heard. Another run may.
    failed: HashSet<String>,
}

/// Wakes the thread, also before it sleeps.
#[derive(Default)]
struct Wake {
    asked: Mutex<Asked>,
    changed: Condvar,
}

#[derive(Clone, Copy, Default)]
struct Asked {
    is_awake: bool,
    is_over: bool,
}

impl Wake {
    fn now(&self) {
        lock(&self.asked).is_awake = true;
        self.changed.notify_all();
    }

    fn end(&self) {
        lock(&self.asked).is_over = true;
        self.changed.notify_all();
    }

    /// Whether to go on.
    fn wait(&self, limit: Option<Duration>) -> bool {
        let is_asleep = |asked: &mut Asked| !asked.is_awake && !asked.is_over;
        let asked = lock(&self.asked);
        let mut asked = match limit {
            Some(limit) => {
                self.changed
                    .wait_timeout_while(asked, limit, is_asleep)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => self
                .changed
                .wait_while(asked, is_asleep)
                .unwrap_or_else(PoisonError::into_inner),
        };
        asked.is_awake = false;
        !asked.is_over
    }
}

impl Drop for Voice {
    fn drop(&mut self) {
        self.wake.end();
    }
}

impl Voice {
    /// Something may have to be heard, or may be heard now.
    pub fn wake(&self) {
        self.wake.now();
    }

    pub fn end(&self) {
        self.wake.end();
    }
}

/// Hears the notes with the agent of this machine from now on.
pub fn start_with_registry(engine: &Arc<Engine>, paths: &Paths) {
    let Some(engines) = paths.suite.engines.clone() else {
        return;
    };
    start(
        engine,
        Arc::new(Registry {
            engines: engines.clone(),
        }),
    );
    // The agent may come later, or be another one after an update.
    let wake = Arc::clone(&engine.notes.speech.wake);
    let watching = std::thread::Builder::new()
        .name("stalker-speech-watch".to_owned())
        .spawn(move || {
            let Ok(mut watcher) = nu9ve_ipc::watch::Watcher::new(vec![engines]) else {
                return;
            };
            while watcher.wait() && !lock(&wake.asked).is_over {
                wake.now();
            }
        });
    if let Err(error) = watching {
        engine.tell(&format!(
            "No se pudo seguir al agente de la suite: {error}."
        ));
    }
}

/// Hears the notes with `agent` from now on. Once per engine.
pub fn start(engine: &Arc<Engine>, agent: Arc<dyn Agent>) {
    if lock(&engine.notes.speech.agent)
        .replace(Arc::clone(&agent))
        .is_some()
    {
        return;
    }
    let wake = Arc::clone(&engine.notes.speech.wake);
    let weak = Arc::downgrade(engine);
    let thread = std::thread::Builder::new()
        .name("stalker-speech".to_owned())
        .spawn(move || {
            loop {
                let Some(pause) = turn(&weak, &*agent) else {
                    return;
                };
                if !wake.wait(pause) {
                    return;
                }
            }
        });
    if let Err(error) = thread {
        engine.tell(&format!("No se pueden pasar las notas a texto: {error}."));
    }
}

/// Looks at what there is and hears what it can. How long until the next one; `None` when the engine is gone.
fn turn(engine: &Weak<Engine>, agent: &dyn Agent) -> Option<Option<Duration>> {
    let engine = engine.upgrade()?;
    let speech = Speech(agent);
    let view = engine.look_at_speech(&speech);
    let model = view.model.clone();
    let is_installing = view.state == "installing";
    engine.show_speech(view);
    let mut pause = is_installing.then_some(LOOK);
    if let Some(model) = model
        && let Err(error) = engine.hear_notes(&speech, &model)
        // The agent or the model went away meanwhile: whoever brings it back wakes this.
        && error.code != speech_code::CANCELLED
    {
        let view = engine.look_at_speech(&speech);
        engine.show_speech(view);
        pause = Some(RETRY);
    }
    Some(pause)
}

impl Engine {
    /// What there is to hear with.
    fn look_at_speech(&self, speech: &Speech) -> SpeechView {
        let models = match speech.models() {
            Ok(models) => models,
            Err(error) => {
                let state = match error.code.as_str() {
                    speech_code::ENGINE_UNAVAILABLE => "no_agent",
                    speech_code::NOT_SUPPORTED => "old_agent",
                    _ => "failed",
                };
                return SpeechView {
                    state,
                    problem: (state == "failed").then_some(error.message),
                    ..SpeechView::default()
                };
            }
        };
        let installing = models
            .iter()
            .find(|model| model.state == ModelState::Installing);
        let progress = installing
            .and_then(|model| model.progress_id.as_deref())
            .and_then(|id| speech.progress(id).ok());
        self.follow_install(speech, installing);
        let chosen = speech::chosen(&models);
        let (done, total) = match progress {
            Some(Progress::Running { done, total }) => (done, total),
            _ => (0, None),
        };
        SpeechView {
            state: match (installing, chosen) {
                (Some(_), _) => "installing",
                (None, Some(_)) => "ready",
                _ if models.is_empty() => "unsupported",
                _ => "missing",
            },
            model: chosen.map(|model| model.id.clone()),
            installing: installing.map(|model| model.id.clone()),
            done,
            total,
            problem: lock(&self.notes.speech.kept).problem.clone(),
            models,
        }
    }

    /// Whether the installation that was asked for ended, and what went wrong with it.
    fn follow_install(&self, speech: &Speech, now: Option<&Model>) {
        let Some(id) = lock(&self.notes.speech.kept).installing.clone() else {
            return;
        };
        if now.is_some_and(|model| model.progress_id.as_ref() == Some(&id)) {
            return;
        }
        let problem = match speech.progress(&id) {
            Ok(Progress::Failed(error)) => Some(error.message),
            Ok(Progress::Running { .. }) | Err(_) => return,
            Ok(_) => None,
        };
        let mut kept = lock(&self.notes.speech.kept);
        kept.installing = None;
        kept.problem = problem;
    }

    fn show_speech(&self, view: SpeechView) {
        self.change_notes(|inner| inner.view.speech = view);
    }

    /// Hears every note that can be, newest first. An error is only that the agent or the model is not there.
    fn hear_notes(&self, speech: &Speech, model: &str) -> std::result::Result<(), AgentError> {
        let mut heard = 0;
        while let Some((store, note)) = self.next_unheard() {
            if self.hear_note(speech, model, &store, &note)? {
                heard += 1;
            }
        }
        if heard > 0 {
            self.notes_changed(Some(match heard {
                1 => "1 nota que no tenía texto ya lo tiene.".to_owned(),
                _ => format!("{heard} notas que no tenían texto ya lo tienen."),
            }));
        }
        Ok(())
    }

    /// Not while it records, nor while it closes.
    fn can_hear(&self) -> bool {
        self.shared
            .read(|state| state.is_idle() && !state.is_closing)
    }

    fn next_unheard(&self) -> Option<(VoiceNotes, VoiceNote)> {
        if !self.can_hear() {
            return None;
        }
        let store = self.voice_notes().ok()?;
        let notes = store.recent(usize::MAX);
        let kept = lock(&self.notes.speech.kept);
        let note = notes.into_iter().find(|note| {
            !note.is_typed
                && !note.is_transcribed
                && !kept.failed.contains(&note.id)
                && note.audio.as_ref().is_some_and(|audio| audio.is_file())
        })?;
        Some((store, note))
    }

    /// Whether it was one of before, and has its text now. The text of a note of this run is told by itself.
    fn hear_note(
        &self,
        speech: &Speech,
        model: &str,
        store: &VoiceNotes,
        note: &VoiceNote,
    ) -> std::result::Result<bool, AgentError> {
        let audio = note.audio.as_deref().unwrap_or(&note.folder);
        let language = lock(&self.notes.inner).view.language.value.clone();
        let language = if language == "auto" {
            system_language()
        } else {
            Some(language)
        };
        let id = note.id.as_str();
        self.change_notes(|inner| {
            inner.transcribing.insert(id.to_owned());
            inner.view.list_changes += 1;
        });
        let pause = || {
            std::thread::sleep(LOOK);
            self.can_hear()
        };
        let answer = speech.transcribe(id, audio, model, language.as_deref(), &pause);
        let fresh = lock(&self.notes.speech.kept).fresh.get(id).copied();
        let text = match answer {
            Ok(transcript) => self.keep_text(store, id, transcript, fresh.flatten()),
            Err(error) if speech::is_waiting(&error) => {
                self.change_notes(|inner| {
                    inner.transcribing.remove(id);
                    inner.view.list_changes += 1;
                });
                return Err(error);
            }
            Err(error) => Err(stalker_session::Error::new(&error.code, error.message)),
        };
        let is_heard = text.is_ok();
        {
            let mut kept = lock(&self.notes.speech.kept);
            kept.fresh.remove(id);
            if !is_heard {
                kept.failed.insert(id.to_owned());
            }
        }
        let status = match text {
            Ok(Some(text)) => format!("«{}»", super::take::excerpt(&text)),
            Ok(None) => "Nota guardada: no se oyó texto.".to_owned(),
            Err(error) => format!("Nota guardada sin transcripción: {}", error.message),
        };
        self.change_notes(|inner| {
            inner.transcribing.remove(id);
            inner.view.list_changes += 1;
            // Another one may be on its way: its words are the ones to see.
            if fresh.is_some() && inner.view.phase == Phase::Idle {
                inner.view.status = Some(status);
            }
        });
        Ok(is_heard && fresh.is_none())
    }

    /// `began_us` is where its audio begins, in the clock of its session.
    fn keep_text(
        &self,
        store: &VoiceNotes,
        id: &str,
        mut transcript: Value,
        began_us: Option<i64>,
    ) -> Result<Option<String>> {
        if let Some(began) = began_us {
            transcript["epoch_us"] = json!(began);
        }
        let item = store.attach_transcript(id, &transcript)?;
        self.refresh_old_projects(PROJECTS_AGE);
        // The note is whole without its tags.
        let _ = store.route(id, &self.note_vocabulary(), false);
        Ok(item["text"].as_str().map(str::to_owned))
    }

    /// A note that was just saved.
    pub(super) fn will_hear(&self, id: &str, began_us: Option<i64>) {
        lock(&self.notes.speech.kept)
            .fresh
            .insert(id.to_owned(), began_us);
        self.notes.speech.wake();
    }

    fn with_speech<T>(
        &self,
        ask: impl FnOnce(&Speech) -> std::result::Result<T, AgentError>,
    ) -> Answer<T> {
        let agent = lock(&self.notes.speech.agent).clone().ok_or_else(|| {
            Failure::new(
                speech_code::ENGINE_UNAVAILABLE,
                "El agente de la suite no está corriendo.",
            )
        })?;
        ask(&Speech(&*agent)).map_err(|error| Failure::new(&error.code, error.message))
    }

    /// The person asked for it, having seen how much it downloads.
    pub(super) fn install_speech(&self, model: &str) -> Answer {
        let id = self.with_speech(|speech| {
            let models = speech.models()?;
            if !models.iter().any(|each| each.id == model) {
                return Err(AgentError::new(
                    code::NOT_FOUND,
                    "Ese modelo no está en el catálogo de la suite.",
                ));
            }
            speech.install(model)
        })?;
        {
            let mut kept = lock(&self.notes.speech.kept);
            kept.installing = Some(id);
            kept.problem = None;
        }
        self.notes.speech.wake();
        self.done()
    }

    pub(super) fn cancel_speech(&self) -> Answer {
        self.with_speech(|speech| {
            let models = speech.models()?;
            let running = models.iter().find_map(|model| model.progress_id.as_deref());
            running.map_or(Ok(()), |id| speech.cancel(id))
        })?;
        self.notes.speech.wake();
        self.done()
    }
}

/// `es-MX`, as Windows shows itself.
fn system_language() -> Option<String> {
    use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
    let mut buffer = [0_u16; 85];
    // SAFETY: the buffer has the length it says.
    let length = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    let end = usize::try_from(length).ok()?.checked_sub(1)?;
    Some(String::from_utf16_lossy(&buffer[..end])).filter(|name| !name.is_empty())
}
