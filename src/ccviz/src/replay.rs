//! The subcommand `ccviz replay`.

use std::num::{NonZeroU32, NonZeroUsize};
use std::path::PathBuf;

use crate::source::{DateRange, EmptyRange, SourceArgs};

pub mod page;
pub mod project;
pub mod timeline;
pub mod tree;

/// The options of `ccviz replay`.
#[derive(Debug, clap::Args)]
pub struct ReplayArgs {
    /// The directory of the project. A worktree counts as its repository [default: the root of the git repository that holds the current directory]
    #[arg(long, value_name = "DIR")]
    project: Option<PathBuf>,

    #[command(flatten)]
    source: SourceArgs,

    /// The longest play time. A short history plays at its real speed, thus it can end earlier
    #[arg(long, value_name = "SECONDS", default_value = "120")]
    duration: NonZeroU32,

    /// The longest gap between two events, in seconds of real time. The replay cuts each longer gap, and then it makes all gaps smaller to fit in the duration
    #[arg(long, value_name = "SECONDS", default_value = "60")]
    max_gap: NonZeroU32,

    /// The most events on the page. Above it, each change stays first, and then an even sample of the reads
    #[arg(long, value_name = "N", default_value = "50000")]
    max_events: NonZeroUsize,

    // The default is in the current directory, because that is where the user
    // wants the file.
    /// The HTML file to write
    #[arg(short, long, value_name = "FILE", default_value = "ccviz-replay.html")]
    output: PathBuf,
}

/// A run of `ccviz replay` that failed. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum ReplayError {}

impl ReplayArgs {
    /// The range that the options ask for.
    ///
    /// # Errors
    ///
    /// Returns [`EmptyRange`] when `--since` is after `--until`.
    pub fn range(&self) -> Result<DateRange, EmptyRange> {
        self.source.range()
    }

    /// Reads the transcripts, writes the page of the events in `range`, and
    /// prints the path of the page.
    ///
    /// # Errors
    ///
    /// Returns a [`ReplayError`] when there is nothing to draw, or when the page
    /// cannot be written. A transcript that cannot be read is not an error.
    pub fn run(&self, range: DateRange) -> Result<(), ReplayError> {
        let _ = range;
        Ok(())
    }
}
