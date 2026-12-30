//! Voice notes (`docs/windows-engine-api.md` §5.4), after `NotesModel.swift`: a touch or a key held takes one, with
//! the microphone of the recording if there is one, and it stays in the library with its audio.
//!
//! A note has a thread for itself, which [`take`] runs: it opens the microphone, looks at it four times per second,
//! and saves. The methods only leave their order for it. At rest nothing runs.

mod lists;
mod microphone;
pub(crate) mod others;
pub mod speech;
mod take;
mod view;

pub use microphone::{Listening, Microphone, WindowsMicrophone};

use crate::app::Engine;
use crate::devices::Session;
use crate::error::{Answer, Failure, code};
use crate::follower::Follower;
use crate::lock;
use crate::params::Params;
use crate::state::State;
use crate::timer::Timer;
use devyat_session::Result;
use devyat_suite::notes::{NoteMode, SpeechLanguage};
use devyat_suite::settings::Flag;
use devyat_suite::{Paths, Trash, VoiceNotes};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};
use view::{Phase, View, shown};

pub const METHODS: &[&str] = &[
    "note_toggle",
    "note_hold_begin",
    "note_hold_end",
    "note_stop",
    "note_dismiss_problem",
    "note_use_input",
    "notes_recent",
    "note_delete",
    "speech_install",
    "speech_install_cancel",
    "speech_look",
    "notes_classify",
    "notes_language_set",
    "notes_vocabulary",
    "agent_changes_recent",
    "agent_change_undo",
];

const TRIGGERS: [&str; 3] = ["hotkey", "menu", "midi"];
/// How long the last word of the bubble stays (§5.8).
const FLASH: Duration = Duration::from_secs(4);
/// The longest a recording waits for a note to let its microphone go. Closing the capture takes much less.
const LET_GO: Duration = Duration::from_secs(5);

/// The note being taken, if any, and what is shown of it.
pub(crate) struct Notes {
    inner: Mutex<Inner>,
    /// `inner` changed.
    changed: Condvar,
    /// RMS in dBFS of the last piece of voice.
    level: Arc<Mutex<Option<f32>>>,
    /// Held while a note is written for the first time, so its id is known to be of this process as soon as it is on
    /// disk.
    starting: Mutex<()>,
    pub(crate) flash_timer: Timer,
    microphone: Mutex<Arc<dyn Microphone>>,
    pub(crate) speech: speech::Voice,
}

#[derive(Default)]
struct Inner {
    view: View,
    order: Option<Order>,
    /// The note has, or is about to have, the microphone of the session.
    holds_session: bool,
    /// It had the microphone of a session that closed, and goes on with its own.
    outlives_session: bool,
    /// The session is closing: another note does not take its microphone.
    is_session_closing: bool,
    /// The notes this process began. What it could not finish waits for the next start.
    begun: HashSet<String>,
    transcribing: HashSet<String>,
    chosen: Option<Chosen>,
    last_trigger: Option<&'static str>,
}

impl Inner {
    fn began_in_session(&self) -> bool {
        self.holds_session || self.outlives_session
    }

    /// The note has no microphone any more.
    fn let_go(&mut self) {
        self.holds_session = false;
        self.outlives_session = false;
    }
}

/// What the thread of the note has to do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    Stop,
    /// Throw away what there is and begin again, with the input that was chosen.
    Replace,
    /// Go on with a microphone of its own: the session closes the one it has.
    HandOver,
}

/// An input for the notes that the preset could not keep.
struct Chosen {
    id: Option<String>,
    /// The one of the preset at the time: with another preset it no longer counts.
    replaces: Option<String>,
}

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "note_toggle" => {
            let trigger = trigger(params)?;
            if engine.stop_note() {
                engine.done()
            } else {
                engine.begin_note(NoteMode::Toggle, trigger)
            }
        }
        "note_hold_begin" => engine.begin_note(NoteMode::Hold, trigger(params)?),
        "note_hold_end" | "note_stop" => {
            engine.stop_note();
            engine.done()
        }
        "note_dismiss_problem" => {
            engine.change_notes(|inner| {
                if inner.view.phase == Phase::Idle {
                    inner.view.set_problem(None, Vec::new());
                }
            });
            engine.done()
        }
        // Never by itself: the person asks, with its size in view.
        "speech_install" => engine.install_speech(params.text("model")?),
        "speech_install_cancel" => engine.cancel_speech(),
        "speech_look" => {
            engine.notes.speech.wake();
            engine.done()
        }
        "note_use_input" => engine.use_note_input(params.optional_text("id")?),
        _ => lists::handle(engine, method, params),
    }
}

