//! The maps Stalker gives a controller that has a profile, the first time it sees it.

use super::map::{Target, assign, text_argument};
use crate::actions::{
    Action, CAPTURE_NOTE, MARKER, NEXT_PIP_CORNER, NEXT_PRESET, PREVIOUS_PRESET, SCENE_WINDOW,
    SELECT_LOOK, SELECT_PRESET, SELECT_SCENE, TOGGLE_PIP, TOGGLE_RECORDING,
};
use crate::notes::NoteMode;
use nu9ve_midi::{DeviceMap, Profile, Zone, ZoneWhen};
use stalker_session::Uuid;

pub(super) const LAUNCHPAD: &str = "novation-launchpad-pro";
const DDJ_SB: &str = "pioneer-ddj-sb";

/// While Stalker records, these controls stay Stalker's with another app in front (nu9ve-surface-v1 §5).
pub(super) fn zones(profile: &str) -> Vec<Zone> {
    let controls: &[&str] = match profile {
        LAUNCHPAD => &["left-8", "left-2", "left-5"],
        DDJ_SB => &["deck-1-play-pause", "deck-1-cue"],
        _ => return Vec::new(),
    };
    vec![Zone {
        when: ZoneWhen::Recording,
        controls: controls.iter().map(|id| (*id).into()).collect(),
    }]
}

/// The map of `port`: the factory one of its profile, or an empty one to fill by learning.
pub fn device(
    profile: Option<&Profile>,
    port: &str,
    presets: &[Uuid],
    scenes: &[String],
) -> DeviceMap {
    let mut device = DeviceMap {
        matches: port.into(),
        profile: None,
        mappings: Vec::new(),
        zones: Vec::new(),
        modes: None,
    };
    let Some(profile) = profile else {
        return device;
    };
    // The alias this port has, so the map also finds a second port of the same name.
    let lower = port.to_lowercase();
    let mut aliases = profile.ports.iter();
    if let Some(alias) = aliases.find(|alias| lower.contains(&alias.to_lowercase())) {
        device.matches.clone_from(alias);
    }
    device.profile = Some(profile.id.clone());
    device.zones = zones(&profile.id);

    let mut set = |control: &str, action: &Action, argument: Option<&str>| {
        if profile.control(control).is_some() {
            let target = Target::Control(control.into());
            assign(&mut device, target, action.id, argument, None);
        }
    };
    match profile.id.as_str() {
        LAUNCHPAD => {
            // The edges for the recording and the presets: Record, Click and the arrows.
            set("left-8", &TOGGLE_RECORDING, None);
            set("left-2", &MARKER, None);
            set("top-3", &PREVIOUS_PRESET, None);
            set("top-4", &NEXT_PRESET, None);
            for (index, id) in presets.iter().take(8).enumerate() {
                let control = format!("right-{}", index + 1);
                set(&control, &SELECT_PRESET, Some(id.as_str()));
            }
            // The scene: its window on User, the PiP on Double and Duplicate, the scenes on the bottom row.
            set("top-8", &SCENE_WINDOW, None);
            set("left-7", &TOGGLE_PIP, None);
            set("left-6", &NEXT_PIP_CORNER, None);
            // A voice note while Quantise is held.
            set("left-5", &CAPTURE_NOTE, Some(NoteMode::Hold.name()));
            for (index, id) in scenes.iter().take(8).enumerate() {
                set(&format!("pad-1-{}", index + 1), &SELECT_SCENE, Some(id));
            }
        }
        DDJ_SB => {
            set("deck-1-play-pause", &TOGGLE_RECORDING, None);
            set("deck-1-cue", &MARKER, None);
            for (index, id) in presets.iter().take(4).enumerate() {
                let control = format!("deck-1-hot-cue-pad-{}", index + 1);
                set(&control, &SELECT_PRESET, Some(id.as_str()));
            }
        }
        _ => {}
    }
    device
}

/// A control learned for a voice note joins the zones of the recording: notes are taken while recording, often with
/// another app in front.
pub fn add_to_recording_zones(device: &mut DeviceMap, control: &str) {
    for zone in &mut device.zones {
        if zone.when == ZoneWhen::Recording && !zone.controls.iter().any(|id| id == control) {
            zone.controls.push(control.into());
        }
    }
}

/// Puts the favorite looks, in order, on the free pads of the second row; the scenes keep the bottom one. A pad with
/// another action keeps it and is skipped, and one with a look that is left over is cleared. Returns whether the map
/// changed.
pub fn sync_favorite_looks(device: &mut DeviceMap, favorites: &[String]) -> bool {
    if device.profile.as_deref() != Some(LAUNCHPAD) {
        return false;
    }
    let before = device.mappings.clone();
    let mut favorites = favorites.iter().map(String::as_str);
    for column in 1..=8 {
        let control = format!("pad-2-{column}");
        let mut mappings = device.mappings.iter();
        let current = mappings.find(|mapping| mapping.control.as_ref() == Some(&control));
        if current.is_some_and(|mapping| mapping.action != SELECT_LOOK.id) {
            continue;
        }
        let shown = current.map(text_argument);
        match favorites.next() {
            Some(look) if shown == Some(Some(look)) => {}
            Some(look) => {
                let target = Target::Control(control);
                assign(device, target, SELECT_LOOK.id, Some(look), None);
            }
            None => {
                device
                    .mappings
                    .retain(|mapping| mapping.control.as_ref() != Some(&control));
            }
        }
    }
    device.mappings != before
}
