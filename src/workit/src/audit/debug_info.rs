//! The findings about the debug info of a dev build and of a test build.
//!
//! Cargo gives full debug info by default, and each binary holds a copy of it.
//! The audit follows the rules of cargo for the `debug` setting of one package:
//!
//! 1. A section with the name of the package, `[profile.dev.package.<name>]`.
//! 2. For a package that is not a member, `[profile.dev.package."*"]`.
//! 3. For a build script and a proc macro, `[profile.dev.build-override]`.
//! 4. `[profile.dev]`.
//!
//! The profile `test` inherits each setting from `dev` that it does not have.
//!
//! The audit reads the root manifest only. It does not read a cargo config
//! file, an environment variable, or a custom profile.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use toml::{Table, Value};

use super::discover::{Package, Workspace};
use super::{Finding, Rule};

/// The profiles of `cargo build` and of `cargo test`.
const DEV: &str = "dev";
const TEST: &str = "test";

/// The names of the levels up to line tables. Cargo also spells the lowest
/// level `false` and `0`.
const PERMITTED_NAMES: [&str; 3] = ["none", "line-directives-only", "line-tables-only"];

/// The package spec for each package that is not a member.
const EACH_DEPENDENCY: &str = "*";

/// One `debug` setting.
#[derive(Debug, Clone)]
struct Setting {
    /// Where the setting is, and its value.
    place: String,
    /// True when it gives more than line tables.
    is_high: bool,
}

/// The `debug` settings of one profile.
#[derive(Debug, Default)]
struct Profile {
    /// For each package.
    base: Option<Setting>,
    /// For the build scripts, the proc macros, and their dependencies.
    build_override: Option<Setting>,
    /// For each package that is not a member.
    dependencies: Option<Setting>,
    /// For each package that a section names.
    named: BTreeMap<String, Setting>,
}

impl Profile {
    /// Reads the profile `name` of a root manifest.
    fn read(manifest: &Table, name: &str) -> Self {
        let Some(section) = table(manifest, "profile").and_then(|all| table(all, name)) else {
            return Self::default();
        };
        let path = format!("profile.{name}");
        let mut named: BTreeMap<String, Setting> = BTreeMap::new();
        for (spec, settings) in table(section, "package").into_iter().flatten() {
            let path = format!("{path}.package.\"{spec}\"");
            let Some(setting) = settings.as_table().and_then(|all| setting(all, &path)) else {
                continue;
            };
            // Two specs can name two versions of one package. The high setting
            // is the one to report.
            let name = package_name(spec).to_owned();
            if setting.is_high || !named.contains_key(&name) {
                named.insert(name, setting);
            }
        }
        Self {
            base: setting(section, &path),
            build_override: table(section, "build-override")
                .and_then(|settings| setting(settings, &format!("{path}.build-override"))),
            dependencies: named.remove(EACH_DEPENDENCY),
            named,
        }
    }

    /// Takes each setting from `parent` that this profile does not have.
    fn inherit(mut self, parent: &Self) -> Self {
        for (name, setting) in &parent.named {
            self.named
                .entry(name.clone())
                .or_insert_with(|| setting.clone());
        }
        Self {
            base: self.base.or_else(|| parent.base.clone()),
            build_override: self
                .build_override
                .or_else(|| parent.build_override.clone()),
            dependencies: self.dependencies.or_else(|| parent.dependencies.clone()),
            named: self.named,
        }
    }
}

