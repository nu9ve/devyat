//! What the controller tells the person.

pub(super) fn unreadable_map(problem: &str) -> String {
    format!(
        "No se pudieron leer las asignaciones del controlador; el archivo se conserva y no se escribe. {problem}"
    )
}

pub(super) fn unsaved_map(problem: &str) -> String {
    format!("No se pudieron guardar las asignaciones del controlador. {problem}")
}

pub(super) fn no_midi(problem: &str) -> String {
    format!("No se pudo abrir el MIDI de Windows: {problem}.")
}

pub(super) fn taken(port: &str) -> String {
    format!(
        "Otra app está usando «{port}». Ciérrala y vuelve a conectar el controlador, o apaga y prende Controles."
    )
}

pub(super) fn not_opened(port: &str, problem: &str) -> String {
    format!("No se pudo abrir «{port}»: {problem}.")
}

pub(super) fn other_mode(profile: &str) -> String {
    format!(
        "{profile} no está en el modo que Stalker conoce (el Launchpad, en Programmer). Sus controles esperan."
    )
}

/// WinMM gives a port to one program at a time, and the agent did not let this one go.
pub(super) fn not_lent(port: &str) -> String {
    format!(
        "Para aprender un control, Stalker tiene que abrir «{port}» un momento, y el agente de la suite lo está usando \
         con otra app. Cierra esa app y vuelve a intentarlo."
    )
}

pub(super) const NOT_CONNECTED: &str = "No hay un controlador conectado.";
pub(super) const NOTHING_FOUND: &str = "Todavía no hay un control que asignar.";
