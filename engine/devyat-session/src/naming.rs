//! Folder names of the media naming contract v1: `YYMONDD-HHMMSS_DEVYAT_MM-SS_PAIS-PROYECTO[].devyat`,
//! `-N[]` on collision. The source and the extension are the producer's: a session of Stalker keeps `_STALKER_` and
//! `.stalker` when its project changes. Names are for people and ordering; identity is always `manifest.sessionID`.

use crate::{MediaTime, SessionProject, Timestamp};

/// Extension of every new session folder, without its dot.
pub(crate) const EXTENSION: &str = crate::capture_names::PRODUCERS[0];

const MONTHS: [&str; 12] = [
    "JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC",
];

/// The suite's slug, the one nüün names with. `None` when nothing remains or it is over 160 characters.
pub fn slug(value: &str) -> Option<String> {
    nu9ve_fs::slug_checked(value).ok()
}

/// Uppercase slug for a part of a name. `_` separates the parts, so inside one it becomes `-`.
pub fn tag(value: &str) -> Option<String> {
    slug(value).map(|slug| slug.to_uppercase().replace('_', "-"))
}

/// Capture start as wall clock at `utc_offset` seconds: `26OCT24-195850`.
pub fn stamp(created_at: Timestamp, utc_offset: i32) -> String {
    let c = created_at.civil(utc_offset);
    format!(
        "{:02}{}{:02}-{:02}{:02}{:02}",
        c.year.rem_euclid(100),
        MONTHS[c.month as usize - 1],
        c.day,
        c.hour,
        c.minute,
        c.second
    )
}

/// `MM-SS`, rounded half to even like Python's `round()`; minutes may exceed 59.
pub fn duration(seconds: Option<f64>) -> String {
    let total = seconds
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map_or(0, |seconds| seconds.round_ties_even() as u64);
    format!("{:02}-{:02}", total / 60, total % 60)
}

/// Name of a finished session with a project, `attempt` counting from 1. `None` when the project or the
/// country does not slug. `producer` is the manifest's.
pub fn bundle_name(
    producer: &str,
    created_at: Timestamp,
    session_duration: Option<MediaTime>,
    project: &SessionProject,
    utc_offset: i32,
    attempt: u32,
) -> Option<String> {
    let (country, name) = (tag(&project.country)?, tag(&project.name)?);
    let seconds = session_duration
        .filter(|time| time.is_valid())
        .map(MediaTime::seconds);
    Some(format!(
        "{}_{}_{}_{country}-{name}{}[].{producer}",
        stamp(created_at, utc_offset),
        producer.to_uppercase(),
        duration(seconds),
        collision(attempt, '-')
    ))
}

/// Name of a session from its first moment: `devyat_2026-10-24_19-58-50.devyat`.
pub(crate) fn provisional(created_at: Timestamp, utc_offset: i32, attempt: u32) -> String {
    let c = created_at.civil(utc_offset);
    format!(
        "{PROVISIONAL}{:04}-{:02}-{:02}_{:02}-{:02}-{:02}{}.{EXTENSION}",
        c.year,
        c.month,
        c.day,
        c.hour,
        c.minute,
        c.second,
        collision(attempt, '_')
    )
}

pub(crate) const PROVISIONAL: &str = "devyat_";
/// The one of the sessions of Stalker.
pub(crate) const FORMER_PROVISIONAL: &str = "Stalker_";

fn collision(attempt: u32, separator: char) -> String {
    if attempt > 1 {
        format!("{separator}{attempt}")
    } else {
        String::new()
    }
}
