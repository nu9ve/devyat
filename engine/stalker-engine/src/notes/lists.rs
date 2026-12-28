//! The notes that are kept, and what assistants changed in them.

use super::view::Phase;
use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::lock;
use crate::params::Params;
use serde_json::{Value, json};
use stalker_suite::notes::others::{OtherNote, others};
use stalker_suite::notes::{SpeechLanguage, VoiceNote};
use stalker_suite::router::{NoteVocabulary, installed_apps};
use stalker_suite::{AgentChanges, NotesEngine};
use std::sync::Arc;
use std::time::Duration;

/// As many as the Mac shows.
const RECENT: u64 = 12;
const CHANGES: u64 = 50;
/// The projects of nüün that classify a note are asked for again when they are older, as in the Mac.
const PROJECTS_AGE: Duration = Duration::from_secs(600);
/// Who undoes from Configuración, in the log of changes.
const PERSON: &str = "Tú, desde Stalker";

pub(super) fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "notes_recent" => {
            let limit = usize::try_from(params.count("limit", RECENT)?).unwrap_or(usize::MAX);
            engine.recent_notes(limit)
        }
        "note_delete" => engine.delete_note(params.text("id")?),
        "notes_classify" => engine.classify_notes(),
        "notes_language_set" => {
            // Without one, that of the machine or the suite.
            let value = params
                .optional_text("value")?
                .filter(|value| !value.is_empty());
            engine.set_note_language(value)
        }
        "notes_vocabulary" => {
            let apps = installed_apps(engine.paths.suite.installed.as_deref());
            let apps: Vec<&str> = apps.iter().map(|app| app_name(app)).collect();
            Ok(json!({"apps": apps}))
        }
        "agent_changes_recent" => engine.recent_agent_changes(),
        "agent_change_undo" => engine.undo_agent_change(params.text("id")?),
        _ => Err(crate::dispatch::unknown(method)),
    }
}

impl Engine {
    fn recent_notes(&self, limit: usize) -> Answer {
        let store = self.voice_notes()?;
        let mut shown: Vec<(VoiceNote, Option<OtherNote>)> = store
            .recent(limit)
            .into_iter()
            .map(|note| (note, None))
            .collect();
        shown.extend(
            others(store.items_root())
                .into_iter()
                .map(|other| (other.note.clone(), Some(other))),
        );
        shown.sort_by(|(a, _), (b, _)| (b.created, &b.id).cmp(&(a.created, &a.id)));
        shown.truncate(limit);
        let (current, transcribing) = {
            let inner = lock(&self.notes.inner);
            (inner.view.id.clone(), inner.transcribing.clone())
        };
        let topics = lock(&self.settings).notes_topics();
        let projects = self.shared.read(|state| state.archive_projects.clone());
        let notes: Vec<Value> = shown
            .iter()
            // The one being taken is not a note yet.
            .filter(|(note, _)| current.as_ref() != Some(&note.id))
            .map(|(note, other)| {
                let is_transcribing = transcribing.contains(&note.id);
                let mut row = row(note, &topics, &projects, is_transcribing);
                if let Some(other) = other {
                    row["origin"] = origin(other).into();
                    row["can_delete"] = false.into();
                }
                row
            })
            .collect();
        Ok(json!({"notes": notes}))
    }

    /// Its text goes away, also from the log; its folder, to the recycle bin.
    fn delete_note(&self, id: &str) -> Answer {
        if lock(&self.notes.inner).view.id.as_deref() == Some(id) {
            return Err(Failure::new(
                code::BUSY,
                "Esa nota se está grabando todavía.",
            ));
        }
        let deleted = self.voice_notes()?.delete(id);
        // Without its folder in the bin the note is gone all the same.
        self.notes_changed(match &deleted {
            Ok(()) => Some("Nota borrada; su carpeta está en la Papelera de reciclaje.".to_owned()),
            Err(_) => None,
        });
        deleted?;
        self.done()
    }

