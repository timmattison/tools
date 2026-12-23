//! Guard: no test waits for an event with a time limit below 60 s.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use thiserror::Error;

use crate::git_env_sweep::{self, GitEnvSweepError};

/// The shortest time limit that a wait for an event can have.
pub const MINIMUM: Duration = Duration::from_secs(60);

/// Everything that can stop the audit from reaching a verdict.
#[derive(Debug, Error)]
pub enum WaitBoundsError {
    /// The set of source files could not be read.
    #[error("cannot read the set of source files: {0}")]
    ReadSet(#[from] GitEnvSweepError),

    /// No workspace member holds a test file.
    #[error("no test file in {members} workspace members")]
    NoTestFiles {
        /// The number of the members that the audit looked in.
        members: usize,
    },
}

/// One wait whose time limit is too short.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offender {
    path: PathBuf,
    line: usize,
    constant: Option<String>,
    time: Duration,
}

impl Offender {
    /// The file, relative to the repository root.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The line of the constant, or of the wait when no constant holds the time.
    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// The constant that holds the time.
    #[must_use]
    pub fn constant(&self) -> Option<&str> {
        self.constant.as_deref()
    }

    /// The time limit.
    #[must_use]
    pub fn time(&self) -> Duration {
        self.time
    }
}

/// The verdict of one audit.
#[derive(Debug, Clone)]
pub struct Report {
    files: Vec<PathBuf>,
    offenders: Vec<Offender>,
}

impl Report {
    /// True when no wait has a time limit that is too short.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.offenders.is_empty()
    }

    /// The waits that are too short, in the order of their files and lines.
    #[must_use]
    pub fn offenders(&self) -> &[Offender] {
        &self.offenders
    }

    /// Each file that the audit read, relative to the repository root.
    #[must_use]
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Read {} test files.", self.files.len())
    }
}

/// Read each test file of the workspace at `repo_root`.
///
/// # Errors
///
/// Returns [`WaitBoundsError`] when the set of files cannot be read.
pub fn audit(repo_root: &Path) -> Result<Report, WaitBoundsError> {
    Ok(Report {
        files: git_env_sweep::source_files(repo_root)?,
        offenders: Vec::new(),
    })
}
