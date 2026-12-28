//! The notes of the suite that Stalker only shows: when they change, the lists change.

use crate::app::Engine;
use nu9ve_ipc::watch::{Wait, Watcher};
use stalker_suite::Paths;
use stalker_suite::notes::others::{REMOTE, others};
use std::sync::{Arc, Weak};
use std::time::Duration;

/// A note is several writes, and the agent tells of them after: they are read once, when they stop.
const PAUSE: Duration = Duration::from_millis(200);
/// For someone that does not stop writing.
const LONGEST: u32 = 5;

/// Looks at them from now on. A notice (nu9ve-agent-v1) or a write is only a reason to read again.
pub fn start(engine: &Arc<Engine>, paths: &Paths) {
    let Some(items) = paths.suite.items.clone() else {
        return;
    };
    let mut roots = vec![items.join("navi"), items.join(REMOTE)];
    roots.extend(
        paths
            .suite
            .agent
            .as_ref()
            .map(|agent| agent.join("notices")),
    );
    let weak = Arc::downgrade(engine);
    let thread = std::thread::Builder::new()
        .name("stalker-other-notes".to_owned())
        .spawn(move || {
            let Ok(mut watcher) = Watcher::new(roots) else {
                return;
            };
            let mut known = others(&items);
            while watcher.wait() {
                for _ in 0..LONGEST {
                    match watcher.wait_for(Some(PAUSE)) {
                        Wait::Stopped => return,
                        Wait::Timeout => break,
                        _ => {}
                    }
                }
                if Weak::strong_count(&weak) == 0 {
                    return;
                }
                let now = others(&items);
                if now != known {
                    known = now;
                    let Some(engine) = weak.upgrade() else {
                        return;
                    };
                    engine.notes_changed(None);
                }
            }
        });
    if let Err(error) = thread {
        engine.tell(&format!(
            "No se pudo seguir las notas de otras apps: {error}."
        ));
    }
}
