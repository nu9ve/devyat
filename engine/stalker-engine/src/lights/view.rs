//! What `lights_view` answers: the page of the lights, from what the agent said last.

use serde_json::{Value, json};
use stalker_suite::lights::{Fixture, Look, Snapshot, library};

pub(super) fn json(snapshot: Option<&Snapshot>) -> Value {
    let none = Snapshot::default();
    let snapshot = snapshot.unwrap_or(&none);
    let inventory = &snapshot.inventory;
    let bridges: Vec<Value> = inventory
        .bridges
        .iter()
        .map(|bridge| {
            let name = bridge.name.as_deref().unwrap_or(&bridge.id);
            json!({"id": bridge.id, "name": name, "model": bridge.model, "state": bridge.state})
        })
        .collect();
    let protocols: Vec<Value> = inventory
        .protocols
        .iter()
        .map(|protocol| {
            // `local_network_refused` says that one, and how to fix it.
            let error = protocol.error.as_ref();
            let error = error.filter(|(code, _)| code != "local_network");
            // Some have only their code.
            let error =
                error.map(|(code, message)| if message.is_empty() { code } else { message });
            json!({"name": protocol.name, "error": error})
        })
        .collect();
    let looks: Vec<Value> = snapshot
        .looks()
        .into_iter()
        .map(|look| look_json(snapshot, look))
        .collect();
    let groups = inventory.groups.iter().map(|group| {
        let detail = match group.members.len() {
            1 => "1 luz".to_owned(),
            count => format!("{count} luces"),
        };
        target(snapshot, &group.id, &group.name, "group", &detail)
    });
    let fixtures = inventory.fixtures.iter().map(|fixture| {
        let detail = fixture_detail(fixture);
        target(snapshot, &fixture.id, &fixture.name, "fixture", &detail)
    });
    let targets: Vec<Value> = groups.chain(fixtures).collect();
    let missing = snapshot.view.as_ref().map(|view| view.missing.as_slice());
    json!({
        "bridges": bridges,
        "protocols": protocols,
        "local_network_refused": inventory.is_local_network_refused(),
        "looks": looks,
        "missing": missing.unwrap_or_default(),
        "targets": targets,
    })
}

fn look_json(snapshot: &Snapshot, look: &Look) -> Value {
    let origin = if look.scene.is_some() {
        "scene"
    } else if look.layer == library::SUITE {
        "suite"
    } else {
        "app"
    };
    let favorites = snapshot.view.as_ref().map(|view| &view.favorites);
    json!({
        "id": look.id,
        "title": look.title,
        "color": look.color,
        "origin": origin,
        "layer": look.layer,
        "favorite": favorites.is_some_and(|ids| ids.contains(&look.id)),
        "active": snapshot.last_look.as_ref() == Some(&look.id),
    })
}

fn target(snapshot: &Snapshot, id: &str, name: &str, kind: &str, detail: &str) -> Value {
    json!({
        "id": id,
        "name": name,
        "detail": detail,
        "kind": kind,
        "on": snapshot.is_on(id),
        "brightness": snapshot.brightness(id),
        "color": snapshot.preview(id),
        "reachable": snapshot.is_reachable(id),
    })
}

fn fixture_detail(fixture: &Fixture) -> String {
    let limit = Snapshot::read_only(fixture).or((!fixture.reachable).then_some("sin alcance"));
    let model = fixture.model.as_deref().filter(|model| !model.is_empty());
    let parts: Vec<&str> = model.into_iter().chain(limit).collect();
    parts.join(" · ")
}
