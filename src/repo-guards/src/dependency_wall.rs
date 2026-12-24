//! Guard: only one workspace member may depend on some packages.
//!
//! A shared crate does one job for the workspace with a package from outside
//! it. A member that depends on that package itself can do the job a second
//! time, and it then bypasses the rules of the shared crate. Each [`Wall`] names
//! the packages and the member that owns them:
//!
//! - [`CLIPBOARD`]: only `sysclip` may depend on `arboard`. `sysclip` applies the
//!   order rule of the clipboard and uses the mosh-rs shims.
//! - [`VIDEO_FRAME`]: only `termvideo` may depend on `ab_glyph` or on
//!   `imageproc`. `termvideo` holds the fonts and the draw of a video frame.
//!
//! [`Wall::audit`] reads the workspace members from `cargo metadata`. It does
//! not read the manifests as text. The metadata answers three questions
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
//! A guard that finds no owner proves nothing. If no workspace member has the
//! name of the owner, the audit returns [`DependencyWallError::OwnerMissing`].
//! The audit also refuses when cargo cannot start, exits with an error, writes
//! output that is not JSON, or writes JSON without the fields that the guard
//! reads. None of these cases gives a clean report.
//!
//! # What this guard does not prove
//!
//! - A dependency of a dependency. The guard reads direct dependencies only
//!   (`--no-deps`).
//! - A crate that does the job of the owner another way, for example when it runs
//!   `pbcopy` itself.

use std::fmt;
use std::path::{Path, PathBuf};

use serde_json::Value;
use thiserror::Error;

use crate::cargo::{array_field, optional_str, str_field, workspace_members, MetadataError};

/// The rule that only one workspace member may depend on some packages.
#[derive(Debug)]
pub struct Wall {
    /// The packages that no member but the owner may depend on.
    packages: &'static [&'static str],
    /// The one member that may depend on the packages.
    owner: &'static str,
    /// What a member does in place of the dependency.
    remedy: &'static str,
}

/// Only `sysclip` may depend on `arboard`, which opens the clipboard.
pub static CLIPBOARD: Wall = Wall {
    packages: &["arboard"],
    owner: "sysclip",
    remedy: "reach the clipboard through `sysclip::Clipboard`",
};

/// Only `termvideo` may depend on `ab_glyph` or on `imageproc`, which draw the
/// text and the boxes of a video frame.
pub static VIDEO_FRAME: Wall = Wall {
    packages: &["ab_glyph", "imageproc"],
    owner: "termvideo",
    remedy: "draw the frames through `termvideo::export_video`",
};

/// Everything that can stop the audit from reaching a verdict.
///
/// Each variant is a refusal. None of them gives a clean report.
#[derive(Debug, Error)]
pub enum DependencyWallError {
    /// The workspace members could not be read.
    #[error(transparent)]
    Metadata(#[from] MetadataError),
    /// No workspace member has the name of the owner.
    #[error(
        "no workspace member is named `{owner}`: the guard has no owner, so it proves nothing"
    )]
    OwnerMissing {
        /// The name of the owner.
        owner: &'static str,
    },
}

/// One dependency on a guarded package that a member must not have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offender {
    /// Name of the member package.
    pub member: String,
    /// Name of the guarded package.
    pub package: String,
    /// Path of the manifest of the member.
    pub manifest_path: PathBuf,
    /// `normal`, `dev`, `build`, or the raw kind that cargo reported.
    pub kind: String,
    /// The local name, when the dependency is renamed.
    pub rename: Option<String>,
    /// The `cfg` or triple of a `[target.*.dependencies]` table.
    pub target: Option<String>,
}

/// The verdict of [`Wall::audit`].
#[derive(Debug)]
pub struct Report {
    wall: &'static Wall,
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

    /// True when no member but the owner depends on a guarded package.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.offenders.is_empty()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Wall {
            packages,
            owner,
            remedy,
        } = self.wall;
        let packages = packages.join("` and `");
        if self.is_compliant() {
            return write!(
                f,
                "no member but `{owner}` depends on `{packages}` ({} members read)",
                self.members_examined
            );
        }
        writeln!(
            f,
            "dependencies on `{packages}` outside `{owner}` ({}):",
            self.offenders.len()
        )?;
        for offender in &self.offenders {
            write!(
                f,
                "  {} ({}): {} dependency on `{}`",
                offender.member,
                offender.manifest_path.display(),
                offender.kind,
                offender.package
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
            "Fix: remove each dependency above from its manifest. Depend on `{owner}` and {remedy}."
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

impl Wall {
    /// Audit the workspace at `repo_root`.
    ///
    /// # Errors
    ///
    /// Returns an error when cargo cannot start or fails, when its output is not
    /// the expected JSON, or when no workspace member has the name of the owner.
    /// An error is never a clean report.
    pub fn audit(&'static self, repo_root: &Path) -> Result<Report, DependencyWallError> {
        let mut report = Report {
            wall: self,
            offenders: Vec::new(),
            members_examined: 0,
        };
        let mut owner_found = false;
        for package in workspace_members(repo_root)? {
            let name = str_field(&package, "name", "packages[]")?;
            let manifest_path = str_field(&package, "manifest_path", "packages[]")?;
            let dependencies = array_field(&package, "dependencies", "packages[]")?;
            report.members_examined += 1;
            if name == self.owner {
                owner_found = true;
                continue;
            }
            for dependency in dependencies {
                let package_name = str_field(dependency, "name", "packages[].dependencies[]")?;
                if !self.packages.contains(&package_name) {
                    continue;
                }
                report.offenders.push(Offender {
                    member: name.to_owned(),
                    package: package_name.to_owned(),
                    manifest_path: PathBuf::from(manifest_path),
                    kind: kind_name(dependency)?,
                    rename: optional_str(dependency, "rename", "packages[].dependencies[]")?,
                    target: optional_str(dependency, "target", "packages[].dependencies[]")?,
                });
            }
        }
        if !owner_found {
            return Err(DependencyWallError::OwnerMissing { owner: self.owner });
        }
        Ok(report)
    }
}
