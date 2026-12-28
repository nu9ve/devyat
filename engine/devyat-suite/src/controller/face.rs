//! What the interface shows of the controller (`docs/windows-engine-api.md` §5.8).

use nu9ve_midi::{Kind, Light, Message, Motion, Profile};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;

pub fn profile_json(profile: &Profile) -> Value {
    let controls: Vec<Value> = profile
        .controls
        .iter()
        // A mirror is another address of a control that is already here.
        .filter(|control| control.mirror_of.is_none())
        .map(|control| {
            let kind = match control.kind {
                Kind::Note => "note",
                Kind::Cc => "cc",
                Kind::PitchBend => "pitch",
            };
            json!({"id": control.id, "label": control.label, "kind": kind, "grid": control.grid})
        })
        .collect();
    json!({
        "id": profile.id,
        "name": profile.name,
        "vendor": profile.vendor,
        "layout": profile.layout,
        "controls": controls,
    })
}

pub fn lights_json(lights: &BTreeMap<String, Light>) -> Value {
    let lights: Map<String, Value> = lights
        .iter()
        .map(|(control, light)| {
            let motion = match light.motion {
                Motion::Solid => "solid",
                Motion::Flash => "blink",
                Motion::Pulse => "pulse",
            };
            let color = light.color.map(|color| color.name());
            let light = json!({"color": color, "motion": motion, "dim": light.dim});
            (control.clone(), light)
        })
        .collect();
    Value::Object(lights)
}

/// A message, to see in Configuración that the controller is heard: «Record · CH 1 · CC 0x50 · 127».
pub fn message_text(message: &Message, profile: Option<&Profile>) -> String {
    let address = format!("{} · {}", message.key.label(), message.value);
    match profile.and_then(|profile| profile.control_by_key(message.key)) {
        Some(control) => format!("{} · {address}", control.label),
        None => address,
    }
}
