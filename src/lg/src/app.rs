//! The entry of lg: parse the command line and run the action.

use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::Cli;
use crate::exit_code;

/// Runs lg and gives its exit code.
#[must_use]
pub fn main() -> ExitCode {
    let cli = Cli::parse();
    if let Err(error) = cli.action() {
        error.exit();
    }
    // A write that fails has no other place to report.
    let _ = writeln!(std::io::stderr(), "lg: this action is not ready");
    ExitCode::from(exit_code::ERROR)
}
