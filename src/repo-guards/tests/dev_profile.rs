//! Tests of `repo_guards::dev_profile`, and of the dev profile itself.
//!
//! The guard is the upper limit of the debug info: line tables and no more. The
//! backtrace tests are the lower limit: a panic of a dev build gives the file
//! and the line of each frame. They build a small fixture with the `[profile]`
//! section of this workspace. They do not read a backtrace of this test binary,
//! because CI builds the workspace with no debug info.
//!
//! Parallel safety: each fixture, its target directory and its cargo home live
//! in one `tempfile::TempDir`.

mod support;

use std::fs;
use std::path::Path;

use repo_guards::dev_profile::{remediation, violations};
use support::{isolated_cargo, write};
use tempfile::TempDir;
use toml::Table;

/// The source of the dependency of the fixture. The panic is on line 3.
const DEPENDENCY: (&str, &str) = (
    "dependency/src/lib.rs",
    "#[inline(never)]\npub fn refuse() {\n    panic!(\"the fixture panics\");\n}\n",
);

/// The source of the workspace crate of the fixture. The call is on line 2.
const USER: (&str, &str) = (
    "user/src/main.rs",
    "fn main() {\n    dependency::refuse();\n}\n",
);

/// A dev profile that obeys the rule. A test adds one more setting to it.
const LINE_TABLES: &str = "[profile.dev]\ndebug = \"line-tables-only\"\n";

/// The violations in `manifest`, which must be TOML.
fn found(manifest: &str) -> Vec<String> {
    violations(manifest).unwrap_or_else(|e| panic!("the fixture is not TOML: {e}\n{manifest}"))
}

#[test]
fn a_dev_profile_with_no_debug_setting_is_reported() {
    // Cargo gives full debug info when the manifest does not name the setting.
    // The setting of the dependencies does not apply to the workspace crates.
    for manifest in [
        "",
        "[workspace]\nmembers = [\"src/*\"]\n",
        "[profile.dev]\nopt-level = 1\n",
        "[profile.release]\ndebug = \"line-tables-only\"\n",
        "[profile.dev.package.\"*\"]\ndebug = \"line-tables-only\"\n",
    ] {
        assert_eq!(
            found(manifest),
            ["profile.dev.debug is not set"],
            "{manifest}"
        );
    }
}

#[test]
fn each_value_above_line_tables_is_reported() {
    for value in ["true", "1", "2", "\"limited\"", "\"full\"", "\"unknown\""] {
        assert_eq!(
            found(&format!("[profile.dev]\ndebug = {value}\n")),
            [format!("profile.dev.debug = {value}")]
        );
    }
}

#[test]
fn line_tables_and_each_value_below_them_are_clean() {
    for value in [
        "\"line-tables-only\"",
        "\"line-directives-only\"",
        "\"none\"",
        "false",
        "0",
    ] {
        assert_eq!(
            found(&format!("[profile.dev]\ndebug = {value}\n")),
            [""; 0],
            "{value}"
        );
    }
}

#[test]
fn each_table_that_can_raise_the_debug_info_is_read() {
    for (table, setting) in [
        (
            "profile.dev.package.\"*\"",
            "profile.dev.package.\"*\".debug",
        ),
        (
            "profile.dev.package.gix",
            "profile.dev.package.\"gix\".debug",
        ),
        (
            "profile.dev.build-override",
            "profile.dev.build-override.debug",
        ),
        // `cargo test` builds with the test profile, which inherits from dev.
        ("profile.test", "profile.test.debug"),
        (
            "profile.test.package.\"*\"",
            "profile.test.package.\"*\".debug",
        ),
        (
            "profile.test.build-override",
            "profile.test.build-override.debug",
        ),
    ] {
        assert_eq!(
            found(&format!("{LINE_TABLES}[{table}]\ndebug = 2\n")),
            [format!("{setting} = 2")]
        );
    }
}

#[test]
fn a_dotted_key_and_an_inline_table_are_read() {
    let expected = [
        "profile.dev.debug = 2",
        "profile.dev.package.\"*\".debug = 2",
    ];
    for manifest in [
        "profile.dev.debug = 2\nprofile.dev.package.\"*\".debug = 2\n",
        "profile = { dev = { debug = 2, package = { \"*\" = { debug = 2 } } } }\n",
    ] {
        assert_eq!(found(manifest), expected, "{manifest}");
    }
}

