//! How notes sort themselves. The cases of NoteRouterTests.swift, without the digest, which stays on the Mac.

mod common;

use common::Sandbox;
use serde_json::json;
use stalker_suite::router::{NoteVocabulary, installed_apps, merged, route};
use std::fs;
use tempfile::tempdir;

fn owned(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|&text| text.to_owned()).collect()
}

/// The suite's apps as on the person's machine, some of nüün's projects and some own words.
fn vocabulary() -> NoteVocabulary {
    NoteVocabulary::standard(
        &owned(&["curado", "fractos", "nuun", "soundbender", "stalker"]),
        &owned(&["la-fabula-del-dron", "finales", "dj"]),
        &owned(&[
            "orden y caos",
            "cliente = la marca, el cliente",
            "app:kyu = cu",
        ]),
    )
}

fn check(cases: &[(&str, &[&str])]) {
    let vocabulary = vocabulary();
    for (text, tags) in cases {
        assert_eq!(route(text, &vocabulary).tags, *tags, "{text}");
    }
}

/// The ways the person starts a note, from their own notes.
#[test]
fn the_start_of_a_note_gives_its_tags() {
    check(&[
        (
            "En curado, una función o playlist de orden y caos.",
            &["app:curado", "tema:orden-y-caos"],
        ),
        (
            "Para Stalker, hay que revisar la ola.",
            &["tipo:tarea", "app:stalker"],
        ),
        (
            "Para devyat, hay que revisar la ola.",
            &["tipo:tarea", "app:stalker"],
        ),
        (
            "Tarea: mandar el build a Fractos",
            &["tipo:tarea", "app:fractos"],
        ),
        ("Fractos… que las notas se vuelvan tareas", &["app:fractos"]),
        (
            "Hay que hacer en nüün la bandeja",
            &["tipo:tarea", "app:nuun"],
        ),
        (
            "Va, estoy pensando en un uso para las notas",
            &["tipo:idea"],
        ),
        ("Recuérdame subir el respaldo", &["tipo:recordatorio"]),
        (
            "Claude, en el grabador revisa por qué la escena tarda",
            &["para:claude"],
        ),
    ]);
}

/// No case, no accents, and what the transcription does with the names.
#[test]
fn aliases_and_folding_find_the_same_app() {
    check(&[
        (
            "Hay que hacer en Non la vista de notas",
            &["tipo:tarea", "app:nuun"],
        ),
        ("Para Nun: el filtro por proyecto", &["app:nuun"]),
        ("NÜÜN tiene que leer esto", &["app:nuun"]),
        ("Clauloud, revisa el MCP", &["para:claude"]),
        ("Cloud, mira esto", &["para:claude"]),
        ("Para Codex: corre las pruebas", &["para:codex"]),
        ("En sound bender falta el fade", &["app:soundbender"]),
    ]);
}

/// Ordinary words that look like a name only count where a name is said.
#[test]
fn ordinary_words_are_not_names() {
    check(&[
        ("Preparar la nube y todo eso lo del Cloud.", &[]),
        ("Nunca como si fuera el otro", &[]),
        ("Ya está curado el audio", &[]),
        ("Los finales de las notas se cortan", &[]),
        ("Nada de esto tiene tipo", &[]),
        ("", &[]),
    ]);
}

/// Only the start is read.
#[test]
fn only_the_first_sentence_is_read() {
    let long = format!("{}stalker", "palabra ".repeat(40));
    check(&[
        ("Una cosa sobre la luz. Luego, en curado, otra.", &[]),
        // A sentence of a word or three borrows the next one.
        ("Va. En curado falta el orden.", &["app:curado"]),
        (&long, &[]),
    ]);
}

#[test]
fn projects_of_nuun_and_the_project_field() {
    let routing = route("Para la fábula del dron, una toma más", &vocabulary());
    assert_eq!(routing.tags, ["proyecto:la-fabula-del-dron"]);
    assert_eq!(routing.project.as_deref(), Some("la-fabula-del-dron"));
    check(&[
        ("En finales, el corte del dron", &["proyecto:finales"]),
        // A name of fewer than four letters is never looked for.
        ("DJ, la mezcla de hoy", &[]),
        // One type and one project: the first said.
        (
            "Tarea, idea: en finales y en la fábula del dron",
            &["tipo:tarea", "proyecto:finales"],
        ),
    ]);
}

