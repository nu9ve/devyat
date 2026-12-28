//! `notes classify`, the router over every note, and `notes digest`, the notes by tag.

use super::arguments::{DigestOptions, Format};
use super::{FAILED, Outcome, WRONG_USE, nuun};
use devyat_session::Result;
use devyat_suite::router::{NoteVocabulary, digest as groups, installed_apps};
use devyat_suite::{Paths, Settings, Trash, VoiceNotes, WallTime};
use nu9ve_time::{DateTime, host_local};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
];
/// Characters of a note that its line shows.
const EXCERPT: usize = 70;

/// A note whose tags change gets a new version, unless it is a dry run.
pub(super) fn classify(is_dry_run: bool) -> Result<Outcome> {
    let paths = Paths::current()?;
    let store = store(&paths)?;
    let apps = installed_apps(paths.suite.installed.as_deref());
    let topics = Settings::open(paths.settings()).notes_topics();
    let own = NoteVocabulary::custom(&topics.join("\n")).0.len();
    let projects = nuun::projects(&paths);
    let vocabulary =
        NoteVocabulary::standard(&apps, projects.as_deref().unwrap_or_default(), &topics);
    let projects = projects.map_or_else(
        || "sin proyectos de nüün".to_owned(),
        |projects| format!("{} proyectos de nüün", projects.len()),
    );

    let mut text = format!(
        "Vocabulario: {} apps ({}) · {projects} · {own} palabras propias\n",
        apps.len(),
        apps.join(", ")
    );
    let mut errors = String::new();
    let mut count = Count::default();
    let mut notes = store.recent(usize::MAX);
    notes.reverse();
    for note in &notes {
        match store.route(&note.id, &vocabulary, is_dry_run) {
            // Deleted since the list was made.
            Ok(None) => {}
            Ok(Some(routed)) => {
                for tag in routed.routing.tags {
                    *count.tags.entry(tag).or_default() += 1;
                }
                count.changed += usize::from(routed.has_changed);
                let mark = match (routed.has_changed, is_dry_run) {
                    (false, _) => "=",
                    (true, true) => "→",
                    (true, false) => "✓",
                };
                let tags = if routed.tags.is_empty() {
                    "—".to_owned()
                } else {
                    routed.tags.join(" ")
                };
                text += &format!(
                    "{mark} {} · {tags} · {}\n",
                    when(note.created),
                    excerpt(note.text.as_deref())
                );
            }
            Err(error) => {
                count.failed += 1;
                errors += &format!("{}: {}\n", note.id, error.message);
            }
        }
    }
    text += &summary(notes.len(), &count, is_dry_run);
    Ok(Outcome {
        text,
        errors,
        code: if count.failed > 0 { FAILED } else { 0 },
    })
}

/// The notes, or how many they are since a day, grouped by tag. It writes nothing.
pub(super) fn digest(options: &DigestOptions) -> Result<Outcome> {
    let store = store(&Paths::current()?)?;
    let since = match &options.since {
        None => None,
        Some(text) => match groups::since(text, WallTime::now(), &host_local) {
            Some(since) => Some(since),
            None => {
                return Ok(Outcome::failed(
                    WRONG_USE,
                    "--since no se entiende: usa 12h, 1d, 2w, 2026-12-14 o una fecha RFC 3339.\n"
                        .to_owned(),
                ));
            }
        },
    };
    let notes = store.recent(usize::MAX);
    let found = groups::groups(&notes, since, options.tag.as_deref());
    // Each note once, though it is in several groups.
    let total = found
        .iter()
        .flat_map(|group| &group.notes)
        .map(|note| &note.id)
        .collect::<BTreeSet<_>>()
        .len();
    Ok(Outcome::said(match options.format {
        Format::Markdown => groups::markdown(&found, since, total, &host_local) + "\n",
        Format::Json => String::from_utf8_lossy(&groups::ndjson(&found, since, total)).into_owned(),
    }))
}

/// The audio of the notes is with the sessions, where the person has them.
fn store(paths: &Paths) -> Result<VoiceNotes> {
    let folder = super::library(paths).map_or_else(
        || paths.default_library.clone(),
        |library| PathBuf::from(library.output_directory),
    );
    Ok(
        VoiceNotes::new(paths.suite.items.clone(), folder, Trash::for_paths(paths))?
            .with_former_library(paths.former_library.clone()),
    )
}

#[derive(Default)]
struct Count {
    changed: usize,
    failed: usize,
    tags: BTreeMap<String, usize>,
}

fn summary(notes: usize, count: &Count, is_dry_run: bool) -> String {
    let what = if is_dry_run {
        "cambiarían (sin escribir: --dry-run)"
    } else {
        "con etiquetas nuevas"
    };
    let mut text = format!("{notes} notas · {} {what}", count.changed);
    if count.failed > 0 {
        text += &format!(" · {} con error", count.failed);
    }
    text.push('\n');
    if !count.tags.is_empty() {
        // The most used first; those used the same stay by name.
        let mut tags: Vec<_> = count.tags.iter().collect();
        tags.sort_by_key(|(_, times)| Reverse(**times));
        let tags: Vec<_> = tags
            .iter()
            .map(|(tag, times)| format!("{tag} {times}"))
            .collect();
        text += &format!("Etiquetas: {}\n", tags.join(" · "));
    }
    text
}

/// In local time, as `24 dic, 16:05`.
fn when(created: WallTime) -> String {
    let local = DateTime::fromtimestamp(created.timestamp().unix() as f64).wall;
    let month = MONTHS[usize::from(local.month().unsigned_abs()).saturating_sub(1) % 12];
    format!(
        "{} {month}, {:02}:{:02}",
        local.day(),
        local.hour(),
        local.minute()
    )
}

fn excerpt(text: Option<&str>) -> String {
    text.map_or_else(
        || "(sin texto)".to_owned(),
        |text| text.replace('\n', " ").chars().take(EXCERPT).collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_shows_the_start_of_the_note() {
        assert_eq!(excerpt(None), "(sin texto)");
        assert_eq!(excerpt(Some("uno\ndos")), "uno dos");
        assert_eq!(excerpt(Some(&"ñ".repeat(100))).chars().count(), EXCERPT);
    }

    #[test]
    fn the_summary_puts_the_most_used_tags_first() {
        let count = Count {
            changed: 2,
            failed: 1,
            tags: [("app:kyu", 1), ("tipo:idea", 3), ("app:nuun", 1)]
                .map(|(tag, times)| (tag.to_owned(), times))
                .into(),
        };
        assert_eq!(
            summary(4, &count, false),
            "4 notas · 2 con etiquetas nuevas · 1 con error\n\
             Etiquetas: tipo:idea 3 · app:kyu 1 · app:nuun 1\n"
        );
        assert_eq!(
            summary(0, &Count::default(), true),
            "0 notas · 0 cambiarían (sin escribir: --dry-run)\n"
        );
    }
}
