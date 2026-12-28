//! The notes for other apps and for assistants, after `StalkerNotesEngine.swift`: the engine's methods
//! [`METHODS`] and the catalog `nu9ve mcp` shows (`mcp_tools_v1`). The rules are nu9ve-mcp-v1's and those of
//! `docs/mcp.md`: levels, `_untrusted` strings, the person's grant to edit, and a log of what assistants changed,
//! with undo.
//!
//! Notes are personal. Through MCP only their shape goes out (no text, title, tags nor transcript) until the
//! person turns on `agents_notes_text`.

mod tools;

pub use tools::catalog;

use crate::agent_changes::{AgentChanges, Change, ChangeKind, is_undone};
use crate::notes::{self, VoiceNotes, is_language, item_text, object, session, strings};
use crate::text::{clean, fold};
use serde_json::{Map, Value, json};
use stalker_session::{Error, Result};
use std::collections::BTreeMap;
use tools::{HIDDEN_HINT, Level, TOOLS, schema};

/// What the engine passes to [`NotesEngine::handle`].
pub const METHODS: [&str; 7] = [
    "note_list",
    "note_get",
    "note_create",
    "agent_changes",
    "agent_undo",
    "mcp_tools",
    "mcp_call",
];
pub const CAPABILITY: &str = "mcp_tools_v1";

const DEFAULT_LIMIT: usize = 20;
const MAX_LIST: usize = 50;
const MAX_CHANGES: usize = 100;
/// `nu9ve mcp` bounds every `_untrusted` string to this; a longer text goes out in pieces.
const PIECE: usize = 300;

/// The `code` of the errors only this module gives; the rest are in [`crate::notes::code`].
pub mod code {
    pub const UNKNOWN_METHOD: &str = "unknown_method";
    pub const UNKNOWN_TOOL: &str = "unknown_tool";
    pub const INVALID_PARAMS: &str = "invalid_params";
    /// An edit without the person's grant.
    pub const PERMISSION_REQUIRED: &str = "permission_required";
    /// The person does not let assistants read the text.
    pub const TEXT_HIDDEN: &str = "text_hidden";
    pub const TOO_LARGE: &str = "too_large";
    pub const NOT_UNDOABLE: &str = "not_undoable";
    pub const ALREADY_UNDONE: &str = "already_undone";
}

/// The answer to a method, and whether a note changed, so the app reads its list again.
#[derive(Clone, Debug, PartialEq)]
pub struct Reply {
    pub data: Value,
    pub has_changed: bool,
}

impl From<Value> for Reply {
    fn from(data: Value) -> Self {
        Self {
            data,
            has_changed: false,
        }
    }
}

/// The notes as other programs reach them, with the setting as it is now.
#[derive(Clone, Copy, Debug)]
pub struct NotesEngine<'a> {
    pub notes: &'a VoiceNotes,
    pub changes: &'a AgentChanges,
    /// The person's `agents_notes_text`.
    pub text_for_agents: bool,
}

/// What came through MCP sees only what the person lets it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Caller {
    App,
    Assistant,
}

