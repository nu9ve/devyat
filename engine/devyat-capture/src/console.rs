//! Ctrl+C in a console, for a recording that has no window to stop it.

use crate::{Error, Result, code};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const CTRL_C: u32 = 0;
const CTRL_BREAK: u32 = 1;

static ASKED: AtomicBool = AtomicBool::new(false);

// Declared here because the crate does not enable the console module of `windows` for one function.
#[link(name = "kernel32")]
unsafe extern "system" {
    fn SetConsoleCtrlHandler(
        handler: Option<unsafe extern "system" fn(u32) -> i32>,
        add: i32,
    ) -> i32;
}

/// From now on, Ctrl+C and closing the console no longer end the process: [`was_interrupted`] says so, and the
/// program ends by itself.
pub fn catch_interrupt() -> Result<()> {
    // SAFETY: the handler has the right signature and lives as long as the program.
    if unsafe { SetConsoleCtrlHandler(Some(on_signal), 1) } != 0 {
        return Ok(());
    }
    Err(Error::new(
        code::CAPTURE,
        format!(
            "No se pudo atender Ctrl+C: {}.",
            std::io::Error::last_os_error()
        ),
    ))
}

/// Whether the person asked to stop.
pub fn was_interrupted() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// Windows calls it on a thread of its own.
unsafe extern "system" fn on_signal(kind: u32) -> i32 {
    ASKED.store(true, Ordering::Relaxed);
    if !matches!(kind, CTRL_C | CTRL_BREAK) {
        // The console is closing, or the session of Windows. Returning would end the process at once; waiting
        // gives it the seconds that Windows allows to save.
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    1
}
