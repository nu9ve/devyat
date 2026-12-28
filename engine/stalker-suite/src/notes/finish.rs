//! From the raw capture of a note to its audio: when the note stops, and at the next start when a crash or a power
//! cut stopped it first.

use super::{AUDIO, VoiceNotes, file};
use crate::files;
use stalker_session::{Error, Result};
use stalker_voice::notes::{Discard, discard};
use stalker_voice::{NoteAnalysis, NotePart};
use std::ops::Range;
use std::path::{Path, PathBuf};

/// Where the encoder writes until the audio is whole.
const PARTIAL: &str = "audio.part.m4a";

/// What the encoder of the system gets: it hands `analysis.render(folder, keep, …)` to AAC and closes `output`, a
/// path that does not exist yet.
#[derive(Debug)]
pub struct NoteTake<'a> {
    pub folder: &'a Path,
    pub analysis: &'a NoteAnalysis,
    /// The frames to keep; `None` is the whole note.
    pub keep: Option<Range<u64>>,
    pub output: PathBuf,
}

/// Encodes a note. It lives in `stalker-capture`, with Media Foundation.
pub type Encode<'a> = &'a mut dyn FnMut(&NoteTake) -> Result<NotePart>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finished {
    Kept(NotePart),
    /// Not worth keeping: the note is deleted, and this says why.
    Discarded(Discard),
}

/// What [`VoiceNotes::recover`] did.
#[derive(Debug, Default)]
pub struct Recovery {
    /// Notes that now have their audio.
    pub recovered: Vec<String>,
    /// Notes left as they were, for the next start.
    pub failed: Vec<(String, Error)>,
}

impl Recovery {
    /// What the panel says, if anything was recovered.
    pub fn status(&self) -> Option<&'static str> {
        match self.recovered.len() {
            0 => None,
            1 => Some("Se recuperó una nota que quedó a medias."),
            _ => Some("Se recuperaron notas que quedaron a medias."),
        }
    }
}

impl VoiceNotes {
    /// Closes a note whose capture has ended. `trim` cuts the silence of its ends (`notes_trim`); `heard` is the
    /// text of a live speech engine, or `None` when there is none, and then no note is dropped for lacking text.
    /// After an error the capture is still there, and [`Self::recover`] tries again at the next start.
    pub fn finish(
        &self,
        id: &str,
        trim: bool,
        heard: Option<&str>,
        encode: Encode,
    ) -> Result<Finished> {
        let folder = self.folder(id);
        let analysis = NoteAnalysis::read(&folder)?;
        if let Some(reason) = discard(
            analysis.duration_s(),
            analysis.peak_db(),
            analysis.activity(),
            heard.unwrap_or_default(),
            heard.is_some(),
        ) {
            self.delete(id)?;
            return Ok(Finished::Discarded(reason));
        }
        let output = folder.join(PARTIAL);
        let mut render = |keep: Option<Range<u64>>| {
            match std::fs::remove_file(&output) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(files::storage("quitar", &output, &error));
                }
                _ => {}
            }
            encode(&NoteTake {
                folder: &folder,
                analysis: &analysis,
                keep,
                output: output.clone(),
            })
        };
        let keep = if trim { analysis.trimmed() } else { None };
        // A cut that fails leaves the capture in place: the note is saved whole.
        let part = match keep {
            Some(keep) => render(Some(keep)).or_else(|_| render(None)),
            None => render(None),
        }?;
        let audio = folder.join(AUDIO);
        std::fs::rename(&output, &audio)
            .map_err(|error| files::storage("guardar", &audio, &error))?;
        self.attach_audio(id, part.duration_s)?;
        NoteAnalysis::remove_capture(&folder)?;
        Ok(Finished::Kept(part))
    }

    /// Finishes the notes that a crash or a power cut left without audio, and deletes the ones where nothing was
    /// recorded. `is_taken` says that a note is of this same process, which is taking it or already did what it
    /// could: it is asked of each one when its turn comes. `duration` reads the length in seconds of an audio that
    /// was already written.
    ///
    /// A note whose folder is not there is left alone: its library may be on a drive that is away.
    pub fn recover(
        &self,
        is_taken: &dyn Fn(&str) -> bool,
        trim: bool,
        encode: Encode,
        duration: &dyn Fn(&Path) -> Result<f64>,
    ) -> Recovery {
        let mut recovery = Recovery::default();
        for (id, item) in self.live() {
            let folder = self.folder(&id);
            if item["body"]["input"] == "typed" || !folder.is_dir() || is_taken(&id) {
                continue;
            }
            if file(&item, "audio").is_some() {
                // The cut came between the item and this: the capture is only a leftover.
                if NoteAnalysis::has_capture(&folder) {
                    let _ = NoteAnalysis::remove_capture(&folder);
                }
                continue;
            }
            let audio = folder.join(AUDIO);
            let outcome = if NoteAnalysis::has_capture(&folder) {
                self.finish(&id, trim, None, &mut *encode)
                    .map(|finished| matches!(finished, Finished::Kept(_)))
            } else if audio.is_file() {
                self.attach_audio(&id, duration(&audio).unwrap_or_default())
                    .map(|_| true)
            } else {
                self.delete(&id).map(|()| false)
            };
            match outcome {
                Ok(true) => recovery.recovered.push(id),
                Ok(false) => {}
                Err(error) => recovery.failed.push((id, error)),
            }
        }
        recovery
    }
}
