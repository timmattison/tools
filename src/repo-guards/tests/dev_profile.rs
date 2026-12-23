//! Tests of `repo_guards::dev_profile`, and of the dev profile itself.
//!
//! The guard is the upper limit of the debug info: line tables and no more.

use repo_guards::dev_profile::{remediation, violations};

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
