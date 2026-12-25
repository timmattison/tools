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

use std::collections::BTreeSet;
use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;
use walkdir::WalkDir;

use crate::cargo::{array_field, str_field, workspace_members, MetadataError};

/// The directory of the test target of a package, relative to the package.
const TEST_DIRECTORY: &str = "tests/integration";

/// The root file of a target that has a directory of its own.
const MAIN_FILE: &str = "main.rs";

/// The kind that `cargo metadata` gives to an integration test.
const TEST_KIND: &str = "test";

/// The kind that `cargo metadata` gives to a binary.
const BIN_KIND: &str = "bin";

/// A package that can have more than one test target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllowedPackage {
    /// The name of the package.
    pub package: &'static str,
    /// Why the package has more than one test target, and the issue that removes
    /// the entry.
    pub reason: &'static str,
}

impl AllowedPackage {
    /// An entry that issue #967 removes.
    const fn issue_967(package: &'static str) -> Self {
        Self {
            package,
            reason: "issue #967 moves its tests into one target",
        }
    }

    /// An entry that issue #971 removes.
    const fn issue_971(package: &'static str) -> Self {
        Self {
            package,
            reason: "issue #971 moves its tests into one target",
        }
    }
}

/// The packages of this workspace that can have more than one test target.
pub const ALLOWED_SPLIT_TESTS: &[AllowedPackage] = &[
    AllowedPackage::issue_967("nwt"),
    AllowedPackage::issue_967("repo-guards"),
    AllowedPackage::issue_967("gitscratch"),
    AllowedPackage::issue_967("cwt"),
    AllowedPackage::issue_967("wdid"),
    AllowedPackage::issue_967("bibibi"),
    AllowedPackage::issue_967("swt"),
    AllowedPackage::issue_967("chf"),
    AllowedPackage::issue_967("cdva"),
    AllowedPackage::issue_967("thermal-watch"),
    AllowedPackage::issue_971("bm"),
    AllowedPackage::issue_971("childenv"),
    AllowedPackage::issue_971("claude-transcript"),
    AllowedPackage::issue_971("crap"),
    AllowedPackage::issue_971("drun"),
    AllowedPackage::issue_971("faulte"),
    AllowedPackage::issue_971("ff"),
    AllowedPackage::issue_971("gitnuke"),
    AllowedPackage::issue_971("gitrdun"),
    AllowedPackage::issue_971("glance"),
    AllowedPackage::issue_971("grind"),
    AllowedPackage::issue_971("grist"),
    AllowedPackage::issue_971("httpfile"),
    AllowedPackage::issue_971("ic"),
    AllowedPackage::issue_971("install-bin"),
    AllowedPackage::issue_971("krt"),
    AllowedPackage::issue_971("lg"),
    AllowedPackage::issue_971("msgs"),
    AllowedPackage::issue_971("nle"),
    AllowedPackage::issue_971("nodenuke"),
    AllowedPackage::issue_971("op-cache"),
    AllowedPackage::issue_971("popstop"),
    AllowedPackage::issue_971("prcp"),
    AllowedPackage::issue_971("prgz"),
    AllowedPackage::issue_971("sidecar"),
    AllowedPackage::issue_971("sirn"),
    AllowedPackage::issue_971("symfix"),
    AllowedPackage::issue_971("wb"),
    AllowedPackage::issue_971("whyslow"),
    AllowedPackage::issue_971("wn"),
    AllowedPackage::issue_971("workit"),
    AllowedPackage::issue_971("zth"),
];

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
        if self.is_compliant() {
            return write!(
                f,
                "each package links one test target, and no empty test harness ({} members read)",
                self.members_examined
            );
        }
        for Offender { package, fault } in &self.offenders {
            match fault {
                Fault::SplitTests(names) => writeln!(
                    f,
                    "`{package}` has {} test targets: {}\n  \
                     Fix: move the files into {TEST_DIRECTORY}/, and give each file a `mod` line \
                     in {TEST_DIRECTORY}/{MAIN_FILE}. The tests of all files then run in one \
                     process, thus no test can change the environment or the directory of that \
                     process.",
                    names.len(),
                    names.join(", ")
                ),
                Fault::StaleEntry => writeln!(
                    f,
                    "`{package}` is in ALLOWED_SPLIT_TESTS, but it has no second test target\n  \
                     Fix: remove the entry from src/repo-guards/src/test_targets.rs."
                ),
                Fault::NotCompiled(file) => writeln!(
                    f,
                    "`{package}` holds `{}`, which no test target compiles, thus its tests never \
                     run\n  \
                     Fix: add `mod {};` to the module above the file, for example to \
                     {TEST_DIRECTORY}/{MAIN_FILE}, or remove the file.",
                    file.display(),
                    module_name(file)
                ),
                Fault::EmptyHarness(binary) => writeln!(
                    f,
                    "The binary `{binary}` of `{package}` has a test harness, but it holds no \
                     test\n  \
                     Fix: set `test = false` in its `[[bin]]` section. That section also needs \
                     its `name` and its `path`."
                ),
                Fault::SilentTests(binary) => writeln!(
                    f,
                    "The binary `{binary}` of `{package}` holds a test, but `test = false` in its \
                     `[[bin]]` section stops that test\n  \
                     Fix: remove `test = false`, or move the test into the library of the package."
                ),
            }?;
        }
        Ok(())
    }
}

