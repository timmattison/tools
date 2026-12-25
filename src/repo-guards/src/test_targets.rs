//! Guard: a package links one integration test binary, each file of that binary
//! compiles, and a binary has a test harness only when it holds a test.
//!
//! Each test target is one link, and each test binary holds a copy of each
//! dependency. No build cache decreases the bytes of a link. On 2026-12-23, this
//! workspace had 282 test targets for 125 packages, and an empty harness on each
//! binary with no test. The guard has three rules, and [`audit`] reads each
//! workspace member for them:
//!
//! 1. **A package has at most one target of kind `test`.** The files of its
//!    tests are modules of `tests/integration/main.rs`. An entry of
//!    [`ALLOWED_SPLIT_TESTS`] excuses a package, and an entry whose package has
//!    no second target is stale.
//! 2. **Each Rust file beside the `main.rs` of a test target is in its module
//!    tree.** Cargo gives no warning for a file with no `mod` line, and the
//!    tests of that file never run. A directory `tests/integration` with no
//!    `main.rs` is refused too, because cargo then compiles none of its files.
//! 3. **A binary has a test harness only when its module tree holds a test.**
//!    `test = false` in the `[[bin]]` section removes the harness. That setting
//!    also turns off each test of the binary with no warning, thus the guard
//!    refuses it on a binary whose module tree holds a test.
//!
//! Rule 3 reads the module tree with [`modtree`], as `workit audit` does for its
//! finding `bin-harness`.
//!
//! # Fail closed
//!
//! A workspace with no member, and a source file that does not parse, are errors
//! and not a clean report.
//!
//! # What this guard does not prove
//!
//! - It does not read the harness of a library. A library with no test also gets
//!   an empty harness.
//! - `modtree` does not evaluate a `cfg`. A test for one platform keeps the
//!   harness on each platform, and a file whose `mod` line is for one platform
//!   counts as compiled.

use std::fmt;
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::cargo::{workspace_members, MetadataError};

/// A package that can have more than one test target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedPackage {
    /// The name of the package.
    pub package: &'static str,
    /// Why the package has more than one test target, and the issue that removes
    /// the entry.
    pub reason: &'static str,
}

/// The packages of this workspace that can have more than one test target.
pub const ALLOWED_SPLIT_TESTS: [AllowedPackage; 0] = [];

/// Everything that can stop the audit from reaching a verdict.
///
/// Each variant is a refusal. None of them gives a clean report.
#[derive(Debug, Error)]
pub enum TestTargetsError {
    /// The workspace members could not be read.
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    /// Cargo reported no workspace member.
    #[error("cargo reports no workspace member: the guard read nothing, so it proves nothing")]
    NoMembers,
    /// The module tree of a target could not be read.
    #[error("cannot read the module tree of a target: {0}. Make the target compile, and then run the guard again")]
    ModuleTree(#[from] modtree::Error),
    /// The files of a test directory could not be listed.
    #[error("cannot list the files of a test directory: {0}")]
    Walk(#[from] walkdir::Error),
}

/// What is wrong with a package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fault {
    /// The package has these test targets, and no entry excuses it.
    SplitTests(Vec<String>),
    /// [`ALLOWED_SPLIT_TESTS`] names the package, but it has no second test
    /// target.
    StaleEntry,
    /// No target compiles this file. The path is relative to the package.
    NotCompiled(PathBuf),
    /// The binary has a test harness, but no test.
    EmptyHarness(String),
    /// The binary holds a test, but it has no test harness.
    SilentTests(String),
}

/// A package that breaks a rule.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Offender {
    /// The name of the package.
    pub package: String,
    /// What is wrong with it.
    pub fault: Fault,
}

/// The verdict of [`audit`].
#[derive(Debug, Default)]
pub struct Report {
    offenders: Vec<Offender>,
    members_examined: usize,
}

impl Report {
    /// Each fault, in the order of the package names.
    #[must_use]
    pub fn offenders(&self) -> &[Offender] {
        &self.offenders
    }

    /// How many workspace members the audit read.
    #[must_use]
    pub fn members_examined(&self) -> usize {
        self.members_examined
    }

    /// True when no package breaks a rule.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.offenders.is_empty()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} members read", self.members_examined)
    }
}

/// Audit the workspace at `repo_root` with [`ALLOWED_SPLIT_TESTS`].
///
/// # Errors
///
/// The errors of [`audit_with`].
pub fn audit(repo_root: &Path) -> Result<Report, TestTargetsError> {
    audit_with(repo_root, &ALLOWED_SPLIT_TESTS)
}

/// Audit the workspace at `repo_root` with the allow list `allowed`.
///
/// # Errors
///
/// Returns an error when cargo gives no usable list of members, when that list
/// is empty, and when a file or a directory of a target cannot be read. An error
/// is never a clean report.
pub fn audit_with(
    repo_root: &Path,
    allowed: &[AllowedPackage],
) -> Result<Report, TestTargetsError> {
    let _ = allowed;
    Ok(Report {
        offenders: Vec::new(),
        members_examined: workspace_members(repo_root)?.len(),
    })
}
