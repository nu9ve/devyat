//! `notes digest`: the notes grouped by tag, to read in a console or hand to something else, after `NoteDigest` of
//! `NoteRouter.swift`. It only reads. A note with several tags is in each of their groups.

use super::PREFIXES;
use crate::notes::VoiceNote;
use crate::text::fold;
use crate::{WallTime, json};
use serde_json::{Value, json};
use std::cmp::Reverse;
use std::collections::BTreeMap;

const MONTHS: [&str; 12] = [
    "ene", "feb", "mar", "abr", "may", "jun", "jul", "ago", "sept", "oct", "nov", "dic",
];

/// From seconds since 1970 in UTC to the seconds that a clock on the wall shows, as `nu9ve_time::host_local`.
pub type Local<'a> = &'a dyn Fn(i64) -> i64;

#[derive(Clone, Debug, PartialEq)]
pub struct Group<'a> {
    /// `None` for the notes without tags.
    pub tag: Option<String>,
    pub notes: Vec<&'a VoiceNote>,
}

/// Since when: `12h`, `1d` or `2w` back from `now`, a day (`2026-12-14`, from its midnight here) or an RFC 3339
/// instant. `None` when it does not read.
pub fn since(text: &str, now: WallTime, local: Local) -> Option<WallTime> {
    let span = [
        ("h", 3_600_000.0),
        ("d", 86_400_000.0),
        ("w", 604_800_000.0),
    ]
    .into_iter()
    .find_map(|(unit, ms)| Some(text.strip_suffix(unit)?.parse::<f64>().ok()? * ms));
    if let Some(span) = span {
        return (span.is_finite() && span >= 0.0)
            .then(|| WallTime::from_unix_ms(now.unix_ms().saturating_sub(span as i64)));
    }
    if text.len() == 10 {
        let wall = WallTime::parse(&format!("{text}T00:00:00Z"))?.unix_ms() / 1000;
        // Twice: the offset at that midnight may not be the one of the first guess.
        let guess = wall - (local(wall) - wall);
        let midnight = wall - (local(guess) - guess);
        return Some(WallTime::from_unix_ms(midnight * 1000));
    }
    WallTime::parse(text)
}

/// The router's prefixes in their order, then any other tag, each by how many notes it has; last, the notes
/// without tags. `tag` keeps only that one, or those that start with it when it ends in `:`, and then there is no
/// group without tags.
pub fn groups<'a>(
    notes: &'a [VoiceNote],
    since: Option<WallTime>,
    tag: Option<&str>,
) -> Vec<Group<'a>> {
    let mut kept: Vec<&VoiceNote> = notes
        .iter()
        .filter(|note| since.is_none_or(|since| note.created >= since))
        .collect();
    kept.sort_by(|a, b| (b.created, &b.id).cmp(&(a.created, &a.id)));
    let wanted = tag.map(fold);
    let fits = |value: &str| {
        wanted.as_deref().is_none_or(|wanted| {
            let have = fold(value);
            if wanted.ends_with(':') {
                have.starts_with(wanted)
            } else {
                have == wanted
            }
        })
    };
    let mut by_tag: BTreeMap<&str, Vec<&VoiceNote>> = BTreeMap::new();
    for note in &kept {
        for value in note.tags.iter().filter(|value| fits(value)) {
            let group = by_tag.entry(value).or_default();
            // The same tag twice in a note counts once.
            if group.last().is_none_or(|last| last.id != note.id) {
                group.push(note);
            }
        }
    }
    let mut ordered: Vec<_> = by_tag.into_iter().collect();
    // Stable: those with as many notes stay by name.
    ordered.sort_by_key(|(tag, notes)| {
        let rank = PREFIXES.iter().position(|prefix| tag.starts_with(prefix));
        (rank.unwrap_or(PREFIXES.len()), Reverse(notes.len()))
    });
    let mut groups: Vec<Group> = ordered
        .into_iter()
        .map(|(tag, notes)| Group {
            tag: Some(tag.to_owned()),
            notes,
        })
        .collect();
    if tag.is_none() {
        kept.retain(|note| note.tags.is_empty());
        if !kept.is_empty() {
            groups.push(Group {
                tag: None,
                notes: kept,
            });
        }
    }
    groups
}