/// Without it, the menu.
fn trigger(params: &Params) -> Answer<&'static str> {
    let Some(name) = params.optional_text("trigger")? else {
        return Ok("menu");
    };
    TRIGGERS
        .into_iter()
        .find(|trigger| *trigger == name)
        .ok_or_else(|| Failure::invalid("trigger tiene que ser hotkey, menu o midi."))
}

impl Notes {
    /// It only reads the language.
    pub fn new(paths: &Paths) -> Self {
        let language = SpeechLanguage::new(paths.suite.settings.clone());
        Self {
            inner: Mutex::new(Inner {
                view: View {
                    language: language.resolve().into(),
                    ..View::default()
                },
                ..Inner::default()
            }),
            changed: Condvar::new(),
            level: Arc::default(),
            starting: Mutex::default(),
            flash_timer: Timer::default(),
            microphone: Mutex::new(Arc::new(WindowsMicrophone)),
            speech: speech::Voice::default(),
        }
    }

    /// `state.notes` with nothing going on.
    pub fn at_rest(&self) -> Value {
        lock(&self.inner).view.to_json()
    }

    /// `None` when no note is being taken, or nothing came yet.
    pub fn level_db(&self) -> Option<f32> {
        *lock(&self.level)
    }

    /// Waits while the condition holds, `limit` at most.
    fn wait_while(&self, limit: Duration, condition: impl Fn(&Inner) -> bool) {
        let _inner = self
            .changed
            .wait_timeout_while(lock(&self.inner), limit, |inner| condition(inner))
            .unwrap_or_else(PoisonError::into_inner);
    }
}

impl Engine {
    /// The notes use this microphone from now on. For the tests.
    pub fn use_note_microphone(&self, microphone: Arc<dyn Microphone>) {
        *lock(&self.notes.microphone) = microphone;
    }

    /// Changes what there is and, if it is seen, the state.
    fn change_notes<T>(&self, change: impl FnOnce(&mut Inner) -> T) -> T {
        let mut inner = lock(&self.notes.inner);
        let before = inner.view.clone();
        let result = change(&mut inner);
        self.notes.changed.notify_all();
        if inner.view != before {
            let (notes, started) = (inner.view.to_json(), inner.view.started);
            self.shared.update(|state| {
                state.notes = notes;
                state.note_started = started;
            });
        }
        result
    }

    /// Where the notes go: beside the sessions.
    fn voice_notes(&self) -> Result<VoiceNotes> {
        let library = self
            .shared
            .read(|state| PathBuf::from(&state.library.output_directory));
        let notes = VoiceNotes::new(
            self.paths.suite.items.clone(),
            library,
            Trash::for_paths(&self.paths),
        )?;
        Ok(notes.with_former_library(self.paths.former_library.clone()))
    }

    fn trims_notes(&self) -> bool {
        lock(&self.settings).is_on(Flag::NotesTrim)
    }

    /// Only from rest: while the last one is saved, or another is taken, nothing.
    fn begin_note(self: &Arc<Self>, mode: NoteMode, trigger: &'static str) -> Answer {
        let begins = self.change_notes(|inner| {
            if inner.view.phase != Phase::Idle {
                return Ok(false);
            }
            // With the lock: whoever closes the engine sees this note, or this sees that it closes.
            if self.shared.read(|state| state.is_closing) {
                return Err(Failure::new(code::CLOSING, "devyat se está cerrando."));
            }
            inner.order = None;
            inner.last_trigger = Some(trigger);
            inner.view.begin(mode, trigger);
            Ok(true)
        })?;
        if !begins {
            return self.done();
        }
        let engine = Arc::clone(self);
        let thread = std::thread::Builder::new()
            .name("devyat-note-take".to_owned())
            .spawn(move || engine.take_notes());
        if let Err(error) = thread {
            let problem = format!("No se pudo empezar la nota: {error}.");
            self.end_note(|view| view.say("No se pudo empezar la nota.", Some(problem.clone())));
            return Err(Failure::new(code::INTERNAL, problem));
        }
        self.done()
    }

    /// Whether there was one to stop. It is saved on its thread.
    fn stop_note(&self) -> bool {
        self.change_notes(|inner| {
            let is_capturing = inner.view.phase == Phase::Capturing;
            if is_capturing {
                inner.order = Some(Order::Stop);
                inner.view.phase = Phase::Saving;
            }
            is_capturing
        })
    }

    /// Whether a microphone is open for a note.
    pub(crate) fn is_taking_note(&self) -> bool {
        lock(&self.notes.inner).view.phase == Phase::Capturing
    }

    /// Ends the note being taken, if any, and returns once it is on disk.
    pub(crate) fn finish_note(&self) {
        self.stop_note();
        while lock(&self.notes.inner).view.phase != Phase::Idle {
            self.notes.wait_while(Duration::from_secs(3600), |inner| {
                inner.view.phase != Phase::Idle
            });
        }
    }

