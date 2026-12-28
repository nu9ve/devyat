//! The lights of the suite (`docs/windows-engine-api.md` §5.5), after `LightsModel.swift`. The agent is the only one
//! that talks to a bridge: the engine follows it ([`watch`]), keeps what it says for the actions and the pads, and
//! sends what is asked for.
//!
//! What waits for the agent runs in a worker, in the order it was asked for; so a look goes on air and off it in
//! order too. Without [`start`] nothing looks for an agent, and there are no lights.

mod cancel;
mod folder;
mod text;
mod view;
mod watch;

use crate::app::Engine;
use crate::devices::Session;
use crate::error::{Answer, Failure, code};
use crate::follower::Follower;
use crate::lock;
use crate::params::Params;
use crate::recording;
use crate::worker::Worker;
use cancel::Cancel;
use serde_json::{Map, Value, json};
use stalker_scene::{SceneEvent, Source};
use stalker_suite::actions::{self, Action};
use stalker_suite::lights::{
    self as suite, Agent, AgentError, Client, Command, HOLD, LookArgument, OnAir, Registry,
    Snapshot, Transition, describe, library,
};
use stalker_suite::{Paths, Settings};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
pub use watch::Changed;

pub const METHODS: &[&str] = &[
    "lights_view",
    "lights_run",
    "lights_pair",
    "lights_pair_cancel",
    "lights_look_save",
    "lights_look_remove",
    "lights_look_favorite",
    "lights_library_read",
    "lights_library_write",
];

/// The name the contract also gives to `lights.look.select`.
const SELECT_LOOK: &str = "select_look";

pub fn handle(engine: &Arc<Engine>, method: &str, params: &Params) -> Answer {
    match method {
        "lights_view" => return Ok(view::json(engine.lights.snapshot().as_deref())),
        "lights_run" => {
            let id = params.text("action")?;
            let action = find(id)
                .filter(|action| action.is_lights())
                .ok_or_else(|| Failure::invalid(format!("{id} no es una acción de luces.")))?;
            let source = recording::source(params)?;
            let control = params.optional_text("control")?;
            engine.run_lights(action, params.optional_text("argument")?, source, control)?;
        }
        "lights_pair" => engine.pair_bridge(params.text("bridge")?)?,
        "lights_pair_cancel" => engine.cancel_pairing(),
        "lights_look_save" => {
            let title = library::title(params.text("title")?)
                .ok_or_else(|| Failure::invalid("Ponle un nombre al look."))?;
            let is_for_all = params.optional_flag("suite")?.unwrap_or(false);
            let layer = if is_for_all {
                library::SUITE
            } else {
                library::OWN
            };
            engine.save_look(title, layer)?;
        }
        "lights_look_remove" => engine.remove_look(params.text("id")?)?,
        "lights_look_favorite" => {
            let id = params.text("id")?.to_owned();
            engine.edit_library(library::OWN, move |document| {
                library::toggle_favorite(document, &id);
            })?;
        }
        "lights_library_read" => {
            let layer = layer(params)?;
            return engine.with_agent(move |_, client| {
                let (document, problem) = client.library(layer).map_err(failure)?;
                Ok(json!({"library": document, "problem": problem}))
            });
        }
        "lights_library_write" => {
            let layer = layer(params)?;
            let Some(document) = params.required("library")?.as_object().cloned() else {
                return Err(Failure::invalid("library tiene que ser un objeto."));
            };
            engine
                .with_agent(move |engine, client| engine.write_library(client, layer, document))?;
        }
        _ => return Err(crate::dispatch::unknown(method)),
    }
    engine.done()
}

/// An action of the catalog by its id, or by the other name the contract gives it.
pub(crate) fn find(action: &str) -> Option<&'static Action> {
    actions::find(if action == SELECT_LOOK {
        actions::SELECT_LOOK.id
    } else {
        action
    })
}

