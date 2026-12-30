//! The microphone of a note, its own or the one of the session.

use super::view::Input;
use devyat_capture::audio::note::{NoteMicrophone, NoteTaken, NoteTaker};
use devyat_capture::recorder::NoteVoice;
use devyat_session::{Result, VoiceProcessing};
use devyat_voice::notes::{MicProblem, check};
use std::path::Path;
use std::sync::Arc;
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

    /// Opens an input for a note that has the one of a session, which is closing. When it returns, the note hears it
    /// alone. When it fails, the note still has the one of the session.
    fn take_over(
        &self,
        taker: Arc<NoteTaker>,
        device_id: Option<&str>,
    ) -> Result<Box<dyn Listening>>;
}

/// An open one. It stays in the thread that opened it.
pub trait Listening {
    /// `None` when it is the one of the session.
    fn input_name(&self) -> Option<String>;
    /// What is wrong with it now.
    fn problem(&self) -> Option<MicProblem>;
    /// The note, when it is the one of the session, for the input that takes over.
    fn of_session(&self) -> Option<Arc<NoteTaker>> {
        None
    }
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

    fn take_over(
        &self,
        taker: Arc<NoteTaker>,
        device_id: Option<&str>,
    ) -> Result<Box<dyn Listening>> {
        Ok(Box::new(NoteMicrophone::take_over(taker, device_id)?))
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
    pub taker: Arc<NoteTaker>,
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

    fn of_session(&self) -> Option<Arc<NoteTaker>> {
        Some(Arc::clone(&self.taker))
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
