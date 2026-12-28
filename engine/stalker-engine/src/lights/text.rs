//! What the lights tell the person.

use stalker_suite::lights::{AgentError, describe};

pub(super) const PRESS_THE_BUTTON: &str = "Pulsa el botón del puente Hue…";
pub(super) const NOT_PRESSED: &str = "No se pulsó el botón a tiempo. Vuelve a intentar.";
pub(super) const NO_AGENT: &str = "No hay un agente que sirva luces.";
pub(super) const NOTHING_TO_SAVE: &str = "No hay luces al alcance para guardar.";

pub(super) fn unreadable_looks(error: &AgentError) -> String {
    format!("No se pudieron leer los looks: {}", describe(error))
}

pub(super) fn on_air(problem: &str) -> String {
    format!("EN EL AIRE: {problem}")
}

pub(super) fn not_paired(error: &AgentError) -> String {
    format!("No se pudo emparejar: {}", describe(error))
}

pub(super) fn not_saved(error: &AgentError) -> String {
    format!("No se pudo guardar el look: {}", describe(error))
}
