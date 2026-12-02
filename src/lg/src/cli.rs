//! The command line of lg.

use clap::Parser;

use crate::exit_code;

/// The command line of `lg`.
#[derive(Parser, Debug)]
#[command(
    name = "lg",
    version = buildinfo::version_string!(),
    about = "Runs the max of all CPU load requests on the machine, not their sum",
    after_help = exit_code::help_section()
)]
pub struct Cli {}
