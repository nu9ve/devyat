//! The thread of a note: from its folder to its audio.

use super::microphone::{Listening, OfSession, others};
use super::view::Phase;
use super::{Inner, Order};
use crate::app::Engine;
use crate::lock;
use crate::state::State;
use devyat_capture::audio::code::NO_MICROPHONE;
use devyat_capture::audio::m4a::{M4aWriter, NOTE_RATE};
use devyat_capture::audio::note::NoteTaken;
use devyat_capture::recorder::NoteVoice;
use devyat_capture::{clock, decode};
use devyat_session::{Result, VoiceProcessing};
use devyat_suite::VoiceNotes;
use devyat_suite::notes::{During, Finished, NoteMode, NoteTake, SpeechLanguage};
use devyat_suite::router::digest;
use devyat_voice::notes::{Discard, MicProblem, MicProblemKind};
use devyat_voice::{NotePart, rms_db};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// How often the microphone is looked at, only while a note is taken.
const LOOK: Duration = Duration::from_millis(250);
/// The words for a note that waits for the next start.
const AGAIN: &str = "Se reintenta al abrir devyat.";
const NOT_SAVED: &str = "Nota sin guardar";

/// A note with its microphone open.
struct Note {
    id: String,
    /// The library may change while it is taken.
    store: VoiceNotes,
    /// Where it begins in the clock of its session, if it is of one.
    began_us: Option<i64>,
    listening: Box<dyn Listening>,
    /// Why it ended without being asked to.
    cut: Option<String>,
}

/// What becomes of a note that is over.
enum After {
    Save,
    /// Another begins in its place.
    Replace,
}

impl Engine {
    /// The whole life of a note, from the phase that `begin_note` left. More than one when the person chooses another
    /// input halfway.
    pub(super) fn take_notes(self: Arc<Self>) {
        let _reset = ResetOnPanic(&self);
        while let Some(mut note) = self.open_note() {
            match self.watch_note(&mut note) {
                After::Save => return self.save_note(note),
                After::Replace => {
                    note.listening.finish();
                    // One that stays is only empty: the next start takes it away.
                    let _ = note.store.delete(&note.id);
                    let goes_on = self.change_notes(|inner| {
                        let trigger = inner.view.trigger.unwrap_or("menu");
                        let goes_on = inner.view.phase == Phase::Capturing;
                        if goes_on {
                            inner.view.begin(NoteMode::Toggle, trigger);
                        }
                        goes_on
                    });
                    // It was asked to stop meanwhile, with nothing said yet.
                    if !goes_on {
                        return self.end_note(|view| {
                            let reason = Discard::TooShort;
                            view.discarded = Some(reason);
                            view.say(reason.flash(), Some(reason.status().to_owned()));
                        });
                    }
                }
            }
        }
    }

    /// Writes the note and opens a microphone for it. `None` when it could not, and then it is over.
    fn open_note(self: &Arc<Self>) -> Option<Note> {
        let language = SpeechLanguage::new(self.paths.suite.settings.clone()).resolve();
        self.change_notes(|inner| inner.view.language = language.into());
        let store = match self.voice_notes() {
            Ok(store) => store,
            Err(error) => {
                self.end_note(|view| {
                    view.say("No hay carpeta para las notas.", Some(error.message));
                });
                return None;
            }
        };
        let session = self.session_for_note();
        let during = session.as_ref().map(|session| During {
            session: session.session_id(),
            t_us: session.epoch().micros(clock::now()).max(0),
        });
        let trigger = lock(&self.notes.inner).view.trigger.unwrap_or("menu");
        let begun = {
            let _starting = lock(&self.notes.starting);
            let begun = store.begin(trigger, during.as_ref());
            if let Ok((id, _)) = &begun {
                self.change_notes(|inner| {
                    inner.begun.insert(id.clone());
                    inner.view.id = Some(id.clone());
                    let flash = if during.is_some() {
                        "Nota en la sesión…"
                    } else {
                        "Nota…"
                    };
                    inner.view.say(flash, None);
                });
            }
            begun
        };
        let (id, folder) = match begun {
            Ok(begun) => begun,
            Err(error) => {
                let status = format!("No se pudo escribir la nota: {}", error.message);
                self.end_note(|view| view.say("No se pudo empezar la nota.", Some(status)));
                return None;
            }
        };
        let of_session = session.and_then(|session| {
            let taker = session.start_note(&folder, self.voice_meter()).ok()?;
            Some(Box::new(OfSession {
                taker: Arc::new(taker),
                began: Instant::now(),
            }) as Box<dyn Listening>)
        });
        let opened = match of_session {
            Some(listening) => Ok(listening),
            // A session without a microphone leaves the note its own.
            None => {
                self.change_notes(|inner| inner.holds_session = false);
                let (voice, device) = self.note_input();
                let microphone = Arc::clone(&lock(&self.notes.microphone));
                microphone.open(&folder, voice, device.as_deref(), self.voice_meter())
            }
        };
        match opened {
            Ok(listening) => {
                let name = listening.input_name();
                self.change_notes(|inner| inner.view.input_name = name);
                Some(Note {
                    id,
                    store,
                    began_us: during.map(|during| during.t_us),
                    listening,
                    cut: None,
                })
            }
            Err(error) => {
                let _ = store.delete(&id);
                let has_none = error.code == NO_MICROPHONE;
                let problem = has_none.then_some(MicProblem {
                    kind: MicProblemKind::NoDevice,
                    input: None,
                });
                let status = format!("No se pudo abrir el micrófono: {}", error.message);
                self.end_note(|view| {
                    // There is no other to offer.
                    view.set_problem(problem, Vec::new());
                    view.discarded = Some(Discard::NoSignal);
                    let flash = if has_none {
                        "Sin micrófono"
                    } else {
                        "Nota vacía"
                    };
                    view.say(flash, Some(status));
                });
                None
            }
        }
    }

