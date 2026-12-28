//! The controller and the catalog of actions (`docs/windows-engine-api.md` §5.5), after `ControllerModel.swift`.
//!
//! A thread of its own has the MIDI system ([`desk`]): the threads of the pipe and of MIDI only leave orders for
//! it, and what a control does runs in another one ([`actions`]). Nothing runs while the controls are off, and with
//! them on it only waits. With the suite's agent the device is the agent's, and Stalker talks with it ([`surface`]).
//!
//! Without [`start`] there is no device. The catalog and `action_run` work the same.

mod actions;
mod desk;
mod surface;
mod text;

use crate::app::Engine;
use crate::error::{Answer, Failure};
use crate::lock;
use crate::params::Params;
use crate::recording;
use crate::worker::Worker;
use desk::{Ask, Desk, Order};
use serde_json::{Value, json};
use stalker_suite::Paths;
use stalker_suite::controller::{Store, Target, find_mapping, text_argument};
use stalker_suite::midi::{DeviceMap, MidiSystem, Profile, Sink};
use std::io;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

pub const METHODS: &[&str] = &[
    "controller_set_enabled",
    "controller_ports",
    "controller_use",
    "controller_mappings",
    "controller_learn",
    "controller_learn_confirm",
    "controller_learn_cancel",
    "controller_remove",
    "controller_restore_factory",
    "controller_test_lights",
    "controller_focus",
    "action_run",
    "actions_catalog",
];

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    let row = || -> Answer<(String, Option<String>)> {
        let argument = params.optional_text("argument")?.map(str::to_owned);
        Ok((params.text("action")?.to_owned(), argument))
    };
    let ask = match method {
        "actions_catalog" => return Ok(engine.actions_catalog()),
        "action_run" => {
            let value = params.get("value").map(|value| {
                value
                    .as_f64()
                    .ok_or_else(|| Failure::invalid("value tiene que ser un número."))
            });
            return engine.run_action(
                params.text("action")?,
                params.optional_text("argument")?,
                recording::source(params)?,
                params.optional_text("control")?,
                value.transpose()?,
            );
        }
        "controller_ports" => {
            let face = engine.controller.face();
            return Ok(json!({"ports": face.ports, "current": face.port}));
        }
        "controller_mappings" => return Ok(engine.controller.face().mappings()),
        "controller_set_enabled" => Ask::Enable(params.flag("on")?),
        "controller_use" => Ask::Use(params.text("port")?.to_owned()),
        "controller_learn" => {
            let (action, argument) = row()?;
            // Known by its id also when it came by its other name.
            let action = crate::lights::find(&action)
                .ok_or_else(|| actions::unknown(&action))?
                .id;
            Ask::Learn(action, argument)
        }
        "controller_learn_confirm" => Ask::Confirm,
        "controller_learn_cancel" => Ask::Cancel,
        "controller_remove" => {
            let (action, argument) = row()?;
            Ask::Remove(action, argument)
        }
        "controller_restore_factory" => Ask::Restore,
        "controller_test_lights" => Ask::TestLights,
        // The app came to the front, and the page of the controller follows it.
        "controller_focus" => Ask::Focus,
        _ => return Err(crate::dispatch::unknown(method)),
    };
    engine.controller.ask(ask)?;
    engine.done()
}

/// `controller` of §5.1, turned off.
pub(crate) fn at_rest() -> Value {
    json!({
        "enabled": false,
        "mode": "off",
        "port": null,
        "profile": null,
        "learning": null,
        "problem": null,
        "lights": {},
        "suite_linked": false,
        "has_page": false,
        "has_feedback": false,
        "last_message": null,
        "can_learn": false,
        "sources": [],
    })
}

/// How long things wait. The tests make it short.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// Between the last frame, all dark, and closing the port.
    pub leave: Duration,
    /// One step of a light that the device cannot blink by itself.
    pub blink: Duration,
    /// How long the test of the lights is on.
    pub test: Duration,
    /// The least between two times that the device is drawn again because it changed its mode.
    pub redraw: Duration,
    /// The least between two messages shown to the person.
    pub message: Duration,
    /// How long it waits for an agent that went away before it opens the device itself.
    pub grace: Duration,
    /// How long the agent has to let the device go when Stalker asks for it to learn a control.
    pub loan: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            leave: Duration::from_millis(350),
            blink: Duration::from_millis(500),
            test: Duration::from_secs(2),
            redraw: Duration::from_secs(2),
            message: Duration::from_millis(100),
            grace: nu9ve_surface::GRACE,
            loan: Duration::from_secs(2),
        }
    }
}

/// Opens the MIDI system. Called each time the controls go on.
pub type OpenMidi = Box<dyn Fn(Sink) -> io::Result<Box<dyn MidiSystem>> + Send>;

