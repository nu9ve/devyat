//! Notes that sort themselves, without a model, after `NoteRouter.swift`: the start of a note, as the person says
//! it («En curado, …», «Tarea: …», «Claude, revisa…»), read against a [`NoteVocabulary`], gives its tags. What is
//! not said at the start stays untagged.
//!
//! The tags carry what they are in a prefix: `para:claude`, `tipo:tarea`, `app:curado`, `proyecto:<slug>`,
//! `tema:<slug>`. The project is a suggestion: the item's own `project` is the person's to set.

pub mod digest;
mod vocabulary;

pub use vocabulary::{NoteTerm, NoteVocabulary, Place, SUITE_TOOLS, installed_apps};

use crate::text::fold;

/// The router's own tags, computed again every time it runs. Any other tag is kept as it is.
pub const PREFIXES: [&str; 5] = ["para:", "tipo:", "app:", "proyecto:", "tema:"];
/// How much of a note is read: its first sentence, or two when the first is a word or three («Va.»), and never
/// more words than this.
const MAX_WORDS: usize = 30;
/// Tags the router gives at most.
const MAX_ROUTED: usize = 16;
/// Tags of an item at most (nu9ve-items-v1 §2).
const MAX_TAGS: usize = 64;
const MAX_SLUG: usize = 48;
/// Said at the start of a clause without meaning anything: skipped before looking for a type or a name.
const FILLERS: [&str; 19] = [
    "va", "vale", "ok", "okay", "bueno", "este", "eh", "oye", "mira", "si", "y", "entonces",
    "pues", "ah", "ya", "a ver", "o sea", "nota", "otra",
];

/// What the router says of one note.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NoteRouting {
    /// In order: destination, type, apps, project, the person's words.
    pub tags: Vec<String>,
    /// The project's slug, also in `tags`.
    pub project: Option<String>,
}

pub fn is_router_tag(tag: &str) -> bool {
    PREFIXES.iter().any(|prefix| tag.starts_with(prefix))
}

/// The tags of a note from its text. The same text and vocabulary always give the same.
pub fn route(text: &str, vocabulary: &NoteVocabulary) -> NoteRouting {
    let words = start(text);
    let leads = lead_positions(&words);
    let mut found: Vec<(&str, usize)> = Vec::new();
    for term in &vocabulary.terms {
        let Some(at) = first_match(term, &words, &leads) else {
            continue;
        };
        match found.iter_mut().find(|(tag, _)| *tag == term.tag) {
            Some((_, first)) => *first = at.min(*first),
            None => found.push((&term.tag, at)),
        }
    }
    // The order in which they are said.
    found.sort_by_key(|&(_, at)| at);
    let all = |prefix: &'static str| {
        found
            .iter()
            .map(|&(tag, _)| tag)
            .filter(move |tag| tag.starts_with(prefix))
    };
    let others = found
        .iter()
        .map(|&(tag, _)| tag)
        .filter(|tag| !PREFIXES[..4].iter().any(|prefix| tag.starts_with(prefix)));
    // One destination, one type and one project, the first said; every app and every word of the person.
    let project = all("proyecto:").next();
    let tags = all("para:")
        .take(1)
        .chain(all("tipo:").take(1))
        .chain(all("app:"))
        .chain(project)
        .chain(others)
        .take(MAX_ROUTED)
        .map(str::to_owned)
        .collect();
    NoteRouting {
        tags,
        project: project
            .and_then(|tag| tag.strip_prefix("proyecto:"))
            .map(str::to_owned),
    }
}

/// A note's tags after routing: the ones that are not the router's stay, first and as they were; the router's
/// are replaced by the new ones.
pub fn merged(existing: &[String], routed: &[String]) -> Vec<String> {
    let mut out: Vec<String> = existing
        .iter()
        .filter(|tag| !is_router_tag(tag))
        .cloned()
        .collect();
    for tag in routed {
        if !out.contains(tag) {
            out.push(tag.clone());
        }
    }
    out.truncate(MAX_TAGS);
    out
}

/// The folded words of a phrase.
pub(crate) fn words(text: &str) -> Vec<String> {
    fold(text)
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect()
}

/// A tag's slug: folded, words joined with `-`. `None` when nothing is left.
pub(crate) fn slug(text: &str) -> Option<String> {
    let joined = words(text).join("-");
    (!joined.is_empty()).then(|| joined.chars().take(MAX_SLUG).collect())
}

struct Word {
    text: String,
    /// First of the note, of a sentence, or after `,` `:` `;` or a dash.
    is_clause: bool,
}

/// The folded words of the first sentence, or two.
fn start(text: &str) -> Vec<Word> {
    let mut sentences: Vec<Vec<Word>> = vec![Vec::new()];
    let mut current = String::new();
    let mut is_clause = true;
    // The space at the end closes the last word.
    for c in fold(text).chars().chain([' ']) {
        if c.is_alphanumeric() {
            current.push(c);
            continue;
        }
        if !current.is_empty()
            && let Some(sentence) = sentences.last_mut()
        {
            sentence.push(Word {
                text: std::mem::take(&mut current),
                is_clause: std::mem::take(&mut is_clause),
            });
        }
        if matches!(c, '.' | '?' | '!' | '¿' | '¡' | '\n') {
            if sentences
                .last()
                .is_some_and(|sentence| !sentence.is_empty())
            {
                sentences.push(Vec::new());
            }
            is_clause = true;
        } else if matches!(c, ',' | ':' | ';' | '—' | '–' | '-') {
            is_clause = true;
        }
        if sentences.len() > 2 {
            break;
        }
    }
    let mut filled = sentences
        .into_iter()
        .filter(|sentence| !sentence.is_empty());
    let mut words = filled.next().unwrap_or_default();
    if words.len() <= 3 {
        words.extend(filled.next().unwrap_or_default());
    }
    words.truncate(MAX_WORDS);
    words
}

/// Where a lead phrase may start: the first word of each clause, and the next ones after its fillers.
fn lead_positions(words: &[Word]) -> Vec<bool> {
    let is_filler = |text: &str| FILLERS.contains(&text);
    let mut leads = vec![false; words.len()];
    for clause in (0..words.len()).filter(|&at| words[at].is_clause) {
        let mut at = clause;
        while at < words.len() {
            leads[at] = true;
            let pair = words
                .get(at + 1)
                .map(|next| format!("{} {}", words[at].text, next.text));
            if pair.is_some_and(|pair| is_filler(&pair)) {
                at += 2;
            } else if is_filler(&words[at].text) {
                at += 1;
            } else {
                break;
            }
        }
    }
    leads
}

fn first_match(term: &NoteTerm, words: &[Word], leads: &[bool]) -> Option<usize> {
    let fits = |at: usize| match term.place {
        Place::Anywhere => true,
        Place::Lead(cues) => leads[at] || (at > 0 && cues.contains(&words[at - 1].text.as_str())),
    };
    let phrases = term.phrases.iter().filter_map(|phrase| {
        words
            .windows(phrase.len())
            .enumerate()
            .find(|(at, window)| {
                window
                    .iter()
                    .zip(phrase)
                    .all(|(word, wanted)| word.text == *wanted)
                    && fits(*at)
            })
            .map(|(at, _)| at)
    });
    phrases.min()
}