/// Each finding about the debug info of `workspace`. `path` is the path of its
/// root manifest, relative to the repository.
///
/// # Errors
///
/// Gives the fault when the root manifest cannot be read or parsed.
pub fn findings(workspace: &Workspace, path: &str) -> Result<Vec<Finding>, String> {
    let manifest = read_manifest(&workspace.manifest())?;
    let dev = Profile::read(&manifest, DEV);
    let test = Profile::read(&manifest, TEST).inherit(&dev);
    // The settings that cause each finding. The two profiles share most of
    // their settings, and a set holds each one one time.
    let mut causes: BTreeMap<(String, Rule), BTreeSet<String>> = BTreeMap::new();
    for profile in [&dev, &test] {
        for (package, rule, setting) in effective(profile, &workspace.packages, path) {
            if setting.is_high {
                causes
                    .entry((package, rule))
                    .or_default()
                    .insert(setting.place);
            }
        }
    }
    Ok(causes
        .into_iter()
        .map(|((package, rule), places)| Finding {
            manifest: Some(path.to_owned()),
            package,
            rule,
            count: places.len(),
            detail: places.into_iter().collect::<Vec<_>>().join(", "),
        })
        .collect())
}

/// Each setting of `profile` that decides the debug info of some package, with
/// the package or the manifest that a finding about it names.
fn effective(
    profile: &Profile,
    members: &[Package],
    manifest: &str,
) -> Vec<(String, Rule, Setting)> {
    let base = profile.base.clone().unwrap_or_else(|| Setting {
        place: format!("profile.{DEV}.debug is not set"),
        is_high: true,
    });
    let mut settings = Vec::new();

    let of_dependencies = |setting: Setting| {
        let setting = profile.dependencies.clone().unwrap_or(setting);
        (manifest.to_owned(), Rule::DebugInfoDependencies, setting)
    };
    settings.push(of_dependencies(base.clone()));
    settings.extend(profile.build_override.clone().map(of_dependencies));

    // A member with a section of its own gets no other setting. The setting of
    // `*` is not for a member.
    let of_members = |setting: Setting| (manifest.to_owned(), Rule::DebugInfoWorkspace, setting);
    let mut inheriting = members
        .iter()
        .filter(|member| !profile.named.contains_key(&member.name))
        .peekable();
    if inheriting.peek().is_some() {
        settings.push(of_members(base));
    }
    if inheriting.any(Package::has_host_target) {
        settings.extend(profile.build_override.clone().map(of_members));
    }

    settings.extend(profile.named.iter().map(|(name, setting)| {
        let rule = if members.iter().any(|member| member.name == *name) {
            Rule::DebugInfoWorkspace
        } else {
            Rule::DebugInfoDependencies
        };
        (name.clone(), rule, setting.clone())
    }));
    settings
}

/// Reads and parses the manifest at `path`.
fn read_manifest(path: &Path) -> Result<Table, String> {
    fs::read_to_string(path)
        .map_err(|error| error.to_string())?
        .parse()
        .map_err(|error: toml::de::Error| error.to_string())
}

/// The table at `key` of `parent`, when there is one.
fn table<'a>(parent: &'a Table, key: &str) -> Option<&'a Table> {
    parent.get(key)?.as_table()
}

/// The `debug` setting of the section at `path`, when it has one. A value that
/// the audit does not know is a high one.
fn setting(section: &Table, path: &str) -> Option<Setting> {
    let debug = section.get("debug")?;
    let is_low = match debug {
        Value::Boolean(full) => !full,
        Value::Integer(level) => *level == 0,
        Value::String(name) => PERMITTED_NAMES.contains(&name.as_str()),
        _ => false,
    };
    Some(Setting {
        place: format!("{path}.debug = {debug}"),
        is_high: !is_low,
    })
}

/// The name of the package in a package ID spec: `name`, `name@version`,
/// `name:version`, or a URL with one of them after a `#`. A URL with only a
/// version after the `#`, or with nothing, has the name in its last segment.
fn package_name(spec: &str) -> &str {
    let is_name = |text: &&str| !text.starts_with(|first: char| first.is_ascii_digit());
    let (url, fragment) = match spec.split_once('#') {
        Some((url, fragment)) => (url, Some(fragment).filter(is_name)),
        None if spec.contains("://") => (spec, None),
        None => ("", Some(spec)),
    };
    match fragment {
        Some(fragment) => fragment.split(['@', ':']).next().unwrap_or(fragment),
        None => {
            let path = url.split('?').next().unwrap_or(url).trim_end_matches('/');
            path.rsplit('/').next().unwrap_or(path)
        }
    }
}
