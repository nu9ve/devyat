//! Stalker's MIDI controller without the device: its map (nu9ve-controller-map-v1 §3), the factory ones, learning, and
//! what the interface shows of it. After `ControllerFactory` and `ControllerStore` of `StalkerActions.swift` and the
//! rules of `ControllerModel.swift`. Opening ports is of [`crate::midi`].

mod face;
mod factory;
mod learning;
mod map;

pub use face::{lights_json, message_text, profile_json};
pub use factory::{add_to_recording_zones, device, sync_favorite_looks};
pub use learning::{BASELINE_MS, Found, LIMIT_MS, Learning, POLL_MS, Step};
pub use map::{
    Assigned, Store, Target, assign, blank, device_index, find_mapping, for_port, remove,
    text_argument,
};

use nu9ve_midi::{MapFile, Profile, bundled_profiles};

/// The profiles of the core, with the names their ports have on Windows.
///
/// The core lists the Launchpad Pro's Standalone port by its CoreMIDI name. WinMM names a device's ports by their
/// order, and that one is the third. Not seen on a unit yet; it belongs in the core's profile.
pub fn profiles() -> Vec<Profile> {
    let mut profiles = bundled_profiles();
    if cfg!(windows) {
        for profile in &mut profiles {
            if profile.id == factory::LAUNCHPAD {
                profile.ports.push("MIDIIN3 (Launchpad Pro)".into());
            }
        }
    }
    profiles
}

/// The profile of a port: the one its device names in the map, or the first that knows the port.
pub fn profile_for<'a>(profiles: &'a [Profile], file: &MapFile, port: &str) -> Option<&'a Profile> {
    let named = file.device(port).and_then(|device| device.profile.as_ref());
    named
        .and_then(|id| profiles.iter().find(|profile| &profile.id == id))
        .or_else(|| profiles.iter().find(|profile| profile.matches(port)))
}

/// Which port to use: the first device of the map that is present, or else the first one with a profile.
pub fn choose<'a>(profiles: &[Profile], file: &MapFile, ports: &'a [String]) -> Option<&'a str> {
    let mapped = file
        .devices
        .iter()
        .find_map(|device| ports.iter().find(|port| device.matches_port(port)));
    mapped
        .or_else(|| {
            let mut ports = ports.iter();
            ports.find(|port| profiles.iter().any(|profile| profile.matches(port)))
        })
        .map(String::as_str)
}
