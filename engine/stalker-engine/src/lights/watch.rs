//! Following the agent: its inventory, and then its events, which it holds back until there is one. Without an
//! agent nothing runs until the registry changes.

use super::cancel::Cancel;
use super::{Pace, text};
use crate::app::Engine;
use stalker_suite::lights::{Agent, AgentError, Client, Snapshot};
use std::sync::{Arc, Weak};

/// Waits until an agent may have come or gone; `false` when nobody will say.
pub type Changed = Box<dyn FnMut() -> bool + Send>;

pub(super) struct Watch {
    pub engine: Weak<Engine>,
    pub agent: Arc<dyn Agent>,
    pub changed: Changed,
    pub pace: Pace,
    pub stop: Cancel,
}

impl Watch {
    pub fn run(mut self) {
        while !self.stop.is_cancelled() {
            if !self.agent.is_available() {
                // None, or one from before the lights: quietly.
                if !self.leave(true) || !(self.changed)() {
                    return;
                }
                continue;
            }
            if self.follow().is_ok() {
                return;
            }
            // It is there and did not answer. Only then is it asked again after a while.
            if !self.leave(false) || !self.stop.sleep(self.pace.retry) {
                return;
            }
        }
    }

    /// Forgets what the agent said. `false` when the engine is gone.
    fn leave(&self, is_gone: bool) -> bool {
        let Some(engine) = self.engine.upgrade() else {
            return false;
        };
        if is_gone {
            // The look it held went with it.
            engine.lights.forget_hold();
        }
        engine.change_lights(Some(!is_gone), |_| None);
        true
    }

    /// Until the agent stops answering, or the engine closes.
    fn follow(&self) -> Result<(), AgentError> {
        let client = Client(&*self.agent);
        loop {
            let inventory = client.inventory()?;
            let looks = client.looks();
            let Some(engine) = self.engine.upgrade() else {
                return Ok(());
            };
            let mut after = inventory.revision;
            if let Err(error) = &looks {
                engine.tell_lights(Some(text::unreadable_looks(error)));
            }
            engine.change_lights(Some(true), |old| {
                let (view, last_look) = old
                    .map(|old| (old.view.clone(), old.last_look.clone()))
                    .unwrap_or_default();
                Some(Snapshot::new(inventory, looks.ok().or(view), last_look))
            });
            engine.sync_on_air();
            drop(engine);
            loop {
                let events = client.events(after, self.pace.events)?;
                if self.stop.is_cancelled() {
                    return Ok(());
                }
                if events.needs_inventory() {
                    break;
                }
                after = events.revision;
                let Some(engine) = self.engine.upgrade() else {
                    return Ok(());
                };
                engine.edit_lights(|snapshot| snapshot.apply(&events.events));
            }
        }
    }
}
