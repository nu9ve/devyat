//! Voice notes, after `VoiceNotes.swift`: a note is an item `note` of nu9ve-items-v1 that devyat writes, and its
//! audio lives in the library, in sight, under `Notes\<id>\`.
//!
//! The order of a note: [`VoiceNotes::begin`] when the microphone opens, `devyat_voice::NoteCapture` while it is
//! taken, [`VoiceNotes::finish`] when it stops, and [`VoiceNotes::attach_transcript`] once a model of this computer
//! has heard it ([`crate::speech`]). Without one a note keeps its audio, and waits for its text.

mod command;
mod finish;
mod language;
pub mod others;

pub use command::{HotKeyNoteGesture, NoteDecision, NoteMode, decide};
pub use finish::{Encode, Finished, NoteTake, Recovery};
pub use language::{ResolvedLanguage, SpeechLanguage, origin};

use crate::router::{self, NoteRouting, NoteVocabulary};
use crate::{Trash, WallTime, files, text};
use devyat_session::{Error, Result, Uuid};
use nu9ve_items::{Writer, WriterError};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const APP: &str = "devyat";
/// The folder of the notes taken when the app was called Stalker. The suite cloud and the other devices know them by
/// it, so they stay there: read, edited and deleted like the rest. New ones go to [`APP`].
pub const FORMER_APP: &str = "stalker";
const COMMAND: &str = "notes.capture";
/// AAC in MPEG-4, as on the Mac: what plays it is any app of the system.
pub const AUDIO: &str = "audio.m4a";
pub const TRANSCRIPT: &str = "transcript.json";

/// The `code` of the errors of the notes and of what assistants do with them.
pub mod code {
    /// nu9ve-items-v1 §1 gives no folder: `NU9VE_ITEMS_DIR` is not absolute.
    pub const NO_ITEMS_FOLDER: &str = "no_items_folder";
    pub const NOT_FOUND: &str = "not_found";
    /// Another process holds the lock; trying again later may work.
    pub const ENGINE_BUSY: &str = "engine_busy";
    pub const WRITE_FAILED: &str = "write_failed";
    pub const INVALID_TRANSCRIPT: &str = "invalid_transcript";
    pub const INVALID_LANGUAGE: &str = "invalid_language";
}

/// The session a note is taken during, and when, in µs of the session's clock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct During {
    pub session: Uuid,
    pub t_us: i64,
}

/// A note as the lists show it.
#[derive(Clone, Debug, PartialEq)]
pub struct VoiceNote {
    pub id: String,
    pub created: WallTime,
    pub text: Option<String>,
    pub language: Option<String>,
    pub duration_s: f64,
    pub folder: PathBuf,
    pub audio: Option<PathBuf>,
    pub is_transcribed: bool,
    /// The id of the session it was taken during.
    pub session: Option<String>,
    /// Written, by an assistant or an automation, instead of said.
    pub is_typed: bool,
    /// `mcp` when an assistant wrote it.
    pub trigger: Option<String>,
    /// The router's and any other.
    pub tags: Vec<String>,
}

/// What [`VoiceNotes::route`] did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Routed {
    pub routing: NoteRouting,
    /// The tags the note has now, or would have.
    pub tags: Vec<String>,
    pub has_changed: bool,
}

/// Writes and reads devyat's notes: its folder of items and `<library>\Notes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceNotes {
    items: PathBuf,
    library: PathBuf,
    /// The library of before the app changed its name, where the folders of its notes stayed.
    former_library: Option<PathBuf>,
    trash: Trash,
}

impl VoiceNotes {
    /// `items` is [`crate::paths::SuitePaths::items`]; `library`, where the sessions go.
    pub fn new(items: Option<PathBuf>, library: PathBuf, trash: Trash) -> Result<Self> {
        let items = items.ok_or_else(|| {
            Error::new(
                code::NO_ITEMS_FOLDER,
                "No hay carpeta de elementos (NU9VE_ITEMS_DIR no es absoluta).",
            )
        })?;
        Ok(Self {
            items,
            library,
            former_library: None,
            trash,
        })
    }

    /// Also looks for the folders of the notes in `library`, [`crate::paths::Paths::former_library`].
    pub fn with_former_library(mut self, library: PathBuf) -> Self {
        self.former_library = Some(library);
        self
    }

    pub fn items_root(&self) -> &Path {
        &self.items
    }

    pub fn notes_folder(&self) -> PathBuf {
        self.library.join("Notes")
    }

    /// `Notes\<id>` of the library, or of the former one when only that has it.
    pub fn folder(&self, id: &str) -> PathBuf {
        let own = self.notes_folder().join(id);
        let former = self
            .former_library
            .as_ref()
            .map(|library| library.join("Notes").join(id));
        match former {
            Some(former) if !own.exists() && former.exists() => former,
            _ => own,
        }
    }

    fn writer(&self, app: &str) -> Result<Writer> {
        Writer::open(&self.items, app).map_err(|error| write_error(error.into()))
    }

