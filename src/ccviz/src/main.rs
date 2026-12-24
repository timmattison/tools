//! The `ccviz` binary.

// Stricter than the inherited `[workspace.lints]` set; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::indexing_slicing)]

use std::process::ExitCode;

use ccviz::stream::StreamArgs;
use clap::error::ErrorKind;
use clap::{Args as _, Command, Parser, Subcommand};

/// The subcommand of [`View::Stream`], as its usage line names it.
const STREAM_COMMAND: &str = "ccviz stream";

/// Draws pictures of the work in the Claude Code transcripts
#[derive(Parser)]
#[command(name = "ccviz", version = buildinfo::version_string!())]
struct Cli {
    #[command(subcommand)]
    view: View,
}

/// One picture.
#[derive(Subcommand)]
enum View {
    /// Draws a stream graph of the activity over time, as one HTML file
    ///
    /// The horizontal axis is time. Each layer is one project, one tool, or one
    /// model, and its thickness is its activity. The page holds names, dates,
    /// and numbers, and it never holds the text of a session.
    Stream(StreamArgs),
}

fn main() -> ExitCode {
    let View::Stream(args) = Cli::parse().view;
    let query = args.query().unwrap_or_else(|error| {
        StreamArgs::augment_args(Command::new(STREAM_COMMAND))
            .error(ErrorKind::ArgumentConflict, error)
            .exit()
    });
    match args.run(&query) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ccviz: {error}");
            ExitCode::FAILURE
        }
    }
}
