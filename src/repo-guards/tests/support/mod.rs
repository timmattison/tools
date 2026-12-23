//! The fixture of a mutation test of a clippy ban, and the cargo that builds a
//! fixture.
//!
//! A test of a ban gives stand-in packages and module files. [`run_clippy`]
//! writes a small workspace on disk, runs the real clippy on it, and gives the
//! ban diagnostics. Each module file holds one syntactic form, so a diagnostic
//! maps to one form by the name of its file.
//!
//! The fixture reads the real `clippy.toml` of this repository. [`run_clippy`]
//! sets `CLIPPY_CONF_DIR` to the repository root, so no copy of the file can
//! drift from the original.
//!
//! A run that gives no compiler message passes the sanity check of
//! [`run_clippy`] only when clippy exits with status 0. A run that failed to
//! build and gave no message fails that check. A healthy run that gave no
//! message fails the positive test, because it found no ban diagnostic. Thus a
//! broken fixture and a quiet ban both fail, and each one fails with its own
//! message.
//!
//! Parallel safety: the fixture and its target directory live in one
//! `tempfile::TempDir`. No function here sets a variable in its own process.

#![allow(
    dead_code,
    reason = "each test binary that holds this module uses a different part of it"
)]

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

pub const TYPES_LINT: &str = "clippy::disallowed_types";
pub const METHODS_LINT: &str = "clippy::disallowed_methods";

/// One module file of the fixture, the lint that the ban must raise on it, and
/// its source. A `None` lint means that the file must raise nothing.
pub type Form = (&'static str, Option<&'static str>, &'static str);

/// A stand-in package that the forms depend on.
pub struct Package {
    /// The directory of the package in the fixture.
    pub directory: &'static str,
    /// The name of the package. Clippy matches a banned path by this name.
    pub name: &'static str,
    /// The name by which the forms call the package. A name other than that of
    /// the package makes a renamed dependency.
    pub dependency: &'static str,
    /// The source of its `lib.rs`.
    pub source: &'static str,
}

/// The pairs of module file and lint that the ban must raise, which are the
/// `Some` entries of `forms`.
pub fn expected_bans(forms: &[Form]) -> BTreeSet<(String, String)> {
    forms
        .iter()
        .filter_map(|(file, lint, _)| lint.map(|lint| ((*file).to_string(), lint.to_string())))
        .collect()
}

/// The module files that must raise nothing, which are the `None` entries of
/// `forms`.
pub fn quiet_files(forms: &[Form]) -> BTreeSet<&'static str> {
    forms
        .iter()
        .filter(|(_, lint, _)| lint.is_none())
        .map(|(file, _, _)| *file)
        .collect()
}

/// The root directory of this repository. The function reads the variable at run
/// time, because `env!` puts the path of the checkout into the test binary, and
/// a build cache then cannot share that binary between worktrees.
pub fn repository_root() -> PathBuf {
    let package = std::env::var_os("CARGO_MANIFEST_DIR")
        .expect("CARGO_MANIFEST_DIR is not set: run this test with `cargo test`");
    Path::new(&package)
        .join("../..")
        .canonicalize()
        .expect("resolve the repository root")
}

/// Writes `text` to the file `relative` of the fixture.
pub fn write(root: &Path, relative: &str, text: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().expect("a fixture path has a parent"))
        .expect("create the fixture directory");
    fs::write(&path, text).expect("write the fixture file");
}

