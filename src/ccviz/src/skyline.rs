//! The subcommand `ccviz skyline`.

use std::path::{Path, PathBuf};

use chrono::{Datelike, NaiveDate};

use crate::skyline::engine::EngineError;
use crate::skyline::grid::{EmptyYear, Grid, Scale, Year};
use crate::source::{self, SourceArgs, SourceError, WriteError};
use crate::table::{daily_totals, Layers, Measure};

pub mod engine;
pub mod grid;
pub mod script;

/// The files of a model when the user names none.
const DEFAULT_MODEL: [&str; 2] = ["ccviz-skyline.glb", "ccviz-skyline.png"];
/// The file of the script when the user names none.
const DEFAULT_SCRIPT: &str = "ccviz-skyline.sculta";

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
pub enum UsageError {
    /// The year does not have four digits.
    #[error("the year {0} does not have four digits. Give a year as YYYY, for example 2026")]
    Year(i32),
    /// More than one file for one script.
    #[error("--script-only writes one file, thus it takes only one --output")]
    ScriptFiles,
    /// `sculta` cannot write to this path.
    #[error(
        "sculta cannot write to the path '{}', because it reads a comma as the end of a path, \
         and it removes white space at the end of a path. Give a path with no comma and with no \
         white space at its end",
        .0.display()
    )]
    Output(PathBuf),
}

/// A run of `ccviz skyline` that failed. Each message gives the next step.
#[derive(Debug, thiserror::Error)]
pub enum SkylineError {
    /// The transcripts cannot be read.
    #[error(transparent)]
    Source(#[from] SourceError),
    /// The year has no value.
    #[error(
        "the transcripts below {} hold no {unit} in {year}. Give a different year with --year \
         <YYYY>, or a different directory with --projects-dir <DIR>.",
        projects_dir.display()
    )]
    Empty {
        /// The directory of the transcripts.
        projects_dir: PathBuf,
        /// What the measure counts.
        unit: &'static str,
        /// The year of the model.
        year: i32,
    },
    /// The script cannot be written.
    #[error(transparent)]
    Write(#[from] WriteError),
    /// The model cannot be made.
    #[error(transparent)]
    Engine(#[from] EngineError),
}

/// What a run makes.
///
/// Only [`SkylineArgs::job`] makes a job, thus `sculta` can write to each file
/// of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Job {
    year: Year,
    files: Files,
}

/// The files of a job.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Files {
    /// Only the script.
    Script(PathBuf),
    /// The files that `sculta` makes from the script.
    Model(Vec<PathBuf>),
}

impl SkylineArgs {
    /// The job that the options ask for. `today` gives the default year.
    ///
    /// # Errors
    ///
    /// Returns a [`UsageError`] when the options name no job.
    pub fn job(&self, today: NaiveDate) -> Result<Job, UsageError> {
        let number = self.year.unwrap_or(today.year());
        let year = Year::new(number).ok_or(UsageError::Year(number))?;
        let files = match (self.script_only, &self.output[..]) {
            (true, []) => Files::Script(DEFAULT_SCRIPT.into()),
            (true, [path]) => Files::Script(path.clone()),
            (true, _) => return Err(UsageError::ScriptFiles),
            (false, []) => Files::Model(DEFAULT_MODEL.map(PathBuf::from).into()),
            (false, paths) => match paths.iter().find(|path| sculta_changes(path)) {
                Some(path) => return Err(UsageError::Output(path.clone())),
                None => Files::Model(paths.into()),
            },
        };
        Ok(Job { year, files })
    }

    /// Reads the transcripts, makes the files of `job`, and prints the path of
    /// each file.
    ///
    /// # Errors
    ///
    /// Returns a [`SkylineError`] when there is nothing to draw, or when a file
    /// cannot be made. A transcript that cannot be read is not an error.
    pub fn run(&self, job: &Job) -> Result<(), SkylineError> {
        let (projects_dir, reading) = self.source.read()?;
        let totals = daily_totals(&reading.entries, self.measure, &chrono::Local);
        let grid =
            Grid::new(job.year, &totals, self.scale).map_err(|EmptyYear| SkylineError::Empty {
                projects_dir,
                unit: Layers::Projects(self.measure).unit(),
                year: job.year.number(),
            })?;
        let script = script::script(&grid);
        match &job.files {
            Files::Script(path) => source::write_file(path, script)?,
            Files::Model(paths) => {
                engine::make_model(&self.sculta, &script, paths)?;
                for path in paths {
                    source::print_path(path);
                }
            }
        }
        Ok(())
    }
}

/// Whether `sculta` writes to a different path than `path`. It divides the value
/// of `--out` at each comma, and it removes white space at the end. It has no
/// escape for them.
fn sculta_changes(path: &Path) -> bool {
    let path = path.to_string_lossy();
    path.contains(',') || path.ends_with(char::is_whitespace)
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