    /// The session that records, if this note can take its microphone. From here on, the session waits for the note
    /// before it closes.
    fn session_for_note(&self) -> Option<Arc<dyn crate::devices::Session>> {
        self.change_notes(|inner| {
            let session = if inner.is_session_closing {
                None
            } else {
                self.recording_session()
            };
            inner.holds_session = session.is_some();
            session
        })
    }

    /// The session is closing: the note goes on with a microphone of its own, and then the session closes its one.
    fn hand_over(&self, note: &mut Note) -> Result<()> {
        // One whose session had no microphone has its own already.
        if let Some(taker) = note.listening.of_session() {
            let (_, device) = self.note_input();
            let microphone = Arc::clone(&lock(&self.notes.microphone));
            note.listening = microphone.take_over(taker, device.as_deref())?;
        }
        let name = note.listening.input_name();
        self.change_notes(|inner| {
            inner.outlives_session = inner.holds_session;
            inner.holds_session = false;
            inner.view.input_name = name;
        });
        Ok(())
    }

    /// The voice of the chosen preset and its input, or the one chosen for the notes in its place.
    fn note_input(&self) -> (VoiceProcessing, Option<String>) {
        let (voice, device) = self.shared.read(|state| {
            state.preset().map_or_else(Default::default, |preset| {
                (preset.voice, preset.microphone_device_id.clone())
            })
        });
        let mut inner = lock(&self.notes.inner);
        let device = match &inner.chosen {
            Some(chosen) if chosen.replaces == device => chosen.id.clone(),
            _ => {
                inner.chosen = None;
                device
            }
        };
        (voice, device)
    }

    /// Keeps the level of each piece of voice for the wave of the bubble.
    fn voice_meter(&self) -> NoteVoice {
        let level = Arc::clone(&self.notes.level);
        Box::new(move |samples: &[f32], _| *lock(&level) = Some(rms_db(samples)))
    }

    /// Returns when the note is over, and says meanwhile what is wrong with its microphone.
    fn watch_note(&self, note: &mut Note) -> After {
        let mut last = None;
        loop {
            let problem = note.listening.problem();
            if problem != last {
                last.clone_from(&problem);
                let inputs = if problem.is_some() {
                    self.other_inputs(note.listening.input_name().as_deref())
                } else {
                    Vec::new()
                };
                self.change_notes(|inner| inner.view.set_problem(problem, inputs));
            }
            self.notes.wait_while(LOOK, |inner| inner.order.is_none());
            let order = lock(&self.notes.inner).order.take();
            match order {
                None => {}
                Some(Order::Stop) => return After::Save,
                Some(Order::Replace) => return After::Replace,
                Some(Order::HandOver) => {
                    if let Err(error) = self.hand_over(note) {
                        note.cut = Some(format!(
                            "La nota terminó con la grabación: no se pudo abrir el micrófono ({}).",
                            error.message.trim_end_matches('.')
                        ));
                        self.stop_note();
                    }
                }
            }
        }
    }

    /// The inputs that the bubble offers. None to a note that began with the microphone of a session: another one
    /// begins again, and what was said would be lost.
    fn other_inputs(&self, current: Option<&str>) -> Vec<super::view::Input> {
        if lock(&self.notes.inner).began_in_session() {
            return Vec::new();
        }
        others(self.devices.microphones().unwrap_or_default(), current)
    }

