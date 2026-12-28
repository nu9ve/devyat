//! The notes of the suite that are not of this devyat, to show them beside its own: the ones said to Navi in the
//! phone, and what the agent brought from the person's other devices (`_remote`, nu9ve-items-v1 §1.1).
//!
//! They are read only, and apart from [`super::VoiceNotes`] on purpose: what recovers, deletes, tags, hears or gives
//! notes to an assistant never sees them.

use super::{APP, COMMAND, FORMER_APP, VoiceNote, file, strings};
use crate::WallTime;
use nu9ve_items::{Source, join, read_sources};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub use nu9ve_items::REMOTE;

const NAVI: &str = "navi";
/// The tag Navi gives to what comes from the phone.
const MOBILE: &str = "source:mobile";

#[derive(Clone, Debug, PartialEq)]
pub struct OtherNote {
    /// Its `id` is `<app>/<id>`: another app may have the same one as a note of devyat (§5.1). `folder` is empty
    /// when its audio is not in this computer.
    pub note: VoiceNote,
    pub app: String,
    /// The device it was brought from, by its name.
    pub device: Option<String>,
}

/// All of them, in no order. `items` is [`crate::paths::SuitePaths::items`].
pub fn others(items: &Path) -> Vec<OtherNote> {
    let sources: Vec<Source> = read_sources(items)
        .into_iter()
        .filter(|source| [NAVI, APP, FORMER_APP].contains(&source.app.as_str()))
        .collect();
    let folders: Vec<(&str, Vec<&Value>)> = sources
        .iter()
        .map(|source| (source.path.as_str(), source.folder.items.values().collect()))
        .collect();
    let mut notes = BTreeMap::<String, OtherNote>::new();
    for (key, winner) in join(&folders).0 {
        let item = &winner.version;
        // Its own folders are what `VoiceNotes` reads.
        if [APP, FORMER_APP].contains(&winner.from.as_str())
            || item["kind"] != "note"
            || item["deleted"] == true
        {
            continue;
        }
        if key.app == NAVI && !is_mobile(item) {
            continue;
        }
        let source = sources.iter().find(|source| source.path == winner.from);
        let Some(other) = source.and_then(|source| read(source, item, &key.id)) else {
            continue;
        };
        // The receiver of Navi and the cloud may bring the same note of the phone, each with its own id.
        let phone = item["body"]["mobile_id"].as_str().unwrap_or(&key.id);
        let same = format!("{}/{}", key.app, phone.to_ascii_lowercase());
        let is_better = notes.get(&same).is_none_or(|known| {
            let worth = |other: &OtherNote| (other.note.audio.is_some(), other.note.text.is_some());
            worth(&other) > worth(known)
        });
        if is_better {
            notes.insert(same, other);
        }
    }
    notes.into_values().collect()
}

fn is_mobile(item: &Value) -> bool {
    item["source"]["command"] == COMMAND && strings(&item["tags"]).iter().any(|tag| tag == MOBILE)
}

fn read(source: &Source, item: &Value, id: &str) -> Option<OtherNote> {
    let owned = |value: &Value| value.as_str().map(str::to_owned);
    let created = [&item["body"]["captured_at"], &item["created_at"]]
        .into_iter()
        .find_map(|at| WallTime::parse(at.as_str()?))?;
    // The files of a replica are named as in the other device: a path that is here is another file.
    let audio = match source.remote {
        Some(_) => None,
        None => file(item, "audio")
            .map(PathBuf::from)
            .filter(|audio| audio.is_file()),
    };
    let device = source.remote.as_ref().map(|remote| {
        let name = remote.state.as_ref().and_then(|state| {
            let name = state["writer"]["name"].as_str()?.trim();
            (!name.is_empty()).then(|| name.to_owned())
        });
        name.unwrap_or_else(|| "otro dispositivo".to_owned())
    });
    Some(OtherNote {
        note: VoiceNote {
            id: format!("{}/{id}", source.app),
            created,
            text: owned(&item["text"]),
            language: owned(&item["language"]),
            duration_s: item["body"]["duration_s"].as_f64().unwrap_or_default(),
            folder: audio
                .as_deref()
                .and_then(Path::parent)
                .unwrap_or(Path::new(""))
                .to_path_buf(),
            audio,
            is_transcribed: item["body"]["transcript"].is_object(),
            session: None,
            is_typed: item["body"]["input"] == "typed",
            trigger: owned(&item["source"]["trigger"]),
            tags: strings(&item["tags"]),
        },
        app: source.app.clone(),
        device,
    })
}
