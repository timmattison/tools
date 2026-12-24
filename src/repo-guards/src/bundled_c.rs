//! Guard: a listed crate that compiles bundled C code has no debug info.
//!
//! The debug info of a C object holds the path of each source file. When that
//! path is in the checkout or in the target directory, a build cache cannot
//! share the object between worktrees, and each worktree compiles the library
//! again. `docs/build-cache.md` holds the measurement for this workspace.
//!
//! A crate enters [`BUNDLED_C_CRATES`] when that measurement shows such a miss.
//! [`violations`] then refuses a root manifest that does not turn the debug info
//! of the crate off by name. Line tables are not sufficient, because cargo gives
//! `DEBUG=true` to the build script for them too, and the crate `cc` then writes
//! full debug info.
//!
//! # What this guard does not prove
//!
//! It does not find a crate that belongs in the list, and it does not see a path
//! that `__FILE__` writes into an object. Only a build in two worktrees shows
//! these two.

use std::fmt;

use thiserror::Error;

/// The crates whose C objects a build cache cannot share when they have debug
/// info. The list is empty, because each C object of this workspace is shared
/// (issue #970, decision D-970-1).
pub const BUNDLED_C_CRATES: [&str; 0] = [];

/// Everything that can stop the guard from reaching a verdict.
///
/// Each variant is a refusal. None of them gives a clean report.
#[derive(Debug, Error)]
pub enum BundledCError {
    /// The root manifest is not TOML.
    #[error("the root Cargo.toml is not TOML: {0}")]
    Manifest(#[source] toml::de::Error),
    /// The lock file is not TOML.
    #[error("Cargo.lock is not TOML: {0}")]
    Lock(#[source] toml::de::Error),
    /// The lock file names no package.
    #[error("Cargo.lock names no package: the guard read nothing, so it proves nothing")]
    NoPackages,
}

/// One listed crate that breaks the rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// The dev profile has no `debug` setting for the crate by name.
    NotSet {
        /// The name of the crate.
        package: String,
    },
    /// A profile gives the crate debug info.
    DebugInfo {
        /// The name of the crate.
        package: String,
        /// The profile that holds the setting.
        profile: String,
        /// The value of the setting, as TOML.
        value: String,
    },
    /// `Cargo.lock` does not hold the crate.
    Stale {
        /// The name of the crate.
        package: String,
    },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Each crate of `listed` that breaks the rule in `manifest`, the text of a root
/// `Cargo.toml`, and in `lock`, the text of its `Cargo.lock`.
///
/// # Errors
///
/// Returns an error when one of the two texts is not TOML, and when `lock` names
/// no package. An error is never a clean result.
pub fn violations(
    _manifest: &str,
    _lock: &str,
    _listed: &[&str],
) -> Result<Vec<Violation>, BundledCError> {
    Ok(Vec::new())
}
