//! The thread that has the device: it takes orders one at a time, and is the only one that uses MIDI. It wakes for
//! an order, or for something that has its time: learning, a light that blinks, the test of the lights.

use super::{Face, OpenMidi, Pace, actions, surface, text};
use crate::app::Engine;
use crate::error::{Answer, Failure, code};
use crate::lock;
use nu9ve_ipc::watch::{Stopper, Watcher};
use nu9ve_surface::{Client, Event, Mode, Notice, suite_link};
use serde_json::{Value, json};
use stalker_capture::clock;
use stalker_scene::MidiMessage;
use stalker_suite::actions::{self as catalog, CAPTURE_NOTE};
use stalker_suite::controller::{
    self as maps, Learning, POLL_MS, Step, Store, Target, device_index, for_port, text_argument,
};
use stalker_suite::midi::{
    Color, DeviceMap, Gesture, Key, Light, LightBoard, MapFile, Message, MidiSystem, PortEvent,
    Profile, Reader, Sink, is_taken,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, SyncSender};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

pub(super) enum Order {
    /// From the MIDI system that was opened with this number.
    Port(u64, PortEvent),
    /// What the lights show may be different.
    Changed,
    /// From the client of the suite's agent that was made with this number. With a sender, the client does not go on
    /// until it hears that the device is closed.
    Surface(u64, Notice, Option<SyncSender<()>>),
    /// The page of the suite may have changed.
    SuitePage,
    Ask(Ask, SyncSender<Answer<()>>),
    /// The engine closes.
    Leave(SyncSender<()>),
}

/// What the methods ask for. The action goes by its id, with its argument.
pub(super) enum Ask {
    Enable(bool),
    Use(String),
    Learn(&'static str, Option<String>),
    Confirm,
    Cancel,
    Remove(String, Option<String>),
    Restore,
    TestLights,
    Focus,
}

/// The port that is open.
struct Device {
    port: String,
    profile: Option<Profile>,
    reader: Reader,
    board: Option<LightBoard>,
    /// The momentary actions whose control is down: each one hears its release, whatever happens to the map
    /// meanwhile.
    held: BTreeMap<Key, Press>,
    /// What the device said of its mode, by the question of its profile, that is not what its addresses need.
    wrong_answers: BTreeSet<usize>,
    drawn: Instant,
    /// When to draw it again, after another mode.
    redraw: Option<Instant>,
}

impl Device {
    fn profile_id(&self) -> Option<&str> {
        self.profile.as_ref().map(|profile| profile.id.as_str())
    }

    /// Its controls have other addresses now.
    fn is_in_other_mode(&self) -> bool {
        !self.wrong_answers.is_empty()
    }

    /// Whether the profile knows how to ask the device for its mode.
    fn has_modes(&self) -> bool {
        let feedback = self.profile.as_ref().and_then(|p| p.feedback.as_ref());
        feedback.is_some_and(|feedback| feedback.mode.is_some())
    }
}

#[derive(Clone)]
struct Press {
    action: String,
    argument: Option<String>,
    control: String,
}

struct Blink {
    due: Instant,
    is_on: bool,
}

pub(super) struct Desk {
    engine: Weak<Engine>,
    store: Store,
    open: OpenMidi,
    pace: Pace,
    orders: Sender<Order>,
    profiles: Vec<Profile>,
    file: MapFile,
    /// The file on disk was read, so it can be written.
    is_writable: bool,
    /// It came from the old place, or from before the zones.
    must_save: bool,
    system: Option<Box<dyn MidiSystem>>,
    /// Of the last system opened: what an earlier one still says is not heard.
    number: u64,
    ports: Vec<String>,
    device: Option<Device>,
    /// The folder of the suite's agent. Without one there is no agent.
    agent: Option<PathBuf>,
    /// The folder of the maps, with the page of the suite.
    controllers: Option<PathBuf>,
    watching: Option<Stopper>,
    /// Talks with the agent, or waits for one.
    client: Option<Client>,
    /// Of the last client: what an earlier one still says is not heard.
    client_number: u64,
    /// Who has the device; `None` while nobody was asked for it.
    mode: Option<Mode>,
    /// The device the agent opened and Stalker shows.
    of_agent: Option<(String, Option<Profile>)>,
    /// The devices where Stalker has the page.
    pages: BTreeSet<String>,
    /// The page of the suite sends actions to Stalker: with the controls off it still connects, only to hear them.
    is_linked: bool,
    /// It opened with no window, and it has not come to the front yet.
    is_hidden: bool,
    /// The agent let the device go while a control is learned.
    is_lent: bool,
    learning: Option<Learning>,
    poll: Option<Instant>,
    problem: Option<String>,
    lights: BTreeMap<String, Light>,
    blink: Option<Blink>,
    test_until: Option<Instant>,
    message: Option<String>,
    /// One that waits its turn to be shown.
    next_message: Option<String>,
    message_due: Option<Instant>,
    /// Something to publish.
    is_dirty: bool,
}

/// The clock of the messages, in milliseconds.
fn now_ms() -> u64 {
    u64::try_from(clock::now() / 10_000).unwrap_or(0)
}

impl Desk {
    pub fn new(
        engine: &Arc<Engine>,
        store: Store,
        open: OpenMidi,
        pace: Pace,
        orders: Sender<Order>,
        is_hidden: bool,
    ) -> Self {
        let (file, must_save, problem) = match store.load() {
            Ok((file, must_save)) => (Some(file), must_save, None),
            Err(problem) => (None, false, Some(text::unreadable_map(&problem))),
        };
        Self {
            engine: Arc::downgrade(engine),
            open,
            pace,
            orders,
            profiles: maps::profiles(),
            is_writable: file.is_some(),
            must_save,
            file: file.unwrap_or_else(maps::blank),
            store,
            system: None,
            number: 0,
            ports: Vec::new(),
            device: None,
            agent: engine.paths.suite.agent.clone(),
            controllers: engine.paths.suite.controllers.clone(),
            watching: None,
            client: None,
            client_number: 0,
            mode: None,
            of_agent: None,
            pages: BTreeSet::new(),
            is_linked: false,
            is_hidden,
            is_lent: false,
            learning: None,
            poll: None,
            problem,
            lights: BTreeMap::new(),
            blink: None,
            test_until: None,
            message: None,
            next_message: None,
            message_due: None,
            is_dirty: true,
        }
    }

