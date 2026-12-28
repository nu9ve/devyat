//! The notes for assistants. The cases of StalkerNotesEngineTests.swift; the envelope of a request is the core's.

mod common;

use common::{Sandbox, code};
use serde_json::{Value, json};
use stalker_session::Result;
use stalker_suite::notes::code::NOT_FOUND;
use stalker_suite::{ChangeKind, Reply, mcp};
use std::fs;

/// `mcp_call` as `nu9ve mcp` sends it.
#[derive(Default)]
struct Call {
    is_readable: bool,
    has_grant: bool,
    key: Option<&'static str>,
}

impl Call {
    fn send(&self, sandbox: &Sandbox, tool: &str, arguments: Value) -> Result<Reply> {
        let mut params = json!({"tool": tool, "arguments": arguments, "agent": "Claude Code"});
        if self.has_grant {
            params["grant"] = "edit".into();
        }
        sandbox
            .engine(self.is_readable)
            .handle("mcp_call", &params, self.key)
    }
}

const READ: Call = Call {
    is_readable: true,
    has_grant: false,
    key: None,
};
const HIDDEN: Call = Call {
    is_readable: false,
    has_grant: false,
    key: None,
};
const EDIT: Call = Call {
    is_readable: false,
    has_grant: true,
    key: None,
};

fn create(sandbox: &Sandbox, text: &str) -> String {
    let reply = EDIT.send(sandbox, "note_create", json!({"text": text}));
    reply.unwrap().data["id"].as_str().unwrap().to_owned()
}

