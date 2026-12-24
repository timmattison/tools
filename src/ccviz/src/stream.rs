//! The subcommand `ccviz stream`.

use std::fmt;
use std::io::{self, Write as _};
use std::num::NonZeroUsize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::NaiveDate;
use clap::ValueEnum;
use indicatif::ProgressBar;
use num_format::{Locale, ToFormattedString};
use termbar::{ProgressStyleBuilder, TerminalWidth};

use crate::page::{self, PageError};
use crate::reader::{FindError, Reading, Transcripts};
use crate::table::{aggregate, AggregateError, Bucket, Layers, Measure, Query};

/// The form of a date on the command line.
const DATE_FORMAT: &str = "%Y-%m-%d";
/// The word before the progress bar.
const BAR_PREFIX: &str = "Files";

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

    /// The first day of the range (YYYY-MM-DD, local, inclusive) [default: the day of the first entry that counts]
    #[arg(long, value_name = "DATE", value_parser = parse_date)]
    since: Option<NaiveDate>,

    /// The last day of the range (YYYY-MM-DD, local, inclusive) [default: the day of the last entry that counts]
    #[arg(long, value_name = "DATE", value_parser = parse_date)]
    until: Option<NaiveDate>,

    /// The directory that holds the transcripts [default: ~/.claude/projects]
    #[arg(long, value_name = "DIR")]
    projects_dir: Option<PathBuf>,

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

/// Reads a date of the command line.
///
/// chrono reads `26-12-01` as a day of the year 26. Thus a date counts only when
/// its own text is `text`.
fn parse_date(text: &str) -> Result<NaiveDate, String> {
    let date = NaiveDate::parse_from_str(text, DATE_FORMAT).map_err(|error| error.to_string());
    date.and_then(|date| {
        (date.format(DATE_FORMAT).to_string() == text)
            .then_some(date)
            .ok_or_else(|| "the form of the date is wrong".to_owned())
    })
    .map_err(|error| format!("{error}. Give a date as YYYY-MM-DD, for example 2026-12-24"))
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
    /// `--since` is after `--until`.
    #[error("--since {since} is after --until {until}. Give a --since that is not after --until")]
    EmptyRange {
        /// The value of `--since`.
        since: NaiveDate,
        /// The value of `--until`.
        until: NaiveDate,
    },
}

/// A run of `ccviz stream` that failed. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum StreamError {
    /// The home directory is not known, thus there is no default store.
    #[error(
        "cannot find the home directory. Give the directory of the transcripts with \
         --projects-dir <DIR>."
    )]
    NoHome,
    /// The store cannot be listed.
    #[error("{0}. Give the directory of the transcripts with --projects-dir <DIR>.")]
    Find(#[from] FindError),
    /// The store has no value in the range.
    #[error(
        "the transcripts below {} hold no {unit}{range}. {}",
        projects_dir.display(),
        range.next_step()
    )]
    Empty {
        /// The store.
        projects_dir: PathBuf,
        /// What the measure counts.
        unit: &'static str,
        /// The range that the user gave.
        range: Range,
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
    #[error(
        "cannot write the page to {}: {source}. Give a file in a directory that exists and that \
         you can write to, with --output <FILE>.",
        path.display()
    )]
    Write {
        /// The file.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
}

/// The range that the user gave, as the end of a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Range {
    since: Option<NaiveDate>,
    until: Option<NaiveDate>,
}

impl Range {
    /// What the user can do when the range is empty.
    fn next_step(self) -> &'static str {
        if self.since.is_none() && self.until.is_none() {
            "Give a different directory with --projects-dir <DIR>."
        } else {
            "Give a larger range with --since and --until, or a different directory with \
             --projects-dir <DIR>."
        }
    }
}

impl fmt::Display for Range {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(since) = self.since {
            write!(f, " from {since}")?;
        }
        if let Some(until) = self.until {
            write!(f, " to {until}")?;
        }
        Ok(())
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
        if let (Some(since), Some(until)) = (self.since, self.until) {
            if since > until {
                return Err(UsageError::EmptyRange { since, until });
            }
        }
        Ok(Query {
            layers,
            bucket: self.bucket,
            since: self.since,
            until: self.until,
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
        let projects_dir = match &self.projects_dir {
            Some(dir) => dir.clone(),
            None => claude_transcript::projects_dir(&dirs::home_dir().ok_or(StreamError::NoHome)?),
        };
        let transcripts = Transcripts::find(&projects_dir)?;
        let reading = read_with_progress(&transcripts);
        report(&reading);

        let table =
            aggregate(&reading.entries, query, &chrono::Local).map_err(|error| match error {
                AggregateError::Empty => StreamError::Empty {
                    projects_dir,
                    unit: query.layers.unit(),
                    range: Range {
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
        std::fs::write(&self.output, page).map_err(|source| StreamError::Write {
            path: self.output.clone(),
            source,
        })?;
        // The page is there also when nobody reads the path.
        let _ = writeln!(io::stdout(), "{}", self.output.display());
        Ok(())
    }
}

/// Reads the transcripts, with a progress bar when standard error is a terminal.
fn read_with_progress(transcripts: &Transcripts) -> Reading {
    let count = transcripts.file_count();
    let bar = ProgressBar::new(transcripts.total_bytes()).with_prefix(BAR_PREFIX);
    let width = TerminalWidth::get_or_default();
    if let Ok(style) = ProgressStyleBuilder::batch().build(width) {
        bar.set_style(style);
    }
    let show = |done: usize| bar.set_message(format!("({done}/{count})"));
    show(0);

    let done = AtomicUsize::new(0);
    let reading = transcripts.read(|bytes| {
        show(done.fetch_add(1, Ordering::Relaxed) + 1);
        bar.inc(bytes);
    });
    bar.finish_and_clear();
    reading
}

/// Writes the closing line of a read to standard error.
fn report(reading: &Reading) {
    let number = |count: usize| count.to_formatted_string(&Locale::en);
    // The line is a report, thus a closed standard error does not stop the run.
    let _ = writeln!(
        io::stderr(),
        "files read: {}, files not readable: {}, entries used: {}, lines skipped: {}",
        number(reading.files),
        number(reading.unreadable),
        number(reading.entries.len()),
        number(reading.skipped_lines),
    );
}
