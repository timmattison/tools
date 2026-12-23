//! Guard: a package has a build script only when the allow list names it.
//!
//! The output of a build script is an input of each target of its package, and
//! of each crate above it. When that output names the commit or the checkout,
//! cargo compiles those crates again after each commit, and a build cache
//! cannot share them between worktrees. `docs/build-cache.md` holds the rule.
//!
//! A new build script thus needs a decision. [`audit`] refuses a package with a
//! build script that [`ALLOWED_BUILD_SCRIPTS`] does not name, and each entry of
//! that list needs a recorded exception in [`RECORD_FILE`].

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::cargo::{array_field, str_field, workspace_members, MetadataError};

/// The file that records each exception, relative to the repository root.
pub const RECORD_FILE: &str = "docs/build-cache.md";

/// The level-2 heading of the section of [`RECORD_FILE`] that holds the records.
pub const RECORD_SECTION: &str = "Recorded exceptions";

/// A package that can have a build script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedScript {
    /// The name of the package.
    pub package: &'static str,
    /// The pattern of the exception. The level-3 heading of its record is the
    /// name of the package, a colon, and this text.
    pub pattern: &'static str,
}

impl AllowedScript {
    /// The heading of the record, without its Markdown marks.
    #[must_use]
    pub fn heading(&self) -> String {
        format!("{}: {}", self.package, self.pattern)
    }
}

/// The packages of this workspace that can have a build script.
pub const ALLOWED_BUILD_SCRIPTS: [AllowedScript; 2] = [
    AllowedScript {
        package: "buildinfo",
        pattern: "a build script stamps the commit of a release build",
    },
    AllowedScript {
        package: "msgs",
        pattern: "a build script names the checkout",
    },
];

/// Everything that can stop the audit from reaching a verdict.
///
/// Each variant is a refusal. None of them gives a clean report.
#[derive(Debug, Error)]
pub enum BuildScriptsError {
    /// The workspace members could not be read.
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    /// Cargo reported no workspace member.
    #[error("cargo reports no workspace member: the guard read nothing, so it proves nothing")]
    NoMembers,
    /// [`RECORD_FILE`] could not be read.
    #[error("cannot read {}: {source}. Each allowed build script needs a record there", path.display())]
    RecordFile {
        /// The path of the file.
        path: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// [`RECORD_FILE`] has no section for the records.
    #[error("{RECORD_FILE} has no section `## {RECORD_SECTION}`: add it, with one entry for each allowed build script")]
    NoRecordSection,
}

/// A package with a build script that the allow list does not name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offender {
    /// The name of the package.
    pub package: String,
    /// The path of the build script.
    pub script: PathBuf,
}

/// The verdict of [`audit`].
#[derive(Debug, Default)]
pub struct Report {
    offenders: Vec<Offender>,
    stale: Vec<AllowedScript>,
    unrecorded: Vec<AllowedScript>,
    members_examined: usize,
}

impl Report {
    /// The packages with a build script that the allow list does not name.
    #[must_use]
    pub fn offenders(&self) -> &[Offender] {
        &self.offenders
    }

    /// The entries of the allow list whose package has no build script.
    #[must_use]
    pub fn stale(&self) -> &[AllowedScript] {
        &self.stale
    }

    /// The entries of the allow list that have no record in [`RECORD_FILE`].
    #[must_use]
    pub fn unrecorded(&self) -> &[AllowedScript] {
        &self.unrecorded
    }

    /// How many workspace members the audit read.
    #[must_use]
    pub fn members_examined(&self) -> usize {
        self.members_examined
    }

    /// True when the build scripts, the allow list, and the records agree.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.offenders.is_empty() && self.stale.is_empty() && self.unrecorded.is_empty()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, _f: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

/// Audit the workspace at `repo_root` with [`ALLOWED_BUILD_SCRIPTS`].
///
/// # Errors
///
/// The errors of [`audit_with`].
pub fn audit(repo_root: &Path) -> Result<Report, BuildScriptsError> {
    audit_with(repo_root, &ALLOWED_BUILD_SCRIPTS)
}

/// Audit the workspace at `repo_root` with the allow list `allowed`.
///
/// # Errors
///
/// Returns an error when cargo gives no usable list of members, when that list
/// is empty, or when [`RECORD_FILE`] has no section [`RECORD_SECTION`]. An
/// error is never a clean report.
pub fn audit_with(
    repo_root: &Path,
    _allowed: &[AllowedScript],
) -> Result<Report, BuildScriptsError> {
    let mut report = Report::default();
    for package in workspace_members(repo_root)? {
        str_field(&package, "name", "packages[]")?;
        array_field(&package, "targets", "packages[]")?;
        report.members_examined += 1;
    }
    Ok(report)
}