fn layer(params: &Params) -> Answer<&'static str> {
    match params.text("layer")? {
        "suite" => Ok(library::SUITE),
        "app" => Ok(library::OWN),
        _ => Err(Failure::invalid("layer tiene que ser suite o app.")),
    }
}

fn no_agent() -> Failure {
    Failure::new(suite::code::ENGINE_UNAVAILABLE, text::NO_AGENT)
}

/// An error of the agent as an answer. `describe` is written to go inside a sentence.
fn failure(error: AgentError) -> Failure {
    let message = describe(&error);
    let mut letters = message.chars();
    let first = letters.next().into_iter().flat_map(char::to_uppercase);
    let mut message: String = first.chain(letters).collect();
    if !message.ends_with(['.', '!', '?', '…']) {
        message.push('.');
    }
    Failure::new(&error.code, message)
}

/// `lights` of §5.1, without an agent.
pub(crate) fn at_rest(settings: &Settings) -> Value {
    json!({
        "available": false,
        "on_air_look": settings.on_air_look(),
        "problem": null,
        "pairing": null,
        "revision": 0,
    })
}

/// How often what cannot be waited for is asked again. The tests make it short.
#[derive(Clone, Copy, Debug)]
pub struct Pace {
    /// How long the agent holds an answer back while nothing changes.
    pub events: Duration,
    /// After an agent that is alive fails.
    pub retry: Duration,
    /// Between two looks at the button of a bridge, and the longest it is waited for.
    pub pair_retry: Duration,
    pub pair_limit: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            events: Duration::from_secs(15),
            retry: Duration::from_secs(5),
            pair_retry: Duration::from_secs(2),
            pair_limit: Duration::from_secs(30),
        }
    }
}

/// The lights of an engine.
pub(crate) struct Lights {
    link: Mutex<Option<Link>>,
    /// What the agent said last; `None` while there is no agent.
    snapshot: Mutex<Option<Arc<Snapshot>>>,
    worker: Worker,
    on_air: Mutex<Air>,
    pairing: Mutex<Option<Cancel>>,
    stop: Cancel,
}

#[derive(Clone)]
struct Link {
    agent: Arc<dyn Agent>,
    pace: Pace,
}

#[derive(Clone, Copy, Default)]
struct Air {
    is_recording: bool,
    /// Stalker put the look and has not released it, also if the person took it away meanwhile.
    is_holding: bool,
}

impl Default for Lights {
    fn default() -> Self {
        Self {
            link: Mutex::default(),
            snapshot: Mutex::default(),
            worker: Worker::new("stalker-lights"),
            on_air: Mutex::default(),
            pairing: Mutex::default(),
            stop: Cancel::default(),
        }
    }
}

impl Lights {
    pub fn snapshot(&self) -> Option<Arc<Snapshot>> {
        lock(&self.snapshot).clone()
    }

    fn link(&self) -> Option<Link> {
        lock(&self.link).clone()
    }

    fn forget_hold(&self) {
        lock(&self.on_air).is_holding = false;
    }
}

/// Follows the agent of this machine from now on.
pub fn start_with_registry(engine: &Arc<Engine>, paths: &Paths) {
    let Some(engines) = paths.suite.engines.clone() else {
        return;
    };
    // Before the first look at it, so an agent that comes meanwhile is not missed.
    let Ok(mut changes) = folder::Changes::of(&engines) else {
        return;
    };
    let changed = Box::new(move || changes.wait());
    start(
        engine,
        Arc::new(Registry { engines }),
        changed,
        Pace::default(),
    );
}

/// Follows `agent` from now on. Once per engine.
pub fn start(engine: &Arc<Engine>, agent: Arc<dyn Agent>, changed: Changed, pace: Pace) {
    let link = Link {
        agent: Arc::clone(&agent),
        pace,
    };
    if lock(&engine.lights.link).replace(link).is_some() {
        return;
    }
    engine.follow(Arc::new(OnAirLook));
    let watch = watch::Watch {
        engine: Arc::downgrade(engine),
        agent,
        changed,
        pace,
        stop: engine.lights.stop.clone(),
    };
    let thread = std::thread::Builder::new()
        .name("stalker-lights-watch".to_owned())
        .spawn(move || watch.run());
    if let Err(error) = thread {
        engine.tell(&format!("No se pudieron seguir las luces: {error}."));
    }
}

