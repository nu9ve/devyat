//! The map of the controls and its file, `nu9ve\controllers\_\stalker.json` (nu9ve-surface-v1 §6): `_`, because
//! Stalker runs without a person's profile. The suite's agent reads the same file. The one of Stalker before 0.5
//! (`controllers.json` in its own folder) is copied once and left as it was.

use super::factory;
use crate::paths::Paths;
use crate::{files, json};
use nu9ve_midi::{Address, Color, DeviceMap, MapFile, Mapping, Profile};
use serde_json::{Value, json};
use stalker_session::{Error, Result, code};
use std::path::PathBuf;

/// More than any map a person makes.
const MAX_BYTES: u64 = 1024 * 1024;
const LEGACY: &str = "controllers.json";

/// What a mapping is on: a control of the profile, or the address of one it does not know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Control(String),
    Address(Address),
}

impl Target {
    pub fn of(mapping: &Mapping) -> Option<Self> {
        match &mapping.control {
            Some(id) => Some(Self::Control(id.clone())),
            None => mapping.key.map(Self::Address),
        }
    }

    /// As the person reads it. A control the profile no longer has says so.
    pub fn label(&self, profile: Option<&Profile>) -> String {
        match self {
            Self::Control(id) => match profile.and_then(|profile| profile.control(id)) {
                Some(control) => control.label.clone(),
                None => format!("{id} · no disponible"),
            },
            Self::Address(address) => address.key().label(),
        }
    }
}

pub fn text_argument(mapping: &Mapping) -> Option<&str> {
    mapping.argument.as_ref()?.as_text()
}

fn is_for(mapping: &Mapping, action: &str, argument: Option<&str>) -> bool {
    mapping.action == action && text_argument(mapping) == argument
}

/// The control of an action, if it has one.
pub fn find_mapping<'a>(
    device: &'a DeviceMap,
    action: &str,
    argument: Option<&str>,
) -> Option<&'a Mapping> {
    let mut mappings = device.mappings.iter();
    mappings.find(|mapping| is_for(mapping, action, argument))
}

/// Gives `target` this action, instead of the one it had. Without a color it keeps the one of the control.
pub fn assign(
    device: &mut DeviceMap,
    target: Target,
    action: &str,
    argument: Option<&str>,
    color: Option<Color>,
) {
    let is_same = |mapping: &Mapping| Target::of(mapping).as_ref() == Some(&target);
    let mut before = device.mappings.iter().filter(|mapping| is_same(mapping));
    let color = color.or_else(|| before.next()?.color);
    device.mappings.retain(|mapping| !is_same(mapping));
    let (control, key) = match target {
        Target::Control(id) => (Some(id), None),
        Target::Address(address) => (None, Some(address)),
    };
    device.mappings.push(Mapping {
        control,
        key,
        action: action.into(),
        argument: argument.map(Into::into),
        color,
    });
}

/// Takes an action away from every control. False when none had it.
pub fn remove(device: &mut DeviceMap, action: &str, argument: Option<&str>) -> bool {
    let before = device.mappings.len();
    device
        .mappings
        .retain(|mapping| !is_for(mapping, action, argument));
    device.mappings.len() != before
}

pub fn device_index(file: &MapFile, port: &str) -> Option<usize> {
    file.devices
        .iter()
        .position(|device| device.matches_port(port))
}

pub fn for_port<'a>(file: &'a mut MapFile, port: &str) -> Option<&'a mut DeviceMap> {
    file.devices
        .iter_mut()
        .find(|device| device.matches_port(port))
}

/// What another action had, and loses, when a control is given this one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Assigned<'a> {
    pub action: &'a str,
    pub argument: Option<&'a str>,
}

impl<'a> Assigned<'a> {
    /// The other action that `target` runs now.
    pub fn displaced(
        device: &'a DeviceMap,
        target: &Target,
        action: &str,
        argument: Option<&str>,
    ) -> Option<Self> {
        let mut mappings = device.mappings.iter();
        mappings
            .find(|mapping| Target::of(mapping).as_ref() == Some(target))
            .filter(|mapping| !is_for(mapping, action, argument))
            .map(|mapping| Self {
                action: &mapping.action,
                argument: text_argument(mapping),
            })
    }
}

/// Turned off and empty: what there is without a file.
pub fn blank() -> MapFile {
    MapFile {
        schema_version: MapFile::VERSION,
        enabled: false,
        devices: Vec::new(),
        classes: Vec::new(),
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Store {
    path: PathBuf,
    legacy: PathBuf,
}

impl Store {
    /// In the suite's folder, or in Stalker's own when the suite gives none.
    pub fn new(paths: &Paths) -> Self {
        let legacy = paths.support.join(LEGACY);
        Self {
            path: match &paths.suite.controllers {
                Some(folder) => folder.join("_").join("stalker.json"),
                None => legacy.clone(),
            },
            legacy,
        }
    }

    /// Without a file, a map that is off. One that does not read is an error, in words: it is never written over.
    /// The second value is whether it has to be saved: it came from the old place, or from before the zones.
    pub fn load(&self) -> std::result::Result<(MapFile, bool), String> {
        for path in [&self.path, &self.legacy] {
            let bytes = files::read_capped(path, MAX_BYTES).map_err(|error| error.to_string())?;
            let Some(bytes) = bytes else { continue };
            if bytes.len() as u64 > MAX_BYTES {
                return Err("El archivo es demasiado grande.".into());
            }
            let text = std::str::from_utf8(&bytes).map_err(|error| error.to_string())?;
            let mut file = MapFile::from_json(text)?;
            let has_new_zones = add_missing_zones(&mut file, text);
            return Ok((file, has_new_zones || *path != self.path));
        }
        Ok((blank(), false))
    }

    pub fn save(&self, file: &MapFile) -> Result<()> {
        let mut value = serde_json::to_value(file)
            .map_err(|error| Error::new(code::STORAGE, format!("{error}.")))?;
        // The core leaves an empty list out, and here it is what the person chose.
        for (index, device) in file.devices.iter().enumerate() {
            let has_factory = device
                .profile
                .as_deref()
                .is_some_and(|profile| !factory::zones(profile).is_empty());
            if device.zones.is_empty() && has_factory {
                value["devices"][index]["zones"] = json!([]);
            }
        }
        let mut bytes = json::pretty(&value);
        bytes.push(b'\n');
        files::replace(&self.path, &bytes)
    }
}

/// A map from before the zones gets the factory ones, once. `"zones": []` is the person's choice and stays.
fn add_missing_zones(file: &mut MapFile, text: &str) -> bool {
    let value: Value = serde_json::from_str(text).unwrap_or_default();
    let mut is_changed = false;
    for (index, device) in file.devices.iter_mut().enumerate() {
        let is_missing = value["devices"][index]["zones"].is_null();
        let Some(profile) = device.profile.as_deref().filter(|_| is_missing) else {
            continue;
        };
        let zones = factory::zones(profile);
        if !zones.is_empty() {
            device.zones = zones;
            is_changed = true;
        }
    }
    is_changed
}
