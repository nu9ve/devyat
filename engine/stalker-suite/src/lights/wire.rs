//! What the agent answers (nu9ve-lights-v1 §2, §4, §5 and §8). A field that is missing or of another kind reads as
//! absent: a newer agent still reads.

use super::LightState;
use serde_json::Value;
use std::collections::BTreeMap;

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::to_owned)
}

fn string(value: &Value) -> String {
    text(value).unwrap_or_default()
}

fn list<T>(value: &Value, read: impl Fn(&Value) -> Option<T>) -> Vec<T> {
    value
        .as_array()
        .map(|items| items.iter().filter_map(read).collect())
        .unwrap_or_default()
}

fn texts(value: &Value) -> Vec<String> {
    list(value, text)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Bridge {
    pub id: String,
    pub name: Option<String>,
    pub model: Option<String>,
    /// `paired`, `needs_pairing` or `unreachable`.
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fixture {
    pub id: String,
    pub name: String,
    pub model: Option<String>,
    pub capabilities: Vec<String>,
    pub reachable: bool,
    /// What the device said it shows: never only what was sent (§8).
    pub state: LightState,
    /// What it should show once the commands on their way land, until a read confirms it.
    pub expected: Option<LightState>,
    /// `#rrggbb`, what it shows now; `None` when off.
    pub preview: Option<String>,
    pub needs_klap: bool,
    pub writable: Option<bool>,
    /// Why the agent cannot write it, in the person's words.
    pub read_only: Option<String>,
}

impl Fixture {
    fn read(value: &Value) -> Option<Self> {
        Some(Self {
            id: text(&value["id"])?,
            name: string(&value["name"]),
            model: text(&value["model"]),
            capabilities: texts(&value["capabilities"]),
            reachable: value["reachable"].as_bool().unwrap_or(false),
            state: LightState::read(&value["state"]),
            expected: value["expected"]
                .is_object()
                .then(|| LightState::read(&value["expected"])),
            preview: text(&value["preview"]),
            needs_klap: value["needs_klap"].as_bool().unwrap_or(false),
            writable: value["writable"].as_bool(),
            read_only: text(&value["read_only"]["message"]),
        })
    }

    /// The state read, with what is on its way.
    pub fn shown(&self) -> LightState {
        match &self.expected {
            Some(expected) => self.state.merge(expected),
            None => self.state.clone(),
        }
    }
}

/// A room or zone of a bridge, or a group of the suite.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Group {
    pub id: String,
    pub name: String,
    pub members: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Protocol {
    pub name: String,
    /// Its `code` and message.
    pub error: Option<(String, String)>,
}

/// The answer of `lights`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inventory {
    pub revision: u64,
    pub bridges: Vec<Bridge>,
    pub fixtures: Vec<Fixture>,
    pub groups: Vec<Group>,
    /// The holds that are on, with the fixtures of each (§6).
    pub holds: BTreeMap<String, Vec<String>>,
    pub protocols: Vec<Protocol>,
}

impl Inventory {
    /// `None` when it is not an inventory.
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            revision: value["revision"].as_u64()?,
            bridges: list(&value["bridges"], |bridge| {
                Some(Bridge {
                    id: text(&bridge["id"])?,
                    name: text(&bridge["name"]),
                    model: text(&bridge["model"]),
                    state: string(&bridge["state"]),
                })
            }),
            fixtures: list(&value["fixtures"], Fixture::read),
            groups: list(&value["groups"], |group| {
                Some(Group {
                    id: text(&group["id"])?,
                    name: string(&group["name"]),
                    members: texts(&group["members"]),
                })
            }),
            holds: value["holds"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(hold, fixtures)| (hold.clone(), texts(fixtures)))
                .collect(),
            protocols: list(&value["protocols"], |protocol| {
                let error = &protocol["error"];
                Some(Protocol {
                    name: text(&protocol["name"])?,
                    error: text(&error["code"]).map(|code| (code, string(&error["message"]))),
                })
            }),
        })
    }

    pub fn fixture(&self, id: &str) -> Option<&Fixture> {
        self.fixtures.iter().find(|fixture| fixture.id == id)
    }

    /// The system refuses the local network to the agent (§10.1).
    pub fn is_local_network_refused(&self) -> bool {
        self.protocols
            .iter()
            .any(|protocol| matches!(&protocol.error, Some((code, _)) if code == "local_network"))
    }
}

/// A look as Stalker sees it, with the layer it comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub id: String,
    pub title: String,
    /// `suite` or `app`.
    pub layer: String,
    pub color: Option<String>,
    /// Set when it recalls a scene of a bridge.
    pub scene: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransitionInfo {
    pub id: String,
    pub title: String,
}

