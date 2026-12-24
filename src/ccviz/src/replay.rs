//! The subcommand `ccviz replay`.

use std::io::{self, Write as _};
use std::iter;
use std::num::{NonZeroU32, NonZeroUsize};
use std::path::{Path, PathBuf};

use chrono::Local;

use crate::replay::project::Project;
use crate::replay::timeline::{Pace, Timeline};
use crate::replay::tree::Tree;
use crate::source::{
    self, number, DateRange, EmptyRange, RangeArgs, SourceArgs, SourceError, WriteError,
};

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
    days: RangeArgs,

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
pub enum ReplayError {
    /// The user gave no project, and the current directory is in no repository.
    #[error(
        "the current directory is in no git repository, thus it names no project. Give the \
         directory of the project with --project <DIR>."
    )]
    NoProject,
    /// The path of the project has no absolute form.
    #[error(
        "cannot find the directory {}: {source}. Give the directory of the project with \
         --project <DIR>.",
        path.display()
    )]
    BadProject {
        /// The path that the user gave.
        path: PathBuf,
        /// The cause.
        source: io::Error,
    },
    /// The transcripts cannot be read.
    #[error(transparent)]
    Source(#[from] SourceError),
    /// The project has no file event in the range.
    #[error(
        "the transcripts below {} hold no read and no change of a file by a session of the \
         project {}{range}. Give a different project with --project <DIR>, {}or a different \
         directory of transcripts with --projects-dir <DIR>.",
        projects_dir.display(),
        project.display(),
        if range.is_open() { "" } else { "a larger range with --since and --until, " }
    )]
    Empty {
        /// The directory of the transcripts.
        projects_dir: PathBuf,
        /// The directory of the project.
        project: PathBuf,
        /// The range that the user gave.
        range: DateRange,
    },
    /// The page cannot be made.
    #[error(
        "the template of the page failed: {0}. This is a defect of ccviz. No fix is recommended, \
         because the cause needs a debug session."
    )]
    Page(#[from] minijinja::Error),
    /// The page cannot be written.
    #[error(transparent)]
    Write(#[from] WriteError),
}

impl ReplayArgs {
    /// The range that the options ask for.
    ///
    /// # Errors
    ///
    /// Returns [`EmptyRange`] when `--since` is after `--until`.
    pub fn range(&self) -> Result<DateRange, EmptyRange> {
        self.days.range()
    }

    /// Reads the transcripts, writes the page of the events in `range`, and
    /// prints the path of the page.
    ///
    /// # Errors
    ///
    /// Returns a [`ReplayError`] when there is nothing to draw, or when the page
    /// cannot be written. A transcript that cannot be read is not an error.
    pub fn run(&self, range: DateRange) -> Result<(), ReplayError> {
        let directory = match &self.project {
            Some(directory) => directory.clone(),
            None => repository().ok_or(ReplayError::NoProject)?,
        };
        let project = project_at(&directory)?;
        let (projects_dir, reading) = self.source.read()?;

        let mut activities = project.activities(&reading.file_events, project::resolve_links);
        activities.retain(|one| range.contains(one.time.with_timezone(&Local).date_naive()));
        if activities.is_empty() {
            return Err(ReplayError::Empty {
                projects_dir,
                project: directory,
                range,
            });
        }
        let count = activities.len();
        let activities = timeline::sample(activities, self.max_events);
        self.report(count, activities.len());

        let tree = Tree::new(activities.iter().map(|activity| &*activity.path));
        let timeline = Timeline::new(
            &activities,
            &tree,
            Pace {
                duration: self.duration,
                max_gap: self.max_gap,
            },
        );
        let page = page::render(&project.name(), &tree, &timeline)?;
        source::write_file(&self.output, page)?;
        Ok(())
    }

    /// Says how many of `count` events the page leaves out, when it has only
    /// `kept` of them.
    fn report(&self, count: usize, kept: usize) {
        if kept < count {
            // The line is a report, thus a closed standard error does not stop
            // the run.
            let _ = writeln!(
                io::stderr(),
                "events left out: {} of {}. To keep more events, give a larger --max-events \
                 (now {})",
                number(count - kept),
                number(count),
                number(self.max_events.get()),
            );
        }
    }
}

/// The main worktree of the repository that holds the current directory.
///
/// The function reads the current directory, because that directory names the
/// project that the user wants.
fn repository() -> Option<PathBuf> {
    // For a submodule, git gives its git directory as the main worktree. That
    // directory holds no `.git` entry.
    repowalker::find_repo_context()
        .map(|context| context.main_worktree().to_path_buf())
        .filter(|root| repowalker::holds_git_entry(root))
        .or_else(repowalker::find_git_repo)
}

/// The project of `directory`, which can be gone.
///
/// A transcript holds the path with no symbolic link in it. A person can give a
/// path through a link, thus the project has the two names.
fn project_at(directory: &Path) -> Result<Project, ReplayError> {
    let absolute = std::path::absolute(directory).map_err(|source| ReplayError::BadProject {
        path: directory.to_path_buf(),
        source,
    })?;
    let real = project::resolve_links(&absolute);
    // As text, `link/..` is the directory that holds the link. For the file
    // system, it is the directory that holds the target of the link.
    let as_text = project::normalize(&absolute);
    let is_same = project::resolve_links(&as_text) == project::normalize(&real);
    Ok(Project::new(
        iter::once(real).chain(is_same.then_some(as_text)),
    ))
}