/// The controller of an engine.
pub(crate) struct Controller {
    store: Store,
    orders: Mutex<Option<Sender<Order>>>,
    face: Mutex<Arc<Face>>,
    /// What the controls do, in the order they were pressed.
    actions: Worker,
}

/// What the device thread has now, for the ones that only look.
#[derive(Clone, Debug, Default)]
struct Face {
    ports: Vec<String>,
    port: Option<String>,
    profile: Option<Profile>,
    map: Option<DeviceMap>,
}

impl Face {
    /// The name of the control an action has.
    fn label(&self, action: &str, argument: Option<&str>) -> Option<String> {
        let mapping = find_mapping(self.map.as_ref()?, action, argument)?;
        Some(Target::of(mapping)?.label(self.profile.as_ref()))
    }

    fn mappings(&self) -> Value {
        let mappings = self.map.iter().flat_map(|map| &map.mappings);
        let mappings: Vec<Value> = mappings
            .filter_map(|mapping| {
                let label = Target::of(mapping)?.label(self.profile.as_ref());
                Some(json!({
                    "action": mapping.action,
                    "argument": text_argument(mapping),
                    "label": label,
                    "control": mapping.control,
                }))
            })
            .collect();
        json!({"mappings": mappings})
    }
}

impl Controller {
    pub fn new(paths: &Paths) -> Self {
        Self {
            store: Store::new(paths),
            orders: Mutex::default(),
            face: Mutex::default(),
            actions: Worker::new("stalker-actions"),
        }
    }

    fn face(&self) -> Arc<Face> {
        Arc::clone(&lock(&self.face))
    }

    /// Returns once it is done and in the state.
    fn ask(&self, ask: Ask) -> Answer<()> {
        let closed = || Failure::not_available("El controlador");
        let orders = lock(&self.orders).clone().ok_or_else(closed)?;
        let (reply, answer) = mpsc::sync_channel(1);
        orders.send(Order::Ask(ask, reply)).map_err(|_| closed())?;
        answer.recv().map_err(|_| closed())?
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        // Its thread also has a way to leave orders, for MIDI, so it has to be told.
        if let Some(orders) = lock(&self.orders).take() {
            let (reply, _) = mpsc::sync_channel(1);
            let _ = orders.send(Order::Leave(reply));
        }
    }
}

/// Uses the MIDI of Windows from now on. `is_hidden` as in [`start`].
pub fn start_with_windows(engine: &Arc<Engine>, is_hidden: bool) {
    let open = Box::new(|sink: Sink| stalker_suite::midi::system("Stalker", sink));
    start(engine, open, Pace::default(), is_hidden);
}

/// Reads the map and, if the controls are on, asks the suite's agent for the device, or opens it. Once per engine.
/// `is_hidden` when Stalker opened with no window, for something the page of the suite asked: until it comes to the
/// front it does not take the page of the controller (nu9ve-surface-v1 §12.3).
pub fn start(engine: &Arc<Engine>, open: OpenMidi, pace: Pace, is_hidden: bool) {
    let (orders, received) = mpsc::channel();
    {
        let mut kept = lock(&engine.controller.orders);
        if kept.is_some() {
            return;
        }
        *kept = Some(orders.clone());
    }
    let desk = Desk::new(
        engine,
        engine.controller.store.clone(),
        open,
        pace,
        orders.clone(),
        is_hidden,
    );
    let device = std::thread::Builder::new()
        .name("stalker-controller".to_owned())
        .spawn(move || desk.run(&received));
    let weak = Arc::downgrade(engine);
    let watch = std::thread::Builder::new()
        .name("stalker-controller-watch".to_owned())
        .spawn(move || watch(&weak, &orders));
    if let Err(error) = device.and(watch) {
        engine.tell(&format!("No se pudo iniciar el controlador: {error}."));
    }
}

/// Leaves the device dark and closed. The answer comes when it is, and may never come from a driver that hangs.
pub(crate) fn stop(engine: &Arc<Engine>) -> Option<Receiver<()>> {
    let orders = lock(&engine.controller.orders).take()?;
    let (reply, answer) = mpsc::sync_channel(1);
    orders.send(Order::Leave(reply)).ok()?;
    Some(answer)
}

/// Says when what the lights of the controls show may have changed.
fn watch(engine: &Weak<Engine>, orders: &Sender<Order>) {
    let Some(mut last) = engine
        .upgrade()
        .map(|engine| engine.shared.read(actions::Look::of))
    else {
        return;
    };
    loop {
        let Some(engine) = engine.upgrade() else {
            return;
        };
        let is_same = engine
            .shared
            .wait_while(Duration::from_secs(3600), |state| {
                !state.is_closing && actions::Look::of(state) == last
            });
        if is_same {
            continue;
        }
        let (look, is_closing) = engine
            .shared
            .read(|state| (actions::Look::of(state), state.is_closing));
        last = look;
        if orders.send(Order::Changed).is_err() || is_closing {
            return;
        }
    }
}