    pub fn run(mut self, orders: &Receiver<Order>) {
        if self.must_save {
            self.save();
        }
        self.watch_suite_page();
        self.follow_suite_page();
        if self.file.enabled {
            self.engage();
        }
        self.publish();
        loop {
            let order = match self.next_due() {
                None => match orders.recv() {
                    Ok(order) => Some(order),
                    Err(_) => return,
                },
                Some(due) => {
                    match orders.recv_timeout(due.saturating_duration_since(Instant::now())) {
                        Ok(order) => Some(order),
                        Err(RecvTimeoutError::Timeout) => None,
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            };
            let mut reply = None;
            match order {
                None => {}
                Some(Order::Port(number, event)) if number == self.number => self.hear(event),
                Some(Order::Port(..)) => {}
                Some(Order::Changed) => self.refresh(),
                Some(Order::Surface(number, notice, done)) => {
                    if number == self.client_number && self.client.is_some() {
                        self.hear_agent(notice);
                    }
                    if let Some(done) = done {
                        let _ = done.send(());
                    }
                }
                Some(Order::SuitePage) => self.follow_suite_page(),
                Some(Order::Ask(ask, sender)) => reply = Some((self.answer(ask), sender)),
                Some(Order::Leave(sender)) => {
                    self.let_go();
                    if let Some(watching) = self.watching.take() {
                        watching.stop();
                    }
                    self.publish();
                    // Whoever asked may have stopped waiting.
                    let _ = sender.send(());
                    return;
                }
            }
            self.keep_time(Instant::now());
            self.publish();
            if let Some((answer, sender)) = reply {
                let _ = sender.send(answer);
            }
        }
    }

    fn answer(&mut self, ask: Ask) -> Answer<()> {
        match ask {
            Ask::Enable(is_on) => self.enable(is_on),
            Ask::Use(port) => return self.use_port(&port),
            Ask::Learn(action, argument) => return self.learn(action, argument.as_deref()),
            Ask::Confirm => return self.confirm_learning(),
            Ask::Cancel => {
                self.cancel_learning();
                self.give_back();
            }
            Ask::Remove(action, argument) => self.edit_map(|map| {
                maps::remove(map, &action, argument.as_deref());
            })?,
            Ask::Restore => return self.restore_factory(),
            Ask::TestLights => return self.test_lights(),
            Ask::Focus => {
                self.is_hidden = false;
                if let Some(client) = &self.client {
                    client.focus();
                }
            }
        }
        Ok(())
    }

    // Time

    fn next_due(&self) -> Option<Instant> {
        [
            self.poll,
            self.blink.as_ref().map(|blink| blink.due),
            self.test_until,
            self.message_due,
            self.device.as_ref().and_then(|device| device.redraw),
        ]
        .into_iter()
        .flatten()
        .min()
    }

    fn keep_time(&mut self, now: Instant) {
        let is_due = |due: Option<Instant>| due.is_some_and(|due| due <= now);
        if is_due(self.poll) {
            self.poll_learning(now);
        }
        if is_due(self.test_until) {
            self.test_until = None;
            self.refresh();
        }
        if is_due(self.device.as_ref().and_then(|device| device.redraw)) {
            self.redraw(now);
        }
        if let Some(blink) = &mut self.blink
            && blink.due <= now
        {
            blink.is_on = !blink.is_on;
            blink.due = now + self.pace.blink;
            let is_on = blink.is_on;
            let board = self
                .device
                .as_ref()
                .and_then(|device| device.board.as_ref());
            let step = board.map(|board| board.blink(is_on)).unwrap_or_default();
            self.send(&step);
        }
        if is_due(self.message_due) {
            self.message_due = None;
            if let Some(message) = self.next_message.take() {
                self.show_message(message);
            }
        }
    }

    // On and off

    fn enable(&mut self, is_on: bool) {
        let is_new = self.file.enabled != is_on;
        if is_new {
            self.file.enabled = is_on;
            self.is_dirty = true;
            self.save();
        }
        if !is_on {
            self.let_go();
            self.follow_suite_page();
        } else if is_new {
            // One that was connected only for the page of the suite says hello again, now with a map.
            self.drop_client();
            self.engage();
        } else if self.mode == Some(Mode::Direct) {
            if self.system.is_none() {
                self.open_system();
            } else {
                // One that another app had.
                self.choose();
            }
        }
    }

    /// An app without a map for any device does not connect (nu9ve-surface-v1 §8): it finds the device by itself, writes
    /// its factory map, and then asks for the agent.
    fn engage(&mut self) {
        if self.file.devices.is_empty() {
            self.mode = Some(Mode::Direct);
            self.open_system();
        } else {
            self.start_client();
        }
    }

    /// Every light off, the device closed and the agent told, in time to close Stalker.
    fn let_go(&mut self) {
        self.cancel_learning();
        self.is_lent = false;
        if let Some(client) = self.client.take() {
            client.leave(self.pace.leave);
        }
        self.drop_client();
        self.close_system();
    }

    // The suite's agent

    fn start_client(&mut self) {
        if self.client.is_some() {
            return;
        }
        self.is_dirty = true;
        let (Some(agent), Some(engine)) = (self.agent.clone(), self.engine.upgrade()) else {
            self.mode_changed(Mode::Direct);
            return;
        };
        if surface::is_served(&agent) {
            // The agent does not open a port that somebody has.
            self.close_system();
        }
        self.client_number += 1;
        let (client, mode) = surface::connect(
            &agent,
            self.pace.grace,
            &engine.look(),
            self.is_hidden,
            self.client_number,
            self.orders.clone(),
        );
        self.client = Some(client);
        self.mode_changed(mode);
    }

    fn drop_client(&mut self) {
        // Going away says goodbye.
        self.client = None;
        self.mode = None;
        self.of_agent = None;
        self.pages.clear();
        self.is_dirty = true;
    }

    fn mode_changed(&mut self, mode: Mode) {
        self.mode = Some(mode);
        self.is_dirty = true;
        match mode {
            Mode::Agent => {
                self.close_system();
                self.refresh();
            }
            // The device stays closed: the agent may be only updating.
            Mode::Waiting => self.pages.clear(),
            Mode::Direct => {
                self.pages.clear();
                self.of_agent = None;
                if self.device.is_none() {
                    self.lights.clear();
                }
                if self.file.enabled {
                    self.open_system();
                }
            }
        }
    }

    fn hear_agent(&mut self, notice: Notice) {
        match notice {
            Notice::Mode(mode) => self.mode_changed(mode),
            Notice::Event(Event::Welcome { devices, .. } | Event::Devices(devices)) => {
                let ports = devices.iter().map(|device| device.port.clone());
                self.ports = ports.collect();
                let mut mapped = devices.iter();
                let shown = mapped
                    .find(|device| self.file.device(&device.port).is_some())
                    .or(devices.first());
                self.of_agent = shown.map(|device| {
                    let mut profiles = self.profiles.iter();
                    let named =
                        profiles.find(|profile| Some(&profile.id) == device.profile.as_ref());
                    let profile = named
                        .or_else(|| maps::profile_for(&self.profiles, &self.file, &device.port));
                    (device.port.clone(), profile.cloned())
                });
                self.lights.clear();
                self.is_dirty = true;
                self.refresh();
            }
            Notice::Event(Event::Page { device, page, .. }) => {
                self.is_dirty |= if page {
                    self.pages.insert(device)
                } else {
                    self.pages.remove(&device)
                };
            }
            // From Stalker's page, or from the one of the suite: both as if it came from its menu.
            Notice::Event(Event::Action(action)) => {
                let argument = action.argument.as_ref();
                let press = Press {
                    argument: argument.and_then(|text| text.as_text()).map(str::to_owned),
                    action: action.action,
                    control: action.control,
                };
                self.act(press, action.value);
            }
            // Stalker sends no effects; and after `Released` the client says it waits.
            Notice::Event(_) => {}
        }
    }

    /// `suite.json` is of another app and changes while Stalker is open.
    fn watch_suite_page(&mut self) {
        let Some(mut watcher) = self
            .controllers
            .clone()
            .and_then(|folder| Watcher::new(vec![folder]).ok())
        else {
            return;
        };
        self.watching = Some(watcher.stopper());
        let orders = self.orders.clone();
        // Without it the page is read when Stalker opens and when the controls go off.
        let _ = std::thread::Builder::new()
            .name("stalker-suite-page".to_owned())
            .spawn(move || while watcher.wait() && orders.send(Order::SuitePage).is_ok() {});
    }

    fn follow_suite_page(&mut self) {
        let folder = self.controllers.as_deref();
        let is_linked =
            folder.is_some_and(|folder| suite_link::sends_actions_in(surface::APP, folder));
        self.is_dirty |= self.is_linked != is_linked;
        self.is_linked = is_linked;
        if self.file.enabled {
            return;
        }
        if !is_linked {
            if self.client.is_some() {
                self.drop_client();
            }
        } else if self.agent.is_some() {
            self.start_client();
        }
    }

    /// WinMM gives a port to one program at a time, so to hear a control Stalker says goodbye to the agent, which closes
    /// a device that no app uses, and has it until the control is learned.
    fn borrow_device(&mut self) -> Answer<()> {
        let (port, _) = self.of_agent.clone().ok_or_else(not_connected)?;
        if let Some(client) = self.client.take() {
            client.leave(self.pace.leave);
        }
        self.drop_client();
        self.mode = Some(Mode::Direct);
        self.is_lent = true;
        self.connect_system();
        let until = Instant::now() + self.pace.loan;
        loop {
            self.open_port(port.clone());
            if self.device.is_some() {
                return Ok(());
            }
            if Instant::now() >= until {
                self.give_back();
                return Err(Failure::new(code::BUSY, text::not_lent(&port)));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    fn give_back(&mut self) {
        if std::mem::take(&mut self.is_lent) {
            self.close_system();
            self.drop_client();
            self.start_client();
        }
    }

    // MIDI

    fn open_system(&mut self) {
        if self.system.is_none() {
            self.connect_system();
            self.choose();
        }
    }

    fn connect_system(&mut self) {
        self.is_dirty = true;
        if self.is_writable {
            self.problem = None;
        }
        self.number += 1;
        let (orders, number) = (self.orders.clone(), self.number);
        // From the threads of the system: it only leaves it for this one.
        let sink: Sink = Arc::new(move |event| {
            let _ = orders.send(Order::Port(number, event));
        });
        match (self.open)(sink) {
            Ok(system) => {
                // All at once, to choose among all of them.
                self.ports = system.sources();
                self.system = Some(system);
            }
            Err(error) => self.problem = Some(text::no_midi(&error.to_string())),
        }
    }

    fn close_system(&mut self) {
        self.close_device(true);
        self.system = None;
        self.ports.clear();
        if self.is_writable {
            self.problem = None;
        }
        self.is_dirty = true;
    }

    // The device

    /// Opens the port that has to be open, if it is not.
    fn choose(&mut self) {
        if self.system.is_none() || self.is_lent {
            return;
        }
        let wanted = maps::choose(&self.profiles, &self.file, &self.ports).map(str::to_owned);
        if self.device.as_ref().map(|device| &device.port) == wanted.as_ref() {
            return;
        }
        self.close_device(true);
        if let Some(port) = wanted {
            self.open_port(port);
        }
        // Now that there is a map, the agent.
        if self.client.is_none() && !self.file.devices.is_empty() {
            self.start_client();
        }
    }

    fn open_port(&mut self, port: String) {
        let Some(system) = &mut self.system else {
            return;
        };
        self.is_dirty = true;
        if let Err(error) = system.open(&port) {
            // It is tried again when a device comes or goes, or the controls go on.
            self.problem = Some(if is_taken(&error) {
                text::taken(&port)
            } else {
                text::not_opened(&port, &error.to_string())
            });
            return;
        }
        if self.is_writable {
            self.problem = None;
        }
        let profile = maps::profile_for(&self.profiles, &self.file, &port).cloned();
        self.add_map(&port);
        // Learning only listens: the lights are the agent's.
        let painted = profile.clone().filter(|_| !self.is_lent);
        self.device = Some(Device {
            reader: Reader::new(profile.clone()),
            board: painted.map(|profile| LightBoard::new(profile).with_batches(true)),
            port,
            profile,
            held: BTreeMap::new(),
            wrong_answers: BTreeSet::new(),
            drawn: Instant::now(),
            redraw: None,
        });
        // It may show anything, from another app or from before.
        self.redraw(Instant::now());
        self.refresh();
    }

    /// Its factory map, the first time it is seen.
    fn add_map(&mut self, port: &str) {
        if self.file.device(port).is_none() {
            let map = self.factory_map(port);
            self.file.devices.push(map);
            self.save();
        }
    }

    fn factory_map(&self, port: &str) -> DeviceMap {
        let context = self
            .engine
            .upgrade()
            .map(|engine| engine.look().context)
            .unwrap_or_default();
        let profile = maps::profile_for(&self.profiles, &self.file, port);
        maps::device(profile, port, &context.presets, &context.scenes)
    }

    /// `is_present` while there is a device to darken.
    fn close_device(&mut self, is_present: bool) {
        self.cancel_learning();
        self.blink = None;
        self.test_until = None;
        let Some(mut device) = self.device.take() else {
            return;
        };
        for press in std::mem::take(&mut device.held).into_values() {
            self.act(press, Some(0.0));
        }
        if let Some(system) = &mut self.system {
            if is_present && let Some(board) = &mut device.board {
                let dark = board.blackout();
                if !dark.is_empty() {
                    let _ = system.send(&device.port, &dark);
                    // The last frame has to arrive.
                    std::thread::sleep(self.pace.leave);
                }
            }
            system.close(&device.port);
        }
        if device.is_in_other_mode() && self.is_writable {
            self.problem = None;
        }
        self.lights.clear();
        self.message = None;
        self.next_message = None;
        self.message_due = None;
        self.is_dirty = true;
    }

    /// From now on this one, with its factory map if it has none.
    fn use_port(&mut self, port: &str) -> Answer<()> {
        if !self.ports.iter().any(|name| name == port) {
            return Err(Failure::new(
                code::NOT_FOUND,
                format!("«{port}» no está conectado."),
            ));
        }
        self.add_map(port);
        if let Some(index) = device_index(&self.file, port).filter(|index| *index > 0) {
            let map = self.file.devices.remove(index);
            self.file.devices.insert(0, map);
            self.save();
        }
        self.choose();
        self.refresh();
        Ok(())
    }

    fn hear(&mut self, event: PortEvent) {
        match event {
            PortEvent::Connected { name } => {
                // Those that were there when it opened are told too.
                if !self.ports.contains(&name) {
                    self.ports.push(name);
                    self.is_dirty = true;
                    self.choose();
                }
            }
            PortEvent::Disconnected { name } => {
                self.ports.retain(|port| *port != name);
                self.is_dirty = true;
                if self.is_open(&name) {
                    self.close_device(false);
                    self.give_back();
                }
                self.choose();
                if self.device.is_none() && self.ports.is_empty() && self.is_writable {
                    self.problem = None;
                }
            }
            PortEvent::Message {
                name,
                bytes,
                host_ns,
            } if self.is_open(&name) => self.receive(bytes, host_ns),
            PortEvent::SysEx { name, bytes, .. } if self.is_open(&name) => self.check_mode(&bytes),
            PortEvent::Message { .. } | PortEvent::SysEx { .. } => {}
        }
    }

    fn is_open(&self, port: &str) -> bool {
        self.device
            .as_ref()
            .is_some_and(|device| device.port == port)
    }

    // What the hand does

    fn receive(&mut self, bytes: [u8; 3], host_ns: u64) {
        let (Some(engine), Some(device)) = (self.engine.upgrade(), &mut self.device) else {
            return;
        };
        if let Some(raw) = MidiMessage::parse(&bytes) {
            let ticks = i64::try_from(host_ns / 100).unwrap_or(i64::MAX);
            engine.log_midi(raw, ticks, &device.port, device.profile_id());
        }
        let Some(message) = Message::parse(&bytes) else {
            return;
        };
        let at_ms = host_ns / 1_000_000;
        let text = maps::message_text(&message, device.profile.as_ref());
        let map = self.file.device(&device.port);
        let mappings = map.map(|map| map.effective(false)).unwrap_or_default();
        // An address of another layout of the device: someone changed its mode by hand.
        let is_foreign = self.learning.is_none()
            && device.has_modes()
            && device
                .profile
                .as_ref()
                .is_some_and(|profile| profile.control_by_key(message.key).is_none())
            && map.is_some_and(|map| map.mapping(&mappings, None, message.key).is_none());
        // While it learns nothing runs, but what was held is let go.
        let is_listening = self.learning.is_none() && !device.is_in_other_mode();
        let mut acts = Vec::new();
        for reading in device.reader.read(message, at_ms) {
            match reading.gesture {
                Gesture::Release => {
                    let held = device.held.remove(&reading.key);
                    acts.extend(held.map(|press| (press, Some(0.0))));
                }
                Gesture::Press if is_listening => {
                    let control = reading.control.as_deref();
                    let mapping = map.and_then(|map| map.mapping(&mappings, control, reading.key));
                    let Some(mapping) = mapping else { continue };
                    let press = Press {
                        action: mapping.action.clone(),
                        argument: text_argument(mapping).map(str::to_owned),
                        control: reading.control.unwrap_or_else(|| reading.key.label()),
                    };
                    // A momentary action hears the press as 1 and the release as 0.
                    if catalog::find(&press.action).is_some_and(|action| action.momentary) {
                        device.held.insert(reading.key, press.clone());
                        acts.push((press, Some(1.0)));
                    } else {
                        acts.push((press, None));
                    }
                }
                // Every action of Stalker is a trigger: a value or a step has nothing to move.
                Gesture::Press | Gesture::Value(_) | Gesture::Step(_) => {}
            }
        }
        if let Some(learning) = &mut self.learning {
            learning.feed(at_ms, message);
        }
        for (press, value) in acts {
            self.act(press, value);
        }
        if self.message_due.is_some() {
            self.next_message = Some(text);
        } else {
            self.show_message(text);
        }
        if is_foreign {
            self.ask_redraw();
        }
    }

    fn show_message(&mut self, message: String) {
        self.message_due = Some(Instant::now() + self.pace.message);
        self.is_dirty |= self.message.as_ref() != Some(&message);
        self.message = Some(message);
    }

    /// In a thread of its own: starting a recording looks at the disk, and MIDI does not wait for it.
    fn act(&self, press: Press, value: Option<f64>) {
        let Some(engine) = self.engine.upgrade() else {
            return;
        };
        let runner = Arc::clone(&engine);
        engine.controller.actions.run(move || {
            let Press {
                action,
                argument,
                control,
            } = press;
            runner.run_from_control(&action, argument.as_deref(), &control, value);
        });
    }

    // The mode of the device

    fn check_mode(&mut self, bytes: &[u8]) {
        let Some(device) = &mut self.device else {
            return;
        };
        let profile = device.profile.as_ref();
        let feedback = profile.and_then(|profile| profile.feedback.as_ref());
        let Some(is_expected) = feedback.and_then(|feedback| feedback.mode_status(bytes)) else {
            return;
        };
        // A device may answer about two things, its mode and its layout, and both have to be right.
        let question = feedback
            .and_then(|feedback| feedback.mode.as_ref())
            .and_then(|mode| {
                let mut questions = mode.status.iter();
                questions.position(|status| answers(&status.message, bytes))
            })
            .unwrap_or(0);
        let other = profile.map(|profile| text::other_mode(&profile.name));
        let was_wrong = device.is_in_other_mode();
        if is_expected {
            device.wrong_answers.remove(&question);
        } else {
            device.wrong_answers.insert(question);
        }
        let is_wrong = device.is_in_other_mode();
        if is_wrong != was_wrong {
            self.is_dirty = true;
            if is_wrong {
                self.problem = other;
            } else if self.problem == other {
                self.problem = None;
            }
        }
        // To take it back to its mode, or because what it showed went with the other one.
        if is_wrong || was_wrong {
            self.ask_redraw();
        }
    }

    /// Now, or when enough time has gone since the last one: a device that insists on its mode is not flooded.
    fn ask_redraw(&mut self) {
        let Some(device) = &mut self.device else {
            return;
        };
        let due = device.drawn + self.pace.redraw;
        // `keep_time` comes right after.
        device.redraw.get_or_insert(due);
    }

    /// Puts the device in the mode of its profile, asks whether it is, and draws everything again.
    fn redraw(&mut self, now: Instant) {
        let Some(device) = &mut self.device else {
            return;
        };
        device.redraw = None;
        device.drawn = now;
        let Some(board) = &mut device.board else {
            return;
        };
        let mut messages = board.forget();
        let feedback = board.profile().feedback.as_ref();
        messages.extend(feedback.map(|f| f.mode_queries()).unwrap_or_default());
        self.send(&messages);
    }

    /// What fails is a device that is going away, and that is told by itself.
    fn send(&mut self, messages: &[Vec<u8>]) {
        if let (Some(system), Some(device)) = (&mut self.system, &self.device)
            && !messages.is_empty()
        {
            let _ = system.send(&device.port, messages);
        }
    }

    // Lights

    /// The lights as the actions are now. Only what changed is sent.
    fn refresh(&mut self) {
        let Some(engine) = self.engine.upgrade() else {
            return;
        };
        let look = engine.look();
        if let Some(client) = &self.client {
            client.set_catalog(surface::items(&look));
            client.update(surface::states(&look));
        }
        let context = look.context;
        // Without the agent's view nothing is known, and the row of the looks stays as it is.
        let view = context
            .lights
            .as_ref()
            .and_then(|lights| lights.view.as_ref());
        if let Some(view) = view.filter(|_| self.is_writable) {
            let favorites: Vec<String> = view
                .favorites
                .iter()
                .filter(|id| view.look(id).is_some())
                .cloned()
                .collect();
            let mut has_changed = false;
            for map in &mut self.file.devices {
                has_changed |= maps::sync_favorite_looks(map, &favorites);
            }
            if has_changed {
                self.is_dirty = true;
                self.save();
            }
        }
        let Some(port) = self.port() else {
            return;
        };
        let map = self.file.device(port);
        // The first of a repeated control is the one that counts.
        let lights: BTreeMap<String, Light> = map
            .into_iter()
            .flat_map(|map| map.mappings.iter().rev())
            .filter_map(|mapping| {
                let light = context.light(&mapping.action, text_argument(mapping), mapping.color);
                Some((mapping.control.clone()?, light))
            })
            .collect();
        if self.lights != lights {
            self.lights.clone_from(&lights);
            self.is_dirty = true;
        }
        if self.test_until.is_none() {
            self.paint(&lights);
        }
    }

    fn paint(&mut self, lights: &BTreeMap<String, Light>) {
        let Some(board) = self
            .device
            .as_mut()
            .and_then(|device| device.board.as_mut())
        else {
            return;
        };
        let changes = board.update(lights);
        let needs_blink = board.needs_blink();
        self.send(&changes);
        if !needs_blink {
            self.blink = None;
        } else if self.blink.is_none() {
            self.blink = Some(Blink {
                due: Instant::now() + self.pace.blink,
                is_on: true,
            });
        }
    }

    /// Every control that has a light, for a while.
    fn test_lights(&mut self) -> Answer<()> {
        let profile = self
            .device
            .as_ref()
            .ok_or_else(not_connected)?
            .profile
            .as_ref();
        let lights: BTreeMap<String, Light> = profile
            .into_iter()
            .flat_map(|profile| {
                let controls = profile.controls.iter();
                controls.filter(move |control| profile.is_lit(control))
            })
            .zip(Color::ALL.into_iter().cycle())
            .map(|(control, color)| (control.id.clone(), Light::solid(color)))
            .collect();
        self.paint(&lights);
        self.test_until = Some(Instant::now() + self.pace.test);
        Ok(())
    }

    // The map

    /// Changes the map of the device that is open.
    fn edit_map(&mut self, change: impl FnOnce(&mut DeviceMap)) -> Answer<()> {
        let port = self.port().ok_or_else(not_connected)?.to_owned();
        let map = for_port(&mut self.file, &port).ok_or_else(not_connected)?;
        change(map);
        self.is_dirty = true;
        self.save();
        self.refresh();
        Ok(())
    }

    fn restore_factory(&mut self) -> Answer<()> {
        let port = self.port().ok_or_else(not_connected)?.to_owned();
        let factory = self.factory_map(&port);
        self.edit_map(|map| *map = factory)
    }

    fn save(&mut self) {
        // A file that did not read is the person's: it stays.
        if self.is_writable
            && let Err(error) = self.store.save(&self.file)
        {
            self.problem = Some(text::unsaved_map(&error.message));
            self.is_dirty = true;
        }
    }

    // Learning

    fn learn(&mut self, action: &'static str, argument: Option<&str>) -> Answer<()> {
        if self.mode == Some(Mode::Agent) {
            self.borrow_device()?;
        } else if self.device.is_none() {
            return Err(not_connected());
        }
        self.learning = Some(Learning::new(action, argument, now_ms()));
        self.poll = Some(Instant::now() + Duration::from_millis(POLL_MS));
        self.is_dirty = true;
        Ok(())
    }

    fn poll_learning(&mut self, now: Instant) {
        self.poll = None;
        let (Some(engine), Some(learning)) = (self.engine.upgrade(), &mut self.learning) else {
            return;
        };
        let at_ms = now_ms();
        if learning.left_ms(at_ms) == Some(0) {
            self.cancel_learning();
            self.give_back();
            return;
        }
        let device = self.device.as_ref();
        let map = device.and_then(|device| self.file.device(&device.port));
        let profile = device.and_then(|device| device.profile.as_ref());
        self.is_dirty |= learning.poll(at_ms, profile, map, |assigned| {
            title(&engine, assigned.action, assigned.argument)
        });
        if learning.is_waiting() {
            self.poll = Some(now + Duration::from_millis(POLL_MS));
        }
    }

    fn confirm_learning(&mut self) -> Answer<()> {
        let nothing = || Failure::new(code::NOT_FOUND, text::NOTHING_FOUND);
        let learning = self.learning.as_ref().ok_or_else(nothing)?;
        let Step::Found(found) = learning.step() else {
            return Err(nothing());
        };
        let target = found.target.clone();
        let (action, argument) = (learning.action.clone(), learning.argument.clone());
        self.cancel_learning();
        let answer = self.edit_map(|map| {
            maps::assign(map, target.clone(), &action, argument.as_deref(), None);
            if let Target::Control(control) = &target
                && action == CAPTURE_NOTE.id
            {
                maps::add_to_recording_zones(map, control);
            }
        });
        self.give_back();
        answer
    }

    fn cancel_learning(&mut self) {
        self.poll = None;
        self.is_dirty |= self.learning.take().is_some();
    }

    // What the others see

    fn publish(&mut self) {
        if !std::mem::take(&mut self.is_dirty) {
            return;
        }
        let Some(engine) = self.engine.upgrade() else {
            return;
        };
        // With the controls off nothing of the device is shown, though the page of the suite may reach Stalker.
        let is_on = self.file.enabled;
        let port = self.port().filter(|_| is_on).map(str::to_owned);
        let profile = self.profile().filter(|_| is_on).cloned();
        let mode = match self.mode.filter(|_| is_on) {
            None => "off",
            Some(Mode::Agent) => "agent",
            Some(Mode::Waiting) => "waiting",
            Some(Mode::Direct) => "direct",
        };
        let can_learn =
            is_on && (self.device.is_some() || (self.mode == Some(Mode::Agent) && port.is_some()));
        let has_feedback = profile
            .as_ref()
            .is_some_and(|profile| profile.feedback.is_some());
        let state = json!({
            "enabled": self.file.enabled,
            "mode": mode,
            "port": port,
            "profile": profile.as_ref().map(maps::profile_json),
            "learning": self.learning.as_ref().map(|learning| learning_json(&engine, learning)),
            "problem": self.problem,
            "lights": maps::lights_json(&self.lights),
            "suite_linked": self.is_linked,
            "has_page": !self.pages.is_empty(),
            "has_feedback": has_feedback,
            "last_message": self.message,
            "can_learn": can_learn,
            "sources": self.ports,
        });
        let map = port.as_deref().and_then(|port| self.file.device(port));
        let face = Face {
            ports: self.ports.clone(),
            map: map.cloned(),
            port,
            profile,
        };
        *lock(&engine.controller.face) = Arc::new(face);
        // Also when the state is the same: the catalog shows the map, which is not in it.
        engine.shared.update(|all| all.controller = state);
    }

    /// The one Stalker has open, or the one the agent has for it.
    fn port(&self) -> Option<&str> {
        let own = self.device.as_ref().map(|device| device.port.as_str());
        own.or_else(|| self.of_agent.as_ref().map(|(port, _)| port.as_str()))
    }

    fn profile(&self) -> Option<&Profile> {
        match &self.device {
            Some(device) => device.profile.as_ref(),
            None => self.of_agent.as_ref()?.1.as_ref(),
        }
    }
}

/// Whether `bytes` is an answer of this template of a profile, whatever its value.
fn answers(template: &str, bytes: &[u8]) -> bool {
    let parts: Vec<&str> = template.split_whitespace().collect();
    parts.len() == bytes.len()
        && parts.iter().zip(bytes).all(|(part, byte)| {
            *part == "{value}" || u8::from_str_radix(part, 16).ok() == Some(*byte)
        })
}

fn not_connected() -> Failure {
    Failure::new(code::NOT_FOUND, text::NOT_CONNECTED)
}

fn title(engine: &Engine, action: &str, argument: Option<&str>) -> String {
    let actions::Look { context, names, .. } = engine.look();
    names.action_title(action, argument, context.lights.as_deref())
}

fn learning_json(engine: &Engine, learning: &Learning) -> Value {
    let argument = learning.argument.as_deref();
    let mut value = json!({
        "step": match learning.step() {
            Step::Baseline => "baseline",
            Step::Listening => "listening",
            Step::Found(_) => "found",
        },
        "action": learning.action,
        "argument": argument,
        "title": title(engine, &learning.action, argument),
        "expires_ms": learning.left_ms(now_ms()),
    });
    if let Step::Found(found) = learning.step() {
        value["label"] = json!(found.label);
        value["displaces"] = json!(found.displaces);
    }
    value
}