/// Leaves the room as it was, and stops following the agent. The answer comes when the look on air is released.
pub(crate) fn stop(engine: &Arc<Engine>) -> Option<Receiver<()>> {
    engine.lights.stop.cancel();
    engine.cancel_pairing();
    engine.on_air(false);
    engine.lights.worker.settled()
}

/// «EN EL AIRE»: the look that is on while it records.
struct OnAirLook;

impl Follower for OnAirLook {
    fn started(&self, engine: &Arc<Engine>, _session: &Arc<dyn Session>) {
        engine.on_air(true);
    }

    fn ending(&self, engine: &Arc<Engine>, _session: &Arc<dyn Session>) {
        engine.on_air(false);
    }

    fn ended(&self, engine: &Arc<Engine>) {
        engine.on_air(false);
    }
}

impl Engine {
    /// Replaces what is known of the lights, and says so when it is not the same. `is_available` as it was when it
    /// is `None`.
    fn change_lights(
        &self,
        is_available: Option<bool>,
        next: impl FnOnce(Option<&Snapshot>) -> Option<Snapshot>,
    ) {
        let mut kept = lock(&self.lights.snapshot);
        let next = next(kept.as_deref());
        let has_changed = next.as_ref() != kept.as_deref();
        if has_changed {
            *kept = next.map(Arc::new);
        }
        self.shared.try_update(|state| {
            let lights = &mut state.lights;
            let was_available = lights["available"] == true;
            let is_available = is_available.unwrap_or(was_available);
            if !has_changed && is_available == was_available {
                return None;
            }
            lights["available"] = json!(is_available);
            if has_changed {
                let revision = lights["revision"].as_u64().unwrap_or(0);
                lights["revision"] = json!(revision + 1);
            }
            Some(())
        });
    }

    fn edit_lights(&self, change: impl FnOnce(&mut Snapshot)) {
        self.change_lights(None, |old| {
            let mut snapshot = old.cloned()?;
            change(&mut snapshot);
            Some(snapshot)
        });
    }

    /// What is wrong with the lights now, if anything.
    fn tell_lights(&self, problem: Option<String>) {
        self.shared.try_update(|state| {
            let problem = json!(problem);
            (state.lights["problem"] != problem).then(|| state.lights["problem"] = problem)
        });
    }

    /// Sends what an action asks for. It returns before the agent answers: what fails is told in the state, and the
    /// light of a pad follows the agent.
    pub(crate) fn run_lights(
        self: &Arc<Self>,
        action: &Action,
        argument: Option<&str>,
        source: Source,
        control: Option<&str>,
    ) -> Answer<()> {
        let (Some(link), Some(snapshot)) = (self.lights.link(), self.lights.snapshot()) else {
            return Err(no_agent());
        };
        let command = argument
            .and_then(|argument| snapshot.command(action, argument))
            .ok_or_else(|| Failure::new(code::NOT_FOUND, "Ese look o esa luz ya no está."))?;
        self.log_scene(|t| line(&command, t, source).with_control(control));
        let engine = Arc::clone(self);
        self.lights.worker.run(move || {
            let problem = match Client(&*link.agent).run(&command) {
                Ok(sent) => snapshot.problem(&sent),
                Err(error) => Some(describe(&error).to_owned()),
            };
            engine.tell_lights(problem);
        });
        Ok(())
    }

    fn on_air(self: &Arc<Self>, is_recording: bool) {
        lock(&self.lights.on_air).is_recording = is_recording;
        self.sync_on_air();
    }