    /// The router again on every note, with the words there are now.
    fn classify_notes(&self) -> Answer {
        self.refresh_old_projects(PROJECTS_AGE);
        let (changed, failed) = self.voice_notes()?.route_all(&self.note_vocabulary());
        let mut status = match changed {
            0 => "Ninguna nota cambió de etiquetas.".to_owned(),
            1 => "1 nota cambió de etiquetas.".to_owned(),
            _ => format!("{changed} notas cambiaron de etiquetas."),
        };
        if failed > 0 {
            status += &format!(" {failed} no se pudieron escribir.");
        }
        self.notes_changed(Some(status));
        Ok(json!({"classified": changed}))
    }

    /// The apps of the suite, the projects that nüün gave last, and the person's words.
    pub(super) fn note_vocabulary(&self) -> NoteVocabulary {
        let apps = installed_apps(self.paths.suite.installed.as_deref());
        let projects = self.shared.read(|state| state.archive_projects.clone());
        let topics = lock(&self.settings).notes_topics();
        NoteVocabulary::standard(&apps, &projects, &topics)
    }

    fn set_note_language(&self, value: Option<&str>) -> Answer {
        let setting = SpeechLanguage::new(self.paths.suite.settings.clone());
        setting.set(value)?;
        let language = setting.resolve();
        self.change_notes(|inner| inner.view.language = language.into());
        self.done()
    }

    fn recent_agent_changes(&self) -> Answer {
        let answer = self.with_notes_engine(|engine| {
            engine.handle("agent_changes", &json!({"limit": CHANGES}), None)
        })?;
        let changes: Vec<Value> = answer.data["data"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|change| {
                json!({
                    "id": change["id"],
                    "at": change["at"],
                    "client": change["agent_untrusted"],
                    "tool": change["tool"],
                    "summary": change["summary"],
                    "can_undo": change["can_undo"],
                    "undone": change["undone"],
                })
            })
            .collect();
        Ok(json!({"changes": changes}))
    }

    fn undo_agent_change(&self, id: &str) -> Answer {
        self.with_notes_engine(|engine| engine.undo(id, PERSON))?;
        self.notes_changed(Some(
            "Cambio deshecho; la carpeta de la nota está en la Papelera de reciclaje.".to_owned(),
        ));
        self.done()
    }

    fn with_notes_engine<T>(
        &self,
        ask: impl FnOnce(&NotesEngine) -> stalker_session::Result<T>,
    ) -> Answer<T> {
        let notes = self.voice_notes()?;
        let changes = AgentChanges::new(self.paths.agent_changes());
        Ok(ask(&NotesEngine {
            notes: &notes,
            changes: &changes,
            // It is the person who asks.
            text_for_agents: true,
        })?)
    }

    /// The lists are not in the state: this says that they may be others, whoever changed them.
    pub(crate) fn notes_changed(&self, status: Option<String>) {
        self.change_notes(|inner| {
            inner.view.list_changes += 1;
            if inner.view.phase == Phase::Idle && status.is_some() {
                inner.view.status = status;
            }
        });
    }
}

fn row(note: &VoiceNote, topics: &[String], projects: &[String], is_transcribing: bool) -> Value {
    let tagged = |prefix: &str| {
        note.tags
            .iter()
            .find(|tag| tag.starts_with(prefix) && tag.len() > prefix.len())
            .map(|tag| (tag.as_str(), &tag[prefix.len()..]))
    };
    // What it is about, in the person's words, or else what kind of note it is.
    let topic = tagged("tema:").or_else(|| tagged("tipo:"));
    let title = topic.map(|(tag, slug)| {
        own_words(topics, |line| NoteVocabulary::custom(line).0, tag)
            .map(|line| head(line).to_owned())
            .unwrap_or_else(|| spaced(slug))
    });
    let project = tagged("proyecto:").map(|(tag, slug)| {
        own_words(
            projects,
            |name| NoteVocabulary::standard(&[], &[name.to_owned()], &[]).terms,
            tag,
        )
        .map_or_else(|| spaced(slug), str::to_owned)
    });
    json!({
        "id": note.id,
        "created_at": note.created.to_string(),
        "seconds": note.duration_s,
        "text": note.text,
        "language": note.language,
        "typed": note.is_typed,
        "by_assistant": note.trigger.as_deref() == Some("mcp"),
        "tags": note.tags,
        "topic": topic.map(|(_, slug)| slug),
        "topic_title": title,
        "project": project,
        // Null for a Stalker note of here.
        "origin": null,
        "path": note.audio.as_ref().unwrap_or(&note.folder).to_string_lossy(),
        "bundle": note.folder.to_string_lossy(),
        "has_audio": note.audio.is_some(),
        "session": note.session,
        "transcribing": is_transcribing,
        // With one and without text, nothing was heard in it.
        "transcribed": note.is_transcribed,
        "can_delete": true,
    })
}

