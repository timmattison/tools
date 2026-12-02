//! The entry of lg: parse the command line and run the action.

use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;

/// Runs lg and gives its exit code.
#[must_use]
pub fn main() -> ExitCode {
    let _cli = Cli::parse();
    ExitCode::SUCCESS
}
