//! Guard: a dev build holds line tables, and no more debug info than that.
//!
//! Cargo gives full debug info to each crate of a dev build but a proc macro or
//! a build script by default. Each binary and each test binary holds a copy of
//! it, thus it is most of the bytes that a build of this workspace writes to the
//! disk. Line tables are sufficient for a backtrace that gives the file and the
//! line.
//!
//! [`violations`] reads the root manifest with a TOML parser, because one
//! setting has many spellings: a table header, a dotted key, an inline table,
//! a number, a boolean and a name. The guard is an upper limit only. The
//! backtrace test in `tests/integration/dev_profile.rs` is the lower limit.
//!
//! The guard does not read a cargo config file, an environment variable, or a
//! custom profile that inherits from dev. Each of them is a correct way to
//! debug one build with no change to the manifest.

use toml::{Table, Value};

/// The profile of `cargo build` and `cargo run`.
pub(crate) const DEV: &str = "dev";

/// The profiles that the guard reads. `cargo test` builds with `test`, which
/// inherits each setting from `dev` that it does not set itself.
pub(crate) const PROFILES: [&str; 2] = [DEV, "test"];

/// The key that sets the debug info of a profile or of an override.
pub(crate) const DEBUG: &str = "debug";

/// The names of the levels up to line tables. Cargo also spells the lowest
/// level `false` and `0`.
const PERMITTED_NAMES: [&str; 3] = ["none", "line-directives-only", "line-tables-only"];

/// Each setting in `manifest`, the text of a root `Cargo.toml`, that gives a
/// crate of a dev build or a test build more than line tables.
///
/// A dev profile with no `debug` setting is a violation, because cargo then
/// gives full debug info. A value that the guard does not know is a violation
/// too.
///
/// # Errors
///
/// Returns the parse error when `manifest` is not TOML. A manifest that the
/// guard cannot read is never a clean result.
pub fn violations(manifest: &str) -> Result<Vec<String>, toml::de::Error> {
    let manifest: Table = manifest.parse()?;
    let profiles = table(&manifest, "profile");
    let mut found = Vec::new();

    if !profiles
        .and_then(|profiles| table(profiles, DEV))
        .is_some_and(|dev| dev.contains_key(DEBUG))
    {
        found.push(format!("profile.{DEV}.{DEBUG} is not set"));
    }

    for name in PROFILES {
        let Some(profile) = profiles.and_then(|profiles| table(profiles, name)) else {
            continue;
        };
        let path = format!("profile.{name}");
        let packages = table(profile, "package").into_iter().flatten();
        let overrides = profile
            .get("build-override")
            .map(|settings| (format!("{path}.build-override"), settings))
            .into_iter()
            .chain(
                packages.map(|(spec, settings)| (format!("{path}.package.\"{spec}\""), settings)),
            )
            .filter_map(|(path, settings)| Some((path, settings.as_table()?)));

        for (path, settings) in std::iter::once((path.clone(), profile)).chain(overrides) {
            if let Some(debug) = settings.get(DEBUG).filter(|debug| !is_permitted(debug)) {
                found.push(format!("{path}.{DEBUG} = {debug}"));
            }
        }
    }

    Ok(found)
}

/// The message that names each setting in `violations` and tells the reader how
/// to correct the manifest.
#[must_use]
pub fn remediation(violations: &[String]) -> String {
    format!(
        "The root Cargo.toml gives a dev build more than line tables:\n\n    {}\n\n\
         Set `debug = \"line-tables-only\"` in [profile.dev], and remove each other setting of \
         this list.\n\
         To debug one crate, change the profile of one command, and not the manifest:\n\n    \
         cargo build --config 'profile.dev.package.<name>.debug=\"full\"'",
        violations.join("\n    ")
    )
}

/// The table at `key` of `parent`, when there is one.
pub(crate) fn table<'a>(parent: &'a Table, key: &str) -> Option<&'a Table> {
    parent.get(key)?.as_table()
}

/// True when `debug` gives line tables or less.
fn is_permitted(debug: &Value) -> bool {
    match debug {
        Value::Boolean(full) => !full,
        Value::Integer(level) => *level == 0,
        Value::String(name) => PERMITTED_NAMES.contains(&name.as_str()),
        _ => false,
    }
}
