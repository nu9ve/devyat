//! The one system notification of Stalker, a session saved (nu9ve-notifications-v1), after `SessionNotice.swift`.
//! The session and the panel's notice are the truth; this is a copy the interface shows.

use std::path::{Path, PathBuf};

/// The kind, as the interface's queue keeps it (§2).
pub const KIND: &str = "session.saved";
/// One identifier per session folder: a repeat replaces, never doubles. The click comes back with it.
const PREFIX: &str = "session:";
/// The bounds of §4 and §8, in Unicode scalars.
const NAME_LIMIT: usize = 80;
const BODY_LIMIT: usize = 240;

/// What the interface shows, bounded and safe to show outside the app. It has no sound of its own: the end of a
/// recording already sounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionNotice {
    pub id: String,
    pub title: &'static str,
    /// The folder's name, and the detail on a second line.
    pub body: String,
}

impl SessionNotice {
    pub fn new(session: &Path, has_failed: bool, detail: &str) -> Self {
        let name = session.file_name().unwrap_or(session.as_os_str());
        let name = clean(&name.to_string_lossy(), NAME_LIMIT);
        let rest = clean(detail, BODY_LIMIT - name.chars().count() - 1);
        Self {
            id: format!("{PREFIX}{}", session.display()),
            title: if has_failed {
                "Sesión guardada con problemas"
            } else {
                "Grabación guardada"
            },
            body: if rest.is_empty() {
                name
            } else {
                format!("{name}\n{rest}")
            },
        }
    }

    /// The folder a clicked notification names, if it is one of Stalker's and still exists. Anything else opens
    /// nothing.
    pub fn folder(id: &str) -> Option<PathBuf> {
        let path = Path::new(id.strip_prefix(PREFIX)?);
        (path.is_absolute() && path.is_dir()).then(|| path.to_path_buf())
    }
}

/// §4: one line with single spaces, without control or bidi characters, full paths reduced to their last part,
/// and at most `limit` characters, the last one `…` when it is cut.
fn clean(text: &str, limit: usize) -> String {
    let is_bidi = |c: char| matches!(c, '\u{61c}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    let shown: String = text.chars().filter(|&c| !is_bidi(c)).collect();
    let words: Vec<&str> = shown
        .split(|c: char| c.is_control() || c.is_whitespace())
        .filter(|word| !word.is_empty())
        .map(last_part)
        .collect();
    let joined = words.join(" ");
    if joined.chars().count() <= limit {
        return joined;
    }
    let mut cut: String = joined.chars().take(limit.saturating_sub(1)).collect();
    if limit > 0 {
        cut.push('…');
    }
    cut
}

/// A full path keeps only its last part.
fn last_part(word: &str) -> &str {
    let bytes = word.as_bytes();
    let has_drive = bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && &bytes[1..3] == b":\\";
    let is_path = has_drive
        || ["/", "~/", "\\\\"]
            .iter()
            .any(|start| word.starts_with(start));
    if !is_path {
        return word;
    }
    word.rsplit(['/', '\\'])
        .find(|part| !part.is_empty())
        .unwrap_or("…")
}
