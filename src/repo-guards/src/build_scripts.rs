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
//!
//! The guard reads the targets of `cargo metadata`, and it does not look for a
//! file `build.rs`. A manifest can name a different file (`build = "…"`), and
//! it can turn a file `build.rs` off (`build = false`).
//!
//! # Fail closed
//!
//! An entry of the list whose package has no build script is stale, and the
//! report refuses it. Thus the list cannot excuse a script that somebody adds
//! later. A workspace with no member, and a record file with no section for the
//! records, are errors and not a clean report.
//!
//! # What this guard does not prove
//!
//! It does not read the output of a build script. An allowed script can start
//! to name more than its record says.

use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};
use serde_json::Value;
use thiserror::Error;

use crate::cargo::{array_field, str_field, workspace_members, MetadataError};

/// The file that records each exception, relative to the repository root.
pub const RECORD_FILE: &str = "docs/build-cache.md";

/// The kind that `cargo metadata` gives to the target of a build script.
const BUILD_SCRIPT_KIND: &str = "custom-build";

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
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_compliant() {
            return write!(
                f,
                "each build script has a recorded exception ({} members read)",
                self.members_examined
            );
        }
        for Offender { package, script } in &self.offenders {
            writeln!(
                f,
                "`{package}` has a build script that no exception allows: {}\n  \
                 Fix: remove the script. If the package cannot work without it, get a decision, \
                 add the package to ALLOWED_BUILD_SCRIPTS in src/repo-guards/src/build_scripts.rs, \
                 and add its record to {RECORD_FILE}.",
                script.display()
            )?;
        }
        for entry in &self.stale {
            writeln!(
                f,
                "`{}` is in ALLOWED_BUILD_SCRIPTS, but it has no build script\n  \
                 Fix: remove the entry, and remove its record from {RECORD_FILE}.",
                entry.package
            )?;
        }
        for entry in &self.unrecorded {
            writeln!(
                f,
                "`{}` is in ALLOWED_BUILD_SCRIPTS, but {RECORD_FILE} has no record of it\n  \
                 Fix: add this heading below `## {RECORD_SECTION}`, with the reason, the cost, \
                 the limit and the decision:\n  ### `{}`: {}",
                entry.package, entry.package, entry.pattern
            )?;
        }
        Ok(())
    }
}

/// The path of the build script of `package`, when it has one.
fn build_script(package: &Value) -> Result<Option<PathBuf>, MetadataError> {
    for target in array_field(package, "targets", "packages[]")? {
        let kinds = array_field(target, "kind", "packages[].targets[]")?;
        if kinds.iter().any(|kind| kind == BUILD_SCRIPT_KIND) {
            let path = str_field(target, "src_path", "packages[].targets[]")?;
            return Ok(Some(PathBuf::from(path)));
        }
    }
    Ok(None)
}

/// The text of each level-3 heading in the section [`RECORD_SECTION`] of
/// `markdown`, without its Markdown marks. `None` when no such section exists.
fn record_headings(markdown: &str) -> Option<Vec<String>> {
    let mut records: Option<Vec<String>> = None;
    let mut in_section = false;
    let mut heading: Option<String> = None;
    for event in Parser::new(markdown) {
        match event {
            Event::Start(Tag::Heading { .. }) => heading = Some(String::new()),
            Event::Text(text) | Event::Code(text) => {
                if let Some(heading) = &mut heading {
                    heading.push_str(&text);
                }
            }
            Event::End(TagEnd::Heading(level)) => {
                let text = heading.take().unwrap_or_default();
                match level {
                    HeadingLevel::H1 | HeadingLevel::H2 => {
                        in_section = level == HeadingLevel::H2 && text == RECORD_SECTION;
                        if in_section {
                            records.get_or_insert_with(Vec::new);
                        }
                    }
                    HeadingLevel::H3 if in_section => {
                        records.get_or_insert_with(Vec::new).push(text);
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    records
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
    allowed: &[AllowedScript],
) -> Result<Report, BuildScriptsError> {
    let mut report = Report::default();
    let mut with_script = Vec::new();
    for package in workspace_members(repo_root)? {
        report.members_examined += 1;
        let name = str_field(&package, "name", "packages[]")?;
        let Some(script) = build_script(&package)? else {
            continue;
        };
        with_script.push(name.to_owned());
        if !allowed.iter().any(|entry| entry.package == name) {
            report.offenders.push(Offender {
                package: name.to_owned(),
                script,
            });
        }
    }
    if report.members_examined == 0 {
        return Err(BuildScriptsError::NoMembers);
    }

    let path = repo_root.join(RECORD_FILE);
    let markdown = fs::read_to_string(&path)
        .map_err(|source| BuildScriptsError::RecordFile { path, source })?;
    let records = record_headings(&markdown).ok_or(BuildScriptsError::NoRecordSection)?;
    for entry in allowed {
        if !with_script.iter().any(|name| name == entry.package) {
            report.stale.push(*entry);
        }
        if !records.contains(&entry.heading()) {
            report.unrecorded.push(*entry);
        }
    }
    Ok(report)
}