/// `lights_looks`: ids in the order the app shows them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct View {
    pub favorites: Vec<String>,
    pub own: Vec<String>,
    pub chosen: Vec<String>,
    pub suite: Vec<String>,
    pub missing: Vec<String>,
    pub looks: Vec<Look>,
    pub transitions: Vec<TransitionInfo>,
}

impl View {
    /// `None` when it is not a view.
    pub fn read(value: &Value) -> Option<Self> {
        value["looks"].as_array()?;
        Some(Self {
            favorites: texts(&value["favorites"]),
            own: texts(&value["own"]),
            chosen: texts(&value["chosen"]),
            suite: texts(&value["suite"]),
            missing: texts(&value["missing"]),
            looks: list(&value["looks"], |look| {
                let id = text(&look["id"])?;
                Some(Look {
                    title: text(&look["title"]).unwrap_or_else(|| id.clone()),
                    layer: string(&look["layer"]),
                    color: text(&look["color"]),
                    scene: text(&look["scene"]),
                    id,
                })
            }),
            transitions: list(&value["transitions"], |transition| {
                let id = text(&transition["id"])?;
                Some(TransitionInfo {
                    title: text(&transition["title"]).unwrap_or_else(|| id.clone()),
                    id,
                })
            }),
        })
    }

    pub fn look(&self, id: &str) -> Option<&Look> {
        self.looks.iter().find(|look| look.id == id)
    }

    /// Favorites, then the app's own, the chosen of the suite and the rest of it. Each once.
    pub fn ordered(&self) -> Vec<&Look> {
        let mut looks: Vec<&Look> = Vec::new();
        let ids = [&self.favorites, &self.own, &self.chosen, &self.suite];
        for look in ids.into_iter().flatten().filter_map(|id| self.look(id)) {
            if !looks.iter().any(|other| other.id == look.id) {
                looks.push(look);
            }
        }
        looks
    }
}

/// A target the agent did not touch (§8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Skipped {
    pub target: String,
    pub reason: String,
    pub message: Option<String>,
}

/// What `lights_look_set` and `lights_set` did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sent {
    pub unreachable: Vec<String>,
    pub skipped: Vec<Skipped>,
}

impl Sent {
    pub fn read(value: &Value) -> Self {
        Self {
            unreachable: texts(&value["unreachable"]),
            skipped: list(&value["skipped"], |skipped| {
                Some(Skipped {
                    target: text(&skipped["target"])?,
                    reason: string(&skipped["reason"]),
                    message: text(&skipped["message"]),
                })
            }),
        }
    }
}

/// One event (§8). `kind` is `state`, `bridge`, `inventory`, `library`, `look`, `released` or `failed`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    pub seq: u64,
    pub kind: String,
    pub fixture: Option<String>,
    /// Only the fields that changed.
    pub state: Option<LightState>,
    pub reachable: Option<bool>,
    /// The agent's expectation after sending, before the bridge confirms.
    pub is_expected: bool,
    pub bridge: Option<String>,
    pub bridge_state: Option<String>,
    pub look: Option<String>,
    pub hold: Option<String>,
    pub target: Option<String>,
}

impl Event {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            seq: value["seq"].as_u64()?,
            kind: text(&value["type"])?,
            fixture: text(&value["fixture"]),
            state: value["state"]
                .is_object()
                .then(|| LightState::read(&value["state"])),
            reachable: value["reachable"].as_bool(),
            is_expected: value["expected"].as_bool().unwrap_or(false),
            bridge: text(&value["bridge"]),
            bridge_state: text(&value["bridge_state"]),
            look: text(&value["look"]),
            hold: text(&value["hold"]),
            target: text(&value["target"]),
        })
    }
}

/// The answer of `lights_events`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Events {
    pub revision: u64,
    /// The agent no longer has the events asked for: the inventory is read again.
    pub is_reset: bool,
    pub events: Vec<Event>,
}

impl Events {
    pub fn read(value: &Value) -> Option<Self> {
        Some(Self {
            revision: value["revision"].as_u64()?,
            is_reset: value["reset"].as_bool().unwrap_or(false),
            events: list(&value["events"], Event::read),
        })
    }

    /// The inventory or the library changed, or events were lost.
    pub fn needs_inventory(&self) -> bool {
        self.is_reset
            || self
                .events
                .iter()
                .any(|event| matches!(event.kind.as_str(), "inventory" | "library"))
    }
}
