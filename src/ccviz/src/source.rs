//! The parts that the subcommands share: the range of days, the read of the
//! transcripts with its progress bar, and the write of a file.

use std::fmt;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use chrono::NaiveDate;
use indicatif::ProgressBar;
use num_format::{Locale, ToFormattedString};
use termbar::{ProgressStyleBuilder, TerminalWidth};

use crate::reader::{FindError, Reading, Transcripts};

/// The form of a date on the command line.
const DATE_FORMAT: &str = "%Y-%m-%d";
/// The word before the progress bar.
const BAR_PREFIX: &str = "Files";

/// The options that select the days.
#[derive(Debug, clap::Args)]
pub struct RangeArgs {
    /// The first day of the range (YYYY-MM-DD, local, inclusive) [default: the day of the first entry that counts]
    #[arg(long, value_name = "DATE", value_parser = parse_date)]
    since: Option<NaiveDate>,

    /// The last day of the range (YYYY-MM-DD, local, inclusive) [default: the day of the last entry that counts]
    #[arg(long, value_name = "DATE", value_parser = parse_date)]
    until: Option<NaiveDate>,
}

/// The option that selects the transcripts.
#[derive(Debug, clap::Args)]
pub struct SourceArgs {
    /// The directory that holds the transcripts [default: ~/.claude/projects]
    #[arg(long, value_name = "DIR")]
    projects_dir: Option<PathBuf>,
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

/// `--since` is after `--until`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("--since {since} is after --until {until}. Give a --since that is not after --until")]
pub struct EmptyRange {
    since: NaiveDate,
    until: NaiveDate,
}

/// The transcripts cannot be read. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    /// The home directory is not known, thus there is no default store.
    #[error(
        "cannot find the home directory. Give the directory of the transcripts with \
         --projects-dir <DIR>."
    )]
    NoHome,
    /// The store cannot be listed.
    #[error("{0}. Give the directory of the transcripts with --projects-dir <DIR>.")]
    Find(#[from] FindError),
}

/// A file cannot be written.
#[derive(Debug, thiserror::Error)]
#[error(
    "cannot write the file {}: {source}. Give a file in a directory that exists and that you \
     can write to, with --output <FILE>.",
    path.display()
)]
pub struct WriteError {
    path: PathBuf,
    source: io::Error,
}

/// The range of days that the user gave. As text, it is the end of a sentence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DateRange {
    /// The first day. `None` when the range has no start.
    pub since: Option<NaiveDate>,
    /// The last day. `None` when the range has no end.
    pub until: Option<NaiveDate>,
}

impl DateRange {
    /// Whether the range holds `date`.
    #[must_use]
    pub fn contains(&self, date: NaiveDate) -> bool {
        self.since.is_none_or(|since| date >= since) && self.until.is_none_or(|until| date <= until)
    }

    /// Whether the range holds each day.
    #[must_use]
    pub fn is_open(&self) -> bool {
        self.since.is_none() && self.until.is_none()
    }
}

impl fmt::Display for DateRange {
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

impl RangeArgs {
    /// The range that the options ask for.
    ///
    /// # Errors
    ///
    /// Returns [`EmptyRange`] when `--since` is after `--until`.
    pub fn range(&self) -> Result<DateRange, EmptyRange> {
        match (self.since, self.until) {
            (Some(since), Some(until)) if since > until => Err(EmptyRange { since, until }),
            (since, until) => Ok(DateRange { since, until }),
        }
    }
}

impl SourceArgs {
    /// Reads the transcripts, and writes the closing line of the read to
    /// standard error. Gives the directory of the transcripts too.
    ///
    /// # Errors
    ///
    /// Returns a [`SourceError`] when the directory of the transcripts cannot be
    /// listed. A transcript that cannot be read is not an error.
    pub fn read(&self) -> Result<(PathBuf, Reading), SourceError> {
        let projects_dir = match &self.projects_dir {
            Some(dir) => dir.clone(),
            None => claude_transcript::projects_dir(&dirs::home_dir().ok_or(SourceError::NoHome)?),
        };
        let reading = read_with_progress(&Transcripts::find(&projects_dir)?);
        report(&reading);
        Ok((projects_dir, reading))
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

/// A count as a person reads it.
pub(crate) fn number(count: usize) -> String {
    count.to_formatted_string(&Locale::en)
}

/// Writes `text` to the file `path`, and prints the path.
///
/// # Errors
///
/// Returns a [`WriteError`] when the file cannot be written.
pub fn write_file(path: &Path, text: String) -> Result<(), WriteError> {
    std::fs::write(path, text).map_err(|source| WriteError {
        path: path.to_path_buf(),
        source,
    })?;
    print_path(path);
    Ok(())
}

/// Prints the path of a file that the run made.
pub(crate) fn print_path(path: &Path) {
    // The file is there also when nobody reads the path.
    let _ = writeln!(io::stdout(), "{}", path.display());
}