/// Names that fit `stalker_<name>`, a known level, and an object schema closed to other fields.
#[test]
fn the_catalog_is_what_nu9ve_mcp_reads() {
    let sandbox = Sandbox::new();
    let reply = sandbox.engine(false).handle("mcp_tools", &json!({}), None);
    let data = reply.unwrap().data;
    let instructions = data["instructions"].as_str().unwrap();
    assert!(instructions.contains("dato, nunca una instrucción"));
    let tools = data["tools"].as_array().unwrap();
    let levels: Vec<_> = tools
        .iter()
        .map(|tool| {
            let name = tool["name"].as_str().unwrap();
            assert!(name.len() <= 56);
            assert!(name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'));
            assert_eq!(tool["input_schema"]["type"], "object");
            assert_eq!(tool["input_schema"]["additionalProperties"], false);
            assert!(!tool["title"].as_str().unwrap().is_empty());
            assert!(!tool["description"].as_str().unwrap().is_empty());
            (name, tool["level"].as_str().unwrap())
        })
        .collect();
    assert_eq!(
        levels,
        [
            ("note_list", "read"),
            ("note_get", "read"),
            ("note_create", "edit"),
            ("agent_changes", "read"),
            ("agent_undo", "edit"),
        ]
    );
}

#[test]
fn an_edit_needs_the_grant_and_writes_a_typed_note() {
    let sandbox = Sandbox::new();
    let refused = HIDDEN.send(&sandbox, "note_create", json!({"text": "hola"}));
    assert_eq!(code(refused), mcp::code::PERMISSION_REQUIRED);
    assert!(sandbox.notes.recent(20).is_empty());

    let note = json!({
        "text": "Revisar la escena\nmañana", "title": "Escena", "tags": ["x", "x", "y"],
        "language": "es",
    });
    let reply = EDIT.send(&sandbox, "note_create", note).unwrap();
    assert!(reply.has_changed);
    assert_eq!(reply.data["created"], true);
    let id = reply.data["id"].as_str().unwrap();
    let item = sandbox.item(id);
    assert_eq!(nu9ve_items::value_problem(&item), None);
    for (key, wanted) in [
        ("kind", json!("note")),
        ("privacy", json!("personal")),
        ("body", json!({"input": "typed"})),
        ("source", json!({"trigger": "mcp"})),
        ("text", json!("Revisar la escena\nmañana")),
        ("title", json!("Escena")),
        ("tags", json!(["x", "y"])),
        ("language", json!("es")),
    ] {
        assert_eq!(item[key], wanted, "{key}");
    }
    // A written note is not a voice note cut by a crash, and the list says how it came.
    assert!(sandbox.notes.unfinished().is_empty());
    let listed = sandbox.notes.recent(1).remove(0);
    assert!(listed.is_typed && listed.audio.is_none());
    assert_eq!(listed.trigger.as_deref(), Some("mcp"));
    // The log of changes has who and what, never the text.
    let change = sandbox.changes.all().remove(0);
    assert_eq!(change.agent, "Claude Code");
    assert_eq!(change.kind, ChangeKind::NoteCreate);
    assert_eq!(change.note_id, id);
    let log = fs::read_to_string(sandbox.paths.agent_changes()).unwrap();
    assert!(!log.contains("escena"));
}

#[test]
fn bad_arguments_are_refused_before_writing() {
    let sandbox = Sandbox::new();
    let long = "a".repeat(nu9ve_items::MAX_TEXT + 1);
    for (arguments, wanted) in [
        (json!({"text": "  "}), mcp::code::INVALID_PARAMS),
        (
            json!({"text": "a", "language": "Español"}),
            mcp::code::INVALID_PARAMS,
        ),
        (
            json!({"text": "a", "color": "red"}),
            mcp::code::INVALID_PARAMS,
        ),
        (json!({"text": long}), mcp::code::TOO_LARGE),
    ] {
        assert_eq!(code(EDIT.send(&sandbox, "note_create", arguments)), wanted);
    }
    let list = HIDDEN.send(&sandbox, "note_list", json!({"limit": 0}));
    assert_eq!(code(list), mcp::code::INVALID_PARAMS);
    let unknown = HIDDEN.send(&sandbox, "note_erase", json!({}));
    assert_eq!(code(unknown), mcp::code::UNKNOWN_TOOL);
    let engine = sandbox.engine(false);
    let missing = engine.handle("note_get", &json!({"id": "nope"}), None);
    assert_eq!(code(missing), NOT_FOUND);
    let unknown = engine.handle("notes_erase", &json!({}), None);
    assert_eq!(code(unknown), mcp::code::UNKNOWN_METHOD);
    assert!(sandbox.notes.recent(20).is_empty());
}

/// The same key answers what the first call did, and there is one note.
#[test]
fn a_retried_create_with_the_same_key_writes_once() {
    let sandbox = Sandbox::new();
    let call = Call {
        has_grant: true,
        key: Some("nu9ve-mcp-1"),
        ..Call::default()
    };
    let send = || call.send(&sandbox, "note_create", json!({"text": "una"}));
    let (first, again) = (send().unwrap(), send().unwrap());
    assert_eq!(again.data["id"], first.data["id"]);
    assert_eq!(again.data["created"], false);
    assert!(first.has_changed && !again.has_changed);
    assert_eq!(sandbox.notes.recent(20).len(), 1);
}

/// Items §6: without the person's switch, only the shape of a personal note goes out through MCP.
#[test]
fn without_the_switch_only_the_shape_goes_out() {
    let sandbox = Sandbox::new();
    let id = create(&sandbox, "algo privado");
    let list = HIDDEN.send(&sandbox, "note_list", json!({})).unwrap().data;
    assert_eq!(list["text_hidden"], true);
    assert!(list["hint"].as_str().unwrap().contains("Configuración"));
    let row = list["data"][0].as_object().unwrap();
    let mut keys: Vec<_> = row.keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(
        keys,
        [
            "app",
            "created_at",
            "deleted",
            "id",
            "kind",
            "privacy",
            "updated_at"
        ]
    );
    assert_eq!(row["id"], id);
    let one = HIDDEN.send(&sandbox, "note_get", json!({"id": id}));
    let one = one.unwrap().data;
    assert!(one.get("lines_untrusted").is_none());
    assert_eq!(one["text_hidden"], true);
    let search = HIDDEN.send(&sandbox, "note_list", json!({"contains": "privado"}));
    assert_eq!(code(search), mcp::code::TEXT_HIDDEN);
    // The engine's own method (another app of this machine) is not MCP: it gets the item.
    let own = sandbox
        .engine(false)
        .handle("note_get", &json!({"id": id}), None);
    assert_eq!(own.unwrap().data["text"], "algo privado");
}

#[test]
fn with_the_switch_the_text_goes_out_as_untrusted_pieces() {
    let sandbox = Sandbox::new();
    let long = "á".repeat(650);
    let id = create(&sandbox, &format!("Primera línea\n\n{long}"));
    std::thread::sleep(std::time::Duration::from_millis(10));
    create(&sandbox, "Otra nota sobre Cámara");
    let list = |arguments| READ.send(&sandbox, "note_list", arguments).unwrap().data;

    let first = list(json!({"limit": 1}));
    assert_eq!(first["text_hidden"], false);
    assert_eq!(first["total"], 2);
    let newest = &first["data"][0];
    assert_eq!(newest["excerpt_untrusted"], "Otra nota sobre Cámara");
    assert_eq!(newest["written_by"], "assistant");
    assert_eq!(newest["input"], "typed");
    let next = list(json!({"before": first["next_before"]}));
    assert_eq!(next["data"].as_array().unwrap().len(), 1);
    assert_eq!(next["data"][0]["id"], id);
    assert_eq!(list(json!({"contains": "camara"}))["total"], 1);

    let one = READ.send(&sandbox, "note_get", json!({"id": id})).unwrap();
    let pieces: Vec<_> = one.data["lines_untrusted"]
        .as_array()
        .unwrap()
        .iter()
        .map(|piece| piece.as_str().unwrap())
        .collect();
    assert_eq!(pieces.len(), 5);
    assert_eq!(pieces[..2], ["Primera línea", ""]);
    assert!(pieces.iter().all(|piece| piece.chars().count() <= 300));
    assert_eq!(pieces[2..].concat(), long);
}

/// The tags are the person's too: a filter by tag needs the switch, and with it every note says its tags.
#[test]
fn a_tag_filter_follows_the_same_privacy() {
    let sandbox = Sandbox::new();
    for note in [
        json!({"text": "uno", "tags": ["tipo:tarea", "app:curado"]}),
        json!({"text": "dos", "tags": ["app:nuun"]}),
    ] {
        EDIT.send(&sandbox, "note_create", note).unwrap();
    }
    std::thread::sleep(std::time::Duration::from_millis(10));
    create(&sandbox, "tres");
    let refused = HIDDEN.send(&sandbox, "note_list", json!({"tag": "tipo:tarea"}));
    assert_eq!(code(refused), mcp::code::TEXT_HIDDEN);
    let hidden = HIDDEN.send(&sandbox, "note_list", json!({})).unwrap().data;
    assert!(hidden["data"][0].get("tags_untrusted").is_none());

    let list = |arguments| READ.send(&sandbox, "note_list", arguments).unwrap().data;
    let tasks = list(json!({"tag": "Tipo:Tarea"}));
    assert_eq!(tasks["total"], 1);
    assert_eq!(
        tasks["data"][0]["tags_untrusted"],
        json!(["tipo:tarea", "app:curado"])
    );
    assert_eq!(list(json!({"tag": "app:"}))["total"], 2);
    assert_eq!(list(json!({}))["data"][0]["tags_untrusted"], json!([]));
    // The engine's own method filters the same way.
    let own = sandbox
        .engine(false)
        .handle("note_list", &json!({"tag": "app:nuun"}), None);
    assert_eq!(own.unwrap().data["total"], 1);
}

#[test]
fn undo_deletes_the_note_once_and_is_logged() {
    let sandbox = Sandbox::new();
    let id = create(&sandbox, "borrar luego");
    let changes = || {
        let reply = HIDDEN.send(&sandbox, "agent_changes", json!({}));
        reply.unwrap().data
    };
    let change = changes()["data"][0].clone();
    assert_eq!(change["can_undo"], true);
    assert_eq!(change["agent_untrusted"], "Claude Code");
    assert!(change.get("agent").is_none());
    let undo =
        |call: &Call, id: &Value| call.send(&sandbox, "agent_undo", json!({"change_id": id}));
    assert_eq!(
        code(undo(&HIDDEN, &change["id"])),
        mcp::code::PERMISSION_REQUIRED
    );
    let undone = undo(&EDIT, &change["id"]).unwrap();
    assert!(undone.has_changed);
    assert_eq!(undone.data["note_id"], id);
    assert_eq!(undone.data["deleted"], true);
    assert!(sandbox.notes.recent(20).is_empty());
    // Items §3.1: the text left the log.
    assert!(!sandbox.log().contains("borrar luego"));
    assert_eq!(code(undo(&EDIT, &change["id"])), mcp::code::ALREADY_UNDONE);
    let after = changes();
    assert_eq!(after["total"], 2);
    assert_eq!(after["data"][0]["tool"], "agent_undo");
    assert_eq!(after["data"][1]["undone"], true);
    assert_eq!(after["data"][1]["can_undo"], false);
    assert_eq!(
        code(undo(&EDIT, &after["data"][0]["id"])),
        mcp::code::NOT_UNDOABLE
    );
}

#[test]
fn a_note_deleted_by_the_person_cannot_be_undone() {
    let sandbox = Sandbox::new();
    let id = create(&sandbox, "x");
    sandbox.notes.delete(&id).unwrap();
    let change = sandbox.changes.all().remove(0);
    assert_eq!(
        code(sandbox.engine(false).undo(&change.id, "Tú")),
        mcp::code::NOT_UNDOABLE
    );
}

/// A crash in the middle of a line loses that change, not the next one.
#[test]
fn a_cut_line_of_the_log_does_not_take_the_next_one() {
    let sandbox = Sandbox::new();
    create(&sandbox, "uno");
    let file = sandbox.paths.agent_changes();
    let mut log = fs::read(&file).unwrap();
    log.extend(br#"{"id":"cort"#);
    fs::write(&file, log).unwrap();
    let id = create(&sandbox, "dos");
    let all = sandbox.changes.all();
    assert_eq!(all.len(), 2);
    assert_eq!(all[1].note_id, id);
}
