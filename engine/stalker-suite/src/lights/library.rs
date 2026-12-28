//! Edits of a layer of the looks (nu9ve-lights-v1 §5), on its document: the agent validates it and writes it.

use super::wire::Inventory;
use super::{APP, LightState};
use crate::text;
use serde_json::{Map, Value, json};

/// The layer of the suite, and Stalker's own.
pub const SUITE: &str = "suite";
pub const OWN: &str = "app";

const MAX_ID: usize = 40;
const MAX_TITLE: usize = 64;
/// The most states a look can have.
const MAX_STATES: usize = 64;

/// A layer that has no file yet.
pub fn empty(layer: &str) -> Map<String, Value> {
    let mut document = Map::new();
    document.insert("contract".into(), json!("nu9ve-lights/1"));
    document.insert("layer".into(), json!(layer));
    if layer != SUITE {
        document.insert("app".into(), json!(APP));
    }
    document.insert("looks".into(), json!([]));
    document
}

/// The title as it is saved; `None` when nothing is left.
pub fn title(typed: &str) -> Option<String> {
    let title: String = text::clean(typed, false).chars().take(MAX_TITLE).collect();
    (!title.is_empty()).then_some(title)
}

/// An id from a title: lowercase letters, digits and dashes, not one of `taken`.
pub fn id(title: &str, taken: &[&str]) -> String {
    let mut slug = String::new();
    for c in text::fold(title).chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    slug.truncate(MAX_ID);
    let slug = match slug.trim_end_matches('-') {
        "" => "look",
        slug => slug,
    };
    if !taken.contains(&slug) {
        return slug.into();
    }
    let mut number = 2;
    loop {
        let candidate = format!("{slug}-{number}");
        if !taken.contains(&candidate.as_str()) {
            return candidate;
        }
        number += 1;
    }
}

/// What the lights within reach show now, as a look with one state for each. Off is only off. `None` when there is
/// no light within reach.
pub fn look(id: &str, title: &str, inventory: &Inventory) -> Option<Value> {
    let states: Vec<Value> = inventory
        .fixtures
        .iter()
        .filter(|fixture| fixture.reachable)
        .take(MAX_STATES)
        .map(|fixture| {
            let can = |capability: &str| fixture.capabilities.iter().any(|c| c == capability);
            let shown = &fixture.state;
            let mut state = LightState {
                on: Some(shown.on != Some(false)),
                ..LightState::default()
            };
            if state.on == Some(true) {
                state.brightness = shown.brightness.filter(|_| can("brightness"));
                state.xy = shown.xy.filter(|_| can("color"));
                if state.xy.is_none() {
                    state.mirek = shown.mirek.filter(|_| can("temperature"));
                }
            }
            json!({"target": fixture.id, "state": state.to_json()})
        })
        .collect();
    if states.is_empty() {
        return None;
    }
    let mut look = json!({"id": id, "title": title, "states": states});
    let mut colors = inventory.fixtures.iter().map(|fixture| &fixture.preview);
    if let Some(color) = colors.find_map(Option::as_ref) {
        look["color"] = json!(color);
    }
    Some(look)
}

/// Changes the list under `key`, made when it is not there.
fn edit<T>(
    object: &mut Map<String, Value>,
    key: &str,
    change: impl FnOnce(&mut Vec<Value>) -> T,
) -> T {
    let mut items = match object.remove(key) {
        Some(Value::Array(items)) => items,
        _ => Vec::new(),
    };
    let result = change(&mut items);
    object.insert(key.into(), Value::Array(items));
    result
}

/// Puts a look, instead of the one with its id.
pub fn add(document: &mut Map<String, Value>, look: Value) {
    edit(document, "looks", |looks| {
        looks.retain(|other| other["id"] != look["id"]);
        looks.push(look);
    });
}

/// Takes a look away, also from what the person chose. False when the layer does not have it.
pub fn remove(document: &mut Map<String, Value>, id: &str) -> bool {
    let is_removed = edit(document, "looks", |looks| {
        let before = looks.len();
        looks.retain(|look| look["id"] != id);
        looks.len() != before
    });
    if let Some(Value::Object(selection)) = document.get_mut("selection") {
        for key in ["show", "favorites"] {
            if let Some(Value::Array(ids)) = selection.get_mut(key) {
                ids.retain(|other| other != id);
            }
        }
    }
    is_removed
}

/// Makes a look a favorite, or no longer one: they go first in the controller and the menu.
pub fn toggle_favorite(document: &mut Map<String, Value>, id: &str) {
    let mut selection = match document.remove("selection") {
        Some(Value::Object(selection)) => selection,
        _ => Map::new(),
    };
    edit(&mut selection, "favorites", |favorites| {
        let before = favorites.len();
        favorites.retain(|other| other != id);
        if favorites.len() == before {
            favorites.push(json!(id));
        }
    });
    selection.entry("show").or_insert_with(|| json!([]));
    document.insert("selection".into(), Value::Object(selection));
}
