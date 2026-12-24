//! Tests of `repo_guards::bundled_c`.
//!
//! The list of this workspace is empty, thus an audit of the workspace alone
//! proves nothing about the guard. Each fixture gives a list of its own, and one
//! test runs the guard on the real files with a crate that breaks the rule.

mod support;

use std::fs;

use repo_guards::bundled_c::{violations, BundledCError, Violation, BUNDLED_C_CRATES};
use support::repository_root;

/// The listed crate of the fixtures.
const LISTED: [&str; 1] = ["zlib-sys"];

/// A lock file that holds the listed crate and one more crate.
const LOCK: &str = "version = 4\n\n[[package]]\nname = \"other-sys\"\nversion = \"2.0.0\"\n\n[[package]]\nname = \"zlib-sys\"\nversion = \"1.0.0\"\n";

/// A manifest that obeys the rule. A test adds one more setting to it.
const DEBUG_OFF: &str =
    "[profile.dev]\ndebug = \"line-tables-only\"\n\n[profile.dev.package.zlib-sys]\ndebug = false\n";

/// The violations in `manifest` with the list [`LISTED`].
fn found(manifest: &str) -> Vec<Violation> {
    violations(manifest, LOCK, &LISTED)
        .unwrap_or_else(|e| panic!("the guard gives no verdict: {e}\n{manifest}"))
}

/// The violation of a listed crate with no setting of its own.
fn not_set() -> Violation {
    Violation::NotSet {
        package: "zlib-sys".to_owned(),
    }
}

/// The violation of a listed crate that gets `value` from `profile`.
fn debug_info(profile: &str, value: &str) -> Violation {
    Violation::DebugInfo {
        package: "zlib-sys".to_owned(),
        profile: profile.to_owned(),
        value: value.to_owned(),
    }
}

#[test]
fn a_listed_crate_with_no_debug_setting_of_its_own_is_refused() {
    for manifest in [
        "",
        "[profile.dev]\ndebug = \"line-tables-only\"\n",
        "[profile.dev]\ndebug = false\n",
        "[profile.dev.package.\"*\"]\ndebug = false\n",
        "[profile.dev.package.other-sys]\ndebug = false\n",
        "[profile.dev.package.zlib-sys]\nopt-level = 3\n",
        "[profile.release.package.zlib-sys]\ndebug = false\n",
        "[profile.test.package.zlib-sys]\ndebug = false\n",
    ] {
        assert_eq!(found(manifest), [not_set()], "{manifest}");
    }
}

#[test]
fn each_value_that_gives_debug_info_is_refused() {
    for value in [
        "true",
        "1",
        "2",
        "\"line-directives-only\"",
        "\"line-tables-only\"",
        "\"limited\"",
        "\"full\"",
        "\"unknown\"",
    ] {
        assert_eq!(
            found(&format!(
                "[profile.dev.package.zlib-sys]\ndebug = {value}\n"
            )),
            [debug_info("dev", value)]
        );
    }
}

#[test]
fn each_spelling_of_no_debug_info_is_clean() {
    for manifest in [
        DEBUG_OFF,
        "[profile.dev.package.zlib-sys]\ndebug = 0\n",
        "[profile.dev.package.zlib-sys]\ndebug = \"none\"\n",
        "[profile.dev.package.\"zlib-sys\"]\ndebug = false\n",
        "profile.dev.package.zlib-sys.debug = false\n",
        "profile = { dev = { package = { zlib-sys = { debug = false } } } }\n",
    ] {
        assert_eq!(found(manifest), [], "{manifest}");
    }
}

/// `cargo test` builds with the test profile, whose settings win over the
/// settings that it inherits from dev.
#[test]
fn a_test_profile_that_gives_the_debug_info_back_is_refused() {
    assert_eq!(
        found(&format!(
            "{DEBUG_OFF}\n[profile.test.package.zlib-sys]\ndebug = 1\n"
        )),
        [debug_info("test", "1")]
    );
}

#[test]
fn a_listed_crate_that_the_lock_file_does_not_hold_is_refused() {
    let lock = "[[package]]\nname = \"zlib-sys-extra\"\nversion = \"1.0.0\"\n";
    assert_eq!(
        violations(DEBUG_OFF, lock, &LISTED).expect("the guard gives a verdict"),
        [Violation::Stale {
            package: "zlib-sys".to_owned()
        }]
    );
}

#[test]
fn a_crate_that_is_not_in_the_list_is_not_judged() {
    assert_eq!(violations("", LOCK, &[]).expect("a verdict"), []);
}

#[test]
fn a_file_that_the_guard_cannot_read_is_an_error() {
    assert!(matches!(
        violations("[profile.dev\n", LOCK, &LISTED),
        Err(BundledCError::Manifest(_))
    ));
    assert!(matches!(
        violations(DEBUG_OFF, "[[package\n", &LISTED),
        Err(BundledCError::Lock(_))
    ));
    // An empty list does not excuse a lock file that holds nothing.
    for lock in ["", "version = 4\n", "package = []\n"] {
        assert!(
            matches!(
                violations(DEBUG_OFF, lock, &[]),
                Err(BundledCError::NoPackages)
            ),
            "{lock}"
        );
    }
}

#[test]
fn each_message_names_the_crate_and_gives_the_correction() {
    for (violation, parts) in [
        (
            not_set(),
            [
                "`zlib-sys`",
                "[profile.dev.package.zlib-sys]\n",
                "debug = false",
            ],
        ),
        (
            debug_info("test", "1"),
            [
                "`zlib-sys`",
                "profile.test.package.zlib-sys.debug = 1",
                "debug = false",
            ],
        ),
        (
            Violation::Stale {
                package: "zlib-sys".to_owned(),
            },
            ["`zlib-sys`", "Cargo.lock", "remove"],
        ),
    ] {
        let message = violation.to_string();
        for part in parts {
            assert!(message.contains(part), "no {part:?} in:\n{message}");
        }
    }
}

/// The text of the file `name` at the root of this repository.
fn repository_file(name: &str) -> String {
    let path = repository_root().join(name);
    fs::read_to_string(&path).unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()))
}

#[test]
fn this_workspace_gives_no_listed_crate_debug_info() {
    let (manifest, lock) = (repository_file("Cargo.toml"), repository_file("Cargo.lock"));
    let found = violations(&manifest, &lock, &BUNDLED_C_CRATES).expect("a verdict");
    let messages: Vec<String> = found.iter().map(ToString::to_string).collect();
    assert!(messages.is_empty(), "{}", messages.join("\n"));

    // The list can be empty. Thus prove that the guard reads the real files:
    // `serde` is in the lock file, and it has no section of its own.
    assert_eq!(
        violations(&manifest, &lock, &["serde"]).expect("a verdict"),
        [Violation::NotSet {
            package: "serde".to_owned()
        }]
    );
}