/// A heading per group and a line per note, with its date, its length and its whole text.
pub fn markdown(groups: &[Group], since: Option<WallTime>, total: usize, local: Local) -> String {
    let since = since.map_or_else(String::new, |since| {
        format!(" desde {}", when(since, local))
    });
    let noun = if total == 1 { "nota" } else { "notas" };
    let mut lines = vec![
        format!("# Notas de Stalker{since} · {total} {noun}"),
        String::new(),
    ];
    for group in groups {
        let name = group.tag.as_deref().unwrap_or("Sin etiqueta");
        lines.push(format!("## {name} ({})", group.notes.len()));
        lines.push(String::new());
        for note in &group.notes {
            let length = if note.is_typed {
                "escrita".to_owned()
            } else {
                clock(note.duration_s)
            };
            let text = match &note.text {
                Some(text) => text.replace('\n', " "),
                None if note.is_transcribed => "(sin texto)".to_owned(),
                None => "(sin transcripción)".to_owned(),
            };
            let others: Vec<&str> = note
                .tags
                .iter()
                .map(String::as_str)
                .filter(|tag| Some(*tag) != group.tag.as_deref())
                .collect();
            let others = if others.is_empty() {
                String::new()
            } else {
                format!(" · {}", others.join(" "))
            };
            let created = when(note.created, local);
            lines.push(format!("- {created} · {length} · {text}{others}"));
        }
        lines.push(String::new());
    }
    if groups.is_empty() {
        lines.push("No hay notas.".to_owned());
    }
    lines.join("\n")
}

/// `{since, total, groups: [{tag, notes: [{id, created_at, duration_s, typed, text, tags}]}]}` in one line, `tag`
/// null for the notes without tags.
pub fn ndjson(groups: &[Group], since: Option<WallTime>, total: usize) -> Vec<u8> {
    let groups: Vec<Value> = groups
        .iter()
        .map(|group| {
            let notes: Vec<Value> = group
                .notes
                .iter()
                .map(|note| {
                    json!({
                        "id": note.id,
                        "created_at": note.created.to_string(),
                        "duration_s": note.duration_s,
                        "typed": note.is_typed,
                        "text": note.text,
                        "tags": note.tags,
                    })
                })
                .collect();
            json!({"tag": group.tag, "notes": notes})
        })
        .collect();
    json::line(&json!({
        "since": since.map(|since| since.to_string()),
        "total": total,
        "groups": groups,
    }))
}