    /// Puts or releases the look on air, if it has to be.
    fn sync_on_air(self: &Arc<Self>) {
        let Some(link) = self.lights.link() else {
            return;
        };
        let engine = Arc::clone(self);
        // Decided when its turn comes, so a release that is on its way is not taken for a look that is on.
        self.lights
            .worker
            .run(move || engine.step_on_air(&Client(&*link.agent)));
    }

    fn step_on_air(&self, client: &Client) {
        // Without an agent there is nothing to tell. When one comes, this runs again.
        let Some(snapshot) = self.lights.snapshot() else {
            return;
        };
        let look = self
            .shared
            .read(|state| state.lights["on_air_look"].as_str().map(str::to_owned));
        let air = *lock(&self.lights.on_air);
        let is_holding = air.is_holding || snapshot.holds(HOLD);
        let Some(step) = OnAir::step(air.is_recording, look.as_deref(), is_holding) else {
            return;
        };
        let is_put = step != OnAir::Release;
        lock(&self.lights.on_air).is_holding = is_put;
        match client.on_air(&step) {
            Ok(sent) => {
                if !is_put {
                    self.edit_lights(|snapshot| {
                        snapshot.inventory.holds.remove(HOLD);
                    });
                }
                if let Some(problem) = snapshot.skipped_problem(&sent) {
                    self.tell_lights(Some(text::on_air(&problem)));
                }
            }
            Err(error) => {
                if is_put {
                    self.lights.forget_hold();
                }
                self.tell_lights(Some(text::on_air(describe(&error))));
            }
        }
    }

    /// Pairs a bridge the agent found, while the person presses its button. One at a time.
    fn pair_bridge(self: &Arc<Self>, bridge: &str) -> Answer<()> {
        let link = self
            .lights
            .link()
            .filter(|_| self.lights.snapshot().is_some())
            .ok_or_else(no_agent)?;
        let cancel = Cancel::default();
        {
            let mut pairing = lock(&self.lights.pairing);
            if pairing.is_some() {
                return Ok(());
            }
            *pairing = Some(cancel.clone());
            self.shared.update(|state| {
                state.lights["pairing"] =
                    json!({"bridge": bridge, "message": text::PRESS_THE_BUTTON});
            });
        }
        let (engine, bridge) = (Arc::clone(self), bridge.to_owned());
        let stop = cancel.clone();
        let thread = std::thread::Builder::new()
            .name("stalker-lights-pair".to_owned())
            .spawn(move || {
                let problem = wait_for_button(&link, &bridge, &stop);
                engine.end_pairing(&stop, problem);
            });
        thread.map(|_| ()).map_err(|error| {
            self.end_pairing(&cancel, None);
            Failure::new(code::INTERNAL, format!("No se pudo emparejar: {error}."))
        })
    }

    fn end_pairing(&self, which: &Cancel, problem: Option<String>) {
        let mut pairing = lock(&self.lights.pairing);
        // Cancelled: nobody waits for how it went, and there may be another one.
        if !pairing.as_ref().is_some_and(|now| now.is_same(which)) {
            return;
        }
        *pairing = None;
        self.shared.update(|state| {
            state.lights["pairing"] = Value::Null;
            state.lights["problem"] = json!(problem);
        });
    }

    fn cancel_pairing(&self) {
        let mut pairing = lock(&self.lights.pairing);
        if let Some(cancel) = pairing.take() {
            cancel.cancel();
            self.shared
                .update(|state| state.lights["pairing"] = Value::Null);
        }
    }

    /// Asks the agent something in turn, and waits for it.
    fn with_agent(
        self: &Arc<Self>,
        work: impl FnOnce(&Engine, &Client) -> Answer + Send + 'static,
    ) -> Answer {
        let link = self
            .lights
            .link()
            .filter(|_| self.lights.snapshot().is_some())
            .ok_or_else(no_agent)?;
        let engine = Arc::clone(self);
        self.lights
            .worker
            .ask(move || work(&engine, &Client(&*link.agent)))
            .unwrap_or_else(|| {
                Err(Failure::new(
                    code::INTERNAL,
                    "No se pudo preguntar al agente.",
                ))
            })
    }