impl NotesEngine<'_> {
    /// Answers one of [`METHODS`]. `key` is the request's idempotency key: the same key creates one note.
    pub fn handle(&self, method: &str, params: &Value, key: Option<&str>) -> Result<Reply> {
        match method {
            "mcp_tools" => Ok(catalog().into()),
            "mcp_call" => self.call(params, key),
            _ if METHODS.contains(&method) => self.run(method, params, params, Caller::App, key),
            _ => Err(Error::new(
                code::UNKNOWN_METHOD,
                format!("El motor de Stalker no conoce {method}."),
            )),
        }
    }

    /// `{tool, arguments, agent, grant?}`. The server sends `grant: "edit"` only inside the time the person gave.
    fn call(&self, params: &Value, key: Option<&str>) -> Result<Reply> {
        let tool = TOOLS
            .iter()
            .find(|tool| params["tool"] == tool.name)
            .ok_or_else(|| Error::new(code::UNKNOWN_TOOL, "Stalker no tiene esa herramienta."))?;
        let none = json!({});
        let arguments = params.get("arguments").unwrap_or(&none);
        let given = arguments
            .as_object()
            .ok_or_else(|| invalid("arguments debe ser un objeto."))?;
        let known = &schema(tool.name)["properties"];
        if let Some(extra) = given.keys().find(|name| known.get(name).is_none()) {
            return Err(invalid(format!(
                "{extra} no es un argumento de {}.",
                tool.name
            )));
        }
        if tool.level == Level::Edit && params["grant"] != "edit" {
            return Err(Error::new(
                code::PERMISSION_REQUIRED,
                "Escribir en Stalker necesita el permiso de edición de la persona.",
            ));
        }
        self.run(tool.name, arguments, params, Caller::Assistant, key)
    }

    /// `envelope` is where the agent's name comes.
    fn run(
        &self,
        method: &str,
        params: &Value,
        envelope: &Value,
        caller: Caller,
        key: Option<&str>,
    ) -> Result<Reply> {
        let agent = agent_name(&envelope["agent"]);
        match method {
            "note_list" => self.list(params, caller).map(Reply::from),
            "note_get" => self.get(params, caller).map(Reply::from),
            "note_create" => self.create(params, &agent, caller, key),
            "agent_changes" => self.list_changes(params).map(Reply::from),
            _ => {
                let id = string(params, "change_id")?.ok_or_else(|| invalid("Falta change_id."))?;
                self.undo(id, &agent)
            }
        }
    }

    fn list(&self, params: &Value, caller: Caller) -> Result<Value> {
        let limit = limit(params, MAX_LIST)?;
        let before = string(params, "before")?
            .map(|text| {
                nu9ve_items::instant(text)
                    .ok_or_else(|| invalid("before no es una fecha RFC 3339."))
            })
            .transpose()?;
        let contains = string(params, "contains")?.map(fold);
        let tag = string(params, "tag")?.map(fold);
        let is_readable = caller == Caller::App || self.text_for_agents;
        if !is_readable && (contains.is_some() || tag.is_some()) {
            return Err(Error::new(
                code::TEXT_HIDDEN,
                "La persona no habilitó que los asistentes lean el texto de sus notas; no se puede buscar en él ni en sus etiquetas.",
            ));
        }
        let live = self.notes.live();
        let mut found: Vec<_> = live
            .iter()
            .filter_map(|(id, item)| {
                let created = nu9ve_items::instant(item["created_at"].as_str()?)?;
                Some((created, id, item))
            })
            .filter(|(created, ..)| before.is_none_or(|before| *created < before))
            .filter(|(.., item)| {
                contains.as_deref().is_none_or(|wanted| {
                    ["text", "title"]
                        .iter()
                        .any(|key| fold(item[key].as_str().unwrap_or_default()).contains(wanted))
                })
            })
            .filter(|(.., item)| tag.as_deref().is_none_or(|wanted| has_tag(item, wanted)))
            .collect();
        found.sort_by(|a, b| (b.0, b.1).cmp(&(a.0, a.1)));
        let page = &found[..limit.min(found.len())];
        let rows: Vec<Value> = page
            .iter()
            .map(|(.., item)| match caller {
                Caller::App => (*item).clone(),
                Caller::Assistant => Value::Object(view(item, is_readable, false)),
            })
            .collect();
        let mut data = object(json!({"data": rows, "total": found.len()}));
        if found.len() > limit
            && let Some((.., last)) = page.last()
        {
            data.insert("next_before".into(), last["created_at"].clone());
        }
        if caller == Caller::Assistant {
            say_hidden(&mut data, is_readable);
        }
        Ok(Value::Object(data))
    }

    fn get(&self, params: &Value, caller: Caller) -> Result<Value> {
        let id = string(params, "id")?.ok_or_else(|| invalid("Falta id."))?;
        let item = self.notes.live().remove(id).ok_or_else(notes::not_found)?;
        if caller == Caller::App {
            return Ok(item);
        }
        let mut data = view(&item, self.text_for_agents, true);
        say_hidden(&mut data, self.text_for_agents);
        Ok(Value::Object(data))
    }

    fn create(
        &self,
        params: &Value,
        agent: &str,
        caller: Caller,
        key: Option<&str>,
    ) -> Result<Reply> {
        let fields = typed_note(params, caller)?;
        let count = fields["text"].as_str().unwrap_or_default().chars().count();
        let (change, is_fresh) = self.changes.append(|existing| {
            // The same key answers what the first call did, without a second note.
            let done = existing.iter().find(|change| {
                key.is_some()
                    && change.idempotency_key.as_deref() == key
                    && change.kind == ChangeKind::NoteCreate
            });
            if let Some(done) = done {
                return Ok(done.clone());
            }
            let id = self.notes.create(fields)?;
            let summary = format!("Nota escrita ({count} caracteres)");
            let mut change = Change::new(agent, ChangeKind::NoteCreate, id, summary)?;
            change.idempotency_key = key.map(str::to_owned);
            Ok(change)
        })?;
        Ok(Reply {
            data: json!({
                "id": change.note_id,
                "change_id": change.id,
                "created": is_fresh,
                "summary": change.summary,
            }),
            has_changed: is_fresh,
        })
    }

    fn list_changes(&self, params: &Value) -> Result<Value> {
        let limit = limit(params, MAX_CHANGES)?;
        let all = self.changes.all();
        let live = self.notes.live();
        let rows: Vec<Value> = all
            .iter()
            .rev()
            .take(limit)
            .map(|change| {
                let mut row = object(change.to_value());
                let agent = row.remove("agent");
                row.insert("agent_untrusted".into(), agent.into());
                row.insert("undone".into(), is_undone(change, &all).into());
                row.insert("can_undo".into(), can_undo(change, &all, &live).into());
                Value::Object(row)
            })
            .collect();
        Ok(json!({"data": rows, "total": all.len()}))
    }

    /// Undoes a change by its id: the note an assistant wrote is deleted, and the undo is one more change. The
    /// person does it from Settings with `agent` «Tú» or the name the engine gives them.
    pub fn undo(&self, id: &str, agent: &str) -> Result<Reply> {
        let (change, _) = self.changes.append(|existing| {
            let target = existing
                .iter()
                .find(|change| change.id == id)
                .ok_or_else(|| {
                    Error::new(notes::code::NOT_FOUND, "No hay un cambio con ese id.")
                })?;
            if target.kind != ChangeKind::NoteCreate {
                return Err(Error::new(
                    code::NOT_UNDOABLE,
                    "Ese cambio ya es un deshacer.",
                ));
            }
            if is_undone(target, existing) {
                return Err(Error::new(
                    code::ALREADY_UNDONE,
                    "Ese cambio ya se deshizo.",
                ));
            }
            if !self.notes.live().contains_key(&target.note_id) {
                return Err(Error::new(
                    code::NOT_UNDOABLE,
                    "La nota ya no está (alguien la borró).",
                ));
            }
            self.notes.delete(&target.note_id)?;
            let mut summary = target.summary.chars();
            let first = summary.next().map(char::to_lowercase);
            let summary: String = "Deshecho: "
                .chars()
                .chain(first.into_iter().flatten())
                .chain(summary)
                .collect();
            let mut change = Change::new(agent, ChangeKind::Undo, target.note_id.clone(), summary)?;
            change.undoes = Some(id.to_owned());
            Ok(change)
        })?;
        Ok(Reply {
            data: json!({
                "change_id": change.id, "undid": id, "note_id": change.note_id, "deleted": true,
            }),
            has_changed: true,
        })
    }
}

