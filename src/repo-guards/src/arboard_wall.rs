//! Guard: only `sysclip` may depend on `arboard`.
//!
//! The crate `sysclip` is the one entrance to the clipboard of the machine. It
//! applies the order rule and uses the mosh-rs shims. A member that depends on
//! `arboard` itself can bypass both. Thus `sysclip` is the only workspace
//! member that may name `arboard` in a dependency table.
//!
//! [`audit`] reads the workspace members from `cargo metadata`. It does not
//! read the manifests as text. The metadata answers three questions
//! that a text match gets wrong:
//!
//! - **Package name or local name.** `clip = { package = "arboard" }` depends
//!   on `arboard` under another name. `arboard = { package = "copypasta" }`
//!   does not. Cargo reports the package as `name` and the local name as
//!   `rename`, so the guard reads `name`.
//! - **Target tables.** An entry in `[target.'cfg(unix)'.dependencies]` is a
//!   dependency. Cargo reports it with its `target`.
//! - **Workspace inheritance.** `arboard.workspace = true` has no version in
//!   the member manifest. Cargo resolves it before it reports.
//!
//! Every `kind` is an offense: normal, `dev` and `build`. An unknown kind is
//! recorded as the raw string and is also an offense.
//!
//! # Fail closed
//!
//! A guard that finds no owner proves nothing. If no workspace member is named
//! [`OWNER`], the audit returns [`ArboardWallError::OwnerMissing`]. The same
//! holds when cargo cannot start, exits with an error, writes output that is
//! not JSON, or writes JSON without the fields that the guard reads. None of
//! these cases gives a clean report.
//!
//! # What this guard does not prove
//!
//! - A dependency of a dependency. The guard reads direct dependencies only
//!   (`--no-deps`).
//! - A crate that reaches the clipboard another way, for example when it runs
//!   `pbcopy` itself.

use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;

use crate::cargo::{array_field, optional_str, str_field, workspace_members, MetadataError};

/// The package that no member but the owner may depend on.
pub const GUARDED_PACKAGE: &str = "arboard";

/// The one member that may depend on [`GUARDED_PACKAGE`].
pub const OWNER: &str = "sysclip";

/// Everything that can stop the audit from reaching a verdict.
///
/// Each variant is a refusal. None of them gives a clean report.
#[derive(Debug, Error)]
pub enum ArboardWallError {
    /// The workspace members could not be read.
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    /// No workspace member is named [`OWNER`].
    #[error(
        "no workspace member is named `{OWNER}`: the guard has no owner, so it proves nothing"
    )]
    OwnerMissing,
}

/// One dependency on [`GUARDED_PACKAGE`] that a member must not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offender {
    /// Name of the member package.
    pub member: String,
    /// Path of the manifest of the member.
    pub manifest_path: PathBuf,
    /// `normal`, `dev`, `build`, or the raw kind that cargo reported.
    pub kind: String,
    /// The local name, when the dependency is renamed.
    pub rename: Option<String>,
    /// The `cfg` or triple of a `[target.*.dependencies]` table.
    pub target: Option<String>,
}

/// The verdict of [`audit`].
#[derive(Debug, Default)]
pub struct Report {
    offenders: Vec<Offender>,
    members_examined: usize,
}

impl Report {
    /// The offenders, in the order of the members.
    #[must_use]
    pub fn offenders(&self) -> &[Offender] {
        &self.offenders
    }

    /// How many workspace members the audit read.
    #[must_use]
    pub fn members_examined(&self) -> usize {
        self.members_examined
    }

    /// True when no member but the owner depends on the guarded package.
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
                "no member but `{OWNER}` depends on `{GUARDED_PACKAGE}` ({} members read)",
                self.members_examined
            );
        }
        writeln!(
            f,
            "dependencies on `{GUARDED_PACKAGE}` outside `{OWNER}` ({}):",
            self.offenders.len()
        )?;
        for offender in &self.offenders {
            write!(
                f,
                "  {} ({}): {} dependency",
                offender.member,
                offender.manifest_path.display(),
                offender.kind
            )?;
            if let Some(rename) = &offender.rename {
                write!(f, ", renamed `{rename}`")?;
            }
            if let Some(target) = &offender.target {
                write!(f, ", target `{target}`")?;
            }
            writeln!(f)?;
        }
        write!(
            f,
            "Fix: remove `{GUARDED_PACKAGE}` from each manifest above. Depend on `{OWNER}` \
             and reach the clipboard through `{OWNER}::Clipboard`."
        )
    }
}

/// The name of a dependency kind. `null` is a normal dependency.
fn kind_name(dependency: &Value) -> Result<String, MetadataError> {
    match dependency.get("kind") {
        None | Some(Value::Null) => Ok("normal".to_owned()),
        Some(Value::String(kind)) => Ok(kind.clone()),
        Some(_) => Err(MetadataError::MissingField {
            field: "packages[].dependencies[].kind".to_owned(),
        }),
    }
}

/// Audit the workspace at `repo_root`.
///
/// # Errors
///
/// Returns an error when cargo cannot start or fails, when its output is not
/// the expected JSON, or when no workspace member is named [`OWNER`]. An error
/// is never a clean report.
pub fn audit(repo_root: &Path) -> Result<Report, ArboardWallError> {
    let mut report = Report::default();
    let mut owner_found = false;
    for package in workspace_members(repo_root)? {
        let name = str_field(&package, "name", "packages[]")?;
        let manifest_path = str_field(&package, "manifest_path", "packages[]")?;
        let dependencies = array_field(&package, "dependencies", "packages[]")?;
        report.members_examined += 1;
        if name == OWNER {
            owner_found = true;
            continue;
        }
        for dependency in dependencies {
            let package_name = str_field(dependency, "name", "packages[].dependencies[]")?;
            if package_name != GUARDED_PACKAGE {
                continue;
            }
            report.offenders.push(Offender {
                member: name.to_owned(),
                manifest_path: PathBuf::from(manifest_path),
                kind: kind_name(dependency)?,
                rename: optional_str(dependency, "rename", "packages[].dependencies[]")?,
                target: optional_str(dependency, "target", "packages[].dependencies[]")?,
            });
        }
    }
    if !owner_found {
        return Err(ArboardWallError::OwnerMissing);
    }
    Ok(report)
}