    /// From the capture to the audio. One with nothing in it is not kept.
    fn save_note(self: &Arc<Self>, note: Note) {
        let Note {
            id,
            store,
            began_us,
            listening,
            cut,
        } = note;
        let input = listening.input_name();
        let taken = listening.finish();
        *lock(&self.notes.level) = None;
        self.change_notes(Inner::let_go);
        if taken.sample_rate.is_none() {
            let _ = store.delete(&id);
            return self.discard_empty(&taken, input);
        }
        match store.finish(&id, self.trims_notes(), None, &mut encode) {
            Ok(Finished::Kept(part)) => {
                let is_recording = !self.shared.read(State::is_idle);
                self.end_note(|view| {
                    let flash = format!("Nota guardada · {}", digest::clock(part.duration_s));
                    let status = match (view.speech.model.is_some(), is_recording) {
                        (true, false) => "Nota guardada. Falta su transcripción.",
                        (true, true) => "Nota guardada. Su texto llega cuando termine la grabación.",
                        (false, _) => {
                            "Nota guardada sin transcripción: el modelo de voz se instala en Configuración › Notas de voz."
                        }
                    };
                    view.say(flash, Some(cut.unwrap_or_else(|| status.to_owned())));
                });
                let began_us = began_us.map(|began| began + (part.offset_s * 1e6).round() as i64);
                self.will_hear(&id, began_us);
            }
            Ok(Finished::Discarded(reason)) => {
                let silent = (reason == Discard::NoSignal).then(|| self.silent(input));
                self.end_note(|view| {
                    if let Some((problem, inputs)) = silent {
                        view.set_problem(Some(problem), inputs);
                    }
                    view.discarded = Some(reason);
                    view.say(reason.flash(), Some(reason.status().to_owned()));
                });
            }
            Err(error) => {
                let status = format!(
                    "No se pudo guardar el audio de la nota: {} {AGAIN}",
                    error.message
                );
                self.end_note(|view| view.say(NOT_SAVED, Some(status)));
            }
        }
    }

    /// The microphone opened and gave nothing.
    fn discard_empty(&self, taken: &NoteTaken, input: Option<String>) {
        let silent = taken.failure.is_none().then(|| self.silent(input));
        let why = taken
            .failure
            .as_ref()
            .map(|failure| format!(" ({})", failure.trim_end_matches('.')))
            .unwrap_or_default();
        self.end_note(|view| {
            if let Some((problem, inputs)) = silent
                && view.problem.is_none()
            {
                view.set_problem(Some(problem), inputs);
            }
            view.discarded = Some(Discard::NoSignal);
            let is_gone = view
                .problem
                .as_ref()
                .is_some_and(|problem| problem.kind == MicProblemKind::NoDevice);
            view.say(
                if is_gone {
                    "Sin micrófono"
                } else {
                    "Nota vacía"
                },
                Some(format!(
                    "La nota no recibió audio del micrófono{why} y no se guardó."
                )),
            );
        });
    }

    fn silent(&self, input: Option<String>) -> (MicProblem, Vec<super::view::Input>) {
        let inputs = self.other_inputs(input.as_deref());
        let problem = MicProblem {
            kind: MicProblemKind::Silent,
            input,
        };
        (problem, inputs)
    }

    /// Finishes the notes that a crash left without audio. It runs once, when the engine opens.
    pub(crate) fn recover_notes(&self) {
        let Ok(store) = self.voice_notes() else {
            return;
        };
        let is_taken = |id: &str| {
            let _starting = lock(&self.notes.starting);
            lock(&self.notes.inner).begun.contains(id)
        };
        let duration = |path: &Path| decode::probe(path).map(|info| info.duration_s);
        let recovery = store.recover(&is_taken, self.trims_notes(), &mut encode, &duration);
        let status = match (recovery.status(), recovery.failed.first()) {
            (Some(status), _) => status.to_owned(),
            (None, Some((_, error))) => format!(
                "No se pudo recuperar una nota que quedó a medias: {} {AGAIN}",
                error.message
            ),
            (None, None) => return,
        };
        self.change_notes(|inner| {
            if inner.view.phase == Phase::Idle {
                inner.view.status = Some(status);
            }
        });
    }
}

/// AAC in MPEG-4, with Media Foundation.
fn encode(take: &NoteTake) -> Result<NotePart> {
    let mut writer = M4aWriter::create(&take.output)?;
    let part = take
        .analysis
        .render(take.folder, take.keep.clone(), NOTE_RATE, |samples| {
            writer.write(samples)
        })?;
    writer.finish()?;
    Ok(part)
}

/// The start of a text, in one line.
pub(super) fn excerpt(text: &str) -> String {
    const LIMIT: usize = 120;
    let flat = text.replace('\n', " ");
    if flat.chars().count() <= LIMIT {
        return flat;
    }
    let start: String = flat.chars().take(LIMIT - 1).collect();
    format!("{start}…")
}

/// A defect must leave neither a note that never ends nor a recording that waits for it. Its capture is on disk.
struct ResetOnPanic<'a>(&'a Arc<Engine>);

impl Drop for ResetOnPanic<'_> {
    fn drop(&mut self) {
        if std::thread::panicking() {
            self.0.end_note(|view| {
                let status = format!("La nota terminó por un error interno. {AGAIN}");
                view.say(NOT_SAVED, Some(status));
            });
        }
    }
}
