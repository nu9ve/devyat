//! The orders of the command line: recovery tools for a session, the notes' router, nüün, and recording without an
//! interface. The same as `stalker-session` on the Mac (`SessionCommand.swift`), plus `record`.
//!
//! The recovery tools write a new file that the person chooses and never change the session, so they are safe on
//! an interrupted one.

mod arguments;
mod notes;
mod nuun;
mod record;
mod session;

use arguments::Order;
use stalker_session::{Platform, PresetLibrary, PresetStore, Result};
use stalker_suite::Paths;
use std::io::Write;
use std::process::ExitCode;

const FAILED: u8 = 1;
/// The order is not understood.
const WRONG_USE: u8 = 2;

/// What an order leaves on the console.
#[derive(Debug, Default, PartialEq, Eq)]
struct Outcome {
    /// For the standard output, with its line breaks.
    text: String,
    /// For the standard error.
    errors: String,
    code: u8,
}

impl Outcome {
    fn said(text: String) -> Self {
        Self {
            text,
            ..Self::default()
        }
    }

    fn failed(code: u8, errors: String) -> Self {
        Self {
            errors,
            code,
            ..Self::default()
        }
    }
}

/// Runs one order. `arguments` go without the program's name.
pub fn run(arguments: Vec<String>) -> ExitCode {
    let outcome = match arguments::parse(&arguments) {
        Ok(order) => obey(order)
            .unwrap_or_else(|error| Outcome::failed(FAILED, format!("{}\n", error.message))),
        Err(message) => Outcome::failed(WRONG_USE, message),
    };
    // Whoever reads may have left, as `… | head` does.
    let _ = std::io::stdout().write_all(outcome.text.as_bytes());
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().write_all(outcome.errors.as_bytes());
    ExitCode::from(outcome.code)
}

fn obey(order: Order) -> Result<Outcome> {
    match order {
        Order::Session { session, what } => session::run(&session, &what).map(Outcome::said),
        Order::Classify { is_dry_run } => notes::classify(is_dry_run),
        Order::Digest(options) => notes::digest(&options),
        Order::Archived(folder) => nuun::archived(&folder),
        Order::Retitle {
            session,
            name,
            country,
        } => Ok(nuun::retitle(&session, &name, &country)),
        Order::NuunRetitle { action } => Ok(nuun::respond(&action)),
        Order::Record(options) => record::run(&options),
    }
}

/// The library of the app. `None` when there is none, or it does not read.
fn library(paths: &Paths) -> Option<PresetLibrary> {
    PresetStore::new(paths.presets())
        .load(
            &paths.default_library.to_string_lossy(),
            &[],
            Platform::Windows,
        )
        .ok()
}