    /// Back to rest, with its last words, which leave by themselves.
    fn end_note(&self, change: impl FnOnce(&mut View)) {
        *lock(&self.notes.level) = None;
        self.change_notes(|inner| {
            inner.order = None;
            inner.let_go();
            inner.view.rest();
            change(&mut inner.view);
        });
        self.notes.flash_timer.after(FLASH);
    }

    /// The timer of the bubble's last word.
    pub(crate) fn forget_flash(&self) {
        self.change_notes(|inner| {
            if inner.view.phase == Phase::Idle {
                inner.view.flash = None;
            }
        });
    }

    /// An input chosen in the bubble: the preset keeps it, when it can change, and it is used at once. The note being
    /// taken, silent or with the wrong input, is replaced by a new one; at rest a new one starts. `None` is the input
    /// of Windows.
    fn use_note_input(self: &Arc<Self>, id: Option<&str>) -> Answer {
        if let Some(id) = id
            && !self
                .devices
                .microphones()?
                .iter()
                .any(|input| input.id == id)
        {
            return Err(Failure::new(
                code::NOT_FOUND,
                "Ese micrófono ya no está conectado.",
            ));
        }
        if lock(&self.notes.inner).began_in_session() {
            return Err(Failure::new(
                code::BUSY,
                "La nota empezó con el micrófono de la grabación: no cambia de entrada.",
            ));
        }
        let (is_kept, replaces) = self.keep_microphone(id);
        let trigger = self.change_notes(|inner| {
            inner.chosen = (!is_kept).then(|| Chosen {
                id: id.map(str::to_owned),
                replaces,
            });
            if inner.view.phase == Phase::Capturing {
                inner.order = Some(Order::Replace);
            }
            (inner.view.phase == Phase::Idle).then_some(inner.last_trigger.unwrap_or("menu"))
        });
        match trigger {
            Some(trigger) => self.begin_note(NoteMode::Toggle, trigger),
            None => self.done(),
        }
    }

    /// Whether the chosen preset has that input now, and the one it had.
    fn keep_microphone(&self, id: Option<&str>) -> (bool, Option<String>) {
        let (is_idle, had) = self.shared.read(|state| {
            let preset = state.preset();
            let had = preset.and_then(|preset| preset.microphone_device_id.clone());
            (state.is_idle(), had)
        });
        if had.as_deref() == id {
            return (true, had);
        }
        // A recording that is starting already took its preset: this one is for the next.
        if !is_idle {
            return (false, had);
        }
        self.change_library(|state| {
            let library = &mut state.library;
            let selected = &library.selected_preset_id;
            let mut presets = library.presets.iter_mut();
            if let Some(preset) = presets.find(|preset| preset.id == *selected) {
                preset.microphone_device_id = id.map(str::to_owned);
            }
        });
        self.restart_monitor();
        (true, had)
    }
}

/// What a note does with a recording ([`Follower`]).
pub(crate) struct WithRecording;

impl Follower for WithRecording {
    fn started(&self, engine: &Arc<Engine>, _: &Arc<dyn Session>) {
        engine.change_notes(|inner| inner.is_session_closing = false);
    }

    /// A note with its microphone goes on with its own, unless the engine closes too. Either way, the session waits
    /// for it to let go.
    fn ending(&self, engine: &Arc<Engine>, _: &Arc<dyn Session>) {
        let goes_on = !engine.shared.read(|state| state.is_closing);
        let holds = engine.change_notes(|inner| {
            inner.is_session_closing = true;
            if inner.holds_session
                && goes_on
                && inner.view.phase == Phase::Capturing
                && inner.order.is_none()
            {
                inner.order = Some(Order::HandOver);
            }
            inner.holds_session
        });
        if !holds {
            return;
        }
        if !goes_on {
            engine.stop_note();
        }
        engine.notes.wait_while(LET_GO, |inner| inner.holds_session);
        // An input that never opens: what was said until here is kept.
        if lock(&engine.notes.inner).holds_session {
            engine.stop_note();
        }
    }

    fn ended(&self, engine: &Arc<Engine>) {
        engine.change_notes(|inner| inner.is_session_closing = false);
        engine.notes.speech.wake();
    }
}

/// How long the note has been going, for the state.
fn elapsed_ms(started: Option<Instant>) -> Option<u64> {
    started.map(|started| u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX))
}

impl State {
    /// `notes` as it goes out.
    pub(crate) fn shown_notes(&self) -> Value {
        shown(&self.notes, elapsed_ms(self.note_started))
    }
}
