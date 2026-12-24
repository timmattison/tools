//! The `ccviz` binary.

// Stricter than the inherited `[workspace.lints]` set; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::indexing_slicing)]

use std::fmt::Display;
use std::process::ExitCode;

use ccviz::replay::ReplayArgs;
use ccviz::skyline::SkylineArgs;
use ccviz::stream::StreamArgs;
use chrono::Local;
use clap::error::ErrorKind;
use clap::{Args, Command, Parser, Subcommand};

/// The subcommand of [`View::Stream`], as its usage line names it.
const STREAM_COMMAND: &str = "ccviz stream";
/// The subcommand of [`View::Replay`], as its usage line names it.
const REPLAY_COMMAND: &str = "ccviz replay";
/// The subcommand of [`View::Skyline`], as its usage line names it.
const SKYLINE_COMMAND: &str = "ccviz skyline";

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
    /// Draws an animation of the sessions of one project, as one HTML file
    ///
    /// Each session moves through the files that it reads and changes. The page
    /// holds the name of the project, the paths of the files below it, times,
    /// and the start of each session ID. It also holds the names of the files
    /// outside the project, but not their directories. It never holds the text
    /// of a session.
    Replay(ReplayArgs),
    /// Makes a 3D model of the activity of one year, with one column for each day
    ///
    /// The subcommand writes a script for Sculta (https://github.com/wrong-nebula/sculta)
    /// and starts the command `sculta`, which makes the model and an image of it.
    /// The model holds the totals of the days, the year, and the text `Claude Code`.
    /// It never holds the name of a project, a path, or the text of a session.
    Skyline(SkylineArgs),
}

fn main() -> ExitCode {
    let result = match Cli::parse().view {
        View::Stream(args) => match args.query() {
            Ok(query) => args.run(&query).map_err(|error| error.to_string()),
            Err(error) => usage_error::<StreamArgs>(STREAM_COMMAND, error),
        },
        View::Replay(args) => match args.range() {
            Ok(range) => args.run(range).map_err(|error| error.to_string()),
            Err(error) => usage_error::<ReplayArgs>(REPLAY_COMMAND, error),
        },
        View::Skyline(args) => match args.job(Local::now().date_naive()) {
            Ok(job) => args.run(&job).map_err(|error| error.to_string()),
            Err(error) => usage_error::<SkylineArgs>(SKYLINE_COMMAND, error),
        },
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("ccviz: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Stops the process with a usage error of the subcommand `command`, whose
/// options are `A`.
fn usage_error<A: Args>(command: &'static str, error: impl Display) -> ! {
    A::augment_args(Command::new(command))
        .error(ErrorKind::ArgumentConflict, error)
        .exit()
}
