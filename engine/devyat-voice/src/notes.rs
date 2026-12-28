//! Which voice notes are kept, and what is said of their microphone. The levels are RMS in dBFS of the voice
//! before its gain, as [`crate::rms_db`] measures them; the times, seconds.

/// Digital silence, or almost: an input that is unplugged, muted or off. A real microphone never goes this low,
/// not even in a quiet room, where its own noise sits between −60 and −75 dBFS.
pub const SILENT_DB: f32 = -90.0;
/// When the microphone is first judged: a device needs this to wake up and deliver.
pub const CHECK_AFTER_S: f64 = 1.2;
/// Under this all along, the voice is very low.
pub const QUIET_DB: f32 = -55.0;
/// A pause before speaking is normal: «very low» is said only after this.
pub const QUIET_AFTER_S: f64 = 4.0;
/// A shorter note is a key or a pad touched by mistake.
pub const MINIMUM_DURATION_S: f64 = 0.7;

/// What to say about the microphone `elapsed_s` into the note, from its loudest buffer so far.
pub fn check(peak_db: f32, elapsed_s: f64) -> Option<MicProblemKind> {
    if elapsed_s >= CHECK_AFTER_S && peak_db <= SILENT_DB {
        Some(MicProblemKind::Silent)
    } else if elapsed_s >= QUIET_AFTER_S && peak_db < QUIET_DB {
        Some(MicProblemKind::Quiet)
    } else {
        None
    }
}

/// Why a finished note is not kept; `None` keeps it. `activity` is whether the audio rose over its own noise
/// ([`crate::trim::activity`]), `heard` the text of the live engine, and `transcribes` whether there is an
/// engine: without one, no note is dropped for having no text.
pub fn discard(
    duration_s: f64,
    peak_db: f32,
    activity: bool,
    heard: &str,
    transcribes: bool,
) -> Option<Discard> {
    if duration_s < MINIMUM_DURATION_S {
        Some(Discard::TooShort)
    } else if peak_db <= SILENT_DB {
        Some(Discard::NoSignal)
    } else if transcribes && !activity && heard.trim().is_empty() {
        Some(Discard::NoVoice)
    } else {
        None
    }
}

/// A note that was not saved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Discard {
    TooShort,
    NoSignal,
    NoVoice,
}

impl Discard {
    /// The last word of the bubble, short.
    pub fn flash(self) -> &'static str {
        match self {
            Self::TooShort | Self::NoVoice => "Nada que guardar",
            Self::NoSignal => "Sin señal del micrófono",
        }
    }

    pub fn status(self) -> &'static str {
        match self {
            Self::TooShort => {
                "La nota duró menos de un segundo y no se guardó (un toque sin querer)."
            }
            Self::NoSignal => "No llegó señal del micrófono y la nota no se guardó.",
            Self::NoVoice => "No se oyó voz ni texto y la nota no se guardó.",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MicProblemKind {
    /// There is no input to record with.
    NoDevice,
    /// The preset's input is not connected; the note records with another one.
    MissingChosen,
    /// Nothing reaches the note: digital silence.
    Silent,
    /// A signal, but very low all along. The note is recorded and kept.
    Quiet,
}

/// Something wrong with the microphone of the note in progress.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MicProblem {
    pub kind: MicProblemKind,
    /// The input the note records with, when it is known.
    pub input: Option<String>,
}

impl MicProblem {
    pub fn message(&self) -> String {
        let name = self.input.as_ref().map(|input| format!("«{input}»"));
        match self.kind {
            MicProblemKind::NoDevice => "No hay micrófono conectado.".to_owned(),
            MicProblemKind::MissingChosen => format!(
                "El micrófono del preset no está: se graba con {}.",
                name.as_deref().unwrap_or("el del sistema")
            ),
            MicProblemKind::Silent => {
                let source = name.map_or("del micrófono".to_owned(), |name| format!("de {name}"));
                format!("Sin señal {source}: ¿está conectado y sin silenciar?")
            }
            MicProblemKind::Quiet => {
                let source = name.map(|name| format!(" en {name}")).unwrap_or_default();
                format!("Se oye muy bajo{source}: ¿es el micrófono que querías?")
            }
        }
    }

    /// Whether, as things are, nothing useful is being recorded.
    pub fn blocks(&self) -> bool {
        matches!(self.kind, MicProblemKind::NoDevice | MicProblemKind::Silent)
    }
}
