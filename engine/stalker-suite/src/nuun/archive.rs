//! Sessions that nüün already keeps a verified copy of.
//!
//! Stalker only shows them, as on the Mac: nüün frees them with a plan, after looking at what Clipper needs of them.

use super::{Conversation, failed};
use crate::files;
use serde_json::{Value, json};
use stalker_session::{
    MANIFEST, Result, SessionManifest, SessionProject, SessionStatus, Timestamp, Uuid,
};
use std::path::{Path, PathBuf};
use std::time::Duration;

const LIMIT: Duration = Duration::from_secs(60);
/// A bigger manifest is not Stalker's.
const MAX_MANIFEST: u64 = 1 << 20;

/// What nüün says of one session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub path: PathBuf,
    pub session_id: Option<Uuid>,
    pub is_completed: bool,
    pub is_archived: bool,
}

/// A session with a copy.
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub path: PathBuf,
    pub session_id: Uuid,
    pub created_at: Timestamp,
    pub seconds: Option<f64>,
    pub project: Option<SessionProject>,
    pub bytes: u64,
}

/// The sessions of `library` with a copy, the oldest first.
pub fn review(talk: &mut dyn Conversation, library: &Path) -> Result<Vec<Candidate>> {
    let root = library.to_string_lossy();
    let answer = talk.ask("captures", json!({"root": root}), LIMIT)?;
    let mut candidates: Vec<Candidate> = statuses(&answer)?
        .iter()
        .filter_map(|row| candidate(row, library))
        .collect();
    candidates.sort_by_key(|candidate| candidate.created_at.unix());
    Ok(candidates)
}

/// `{sessions: [...]}`. Anything else is an error, never an empty list.
pub fn statuses(answer: &Value) -> Result<Vec<Status>> {
    let rows = answer["sessions"]
        .as_array()
        .ok_or_else(|| failed("nüün respondió algo que no es la lista de sesiones."))?;
    rows.iter()
        .map(|row| {
            Some(Status {
                path: row["path"].as_str()?.into(),
                session_id: row["session_id"].as_str().and_then(Uuid::parse),
                is_completed: row["status"] == "completed",
                is_archived: row["archived"] == true,
            })
        })
        .collect::<Option<_>>()
        .ok_or_else(|| failed("nüün respondió una sesión sin ruta."))
}

/// `None` unless nüün has a copy of it, it is a folder right inside `library`, and its own manifest is one of
/// Stalker, complete and with the same id.
pub fn candidate(row: &Status, library: &Path) -> Option<Candidate> {
    if !row.is_archived || !row.is_completed {
        return None;
    }
    let reported = row.session_id.as_ref()?;
    let path = std::path::absolute(&row.path).ok()?;
    let is_session = path
        .extension()
        .is_some_and(|extension| extension == stalker_session::naming::EXTENSION);
    let is_inside = || Some(path.parent()?.canonicalize().ok()? == library.canonicalize().ok()?);
    // A link is not a folder here.
    let is_folder = || {
        std::fs::symlink_metadata(&path)
            .is_ok_and(|entry| entry.is_dir() && !entry.file_type().is_symlink())
    };
    if !is_session || !is_folder() || is_inside() != Some(true) {
        return None;
    }
    let bytes = files::read_capped(&path.join(MANIFEST), MAX_MANIFEST)
        .ok()
        .flatten()?;
    let manifest = SessionManifest::from_json(&bytes).ok()?;
    if manifest.producer != "stalker"
        || manifest.status != SessionStatus::Completed
        || manifest.session_id != *reported
    {
        return None;
    }
    Some(Candidate {
        bytes: size(&path),
        path,
        session_id: manifest.session_id,
        created_at: manifest.created_at,
        seconds: manifest.duration.map(|time| time.seconds()),
        project: manifest.project,
    })
}

/// What its files take, without following links.
fn size(folder: &Path) -> u64 {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| match entry.file_type() {
            Ok(kind) if kind.is_dir() => size(&entry.path()),
            Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |file| file.len()),
            _ => 0,
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::super::fake::FakeNuun;
    use super::super::retitle::testing::{finished, project};
    use super::*;

    fn row(path: &Path, id: &Uuid) -> Value {
        json!({"path": path.to_string_lossy(), "session_id": id.to_lowercase(),
               "status": "completed", "archived": true, "otro": 1})
    }

    fn nuun(rows: Vec<Value>) -> FakeNuun {
        FakeNuun::new(move |_, _| Ok(json!({"sessions": rows})))
    }

    #[test]
    fn only_complete_sessions_of_stalker_with_a_copy_are_offered() {
        let library = tempfile::tempdir().unwrap();
        let (path, manifest) = finished(library.path(), Some(project("Demo", "MX")));
        let id = &manifest.session_id;
        let good = row(&path, id);
        let changed = |key: &str, value: Value| {
            let mut row = good.clone();
            row[key] = value;
            row
        };
        let elsewhere = tempfile::tempdir().unwrap();
        let (outside, other) = finished(elsewhere.path(), None);
        let mut talk = nuun(vec![
            changed("archived", json!(false)),
            changed("archived", Value::Null),
            changed("status", json!("interrupted")),
            changed("session_id", json!(other.session_id.to_lowercase())),
            changed("session_id", Value::Null),
            row(&outside, &other.session_id),
            row(&library.path().join("nada.stalker"), id),
            good.clone(),
        ]);
        let found = review(&mut talk, library.path()).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, path);
        assert_eq!(found[0].session_id, *id);
        assert_eq!(found[0].project, manifest.project);
        assert!(found[0].bytes > 0);

        // Not Stalker's, although it says the same.
        let file = path.join(MANIFEST);
        let text = std::fs::read_to_string(&file).unwrap();
        let mut value: Value = serde_json::from_str(&text).unwrap();
        value["producer"] = json!("otro");
        std::fs::write(&file, value.to_string()).unwrap();
        assert!(
            review(&mut nuun(vec![good]), library.path())
                .unwrap()
                .is_empty()
        );
    }

    #[test]
    fn an_answer_that_is_not_the_list_is_an_error() {
        for wrong in [
            json!({}),
            json!([]),
            json!({"sessions": [{"archived": true}]}),
        ] {
            assert_eq!(
                statuses(&wrong).unwrap_err().code,
                super::super::code::FAILED
            );
        }
        assert_eq!(statuses(&json!({"sessions": []})).unwrap(), []);
    }
}
