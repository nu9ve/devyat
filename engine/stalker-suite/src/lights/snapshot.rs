//! What the lights actions read: the agent's inventory, the looks Stalker sees and the last one put.

use super::LightState;
use super::argument::{Command, LookArgument, StepArgument, Transition, next_brightness};
use super::color::preview;
use super::wire::{Event, Fixture, Inventory, Look, Sent, View};
use crate::actions::{Action, ArgumentKind};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Snapshot {
    pub inventory: Inventory,
    /// `None` until it is read, or when it failed.
    pub view: Option<View>,
    /// The last look any app put, until a light changes by hand or a hold is released.
    pub last_look: Option<String>,
}

impl Snapshot {
    pub fn new(inventory: Inventory, view: Option<View>, last_look: Option<String>) -> Self {
        Self {
            inventory,
            view,
            last_look,
        }
    }

    pub fn looks(&self) -> Vec<&Look> {
        self.view.as_ref().map(View::ordered).unwrap_or_default()
    }

    pub fn look(&self, id: &str) -> Option<&Look> {
        self.view.as_ref()?.look(id)
    }

    /// What a toggle or a step can name, with its name: rooms, zones and the suite's groups, then each fixture.
    pub fn targets(&self) -> impl Iterator<Item = (&str, &str)> {
        let groups = self.inventory.groups.iter();
        let fixtures = self.inventory.fixtures.iter();
        groups
            .map(|group| (group.id.as_str(), group.name.as_str()))
            .chain(fixtures.map(|fixture| (fixture.id.as_str(), fixture.name.as_str())))
    }

    pub fn target_name(&self, id: &str) -> Option<&str> {
        self.targets()
            .find(|(target, _)| *target == id)
            .map(|(_, name)| name)
    }

    /// The members of a group, or the fixture itself.
    pub fn fixtures(&self, target: &str) -> Vec<&Fixture> {
        match self
            .inventory
            .groups
            .iter()
            .find(|group| group.id == target)
        {
            Some(group) => group
                .members
                .iter()
                .filter_map(|id| self.inventory.fixture(id))
                .collect(),
            None => self.inventory.fixture(target).into_iter().collect(),
        }
    }

    /// Any of its fixtures is on, counting what is on its way.
    pub fn is_on(&self, target: &str) -> bool {
        self.fixtures(target)
            .iter()
            .any(|fixture| fixture.shown().on == Some(true))
    }

    pub fn is_reachable(&self, target: &str) -> bool {
        self.fixtures(target)
            .iter()
            .any(|fixture| fixture.reachable)
    }

    /// Of its brightest lit fixture; `None` when all are off.
    pub fn brightness(&self, target: &str) -> Option<f64> {
        self.fixtures(target)
            .iter()
            .map(|fixture| fixture.shown())
            .filter(|state| state.on == Some(true))
            .filter_map(|state| state.brightness)
            .max_by(f64::total_cmp)
    }

    /// `#rrggbb` of what the target shows now, with what is on its way: its first lit fixture's.
    pub fn preview(&self, target: &str) -> Option<String> {
        self.fixtures(target)
            .iter()
            .find_map(|fixture| match fixture.expected {
                None => fixture.preview.clone(),
                Some(_) => preview(&fixture.shown(), fixture.preview.as_deref()),
            })
    }

    /// Why the agent cannot write a fixture now, in the person's words; `None` when it can.
    pub fn read_only(fixture: &Fixture) -> Option<&str> {
        if fixture.writable != Some(false) && !fixture.needs_klap {
            return None;
        }
        let said = fixture.read_only.as_deref().filter(|text| !text.is_empty());
        Some(said.unwrap_or(if fixture.needs_klap {
            "Kasa con KLAP: sólo lectura"
        } else {
            "sólo lectura"
        }))
    }

    /// Whether a hold is on, by what the agent said.
    pub fn holds(&self, hold: &str) -> bool {
        self.inventory.holds.contains_key(hold)
    }

    /// Follows the agent's events. `inventory` and `library` need a new read.
    pub fn apply(&mut self, events: &[Event]) {
        for event in events {
            self.apply_one(event);
            self.inventory.revision = self.inventory.revision.max(event.seq);
        }
    }

