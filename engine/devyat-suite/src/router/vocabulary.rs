//! The words the router knows: the types, the destinations, the suite's apps, nüün's projects and the person's.

use super::{slug, words};
use std::path::Path;

/// Where in the start of a note a phrase counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Anywhere,
    /// At the start of a clause, or right after one of these words («en Nun», «para Cloud»): for words the
    /// transcription confuses with others, and for the types.
    Lead(&'static [&'static str]),
}

/// Some phrases, and the tag they give.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NoteTerm {
    pub tag: String,
    /// The folded words of each phrase; none is empty.
    pub(super) phrases: Vec<Vec<String>>,
    pub place: Place,
}

impl NoteTerm {
    pub fn new(tag: impl Into<String>, phrases: &[&str], place: Place) -> Self {
        Self {
            tag: tag.into(),
            phrases: phrases
                .iter()
                .map(|phrase| words(phrase))
                .filter(|phrase| !phrase.is_empty())
                .collect(),
            place,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteVocabulary {
    pub terms: Vec<NoteTerm>,
}

/// Tools of the suite without an app in `installed/` that a note can still be for. A note «para Clipper», to run
/// or automate, is not one «para neuf», to edit by eye.
pub const SUITE_TOOLS: [&str; 1] = ["clipper"];

/// Words that put an app right after them.
const APP_CUES: &[&str] = &["en", "para", "de", "del", "con", "sobre", "a"];
const PROJECT_CUES: &[&str] = &["en", "para", "de", "del", "con", "sobre", "a", "proyecto"];
/// Only these for a destination: «lo del Cloud» is the cloud, «para Cloud» is Claude.
const AGENT_CUES: &[&str] = &["para", "pidele", "dile", "pregunta", "preguntale", "pasale"];

const TYPES: [(&str, &[&str]); 4] = [
    (
        "tipo:tarea",
        &[
            "tarea",
            "pendiente",
            "hay que",
            "tengo que",
            "tenemos que",
            "hay q",
            "to do",
        ],
    ),
    (
        "tipo:idea",
        &[
            "idea",
            "se me ocurre",
            "se me ocurrio",
            "estoy pensando",
            "estaba pensando",
            "que tal si",
            "podriamos",
            "estaria bien",
            "seria bueno",
            "seria padre",
            "poder",
            "vamos a pensar",
        ],
    ),
    (
        "tipo:recordatorio",
        &[
            "recordatorio",
            "recuerdame",
            "recordar",
            "acuerdate",
            "no olvidar",
            "no olvides",
            "que no se me olvide",
        ],
    ),
    (
        "tipo:error",
        &["bug", "error", "falla", "fallo", "no funciona"],
    ),
];

const AGENTS: [(&str, &[&str]); 2] = [
    (
        "para:claude",
        &[
            "claude",
            "claude code",
            "clauloud",
            "claud",
            "cloud",
            "cloud code",
            "clod",
            "cloude",
            "clode",
        ],
    ),
    ("para:codex", &["codex", "codecs", "codec", "codex cli"]),
];

/// What the transcription makes of the suite's apps: the forms that are not ordinary words, which count
/// anywhere, and those that are.
type AppWords = (
    &'static str,
    &'static [&'static str],
    &'static [&'static str],
);
const APPS: [AppWords; 9] = [
    (
        "nuun",
        &["nuun", "nuunn"],
        &["non", "nun", "noon", "nunn", "nu un"],
    ),
    (
        "fractos",
        &["fractos", "fractus"],
        &["fracto", "fractal", "fractals", "fractales"],
    ),
    ("curado", &[], &["curado", "curada"]),
    (
        "devyat",
        &["stalker", "estalker", "devyat", "deviat", "debiat"],
        &["stocker", "stalke", "stoker"],
    ),
    (
        "soundbender",
        &["soundbender", "sound bender"],
        &["son bender", "sombender", "sound vendor"],
    ),
    ("neuf", &["neuf"], &["nef", "nuf"]),
    ("clipper", &["clipper", "cliper", "klipper", "kliper"], &[]),
    ("kyu", &["kyu"], &["kiu", "kiyu", "quiu"]),
    ("jiu", &["jiu"], &["yiu", "jiu jitsu"]),
];

impl NoteVocabulary {
    /// The types, the destinations, the installed `apps` and [`SUITE_TOOLS`], nüün's `projects`, and the
    /// person's `topics` (the `notes_topics` setting: a line of [`Self::custom`] each).
    pub fn standard(apps: &[String], projects: &[String], topics: &[String]) -> Self {
        let lead = |terms: &[(&str, &[&str])], cues: &'static [&'static str]| {
            terms
                .iter()
                .map(|(tag, phrases)| NoteTerm::new(*tag, phrases, Place::Lead(cues)))
                .collect::<Vec<_>>()
        };
        let mut terms = lead(&TYPES, &[]);
        terms.extend(lead(&AGENTS, AGENT_CUES));
        terms.extend(apps.iter().flat_map(|name| app(name)));
        for tool in SUITE_TOOLS {
            if !apps.iter().any(|name| name == tool) {
                terms.extend(app(tool));
            }
        }
        terms.extend(projects.iter().filter_map(|name| project(name)));
        terms.extend(Self::custom(&topics.join("\n")).0);
        Self { terms }
    }