#[test]
fn the_persons_words() {
    check(&[
        ("El cliente quiere otro corte", &["tema:cliente"]),
        ("En cu falta el loop", &["app:kyu"]),
    ]);
    let text = "# comentario\nbien\n = nada\n:\nproyecto:Mi Corto = el corto  # nota";
    let (terms, problems) = NoteVocabulary::custom(text);
    let tags: Vec<_> = terms.iter().map(|term| &term.tag).collect();
    assert_eq!(tags, ["tema:bien", "proyecto:mi-corto"]);
    assert_eq!(problems, ["= nada", ":"]);
}

/// Computing again replaces only the router's tags: the others stay, first.
#[test]
fn merging_keeps_the_tags_that_are_not_the_routers() {
    assert_eq!(
        merged(
            &owned(&["urgente", "app:curado", "tipo:idea"]),
            &owned(&["tipo:tarea", "app:curado"])
        ),
        ["urgente", "tipo:tarea", "app:curado"]
    );
    assert_eq!(merged(&owned(&["urgente", "app:curado"]), &[]), ["urgente"]);
}

#[test]
fn clipper_and_neuf_are_separate_apps() {
    let vocabulary = NoteVocabulary::standard(&owned(&["neuf", "stalker"]), &[], &[]);
    let tags = |text| route(text, &vocabulary).tags;
    assert_eq!(
        tags("Para Clipper, que corte los silencios del lote"),
        ["app:clipper"]
    );
    assert_eq!(tags("En neuf, abrir la toma para editarla"), ["app:neuf"]);
    assert_eq!(
        tags("Hay que ver en clíper y en neuf el layout"),
        ["tipo:tarea", "app:clipper", "app:neuf"]
    );
}

#[test]
fn installed_apps_come_from_the_registry() {
    let folder = tempdir().unwrap();
    let record = json!({
        "contract": "nu9ve-installed/1", "app": "curado", "app_version": "0.1.0",
        "bundle": "/Applications/curado.app", "engine": "Contents/MacOS/curado", "serve": "lines",
        "profile_arg": false, "team_id": null, "written_at": "2026-12-15T06:52:09.364Z",
    })
    .to_string();
    for (name, body) in [
        ("curado.json", record.as_str()),
        ("roto.json", "{"),
        ("nota.txt", record.as_str()),
    ] {
        let path = folder.path().join(name);
        fs::write(&path, body).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
        }
    }
    assert_eq!(installed_apps(Some(folder.path())), ["curado"]);
    assert!(installed_apps(None).is_empty());
}

/// Routing writes the tags as one more version; again writes nothing, and a dry run never writes.
#[test]
fn routing_writes_one_version_with_the_tags() {
    let sandbox = Sandbox::new();
    let note = json!({"text": "Hay que hacer en Non la bandeja", "tags": ["urgente"]});
    let engine = sandbox.engine(true);
    let reply = engine.handle("note_create", &note, None).unwrap();
    let id = reply.data["id"].as_str().unwrap();
    let vocabulary = vocabulary();
    let wanted = ["urgente", "tipo:tarea", "app:nuun"];

    let dry = sandbox.notes.route(id, &vocabulary, true).unwrap().unwrap();
    assert!(dry.has_changed);
    assert_eq!(dry.tags, wanted);
    assert_eq!(sandbox.item(id)["rev"], 1);

    let wet = sandbox
        .notes
        .route(id, &vocabulary, false)
        .unwrap()
        .unwrap();
    assert!(wet.has_changed);
    let item = sandbox.item(id);
    assert_eq!(item["rev"], 2);
    assert_eq!(item["tags"], json!(wanted));
    assert_eq!(item["text"], note["text"]);

    let again = sandbox.notes.route(id, &vocabulary, false).unwrap();
    assert!(!again.unwrap().has_changed);
    assert_eq!(sandbox.notes.route_all(&vocabulary), (0, 0));
    assert_eq!(sandbox.item(id)["rev"], 2);
    assert_eq!(sandbox.notes.recent(1)[0].tags, wanted);
    assert_eq!(sandbox.notes.route("nada", &vocabulary, false), Ok(None));
}