#[test]
fn a_release_profile_with_debug_info_is_clean() {
    assert_eq!(
        found(&format!("{LINE_TABLES}[profile.release]\ndebug = 2\n")),
        [""; 0]
    );
}

#[test]
fn a_manifest_that_is_not_toml_is_refused() {
    assert!(violations("[profile.dev\ndebug = 0\n").is_err());
}

#[test]
fn the_message_names_each_setting_and_gives_the_correction() {
    let message = remediation(&found(&format!(
        "{LINE_TABLES}[profile.dev.package.gix]\ndebug = true\n"
    )));

    for part in [
        "profile.dev.package.\"gix\".debug = true",
        "debug = \"line-tables-only\"",
        // The way to debug one crate with no change to the manifest.
        "--config",
    ] {
        assert!(message.contains(part), "no {part:?} in:\n{message}");
    }
}

/// The text of the root manifest of this workspace.
fn workspace_manifest() -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

#[test]
fn this_workspace_gives_no_crate_more_than_line_tables() {
    let found = found(&workspace_manifest());
    assert!(found.is_empty(), "{}", remediation(&found));
}

/// Runs a dev build that panics in a dependency, with the `[profile]` section
/// of `manifest`. Gives the `file:line:column` of each frame of the backtrace
/// that is in the source of the fixture, from the innermost frame outward.
///
/// The line `thread 'main' panicked at …` also gives a position, and a build
/// with no debug info writes it too. Thus only the lines of the frames count.
fn positions_in_backtrace(manifest: &str) -> Vec<String> {
    let manifest: Table = manifest.parse().expect("the manifest must be TOML");
    let profile: Table = manifest
        .into_iter()
        .filter(|(key, _)| key == "profile")
        .collect();
    let temp = TempDir::new().expect("create the temporary directory");
    let root = temp.path().join("fixture");
    // The excluded package is not a workspace member, thus `package."*"`
    // applies to it as to a crate of the registry.
    write(
        &root,
        "Cargo.toml",
        &format!("[workspace]\nresolver = \"2\"\nmembers = [\"user\"]\nexclude = [\"dependency\"]\n\n{profile}"),
    );
    write(
        &root,
        "dependency/Cargo.toml",
        "[package]\nname = \"dependency\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    );
    write(
        &root,
        "user/Cargo.toml",
        "[package]\nname = \"user\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[dependencies]\ndependency = { path = \"../dependency\" }\n",
    );
    for (file, source) in [DEPENDENCY, USER] {
        write(&root, file, source);
    }

    let output = isolated_cargo(&root, &temp.path().join("target"))
        .args(["run", "--offline", "--quiet", "--color", "never"])
        // The config of the cargo home of a person or of CI can set a profile.
        .env("CARGO_HOME", temp.path().join("cargo-home"))
        .env("RUST_BACKTRACE", "1")
        .output()
        .expect("start cargo run");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("stack backtrace:"),
        "the fixture gave no backtrace:\n{stderr}"
    );

    stderr
        .lines()
        .filter_map(|line| line.trim_start().strip_prefix("at "))
        .filter_map(|frame| {
            [DEPENDENCY, USER].iter().find_map(|(file, _)| {
                let (_, position) = frame.split_once(file)?;
                Some(format!("{file}{position}"))
            })
        })
        .collect()
}

#[test]
fn a_panic_backtrace_of_a_dev_build_gives_the_file_and_the_line() {
    assert_eq!(
        positions_in_backtrace(&workspace_manifest()),
        ["dependency/src/lib.rs:3:5", "user/src/main.rs:2:5"]
    );
}

/// Proves that the test above can fail: with no debug info, the frames give no
/// position.
#[test]
fn a_dev_build_with_no_debug_info_loses_the_file_and_the_line() {
    assert_eq!(
        positions_in_backtrace("[profile.dev]\ndebug = 0\n"),
        [""; 0]
    );
}