    /// The person's words, one per line, and the lines that did not read:
    ///
    /// ```text
    /// orden y caos                  → tema:orden-y-caos
    /// cliente = cliente, la marca   → tema:cliente
    /// app:kyu = cu, kiu             → app:kyu (another alias of an app)
    /// ```
    ///
    /// Before `=`, the tag; after it, the words, separated by commas. `#` starts a comment.
    pub fn custom(text: &str) -> (Vec<NoteTerm>, Vec<String>) {
        let mut terms = Vec::new();
        let mut problems = Vec::new();
        for raw in text.lines() {
            let line = raw.split('#').next().unwrap_or_default().trim();
            if line.is_empty() {
                continue;
            }
            let (head, said) = line.split_once('=').unwrap_or((line, line));
            let phrases: Vec<&str> = said.split(',').collect();
            let term = custom_tag(head.trim())
                .map(|tag| NoteTerm::new(tag, &phrases, Place::Anywhere))
                .filter(|term| !term.phrases.is_empty());
            match term {
                Some(term) => terms.push(term),
                None => problems.push(line.to_owned()),
            }
        }
        (terms, problems)
    }
}

/// An app's terms: its name, and what the transcription makes of it.
fn app(name: &str) -> Vec<NoteTerm> {
    let tag = format!("app:{name}");
    let own = [name];
    let none: &[&str] = &[];
    let (anywhere, lead) = APPS
        .iter()
        .find(|(known, ..)| *known == name)
        .map_or((&own[..], none), |&(_, anywhere, lead)| (anywhere, lead));
    [(anywhere, Place::Anywhere), (lead, Place::Lead(APP_CUES))]
        .into_iter()
        .filter(|(phrases, _)| !phrases.is_empty())
        .map(|(phrases, place)| NoteTerm::new(tag.clone(), phrases, place))
        .collect()
}

/// A project of nüün by its name (`la-fabula-del-dron` is «la fábula del dron»). Fewer than four letters say too
/// little. A single word is often an ordinary one («finales»), so it needs its place.
fn project(name: &str) -> Option<NoteTerm> {
    let words = words(name);
    if words.iter().map(|word| word.chars().count()).sum::<usize>() < 4 {
        return None;
    }
    let place = if words.len() > 1 {
        Place::Anywhere
    } else {
        Place::Lead(PROJECT_CUES)
    };
    Some(NoteTerm::new(
        format!("proyecto:{}", slug(name)?),
        &[name],
        place,
    ))
}

/// `prefix:slug` as written, or `tema:<slug>` for a bare word.
fn custom_tag(head: &str) -> Option<String> {
    let prefixed = head
        .split_once(':')
        .and_then(|(prefix, rest)| Some(format!("{}:{}", slug(prefix)?, slug(rest)?)));
    let tag = match prefixed {
        Some(tag) => tag,
        None => format!("tema:{}", slug(head)?),
    };
    (tag.chars().count() <= 64).then_some(tag)
}

/// The suite's installed apps, devyat included: the names of the valid records in `installed/`
/// ([`crate::paths::SuitePaths::installed`]). It launches nothing.
pub fn installed_apps(folder: Option<&Path>) -> Vec<String> {
    let Some(folder) = folder else {
        return Vec::new();
    };
    let mut names: Vec<String> = std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let app = name.strip_suffix(".json")?;
            matches!(nu9ve_ipc::installed::read(folder, app), Ok(Some(Ok(_))))
                .then(|| app.to_owned())
        })
        // The record of before the app changed its name is this same app.
        .map(|app| {
            if app == crate::notes::FORMER_APP {
                crate::notes::APP.to_owned()
            } else {
                app
            }
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}
