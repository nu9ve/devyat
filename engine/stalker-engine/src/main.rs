//! `stalker-engine.exe`: the engine of the app, or one order of the command line (`docs/windows-engine-api.md` §1).

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    let arguments = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    stalker_engine::run(arguments)
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("stalker-engine sólo corre en Windows.");
    ExitCode::FAILURE
}
