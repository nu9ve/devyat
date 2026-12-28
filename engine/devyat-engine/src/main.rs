//! `devyat-engine.exe`: the engine of the app, or one order of the command line (`docs/windows-engine-api.md` §1).

use std::process::ExitCode;

#[cfg(windows)]
fn main() -> ExitCode {
    let arguments = std::env::args_os()
        .skip(1)
        .map(|argument| argument.to_string_lossy().into_owned())
        .collect();
    devyat_engine::run(arguments)
}

#[cfg(not(windows))]
fn main() -> ExitCode {
    eprintln!("devyat-engine sólo corre en Windows.");
    ExitCode::FAILURE
}