/// `1:05`.
pub fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// On the wall, as `24 dic 16:05`.
fn when(time: WallTime, local: Local) -> String {
    let wall = local(time.unix_ms().div_euclid(1000));
    // `2026-12-24T16:05:…`: the same writer with another clock.
    let text = WallTime::from_unix_ms(wall.saturating_mul(1000)).to_string();
    let part = |range: std::ops::Range<usize>| text.get(range).unwrap_or_default();
    let month = part(5..7).parse::<usize>().unwrap_or(1);
    let month = MONTHS[month.saturating_sub(1) % 12];
    let day = part(8..10).trim_start_matches('0');
    format!("{day} {month} {}", part(11..16))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const NOW: WallTime = WallTime::from_unix_ms(1_800_000_000_000);
    const HOUR: i64 = 3_600_000;

    fn utc(at: i64) -> i64 {
        at
    }

    fn note(id: &str, hours_ago: i64, text: Option<&str>, tags: &[&str]) -> VoiceNote {
        VoiceNote {
            id: id.to_owned(),
            created: WallTime::from_unix_ms(NOW.unix_ms() - hours_ago * HOUR),
            text: text.map(str::to_owned),
            language: None,
            duration_s: 65.0,
            folder: PathBuf::new(),
            audio: None,
            is_transcribed: text.is_some(),
            session: None,
            is_typed: false,
            trigger: None,
            tags: tags.iter().map(|tag| (*tag).to_owned()).collect(),
        }
    }

    fn notes() -> Vec<VoiceNote> {
        vec![
            note(
                "a",
                0,
                Some("Tarea en curado"),
                &["app:curado", "tipo:tarea"],
            ),
            note("b", 1, Some("Tarea\notra"), &["tipo:tarea"]),
            note("c", 2, None, &[]),
            note("d", 3, Some("Una idea"), &["tipo:idea", "mío"]),
        ]
    }

    fn tags<'a>(groups: &'a [Group]) -> Vec<Option<&'a str>> {
        groups.iter().map(|group| group.tag.as_deref()).collect()
    }

    #[test]
    fn groups_go_by_prefix_and_then_by_how_many() {
        let notes = notes();
        let all = groups(&notes, None, None);
        assert_eq!(
            tags(&all),
            [
                Some("tipo:tarea"),
                Some("tipo:idea"),
                Some("app:curado"),
                Some("mío"),
                None
            ]
        );
        let ids: Vec<_> = all[0].notes.iter().map(|note| note.id.as_str()).collect();
        assert_eq!(ids, ["a", "b"]);

        let recent = WallTime::from_unix_ms(NOW.unix_ms() - HOUR / 2);
        assert_eq!(groups(&notes, Some(recent), None)[0].notes.len(), 1);
        assert_eq!(
            tags(&groups(&notes, None, Some("APP:"))),
            [Some("app:curado")]
        );
        assert_eq!(tags(&groups(&notes, None, Some("mio"))), [Some("mío")]);
        assert!(groups(&notes, None, Some("app")).is_empty());
    }

    #[test]
    fn it_reads_as_markdown_and_as_json() {
        let notes = notes();
        let found = groups(&notes, None, Some("tipo:tarea"));
        let text = markdown(&found, Some(NOW), 2, &utc);
        assert!(
            text.starts_with(
                "# Notas de Stalker desde 15 ene 08:00 · 2 notas\n\n## tipo:tarea (2)\n"
            ),
            "{text}"
        );
        assert!(text.contains("- 15 ene 08:00 · 1:05 · Tarea en curado · app:curado\n"));
        assert!(text.contains(" · Tarea otra\n"));
        let empty = markdown(&[], None, 0, &utc);
        assert_eq!(empty, "# Notas de Stalker · 0 notas\n\nNo hay notas.");
        let silent = markdown(&groups(&notes, None, None), None, 4, &utc);
        assert!(silent.contains("## Sin etiqueta (1)\n"));
        assert!(silent.contains(" · (sin transcripción)\n"));

        let line = ndjson(&groups(&notes, None, None), None, 4);
        assert_eq!(line.last(), Some(&b'\n'));
        let value: Value = serde_json::from_slice(&line).unwrap();
        assert_eq!(value["since"], Value::Null);
        assert_eq!(value["total"], 4);
        assert_eq!(value["groups"][4]["tag"], Value::Null);
        assert_eq!(
            value["groups"][0]["notes"][0]["tags"],
            json!(["app:curado", "tipo:tarea"])
        );
    }

    #[test]
    fn since_reads_spans_days_and_instants() {
        let ago = |hours: i64| Some(WallTime::from_unix_ms(NOW.unix_ms() - hours * HOUR));
        assert_eq!(since("1d", NOW, &utc), ago(24));
        assert_eq!(since("12h", NOW, &utc), ago(12));
        assert_eq!(since("2w", NOW, &utc), ago(336));
        assert_eq!(
            since("2026-12-14", NOW, &utc),
            WallTime::parse("2026-12-14T00:00:00Z")
        );
        // Six hours behind: its midnight is six in the morning in UTC.
        assert_eq!(
            since("2026-12-14", NOW, &|at| at - 6 * 3600),
            WallTime::parse("2026-12-14T06:00:00Z")
        );
        assert_eq!(
            since("2026-12-14T10:00:00Z", NOW, &utc),
            WallTime::parse("2026-12-14T10:00:00Z")
        );
        for wrong in ["ayer", "xd", "-1d", "infd", "2026-13-41", ""] {
            assert_eq!(since(wrong, NOW, &utc), None, "{wrong}");
        }
    }
}
