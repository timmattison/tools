//! The entry of lg: parse the command line and run the action.

use std::io::Write;
use std::process::ExitCode;

use clap::Parser;

use crate::cli::{Action, Cli};
use crate::{daemon, exit_code};

/// Runs lg and gives its exit code.
#[must_use]
pub fn main() -> ExitCode {
    let cli = Cli::parse();
    let action = match cli.action() {
        Ok(action) => action,
        Err(error) => error.exit(),
    };
    match action {
        Action::Daemon { dir } => ExitCode::from(daemon::run(&dir)),
        Action::List { .. } | Action::Set(_) | Action::Stop(_) | Action::StopAll => {
            // A write that fails has no other place to report.
            let _ = writeln!(std::io::stderr(), "lg: this action is not ready");
            ExitCode::from(exit_code::ERROR)
        }
    }
}