    fn apply_one(&mut self, event: &Event) {
        match event.kind.as_str() {
            "state" => {
                let id = event.fixture.as_deref();
                let mut fixtures = self.inventory.fixtures.iter_mut();
                let Some(fixture) = fixtures.find(|fixture| Some(fixture.id.as_str()) == id) else {
                    return;
                };
                if let Some(reachable) = event.reachable {
                    fixture.reachable = reachable;
                }
                let Some(change) = &event.state else { return };
                if event.is_expected {
                    // On its way: `state` keeps what the device said until a read confirms it.
                    let expected = fixture.expected.take().unwrap_or_default();
                    fixture.expected = Some(expected.merge(change));
                } else {
                    // A read wins, and nothing of those fields is pending any more.
                    fixture.state = fixture.state.merge(change);
                    fixture.expected = fixture.expected.take().and_then(|e| without(e, change));
                    fixture.preview = preview(&fixture.state, fixture.preview.as_deref());
                    // Not the agent's own expectation, so the person's: no look holds.
                    self.last_look = None;
                }
            }
            "bridge" => {
                let id = event.bridge.as_deref();
                let mut bridges = self.inventory.bridges.iter_mut();
                if let Some(bridge) = bridges.find(|bridge| Some(bridge.id.as_str()) == id)
                    && let Some(state) = &event.bridge_state
                {
                    bridge.state.clone_from(state);
                }
            }
            "look" => {
                self.last_look.clone_from(&event.look);
                if let Some(hold) = &event.hold {
                    self.inventory.holds.entry(hold.clone()).or_default();
                }
            }
            "released" => {
                self.last_look = None;
                if let Some(hold) = &event.hold {
                    self.inventory.holds.remove(hold);
                }
            }
            "failed" => {
                // Not sent after its retries: what was expected of it will not come.
                let target = event.target.as_deref().unwrap_or_default();
                let ids: Vec<String> = self
                    .fixtures(target)
                    .iter()
                    .map(|fixture| fixture.id.clone())
                    .collect();
                for fixture in &mut self.inventory.fixtures {
                    if ids.contains(&fixture.id) {
                        fixture.expected = None;
                    }
                }
            }
            _ => {}
        }
    }

    /// What an action of the catalog sends; `None` when it does not apply now.
    pub fn command(&self, action: &Action, argument: &str) -> Option<Command> {
        match action.argument? {
            ArgumentKind::Look => {
                let look = LookArgument::parse(argument)?;
                self.look(&look.look)?;
                Some(Command::Look(look))
            }
            ArgumentKind::LightTarget => {
                if self.fixtures(argument).is_empty() {
                    return None;
                }
                // One that is off comes back as it was: only `on`.
                let state = LightState {
                    on: Some(!self.is_on(argument)),
                    ..LightState::default()
                };
                Some(Command::Set {
                    target: argument.into(),
                    state,
                })
            }
            ArgumentKind::LightStep => {
                let StepArgument { target, is_up } = StepArgument::parse(argument)?;
                if self.fixtures(&target).is_empty() {
                    return None;
                }
                let state = LightState {
                    on: Some(true),
                    brightness: Some(next_brightness(self.brightness(&target), is_up)),
                    ..LightState::default()
                };
                Some(Command::Set { target, state })
            }
            _ => None,
        }
    }

    /// A lights argument in words: the look and its transition, or the target and the step.
    pub fn argument_title(&self, kind: ArgumentKind, argument: &str) -> Option<String> {
        match kind {
            ArgumentKind::Look => {
                let LookArgument { look, transition } = LookArgument::parse(argument)?;
                let title = self.look(&look).map_or(look.as_str(), |look| &look.title);
                Some(match transition {
                    None => title.into(),
                    Some(Transition::Milliseconds(ms)) => format!("{title} · {ms} ms"),
                    Some(Transition::Id(id)) => {
                        let mut known = self.view.iter().flat_map(|view| &view.transitions);
                        let name = known
                            .find(|transition| transition.id == id)
                            .map(|transition| transition.title.as_str());
                        format!("{title} · {}", name.unwrap_or(&id))
                    }
                })
            }
            ArgumentKind::LightTarget => self.target_name(argument).map(str::to_owned),
            ArgumentKind::LightStep => {
                let StepArgument { target, is_up } = StepArgument::parse(argument)?;
                let name = self.target_name(&target).unwrap_or(&target);
                Some(format!("{name} {}", if is_up { "+" } else { "−" }))
            }
            _ => None,
        }
    }

    /// What to tell the person about what the agent answered; `None` when it did it all.
    pub fn problem(&self, sent: &Sent) -> Option<String> {
        self.skipped_problem(sent).or_else(|| {
            (!sent.unreachable.is_empty()).then(|| {
                format!(
                    "Sin alcance ahora (se manda al volver): {}",
                    sent.unreachable.join(", ")
                )
            })
        })
    }

    /// The targets the agent left as they were, each by its name and with the reason it gave.
    pub fn skipped_problem(&self, sent: &Sent) -> Option<String> {
        let skipped: Vec<String> = sent
            .skipped
            .iter()
            .map(|skipped| {
                let name = self.target_name(&skipped.target).unwrap_or(&skipped.target);
                let said = skipped.message.as_deref().filter(|text| !text.is_empty());
                let reason = said.unwrap_or(if skipped.reason == "not_found" {
                    "no existe"
                } else {
                    "no se puede ahora"
                });
                format!("{name} ({reason})")
            })
            .collect();
        (!skipped.is_empty()).then(|| format!("Sin cambio en {}", skipped.join(", ")))
    }
}

/// `expected` without the fields a read just reported; color and temperature are one mode.
fn without(mut expected: LightState, read: &LightState) -> Option<LightState> {
    if read.on.is_some() {
        expected.on = None;
    }
    if read.brightness.is_some() {
        expected.brightness = None;
    }
    if read.xy.is_some() || read.mirek.is_some() {
        expected.xy = None;
        expected.mirek = None;
    }
    (!expected.is_empty()).then_some(expected)
}