    /// Reads a layer, changes it and writes it whole. One that cannot be read is left as it is.
    fn edit_library(
        self: &Arc<Self>,
        layer: &'static str,
        change: impl FnOnce(&mut Map<String, Value>) + Send + 'static,
    ) -> Answer<()> {
        self.with_agent(move |engine, client| {
            let not_saved = |error: AgentError| Failure::new(&error.code, text::not_saved(&error));
            let mut document = match client.library(layer).map_err(not_saved)? {
                (Some(document), _) => document,
                (None, None) => library::empty(layer),
                (None, Some(problem)) => {
                    let error = AgentError::new(suite::code::INVALID_RESPONSE, problem);
                    return Err(not_saved(error));
                }
            };
            change(&mut document);
            engine.write_library(client, layer, document)
        })
        .map(drop)
    }

    fn write_library(&self, client: &Client, layer: &str, document: Map<String, Value>) -> Answer {
        client
            .write_library(layer, document)
            .map_err(|error| Failure::new(&error.code, text::not_saved(&error)))?;
        match client.looks() {
            Ok(looks) => {
                self.edit_lights(|snapshot| snapshot.view = Some(looks));
                self.tell_lights(None);
            }
            Err(error) => self.tell_lights(Some(text::unreadable_looks(&error))),
        }
        Ok(json!({}))
    }

    /// Keeps what the lights show now as a look.
    fn save_look(self: &Arc<Self>, title: String, layer: &'static str) -> Answer<()> {
        let snapshot = self.lights.snapshot().ok_or_else(no_agent)?;
        let taken: Vec<&str> = snapshot
            .view
            .iter()
            .flat_map(|view| &view.looks)
            .map(|look| look.id.as_str())
            .collect();
        let id = library::id(&title, &taken);
        let look = library::look(&id, &title, &snapshot.inventory)
            .ok_or_else(|| Failure::new(code::NOT_FOUND, text::NOTHING_TO_SAVE))?;
        self.edit_library(layer, move |document| library::add(document, look))
    }

    fn remove_look(self: &Arc<Self>, id: &str) -> Answer<()> {
        let snapshot = self.lights.snapshot().ok_or_else(no_agent)?;
        let look = snapshot
            .look(id)
            .ok_or_else(|| Failure::new(code::NOT_FOUND, "Ese look ya no está."))?;
        let layer = if look.layer == library::SUITE {
            library::SUITE
        } else {
            library::OWN
        };
        let id = id.to_owned();
        self.edit_library(layer, move |document| {
            library::remove(document, &id);
        })
    }
}

/// What went wrong, if it did.
fn wait_for_button(link: &Link, bridge: &str, cancel: &Cancel) -> Option<String> {
    let limit = Instant::now() + link.pace.pair_limit;
    while Instant::now() < limit {
        match Client(&*link.agent).pair(bridge) {
            Ok(()) => return None,
            Err(error) if error.code == suite::code::LINK_BUTTON => {
                if !cancel.sleep(link.pace.pair_retry) {
                    return None;
                }
            }
            Err(error) => return Some(text::not_paired(&error)),
        }
    }
    Some(text::NOT_PRESSED.to_owned())
}

/// The line of a command in the session.
fn line(command: &Command, t: i64, source: Source) -> SceneEvent {
    let line = SceneEvent::new(t, "lights", source);
    match command {
        Command::Look(LookArgument { look, transition }) => {
            let line = line.with("look", look.as_str());
            match transition {
                None => line,
                Some(Transition::Id(id)) => line.with("transition", id.as_str()),
                Some(Transition::Milliseconds(ms)) => line.with("ms", i64::from(*ms)),
            }
        }
        Command::Set { target, state } => {
            let mut line = line.with("target", target.as_str());
            if let Some(is_on) = state.on {
                line = line.with("on", is_on);
            }
            if let Some(brightness) = state.brightness {
                line = line.with("brightness", brightness.round() as i64);
            }
            line
        }
    }
}
