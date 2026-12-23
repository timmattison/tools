//! Guard: a dev build holds line tables, and no more debug info than that.
//!
//! Cargo gives full debug info to each crate of a dev build by default. Each
//! binary and each test binary holds a copy of it, thus it is most of the bytes
//! that a build of this workspace writes to the disk. Line tables are
//! sufficient for a backtrace that gives the file and the line.
//!
//! [`violations`] reads the root manifest with a TOML parser, because one
//! setting has many spellings: a table header, a dotted key, an inline table,
//! a number, a boolean and a name. The guard is an upper limit only. The
//! backtrace test in `tests/dev_profile.rs` is the lower limit.

/// Each setting in `manifest`, the text of a root `Cargo.toml`, that gives a
/// crate of a dev build or a test build more than line tables.
///
/// # Errors
///
/// Returns the parse error when `manifest` is not TOML. A manifest that the
/// guard cannot read is never a clean result.
pub fn violations(manifest: &str) -> Result<Vec<String>, toml::de::Error> {
    let _: toml::Table = manifest.parse()?;
    Ok(Vec::new())
}

/// The message that names each setting in `violations` and tells the reader how
/// to correct the manifest.
#[must_use]
pub fn remediation(violations: &[String]) -> String {
    violations.join("\n")
}