/// Where a note that is only shown comes from: «Navi», «Navi · iPhone».
fn origin(other: &OtherNote) -> String {
    let app = app_name(&other.app);
    match &other.device {
        Some(device) => format!("{app} · {device}"),
        None => app.to_owned(),
    }
}

/// How the suite writes the names of its apps.
fn app_name(app: &str) -> &str {
    match app {
        "nuun" => "nüün",
        "soundbender" => "SoundBender",
        "stalker" => "Stalker",
        "fractos" => "Fractos",
        "neuf" => "Neuf",
        "kyu" => "Kyu",
        "navi" => "Navi",
        other => other,
    }
}

/// The first of these whose terms give the tag.
fn own_words<'a>(
    words: &'a [String],
    terms: impl Fn(&str) -> Vec<stalker_suite::router::NoteTerm>,
    tag: &str,
) -> Option<&'a str> {
    words
        .iter()
        .find(|line| terms(line).iter().any(|term| term.tag == tag))
        .map(String::as_str)
}

/// What a line of `notes_topics` says before its words, without the prefix.
fn head(line: &str) -> &str {
    let line = line.split('#').next().unwrap_or_default();
    let head = line.split('=').next().unwrap_or_default().trim();
    head.strip_prefix("tema:").unwrap_or(head).trim()
}

fn spaced(slug: &str) -> String {
    slug.replace('-', " ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use stalker_suite::WallTime;

    fn note(tags: &[&str]) -> VoiceNote {
        VoiceNote {
            id: "n1".to_owned(),
            created: WallTime::parse("2026-12-24T16:05:00Z").unwrap(),
            text: None,
            language: None,
            duration_s: 3.5,
            folder: "C:\\Videos\\Notes\\n1".into(),
            audio: None,
            is_transcribed: false,
            session: None,
            is_typed: false,
            trigger: None,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        }
    }

    #[test]
    fn a_row_says_its_topic_and_project_as_the_person_wrote_them() {
        let topics = ["Orden y Caos".to_owned(), "cliente = la marca".to_owned()];
        let projects = ["La fábula del dron".to_owned()];
        let tags = [
            "tipo:idea",
            "tema:orden-y-caos",
            "proyecto:la-fabula-del-dron",
        ];
        let shown = row(&note(&tags), &topics, &projects, false);
        assert_eq!(shown["topic"], "orden-y-caos");
        assert_eq!(shown["topic_title"], "Orden y Caos");
        assert_eq!(shown["project"], "La fábula del dron");
        assert_eq!(shown["path"], "C:\\Videos\\Notes\\n1");
        assert_eq!(shown["has_audio"], false);
        assert_eq!(shown["tags"], json!(tags));
        assert_eq!(
            (&shown["typed"], &shown["by_assistant"]),
            (&json!(false), &json!(false))
        );
        let written = VoiceNote {
            is_typed: true,
            trigger: Some("mcp".to_owned()),
            ..note(&[])
        };
        let shown = row(&written, &[], &[], false);
        assert_eq!(
            (&shown["typed"], &shown["by_assistant"]),
            (&json!(true), &json!(true))
        );

        // Words that are no longer there.
        let shown = row(&note(&["proyecto:otro-dron", "tipo:tarea"]), &[], &[], true);
        assert_eq!(shown["topic_title"], "tarea");
        assert_eq!(shown["project"], "otro dron");
        assert_eq!(shown["transcribing"], true);
        let shown = row(&note(&["app:kyu"]), &[], &[], false);
        assert_eq!(
            (&shown["topic"], &shown["project"]),
            (&Value::Null, &Value::Null)
        );
    }
}
