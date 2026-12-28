//! The project of the next session: what is typed, the name it gives and what is offered.

use crate::state::State;
use devyat_session::{SessionProject, Timestamp, capture_names, naming};
use std::collections::HashSet;

const MAX_SUGGESTIONS: usize = 10;

/// `None` without a name.
pub(crate) fn typed(name: &str, country: &str) -> Option<SessionProject> {
    let project = SessionProject::new(name, country);
    (!project.name.is_empty()).then_some(project)
}

/// The name the folder will have, with the length still to be known.
pub(crate) fn preview(state: &State) -> Option<String> {
    let project = state.typed_project()?;
    if project.validate().is_err() {
        return Some("Escribe proyecto y país (letras o números).".to_owned());
    }
    let now = Timestamp::now();
    naming::bundle_name(
        capture_names::PRODUCERS[0],
        now,
        None,
        &project,
        utc_offset(now),
        1,
    )
    .map(|name| name.replace("_00-00_", "_MM-SS_"))
}

/// The seconds local time is ahead of UTC at an instant.
fn utc_offset(at: Timestamp) -> i32 {
    let unix = at.unix();
    i32::try_from(nu9ve_time::host_local(unix) - unix).unwrap_or(0)
}

/// devyat's last project first, then the archive's, without repeats.
pub(crate) fn suggestions(state: &State) -> Vec<String> {
    let mut seen = HashSet::new();
    state
        .library
        .last_project
        .iter()
        .map(|project| &project.name)
        .chain(&state.archive_projects)
        .filter(|name| seen.insert(naming::tag(name).unwrap_or_else(|| (*name).clone())))
        .take(MAX_SUGGESTIONS)
        .cloned()
        .collect()
}
