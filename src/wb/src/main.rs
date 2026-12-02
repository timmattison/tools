//! `wb` ("Whoa, Buddy!") — holds the combined CPU use of all processes of one
//! name to a limit, on macOS.

use std::process::ExitCode;

use clap::Parser;
use wb::cli::Cli;

fn main() -> ExitCode {
    run(&Cli::parse())
}

/// Says that `wb` supports only macOS.
///
/// The process list, the CPU time of each process, and the job rule come
/// from calls of the macOS kernel. No other platform has them.
#[cfg(not(target_os = "macos"))]
fn run(_cli: &Cli) -> ExitCode {
    eprintln!("{}", wb::startup::UNSUPPORTED_PLATFORM);
    ExitCode::from(wb::startup::EXIT_UNSUPPORTED)
}

/// Runs the dry run, and gives the exit code.
#[cfg(target_os = "macos")]
fn run(_cli: &Cli) -> ExitCode {
    ExitCode::SUCCESS
}
