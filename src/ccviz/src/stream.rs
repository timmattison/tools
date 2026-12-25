//! The subcommand `ccviz stream`.

use std::num::NonZeroUsize;
use std::path::PathBuf;

use clap::ValueEnum;

use crate::page::{self, PageError};
use crate::source::{self, DateRange, EmptyRange, RangeArgs, SourceArgs, SourceError, WriteError};
use crate::table::{aggregate, AggregateError, Bucket, Layers, Measure, Query};

/// The options of `ccviz stream`.
#[derive(Debug, clap::Args)]
pub struct StreamArgs {
    /// What one layer is
    #[arg(long, value_enum, default_value_t = LayerKind::Project)]
    by: LayerKind,

    /// What the thickness of a layer counts. With `--by tool`, it is always the count of the tool calls
    #[arg(long, value_enum, default_value_t = Measure::Messages)]
    measure: Measure,

    /// The count of the largest layers that keep their name. The others go into one layer, `other`, or `(other)` when a layer that keeps its name is `other`
    #[arg(long, value_name = "N", default_value = "12")]
    top: NonZeroUsize,

    /// The width of one bucket, in the local time zone
    #[arg(long, value_enum, default_value_t = Bucket::Day)]
    bucket: Bucket,

    #[command(flatten)]
    days: RangeArgs,

    #[command(flatten)]
    source: SourceArgs,

    // The default is in the current directory, because that is where the user
    // wants the file.
    /// The HTML file to write
    #[arg(short, long, value_name = "FILE", default_value = "ccviz-stream.html")]
    output: PathBuf,
}

/// A value of `--by`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
enum LayerKind {
    /// The last component of the working directory. A worktree in `X-worktrees/` belongs to `X`
    Project,
    /// The name of the tool of each tool call
    Tool,
    /// The model of each answer. A prompt has no model
    Model,
}

/// Options that do not go together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum UsageError {
    /// `--measure tokens` with `--by tool`.
    #[error(
        "--measure tokens does not go together with --by tool, because a tool call has no tokens \
         of its own. Remove --measure tokens, or use --by project or --by model"
    )]
    TokensOfTools,
    /// The range holds no day.
    #[error(transparent)]
    Range(#[from] EmptyRange),
}

/// A run of `ccviz stream` that failed. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    /// The transcripts cannot be read.
    #[error(transparent)]
    Source(#[from] SourceError),
    /// The store has no value in the range.
    #[error(
        "the transcripts below {} hold no {unit}{range}. {}",
        projects_dir.display(),
        next_step(*range)
    )]
    Empty {
        /// The store.
        projects_dir: PathBuf,
        /// What the measure counts.
        unit: &'static str,
        /// The range that the user gave.
        range: DateRange,
    },
    /// The range has too many buckets.
    #[error(
        "{error}. Make the range smaller with --since and --until{}.",
        match bucket {
            Bucket::Day => ", or use --bucket week",
            Bucket::Week => "",
        }
    )]
    TooLarge {
        /// The range and the count of its buckets.
        error: AggregateError,
        /// The width of a bucket that the user asked for.
        bucket: Bucket,
    },
    /// The page cannot be made.
    #[error(
        "{0}. This is a defect of ccviz. No fix is recommended, because the cause needs a debug \
         session."
    )]
    Page(#[from] PageError),
    /// The page cannot be written.
    #[error(transparent)]
    Write(#[from] WriteError),
}

/// What the user can do when `range` holds nothing.
fn next_step(range: DateRange) -> &'static str {
    if range.is_open() {
        "Give a different directory with --projects-dir <DIR>."
    } else {
        "Give a larger range with --since and --until, or a different directory with \
         --projects-dir <DIR>."
    }
}

impl StreamArgs {
    /// The query that the options ask for.
    ///
    /// # Errors
    ///
    /// Returns a [`UsageError`] when two options do not go together.
    pub fn query(&self) -> Result<Query, UsageError> {
        let layers = match (self.by, self.measure) {
            (LayerKind::Project, measure) => Layers::Projects(measure),
            (LayerKind::Model, measure) => Layers::Models(measure),
            (LayerKind::Tool, Measure::Messages) => Layers::Tools,
            (LayerKind::Tool, Measure::Tokens) => return Err(UsageError::TokensOfTools),
        };
        let DateRange { since, until } = self.days.range()?;
        Ok(Query {
            layers,
            bucket: self.bucket,
            since,
            until,
            top: self.top,
        })
    }

    /// Reads the transcripts, writes the page of `query`, and prints the path of
    /// the page.
    ///
    /// # Errors
    ///
    /// Returns a [`StreamError`] when there is nothing to draw, or when the page
    /// cannot be written. A transcript that cannot be read is not an error.
    pub fn run(&self, query: &Query) -> Result<(), StreamError> {
        let (projects_dir, reading) = self.source.read()?;
        let table =
            aggregate(&reading.entries, query, &chrono::Local).map_err(|error| match error {
                AggregateError::Empty => StreamError::Empty {
                    projects_dir,
                    unit: query.layers.unit(),
                    range: DateRange {
                        since: query.since,
                        until: query.until,
                    },
                },
                error @ AggregateError::TooManyBuckets { .. } => StreamError::TooLarge {
                    error,
                    bucket: query.bucket,
                },
            })?;
        let page = page::render(&table, query)?;
        source::write_file(&self.output, page)?;
        Ok(())
    }
}
