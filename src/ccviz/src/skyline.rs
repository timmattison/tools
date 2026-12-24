//! The subcommand `ccviz skyline`.

use std::path::PathBuf;

use chrono::{Datelike, NaiveDate};

use crate::skyline::grid::{Scale, Year};
use crate::source::{SourceArgs, SourceError};
use crate::table::Measure;

pub mod engine;
pub mod grid;
pub mod script;

/// The options of `ccviz skyline`.
#[derive(Debug, clap::Args)]
pub struct SkylineArgs {
    /// The year of the model (YYYY), in the local time zone [default: the current year]
    #[arg(long, value_name = "YYYY")]
    year: Option<i32>,

    /// What the height of a column counts, for all projects together
    #[arg(long, value_enum, default_value_t = Measure::Messages)]
    measure: Measure,

    /// How a value becomes a height. The largest day always gets the full height
    #[arg(long, value_enum, default_value_t = Scale::Sqrt)]
    scale: Scale,

    #[command(flatten)]
    source: SourceArgs,

    // The defaults are in the current directory, because that is where the user
    // wants the files.
    /// A file to write. Its extension selects the format, for example .glb, .stl, .3mf, or .png for an image. Give the option one time for each file [default: ccviz-skyline.glb and ccviz-skyline.png, or ccviz-skyline.sculta with --script-only]
    #[arg(short, long, value_name = "FILE")]
    output: Vec<PathBuf>,

    /// Write only the Sculta script of the model, and do not start sculta
    #[arg(long)]
    script_only: bool,

    /// The command sculta: a path, or a name on PATH
    #[arg(long, value_name = "PATH", default_value = "sculta")]
    sculta: PathBuf,
}

/// Options that have no meaning, or that do not go together.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum UsageError {}

/// A run of `ccviz skyline` that failed. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum SkylineError {
    /// The transcripts cannot be read.
    #[error(transparent)]
    Source(#[from] SourceError),
}

/// What a run makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    year: Year,
}

impl SkylineArgs {
    /// The job that the options ask for. `today` gives the default year.
    ///
    /// # Errors
    ///
    /// Returns a [`UsageError`] when the options name no job.
    pub fn job(&self, today: NaiveDate) -> Result<Job, UsageError> {
        let _ = (self.year, today.year());
        Ok(Job {
            year: Year::new(2026).unwrap_or_else(|| unreachable!("2026 has four digits")),
        })
    }

    /// Reads the transcripts, and makes the files of `job`.
    ///
    /// # Errors
    ///
    /// Returns a [`SkylineError`] when there is nothing to draw, or when a file
    /// cannot be made. A transcript that cannot be read is not an error.
    pub fn run(&self, job: &Job) -> Result<(), SkylineError> {
        let _ = (job, self.source.read()?);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    #[derive(Parser)]
    struct Cli {
        #[command(flatten)]
        args: SkylineArgs,
    }

    /// The year of the job of these options on 3 May 2031.
    fn year(arguments: &[&str]) -> i32 {
        let arguments = ["skyline"].iter().chain(arguments);
        let args = Cli::try_parse_from(arguments).expect("the options").args;
        let today = NaiveDate::from_ymd_opt(2031, 5, 3).expect("a date");
        args.job(today).expect("a job").year.number()
    }

    #[test]
    fn the_default_year_is_the_year_of_today() {
        assert_eq!(year(&[]), 2031);
        assert_eq!(year(&["--year", "2026"]), 2026);
    }
}