    /// The writer of the folder that has the note.
    fn writer_of(&self, id: &str) -> Result<Writer> {
        let is_former = nu9ve_items::read_app(&self.items, FORMER_APP)
            .items
            .contains_key(id)
            && !nu9ve_items::read_app(&self.items, APP)
                .items
                .contains_key(id);
        self.writer(if is_former { FORMER_APP } else { APP })
    }

    /// Every live note by id, as its item, with the former app's.
    pub(crate) fn live(&self) -> BTreeMap<String, Value> {
        let mut items = nu9ve_items::read_app(&self.items, FORMER_APP).items;
        items.extend(nu9ve_items::read_app(&self.items, APP).items);
        items.retain(|_, item| item["kind"] == "note" && item["deleted"] != true);
        items
    }

    fn item(&self, id: &str) -> Result<Value> {
        self.live().remove(id).ok_or_else(not_found)
    }

    /// Starts a note: its item, still without audio, and its folder, which is returned with the id. It is written
    /// first so a note cut by a crash is found and finished at the next start.
    pub fn begin(&self, trigger: &str, during: Option<&During>) -> Result<(String, PathBuf)> {
        let mut fields = object(json!({
            "privacy": "personal",
            "source": {"trigger": trigger, "command": COMMAND},
            "body": {"input": "voice", "duration_s": 0},
        }));
        if let Some(during) = during {
            fields.insert(
                "refs".into(),
                json!([{
                    "rel": "during",
                    "target": {
                        "app": APP, "kind": "session", "id": during.session.to_lowercase(),
                    },
                    "t_us": during.t_us.max(0),
                }]),
            );
        }
        let id = self.create(fields)?;
        let folder = self.folder(&id);
        std::fs::create_dir_all(&folder)
            .map_err(|error| files::storage("crear", &folder, &error))?;
        Ok((id, folder))
    }

    /// Writes a new note with these fields and returns its id.
    pub(crate) fn create(&self, fields: Map<String, Value>) -> Result<String> {
        let item = self
            .writer(APP)?
            .create("note", fields)
            .map_err(write_error)?;
        Ok(item["id"].as_str().unwrap_or_default().to_owned())
    }

    fn update(&self, id: &str, changes: Value) -> Result<Value> {
        self.writer_of(id)?
            .update(id, object(changes))
            .map_err(write_error)
    }

    /// The audio is in its folder ([`AUDIO`]): the item gets its path, hash, size and length.
    pub fn attach_audio(&self, id: &str, duration_s: f64) -> Result<Value> {
        let item = self.item(id)?;
        let mut body = item["body"].as_object().cloned().unwrap_or_default();
        let duration = if duration_s.is_finite() {
            duration_s.max(0.0)
        } else {
            0.0
        };
        body.insert("input".into(), "voice".into());
        body.insert("duration_s".into(), duration.into());
        let audio = described("audio", &self.folder(id).join(AUDIO))?;
        self.update(id, json!({"files": [audio], "body": body}))
    }

    /// What a speech engine heard, a nu9ve-transcript-v1 document. It is kept in its normal form as
    /// [`TRANSCRIPT`], and the item gets `text`, `language` and `body.transcript`. An empty text is still a
    /// transcript: it says nothing was heard.
    pub fn attach_transcript(&self, id: &str, transcript: &Value) -> Result<Value> {
        if let Some(problem) = nu9ve_transcript::shape_problem(transcript) {
            return Err(Error::new(
                code::INVALID_TRANSCRIPT,
                format!("La transcripción no es válida ({problem})."),
            ));
        }
        let transcript = &nu9ve_transcript::normal(transcript);
        let item = self.item(id)?;
        let path = self.folder(id).join(TRANSCRIPT);
        files::replace(&path, &nu9ve_json::canonical(transcript))?;
        let mut attached: Vec<Value> = item["files"].as_array().cloned().unwrap_or_default();
        attached.retain(|file| file["role"] != "transcript");
        attached.push(described("transcript", &path)?);
        let mut body = item["body"].as_object().cloned().unwrap_or_default();
        let model = [&transcript["model"], &transcript["provider"]]
            .into_iter()
            .find_map(Value::as_str)
            .unwrap_or("speech");
        body.insert(
            "transcript".into(),
            json!({"model": model, "revision": transcript["revision"].as_str(), "final": true}),
        );
        let changes = json!({
            "files": attached,
            "body": body,
            "text": item_text(transcript["text"].as_str().unwrap_or_default()),
            "language": transcript["language"].as_str().filter(|tag| is_language(tag)),
        });
        self.update(id, changes)
    }

    /// Runs the router on a note's text and, when its tags change, writes them as a new version. `dry_run`
    /// writes nothing. `None` for a note that is not there. A note without text gets no tags.
    pub fn route(
        &self,
        id: &str,
        vocabulary: &NoteVocabulary,
        dry_run: bool,
    ) -> Result<Option<Routed>> {
        let Some(item) = self.live().remove(id) else {
            return Ok(None);
        };
        let existing = strings(&item["tags"]);
        let routing = router::route(item["text"].as_str().unwrap_or_default(), vocabulary);
        let tags = router::merged(&existing, &routing.tags);
        let has_changed = tags != existing;
        if has_changed && !dry_run {
            self.update(id, json!({"tags": tags}))?;
        }
        Ok(Some(Routed {
            routing,
            tags,
            has_changed,
        }))
    }