/// Builds the fixture workspace and returns its root.
fn build_fixture(temp: &TempDir, packages: &[Package], forms: &[Form]) -> PathBuf {
    let root = temp.path().join("fixture");
    let mut excluded = Vec::new();
    let mut dependencies = String::new();
    // Two packages of one name need two versions, or cargo refuses the lock file.
    for (patch, package) in packages.iter().enumerate() {
        let Package {
            directory,
            name,
            dependency,
            source,
        } = package;
        excluded.push(format!("\"{directory}\""));
        dependencies.push_str(&format!(
            "{dependency} = {{ package = \"{name}\", path = \"../{directory}\" }}\n"
        ));
        write(
            &root,
            &format!("{directory}/Cargo.toml"),
            &format!("[package]\nname = \"{name}\"\nversion = \"0.0.{patch}\"\nedition = \"2021\"\npublish = false\n\n[workspace]\n"),
        );
        write(&root, &format!("{directory}/src/lib.rs"), source);
    }
    write(
        &root,
        "Cargo.toml",
        &format!(
            "[workspace]\nresolver = \"2\"\nmembers = [\"user\"]\nexclude = [{}]\n",
            excluded.join(", ")
        ),
    );
    write(
        &root,
        "user/Cargo.toml",
        &format!("[package]\nname = \"user\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n[dependencies]\n{dependencies}"),
    );
    let mut lib = String::new();
    for (file, _, source) in forms {
        let module = file.trim_end_matches(".rs");
        lib.push_str(&format!("pub mod {module};\n"));
        write(&root, &format!("user/src/{file}"), source);
    }
    write(&root, "user/src/lib.rs", &lib);
    root
}

/// A cargo that runs in `directory` and builds into `target`. It gets no build
/// setting from the environment of the test run, thus a flag, a target or a
/// profile that a caller of `cargo test` sets does not change the fixture.
pub fn isolated_cargo(directory: &Path, target: &Path) -> Command {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let mut command = childenv::fixture_command(cargo);
    for (name, _) in std::env::vars_os() {
        if is_build_setting(&name.to_string_lossy()) {
            command.env_remove(name);
        }
    }
    command
        .current_dir(directory)
        .env("CARGO_TARGET_DIR", target);
    command
}

/// True when `name` is a variable that changes how cargo builds. Cargo reads
/// each key of its config from a variable that starts with `CARGO_`.
/// `CARGO_HOME` is a location and not a setting.
fn is_build_setting(name: &str) -> bool {
    name != "CARGO_HOME"
        && ["CARGO_", "RUSTC", "RUSTDOC", "RUSTFLAGS"]
            .iter()
            .any(|prefix| name.starts_with(prefix))
}

/// Runs clippy on a workspace whose one member holds `forms` and depends on
/// `packages`. Gives each ban diagnostic as a pair of the module file name and
/// the lint code.
///
/// # Panics
///
/// Panics when the workspace cannot be written, and when clippy fails with no
/// compiler message, because such a run did not build the fixture.
pub fn run_clippy(packages: &[Package], forms: &[Form]) -> BTreeSet<(String, String)> {
    let temp = TempDir::new().expect("create the temporary directory");
    let root = build_fixture(&temp, packages, forms);

    let output = isolated_cargo(&root, &temp.path().join("target"))
        .args([
            "clippy",
            "--offline",
            "--quiet",
            "--message-format=json",
            "-p",
            "user",
        ])
        .env("CLIPPY_CONF_DIR", repository_root())
        .output()
        .expect("start cargo clippy");

    let mut messages = 0_usize;
    let mut found = BTreeSet::new();
    for line in String::from_utf8_lossy(&output.stdout).lines() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value["reason"] != "compiler-message" {
            continue;
        }
        messages += 1;
        let Some(code) = value["message"]["code"]["code"].as_str() else {
            continue;
        };
        if code != TYPES_LINT && code != METHODS_LINT {
            continue;
        }
        let spans = value["message"]["spans"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let Some(file) = spans
            .iter()
            .find(|span| span["is_primary"] == true)
            .and_then(|span| span["file_name"].as_str())
        else {
            continue;
        };
        let Some(name) = Path::new(file)
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|_| file.contains("user/src/"))
        else {
            continue;
        };
        found.insert((name.to_string(), code.to_string()));
    }
    // The stand-in compiles without a message, so a run that is healthy and
    // finds nothing gives no message at all. That run cannot be told from a
    // run that failed to build, so the exit status decides between the two.
    assert!(
        messages > 0 || output.status.success(),
        "cargo clippy produced no compiler message and failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    found
}