/// The fields of a written note, checked.
fn typed_note(params: &Value, caller: Caller) -> Result<Map<String, Value>> {
    let raw = string(params, "text")?.ok_or_else(|| invalid("Falta text."))?;
    if raw.len() > nu9ve_items::MAX_TEXT {
        return Err(Error::new(code::TOO_LARGE, "El texto pasa de 64 KiB."));
    }
    let text = item_text(raw).ok_or_else(|| invalid("El texto está vacío."))?;
    let trigger = match caller {
        Caller::App => "automation",
        Caller::Assistant => "mcp",
    };
    let mut fields = object(json!({
        "privacy": "personal",
        "text": text,
        "body": {"input": "typed"},
        "source": {"trigger": trigger},
    }));
    if let Some(title) = string(params, "title")? {
        let title = clean(title, false);
        if title.chars().count() > 512 {
            return Err(invalid("title pasa de 512 caracteres."));
        }
        if !title.is_empty() {
            fields.insert("title".into(), title.into());
        }
    }
    if let Some(tags) = params.get("tags").filter(|tags| !tags.is_null()) {
        let list = tags
            .as_array()
            .filter(|list| list.len() <= 64)
            .ok_or_else(|| invalid("tags debe ser una lista de hasta 64."))?;
        let mut seen: Vec<String> = Vec::new();
        for tag in list {
            let tag = tag
                .as_str()
                .map(|tag| clean(tag, false))
                .filter(|tag| (1..=64).contains(&tag.chars().count()))
                .ok_or_else(|| invalid("Cada etiqueta tiene de 1 a 64 caracteres."))?;
            if !seen.contains(&tag) {
                seen.push(tag);
            }
        }
        if !seen.is_empty() {
            fields.insert("tags".into(), seen.into());
        }
    }
    if let Some(language) = string(params, "language")? {
        if !is_language(language) {
            return Err(invalid("language no es una etiqueta BCP 47."));
        }
        fields.insert("language".into(), language.into());
    }
    Ok(fields)
}