    /// Routes every note: how many changed, and how many could not be written.
    pub fn route_all(&self, vocabulary: &NoteVocabulary) -> (usize, usize) {
        let mut counts = (0, 0);
        for id in self.live().keys() {
            match self.route(id, vocabulary, false) {
                Ok(routed) => counts.0 += usize::from(routed.is_some_and(|note| note.has_changed)),
                Err(_) => counts.1 += 1,
            }
        }
        counts
    }

    /// Deletes a note: a version without content, which also purges its text from the log, and then its folder
    /// goes to the trash, from where its audio can be taken back.
    pub fn delete(&self, id: &str) -> Result<()> {
        self.writer_of(id)?.delete(id).map_err(write_error)?;
        self.trash.take(&self.folder(id))
    }

    /// The newest notes first.
    pub fn recent(&self, limit: usize) -> Vec<VoiceNote> {
        let mut notes: Vec<VoiceNote> = self
            .live()
            .values()
            .filter_map(|item| self.note(item))
            .collect();
        notes.sort_by(|a, b| (b.created, &b.id).cmp(&(a.created, &a.id)));
        notes.truncate(limit);
        notes
    }

    /// Voice notes cut before their audio was written. A written note has no audio and is never one.
    pub fn unfinished(&self) -> Vec<String> {
        self.live()
            .into_iter()
            .filter(|(_, item)| item["body"]["input"] != "typed" && file(item, "audio").is_none())
            .map(|(id, _)| id)
            .collect()
    }

    fn note(&self, item: &Value) -> Option<VoiceNote> {
        let id = item["id"].as_str()?;
        let owned = |value: &Value| value.as_str().map(str::to_owned);
        Some(VoiceNote {
            id: id.to_owned(),
            created: WallTime::parse(item["created_at"].as_str()?)?,
            text: owned(&item["text"]),
            language: owned(&item["language"]),
            duration_s: item["body"]["duration_s"].as_f64().unwrap_or_default(),
            folder: self.folder(id),
            audio: file(item, "audio").map(PathBuf::from),
            is_transcribed: item["body"]["transcript"].is_object(),
            session: session(item).map(str::to_owned),
            is_typed: item["body"]["input"] == "typed",
            trigger: owned(&item["source"]["trigger"]),
            tags: strings(&item["tags"]),
        })
    }
}

pub(crate) fn not_found() -> Error {
    Error::new(code::NOT_FOUND, "No hay una nota con ese id.")
}

fn write_error(error: WriterError) -> Error {
    match error {
        WriterError::Unknown(_) | WriterError::Refused("deleted_item") => not_found(),
        // What `nu9ve_fs::lock` gives when its time runs out.
        WriterError::Io(error) if error.kind() == std::io::ErrorKind::WouldBlock => Error::new(
            code::ENGINE_BUSY,
            "Otro proceso de devyat escribe las notas; inténtalo de nuevo.",
        ),
        error => Error::new(
            code::WRITE_FAILED,
            format!("No se pudo escribir la nota: {error}."),
        ),
    }
}

/// The fields of a literal object.
pub(crate) fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

pub(crate) fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_str().map(str::to_owned))
        .collect()
}

/// The path of the item's file with this role.
pub(crate) fn file<'a>(item: &'a Value, role: &str) -> Option<&'a str> {
    item["files"]
        .as_array()?
        .iter()
        .find(|file| file["role"] == role)?["path"]
        .as_str()
}

/// The session the item was taken during.
pub(crate) fn session(item: &Value) -> Option<&str> {
    item["refs"]
        .as_array()?
        .iter()
        .find(|reference| reference["rel"] == "during")?["target"]["id"]
        .as_str()
}

/// nu9ve-items-v1 §2.3.
fn described(role: &str, path: &Path) -> Result<Value> {
    let (hash, bytes) = files::hash(path)?;
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    Ok(json!({
        "role": role,
        "path": absolute.to_string_lossy(),
        "sha256": hash,
        "bytes": bytes,
    }))
}

/// `text` of an item: clean and within its 64 KiB. `None` when nothing is left.
pub(crate) fn item_text(raw: &str) -> Option<String> {
    let clean = text::clean(raw, true);
    let kept = text::prefix(&clean, nu9ve_items::MAX_TEXT);
    (!kept.is_empty()).then(|| kept.to_owned())
}

/// A BCP 47 tag as nu9ve-items-v1 §2 takes it.
pub(crate) fn is_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let primary = parts.next().unwrap_or_default();
    (2..=3).contains(&primary.len())
        && primary.bytes().all(|byte| byte.is_ascii_lowercase())
        && parts.all(|part| {
            (2..=8).contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric())
        })
}
