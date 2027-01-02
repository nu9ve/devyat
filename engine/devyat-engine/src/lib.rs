//! The engine of devyat for Windows (`docs/windows-engine-api.md` §5): the app's state machine, its methods and
//! the pipe. The rules are those of `AppModel.swift`; the interface in C# only shows [`state`] and asks.
//!
//! What it records with is behind [`devices`], so the tests run without a screen or a microphone.
//!
//! No lock is held while a device, a file or the pipe is used, except the ones that put those in order. When two
//! are taken, the one of [`state::Shared`] is always the last.
#![cfg(windows)]

pub mod app;
pub mod cli;
pub mod controller;
pub mod devices;
pub mod dispatch;
pub mod error;
pub mod follower;
pub mod library;
pub mod lights;
pub mod mcp;
pub mod monitor;
pub mod notes;
pub mod nuun;
mod os;
pub mod params;
mod preview;
mod project;
pub mod recording;
pub mod samples;
pub mod scene;
pub mod server;
mod signal;
pub mod state;
pub mod summary;
mod timer;
mod worker;

use std::process::ExitCode;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// Runs what the command line asks for. `arguments` go without the program's name.
pub fn run(arguments: Vec<String>) -> ExitCode {
    // Before anything looks at a screen: Windows decides it once per process.
    devyat_capture::sources::use_physical_pixels();
    match arguments.split_first() {
        Some((order, rest)) if order == "serve" => server::run(rest),
        _ => cli::run(arguments),
    }
}

/// A panic in another thread does not take the engine with it: what it left is still used.
pub(crate) fn lock<T: ?Sized>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
