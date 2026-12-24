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
use toml::{Table, Value};

use crate::dev_profile::{table, DEBUG, DEV, PROFILES};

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
        match self {
            Self::NotSet { package } => write!(
                f,
                "`{package}` compiles C code, and its debug info keeps the objects out of the \
                 build cache of other worktrees\n  \
                 Fix: add this section to the root Cargo.toml:\n\n    \
                 [profile.{DEV}.package.{package}]\n    {DEBUG} = false"
            ),
            Self::DebugInfo {
                package,
                profile,
                value,
            } => write!(
                f,
                "`{package}` compiles C code, and the root Cargo.toml gives it debug info: \
                 profile.{profile}.package.{package}.{DEBUG} = {value}\n  \
                 Fix: write `{DEBUG} = false` there. Line tables also keep the objects out of the \
                 build cache of other worktrees."
            ),
            Self::Stale { package } => write!(
                f,
                "`{package}` is in BUNDLED_C_CRATES, but Cargo.lock does not hold it\n  \
                 Fix: remove the entry from src/repo-guards/src/bundled_c.rs, and remove the \
                 section of the crate from the root Cargo.toml."
            ),
        }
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
    manifest: &str,
    lock: &str,
    listed: &[&str],
) -> Result<Vec<Violation>, BundledCError> {
    let manifest: Table = manifest.parse().map_err(BundledCError::Manifest)?;
    let lock: Table = lock.parse().map_err(BundledCError::Lock)?;
    let locked: Vec<&str> = lock
        .get("package")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|package| package.get("name")?.as_str())
        .collect();
    if locked.is_empty() {
        return Err(BundledCError::NoPackages);
    }

    let mut found = Vec::new();
    for &package in listed {
        if !locked.contains(&package) {
            found.push(Violation::Stale {
                package: package.to_owned(),
            });
            continue;
        }
        if debug_setting(&manifest, DEV, package).is_none() {
            found.push(Violation::NotSet {
                package: package.to_owned(),
            });
        }
        for profile in PROFILES {
            if let Some(value) =
                debug_setting(&manifest, profile, package).filter(|value| !is_off(value))
            {
                found.push(Violation::DebugInfo {
                    package: package.to_owned(),
                    profile: profile.to_owned(),
                    value: value.to_string(),
                });
            }
        }
    }
    Ok(found)
}

/// The `debug` setting that `profile` of `manifest` gives to `package` by name.
fn debug_setting<'a>(manifest: &'a Table, profile: &str, package: &str) -> Option<&'a Value> {
    let profile = table(table(manifest, "profile")?, profile)?;
    table(table(profile, "package")?, package)?.get(DEBUG)
}

/// True when `debug` gives no debug info.
fn is_off(debug: &Value) -> bool {
    match debug {
        Value::Boolean(on) => !on,
        Value::Integer(level) => *level == 0,
        Value::String(name) => name == "none",
        _ => false,
    }
}