/// The name of the module that the file `file` holds.
fn module_name(file: &Path) -> String {
    file.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .replace('-', "_")
}

/// The fields of a target that the guard reads.
struct Target<'a> {
    name: &'a str,
    root: &'a Path,
    /// True when `cargo test` builds the target with a test harness.
    test: bool,
}

/// The targets of `package` whose kind is `kind`.
fn targets<'a>(package: &'a Value, kind: &str) -> Result<Vec<Target<'a>>, MetadataError> {
    const PATH: &str = "packages[].targets[]";
    let mut found = Vec::new();
    for target in array_field(package, "targets", "packages[]")? {
        if !array_field(target, "kind", PATH)?
            .iter()
            .any(|name| name == kind)
        {
            continue;
        }
        found.push(Target {
            name: str_field(target, "name", PATH)?,
            root: Path::new(str_field(target, "src_path", PATH)?),
            test: target.get("test").and_then(Value::as_bool).ok_or_else(|| {
                MetadataError::MissingField {
                    field: format!("{PATH}.test"),
                }
            })?,
        });
    }
    Ok(found)
}

/// Each Rust file, relative to the package in `directory`, that lies in the
/// directory of a test target and that no module tree of `tests` reaches.
fn files_with_no_target(
    directory: &Path,
    tests: &[Target<'_>],
) -> Result<Vec<PathBuf>, TestTargetsError> {
    // Cargo gives a target `tests/main.rs` no directory of its own.
    let shared = directory.join("tests");
    let mut directories: BTreeSet<PathBuf> = tests
        .iter()
        .filter(|test| test.root.ends_with(MAIN_FILE))
        .filter_map(|test| test.root.parent())
        .filter(|parent| *parent != shared)
        .map(Path::to_path_buf)
        .collect();
    directories.insert(directory.join(TEST_DIRECTORY));
    directories.retain(|directory| directory.is_dir());
    if directories.is_empty() {
        return Ok(Vec::new());
    }

    let mut compiled = BTreeSet::new();
    for test in tests {
        compiled.append(&mut modtree::files(test.root)?);
    }
    let mut lost = Vec::new();
    for test_directory in directories {
        for entry in WalkDir::new(test_directory).sort_by_file_name() {
            let path = entry?.into_path();
            if path.is_dir() || path.extension().is_none_or(|extension| extension != "rs") {
                continue;
            }
            let known = path
                .canonicalize()
                .is_ok_and(|path| compiled.contains(&path));
            if !known {
                lost.push(path.strip_prefix(directory).unwrap_or(&path).to_path_buf());
            }
        }
    }
    Ok(lost)
}

/// Audit the workspace at `repo_root` with [`ALLOWED_SPLIT_TESTS`].
///
/// # Errors
///
/// The errors of [`audit_with`].
pub fn audit(repo_root: &Path) -> Result<Report, TestTargetsError> {
    audit_with(repo_root, ALLOWED_SPLIT_TESTS)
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
    let members = workspace_members(repo_root)?;
    if members.is_empty() {
        return Err(TestTargetsError::NoMembers);
    }

    let mut offenders = Vec::new();
    let mut split = BTreeSet::new();
    for package in &members {
        let name = str_field(package, "name", "packages[]")?;
        let manifest = Path::new(str_field(package, "manifest_path", "packages[]")?);
        let mut refuse = |fault| {
            offenders.push(Offender {
                package: name.to_owned(),
                fault,
            });
        };

        let tests = targets(package, TEST_KIND)?;
        if tests.len() > 1 {
            split.insert(name);
            if !allowed.iter().any(|entry| entry.package == name) {
                let mut names: Vec<String> =
                    tests.iter().map(|test| test.name.to_owned()).collect();
                names.sort();
                refuse(Fault::SplitTests(names));
            }
        }
        let directory = manifest.parent().unwrap_or(manifest);
        for file in files_with_no_target(directory, &tests)? {
            refuse(Fault::NotCompiled(file));
        }
        for binary in targets(package, BIN_KIND)? {
            match (binary.test, modtree::holds_test(binary.root)?) {
                (true, false) => refuse(Fault::EmptyHarness(binary.name.to_owned())),
                (false, true) => refuse(Fault::SilentTests(binary.name.to_owned())),
                (true, true) | (false, false) => {}
            }
        }
    }
    for entry in allowed {
        if !split.contains(entry.package) {
            offenders.push(Offender {
                package: entry.package.to_owned(),
                fault: Fault::StaleEntry,
            });
        }
    }
    offenders.sort();
    Ok(Report {
        offenders,
        members_examined: members.len(),
    })
}
