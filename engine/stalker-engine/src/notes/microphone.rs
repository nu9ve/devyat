//! The microphone of a note, its own or the one of the session.

use super::view::Input;
use stalker_capture::audio::note::{NoteMicrophone, NoteTaken, NoteTaker};
use stalker_capture::recorder::NoteVoice;
use stalker_session::{Result, VoiceProcessing};
use stalker_voice::notes::{MicProblem, check};
use std::path::Path;
use std::time::Instant;

/// Opens an input for one note. [`WindowsMicrophone`] is the real one; the tests bring their own.
pub trait Microphone: Send + Sync {
    /// `folder` is the note's, and gets the raw capture. Without `device_id`, or when it is not connected, the input
    /// of Windows. `on_voice` gets the voice as it comes, in mono.
    fn open(
        &self,
        folder: &Path,
        voice: VoiceProcessing,
        device_id: Option<&str>,
        on_voice: NoteVoice,
    ) -> Result<Box<dyn Listening>>;
}

/// An open one. It stays in the thread that opened it.
pub trait Listening {
    /// `None` when it is the one of the session.
    fn input_name(&self) -> Option<String>;
    /// What is wrong with it now.
    fn problem(&self) -> Option<MicProblem>;
    /// Closes the capture, with everything that came.
    fn finish(self: Box<Self>) -> NoteTaken;
}

pub struct WindowsMicrophone;

impl Microphone for WindowsMicrophone {
    fn open(
        &self,
        folder: &Path,
        voice: VoiceProcessing,
        device_id: Option<&str>,
        on_voice: NoteVoice,
    ) -> Result<Box<dyn Listening>> {
        let microphone = NoteMicrophone::start(folder, voice, device_id, on_voice)?;
        Ok(Box::new(microphone))
    }
}

impl Listening for NoteMicrophone {
    fn input_name(&self) -> Option<String> {
        Some(NoteMicrophone::input_name(self).to_owned())
    }

    fn problem(&self) -> Option<MicProblem> {
        NoteMicrophone::problem(self)
    }

    fn finish(self: Box<Self>) -> NoteTaken {
        NoteMicrophone::finish(*self)
    }
}

/// The one of the session, which the recording has open.
pub(super) struct OfSession {
    pub taker: NoteTaker,
    pub began: Instant,
}

impl Listening for OfSession {
    fn input_name(&self) -> Option<String> {
        None
    }

    fn problem(&self) -> Option<MicProblem> {
        let peak_db = self.taker.taken().peak_db;
        check(peak_db, self.began.elapsed().as_secs_f64())
            .map(|kind| MicProblem { kind, input: None })
    }

    fn finish(self: Box<Self>) -> NoteTaken {
        self.taker.finish()
    }
}

/// The inputs to offer instead of the one in use.
pub(super) fn others(all: Vec<crate::devices::Microphone>, current: Option<&str>) -> Vec<Input> {
    all.into_iter()
        .filter(|input| Some(input.name.as_str()) != current)
        .map(|input| Input {
            id: input.id,
            name: input.name,
        })
        .collect()
}