/// What an assistant sees of a note. Unless it may read, only the shape.
fn view(item: &Value, is_readable: bool, is_whole: bool) -> Map<String, Value> {
    let mut view: Map<String, Value> = [
        "app",
        "id",
        "kind",
        "privacy",
        "created_at",
        "updated_at",
        "deleted",
    ]
    .iter()
    .map(|&key| (key.to_owned(), item[key].clone()))
    .collect();
    if !is_readable && item["privacy"] != "public" {
        return view;
    }
    let body = &item["body"];
    let text = item["text"].as_str().unwrap_or_default();
    let is_assistants = item["source"]["trigger"] == "mcp";
    view.extend(object(json!({
        "input": body["input"],
        "duration_s": body["duration_s"],
        "transcribed": body["transcript"].is_object(),
        "language": item["language"],
        "written_by": if is_assistants { "assistant" } else { "person" },
        "session": session(item),
        "has_audio": notes::file(item, "audio").is_some(),
        "tags_untrusted": strings(&item["tags"]),
        "chars": text.chars().count(),
    })));
    if let Some(title) = item["title"].as_str() {
        view.insert("title_untrusted".into(), title.into());
    }
    if is_whole {
        view.insert("lines_untrusted".into(), pieces(text).into());
    } else if !text.is_empty() {
        let excerpt: String = text.replace('\n', " ").chars().take(PIECE).collect();
        view.insert("excerpt_untrusted".into(), excerpt.into());
    }
    view
}

/// The text in pieces of at most [`PIECE`] characters, one line after another; an empty piece is a blank line.
fn pieces(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    for line in text.split('\n') {
        let line: Vec<char> = line
            .chars()
            .map(|c| if c == '\t' { ' ' } else { c })
            .collect();
        if line.is_empty() {
            out.push(String::new());
        }
        out.extend(
            line.chunks(PIECE)
                .map(|piece| piece.iter().collect::<String>()),
        );
    }
    out
}

fn say_hidden(data: &mut Map<String, Value>, is_readable: bool) {
    data.insert("text_hidden".into(), (!is_readable).into());
    if !is_readable {
        data.insert("hint".into(), HIDDEN_HINT.into());
    }
}

/// Whether a note has the folded `wanted`, or a tag that starts with it when it ends in `:`.
fn has_tag(item: &Value, wanted: &str) -> bool {
    strings(&item["tags"]).iter().any(|tag| {
        let tag = fold(tag);
        if wanted.ends_with(':') {
            tag.starts_with(wanted)
        } else {
            tag == wanted
        }
    })
}

fn can_undo(change: &Change, all: &[Change], live: &BTreeMap<String, Value>) -> bool {
    change.kind == ChangeKind::NoteCreate
        && !is_undone(change, all)
        && live.contains_key(&change.note_id)
}

/// Who asked, clean and short.
fn agent_name(value: &Value) -> String {
    let name = clean(value.as_str().unwrap_or_default(), false);
    if name.is_empty() {
        "Un asistente".into()
    } else {
        name.chars().take(64).collect()
    }
}

fn invalid(message: impl Into<String>) -> Error {
    Error::new(code::INVALID_PARAMS, message)
}

fn string<'a>(params: &'a Value, name: &str) -> Result<Option<&'a str>> {
    match params.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(invalid(format!("{name} debe ser texto."))),
    }
}

fn limit(params: &Value, max: usize) -> Result<usize> {
    match params.get("limit") {
        None | Some(Value::Null) => Ok(DEFAULT_LIMIT),
        Some(value) => value
            .as_u64()
            .and_then(|limit| usize::try_from(limit).ok())
            .filter(|limit| (1..=max).contains(limit))
            .ok_or_else(|| invalid(format!("limit debe ser un entero de 1 a {max}."))),
    }
}
