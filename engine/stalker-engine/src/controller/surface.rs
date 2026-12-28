//! The suite's agent and the controller (nu9ve-surface-v1): what Stalker offers it, and the client that talks with
//! it. With the agent, the device is the agent's: Stalker says what its controls can show and runs what it receives.

use super::actions::Look;
use super::desk::Order;
use nu9ve_surface::{Client, Config, Item, Mode, Notice, Session, State};
use std::path::Path;
use std::sync::mpsc::{Sender, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Its name in the registry of the suite.
pub(super) const APP: &str = "stalker";
/// A driver that does not come back from closing holds the agent no longer than this.
const LETTING_GO: Duration = Duration::from_secs(3);

/// The actions Stalker offers now, with the names the person gave to their arguments.
pub(super) fn items(look: &Look) -> Vec<Item> {
    let (context, names) = (&look.context, &look.names);
    let lights = context.lights.as_deref();
    stalker_suite::actions::offered(lights.is_some())
        .map(|action| {
            let mut item = Item::trigger(action.id, action.title, action.group)
                .color(stalker_suite::actions::default_color(action.id));
            if action.momentary {
                item = item.momentary();
            }
            let arguments = context.arguments(action).into_iter().flatten();
            arguments.fold(item, |item, argument| {
                let title = action
                    .argument
                    .map(|kind| names.title(kind, &argument, lights));
                let title = title.unwrap_or_else(|| argument.clone());
                item.argument(argument.as_str(), &title)
            })
        })
        .collect()
}

/// What each one shows. Without a light of its own, the agent paints the one of its state.
pub(super) fn states(look: &Look) -> Vec<State> {
    let context = &look.context;
    let mut states = Vec::new();
    for action in stalker_suite::actions::offered(context.lights.is_some()) {
        for argument in context.arguments(action) {
            let argument = argument.as_deref();
            let mut state = State::new(action.id, context.state(action.id, argument));
            if let Some(light) = context.requested_light(action.id, argument) {
                state = state.light(light);
            }
            if let Some(argument) = argument {
                state = state.argument(argument);
            }
            states.push(state);
        }
    }
    states
}

/// Whether an agent serves controllers now.
pub(super) fn is_served(agent: &Path) -> bool {
    nu9ve_surface::trusted(&Config::new(agent).socket)
}

/// Connects, or waits for the agent when there is none, and says in which of the two it ended. From then on what the
/// client hears comes as orders with this `number`.
///
/// The client says [`Mode::Agent`] before it connects, and the device has to be closed by then: WinMM gives a port to
/// one program at a time. So its threads wait there for the desk; except here, on the thread of the desk itself, which
/// closes it before calling.
pub(super) fn connect(
    agent: &Path,
    grace: Duration,
    look: &Look,
    is_hidden: bool,
    number: u64,
    orders: Sender<Order>,
) -> (Client, Mode) {
    let mut session = Session::new(APP, None, items(look));
    let _ = session.update(states(look));
    let _ = session.set_hidden(is_hidden);
    let desk = std::thread::current().id();
    let first = Arc::new(Mutex::new(Mode::Direct));
    let heard = Arc::clone(&first);
    let config = Config {
        grace,
        ..Config::new(agent)
    };
    let client = Client::start(config, session, move |notice| {
        if std::thread::current().id() == desk {
            if let Notice::Mode(mode) = notice {
                *crate::lock(&heard) = mode;
            }
            return;
        }
        let must_wait = notice == Notice::Mode(Mode::Agent);
        let (done, waited) = sync_channel(1);
        let order = Order::Surface(number, notice, must_wait.then_some(done));
        if orders.send(order).is_ok() && must_wait {
            let _ = waited.recv_timeout(LETTING_GO);
        }
    });
    let mode = *crate::lock(&first);
    (client, mode)
}
