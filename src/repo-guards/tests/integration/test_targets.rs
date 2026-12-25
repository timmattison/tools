//! Tests of `repo_guards::test_targets`.
//!
//! Each fixture is a real cargo workspace with one member, and the real
//! `audit_with` reads it through `cargo metadata`. No fixture is built.
//!
//! Parallel safety: each fixture is in a temporary directory of its own.

use std::path::PathBuf;

use crate::support::{repository_root, write};
use repo_guards::test_targets::{
    audit, audit_with, AllowedPackage, Fault, Offender, Report, TestTargetsError,
    ALLOWED_SPLIT_TESTS,
};
use tempfile::TempDir;

/// The member of each fixture.
const MEMBER: &str = "one";

/// The manifest of the member. A test can add a section to it.
const MANIFEST: &str = "[package]\nname = \"one\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

/// A `[[bin]]` section that removes the test harness of `src/main.rs`.
const NO_HARNESS: &str = "\n[[bin]]\nname = \"one\"\npath = \"src/main.rs\"\ntest = false\n";

/// A file with one test.
const TEST: &str = "#[test]\nfn works() {}\n";

/// A library with no content, for a member with no binary.
const LIBRARY: (&str, &str) = ("src/lib.rs", "");

/// The entry that lets the member have more than one test target.
const ENTRY: AllowedPackage = AllowedPackage {
    package: MEMBER,
    reason: "issue #1 moves its tests",
};

/// Audits a workspace whose one member has `sections` after its `[package]`
/// section, and holds `files`.
fn try_audit(
    sections: &str,
    files: &[(&str, &str)],
    allowed: &[AllowedPackage],
) -> Result<Report, TestTargetsError> {
    let temp = TempDir::new().expect("create the temporary directory");
    write(
        temp.path(),
        "Cargo.toml",
        "[workspace]\nresolver = \"2\"\nmembers = [\"src/*\"]\n",
    );
    write(
        temp.path(),
        "src/one/Cargo.toml",
        &format!("{MANIFEST}{sections}"),
    );
    for (path, content) in files {
        write(temp.path(), &format!("src/one/{path}"), content);
    }
    audit_with(temp.path(), allowed)
}

/// The faults of the member in the fixture of [`try_audit`].
fn faults(sections: &str, files: &[(&str, &str)], allowed: &[AllowedPackage]) -> Vec<Fault> {
    let report = try_audit(sections, files, allowed)
        .unwrap_or_else(|error| panic!("the guard gives no verdict: {error}"));
    assert_eq!(report.members_examined(), 1);
    assert_eq!(report.is_compliant(), report.offenders().is_empty());
    report
        .offenders()
        .iter()
        .map(|Offender { package, fault }| {
            assert_eq!(package, MEMBER);
            fault.clone()
        })
        .collect()
}

/// The fault of a package with the test targets `names`.
fn split(names: &[&str]) -> Fault {
    Fault::SplitTests(names.iter().map(|name| (*name).to_owned()).collect())
}

/// The fault of a file of the member that no target compiles.
fn not_compiled(path: &str) -> Fault {
    Fault::NotCompiled(PathBuf::from(path))
}

#[test]
fn a_second_test_target_is_refused_in_each_form() {
    // Two files, as cargo finds them.
    assert_eq!(
        faults(
            "",
            &[LIBRARY, ("tests/a.rs", TEST), ("tests/b.rs", TEST)],
            &[]
        ),
        [split(&["a", "b"])]
    );
    // One file beside the directory of the other tests.
    assert_eq!(
        faults(
            "",
            &[
                LIBRARY,
                ("tests/integration/main.rs", TEST),
                ("tests/stray.rs", TEST)
            ],
            &[]
        ),
        [split(&["integration", "stray"])]
    );
    // A target that only the manifest names, outside the directory `tests`.
    assert_eq!(
        faults(
            "\n[[test]]\nname = \"declared\"\npath = \"checks/declared.rs\"\n",
            &[LIBRARY, ("tests/a.rs", TEST), ("checks/declared.rs", TEST)],
            &[]
        ),
        [split(&["a", "declared"])]
    );
}

#[test]
fn at_most_one_test_target_is_clean() {
    assert_eq!(faults("", &[LIBRARY], &[]), []);
    assert_eq!(faults("", &[LIBRARY, ("tests/a.rs", TEST)], &[]), []);
    // A benchmark and an example are not test targets.
    assert_eq!(
        faults(
            "",
            &[
                LIBRARY,
                ("tests/a.rs", TEST),
                ("benches/b.rs", "fn main() {}"),
                ("examples/c.rs", "fn main() {}")
            ],
            &[]
        ),
        []
    );
}

#[test]
fn an_entry_of_the_allow_list_excuses_a_second_test_target_and_nothing_else() {
    let files = [
        LIBRARY,
        ("tests/integration/main.rs", TEST),
        ("tests/integration/orphan.rs", TEST),
        ("tests/stray.rs", TEST),
    ];
    assert_eq!(
        faults("", &files, &[ENTRY]),
        [not_compiled("tests/integration/orphan.rs")]
    );
}

#[test]
fn an_entry_whose_package_has_no_second_test_target_is_stale() {
    assert_eq!(
        faults("", &[LIBRARY, ("tests/a.rs", TEST)], &[ENTRY]),
        [Fault::StaleEntry]
    );

    let gone = AllowedPackage {
        package: "gone",
        ..ENTRY
    };
    let report = try_audit("", &[LIBRARY], &[gone]).expect("the guard gives a verdict");
    assert_eq!(
        report.offenders(),
        [Offender {
            package: "gone".to_owned(),
            fault: Fault::StaleEntry
        }],
        "an entry of a package that is not in the workspace is stale too"
    );
}

#[test]
fn a_file_of_a_test_directory_with_no_mod_line_is_refused() {
    assert_eq!(
        faults(
            "",
            &[
                LIBRARY,
                ("tests/integration/main.rs", "mod a;\n// mod orphan;\n"),
                ("tests/integration/a.rs", TEST),
                ("tests/integration/orphan.rs", TEST),
                ("tests/integration/support/lost.rs", ""),
            ],
            &[]
        ),
        [
            not_compiled("tests/integration/orphan.rs"),
            not_compiled("tests/integration/support/lost.rs")
        ]
    );
    // The rule reads each directory with a main.rs, whatever its name is.
    assert_eq!(
        faults(
            "",
            &[
                LIBRARY,
                ("tests/cli/main.rs", TEST),
                ("tests/cli/orphan.rs", TEST)
            ],
            &[]
        ),
        [not_compiled("tests/cli/orphan.rs")]
    );
}

#[test]
fn a_test_directory_with_no_main_file_is_refused() {
    // Cargo makes no target of such a directory, and it gives no warning.
    assert_eq!(
        faults("", &[LIBRARY, ("tests/integration/a.rs", TEST)], &[]),
        [not_compiled("tests/integration/a.rs")]
    );
}

#[test]
fn a_file_that_the_module_tree_reaches_is_clean() {
    assert_eq!(
        faults(
            "",
            &[
                LIBRARY,
                (
                    "tests/integration/main.rs",
                    "mod a;\n#[path = \"b-c.rs\"]\nmod b_c;\n#[cfg(windows)]\nmod only_windows;\nmod support;\n"
                ),
                ("tests/integration/a.rs", TEST),
                ("tests/integration/b-c.rs", TEST),
                ("tests/integration/only_windows.rs", TEST),
                ("tests/integration/support/mod.rs", "mod inner;\n"),
                ("tests/integration/support/inner.rs", ""),
                ("tests/integration/notes.md", "not Rust"),
            ],
            &[]
        ),
        []
    );
}

#[test]
fn a_file_outside_the_directory_of_a_test_target_is_not_its_module() {
    // `tests/fixtures` holds data. `tests/main.rs` is a target with no directory
    // of its own.
    for root in ["tests/cli.rs", "tests/main.rs"] {
        assert_eq!(
            faults(
                "",
                &[LIBRARY, (root, TEST), ("tests/fixtures/broken.rs", "fn {")],
                &[]
            ),
            [],
            "{root}"
        );
    }
}

#[test]
fn a_harness_on_a_binary_with_no_test_is_refused() {
    let binary = ("src/main.rs", "mod a;\n// #[test]\nfn main() {}\n");
    let module = ("src/a.rs", "const TEXT: &str = \"#[test]\";\n");
    let empty = || Fault::EmptyHarness(MEMBER.to_owned());
    // The binary that cargo finds, and the one that the manifest names.
    assert_eq!(faults("", &[binary, module], &[]), [empty()]);
    assert_eq!(
        faults(
            "\n[[bin]]\nname = \"one\"\npath = \"src/main.rs\"\n",
            &[binary, module],
            &[]
        ),
        [empty()]
    );
    // The guard reads each binary of a package.
    assert_eq!(
        faults(
            NO_HARNESS,
            &[binary, module, ("src/bin/two.rs", "fn main() {}\n")],
            &[]
        ),
        [Fault::EmptyHarness("two".to_owned())]
    );
    assert_eq!(faults(NO_HARNESS, &[binary, module], &[]), []);
}

#[test]
fn a_binary_with_a_test_in_its_module_tree_keeps_its_harness() {
    for files in [
        &[("src/main.rs", "fn main() {}\n#[test]\nfn works() {}\n")][..],
        &[
            ("src/main.rs", "mod a;\nfn main() {}\n"),
            ("src/a.rs", TEST),
        ],
        &[
            (
                "src/main.rs",
                "#[path = \"b/c.rs\"]\nmod a;\nfn main() {}\n",
            ),
            ("src/b/c.rs", TEST),
        ],
    ] {
        assert_eq!(faults("", files, &[]), [], "{files:?}");
        assert_eq!(
            faults(NO_HARNESS, files, &[]),
            [Fault::SilentTests(MEMBER.to_owned())],
            "{files:?}"
        );
    }
}

#[test]
fn a_target_that_does_not_parse_gives_no_verdict() {
    for files in [
        &[("src/main.rs", "fn main( {")][..],
        &[LIBRARY, ("tests/integration/main.rs", "mod gone;\n")],
    ] {
        let error = try_audit("", files, &[]).expect_err("the guard cannot read the target");
        assert!(
            matches!(error, TestTargetsError::ModuleTree(_)),
            "{error:?}"
        );
    }
}

#[test]
fn a_workspace_with_no_member_gives_no_verdict() {
    let temp = TempDir::new().expect("create the temporary directory");
    write(temp.path(), "Cargo.toml", "[workspace]\nresolver = \"2\"\n");
    let error = audit_with(temp.path(), &[]).expect_err("the guard read nothing");
    assert!(matches!(error, TestTargetsError::NoMembers), "{error:?}");
}

#[test]
fn the_report_names_each_fault_and_its_fix() {
    let split_tests = try_audit(
        "",
        &[
            ("src/main.rs", "fn main() {}\n"),
            ("tests/integration/orphan.rs", TEST),
            ("tests/a.rs", TEST),
            ("tests/b.rs", TEST),
        ],
        &[],
    )
    .expect("the guard gives a verdict")
    .to_string();
    for part in [
        "`one` has 2 test targets: a, b",
        "tests/integration/main.rs",
        "`one` holds `tests/integration/orphan.rs`, which no test target compiles",
        "mod orphan;",
        "binary `one` of `one` has a test harness, but it holds no test",
        "test = false",
    ] {
        assert!(split_tests.contains(part), "no `{part}` in:\n{split_tests}");
    }

    let stale = try_audit(
        NO_HARNESS,
        &[("src/main.rs", "fn main() {}\n#[test]\nfn works() {}\n")],
        &[ENTRY],
    )
    .expect("the guard gives a verdict")
    .to_string();
    for part in [
        "`one` is in ALLOWED_SPLIT_TESTS",
        "remove the entry",
        "binary `one` of `one` holds a test, but `test = false`",
    ] {
        assert!(stale.contains(part), "no `{part}` in:\n{stale}");
    }

    let clean = try_audit("", &[LIBRARY], &[])
        .expect("the guard gives a verdict")
        .to_string();
    assert!(clean.contains("1 members read"), "{clean}");
}

#[test]
fn the_fix_of_a_lost_file_gives_the_mod_line_that_rustc_accepts() {
    for (file, fix) in [
        ("tests/integration/orphan.rs", "Fix: add `mod orphan;` to"),
        // rustc reads `helpers/mod.rs` for `mod helpers;`.
        (
            "tests/integration/helpers/mod.rs",
            "Fix: add `mod helpers;` to",
        ),
        // rustc does not read `b-c.rs` for `mod b_c;`.
        (
            "tests/integration/b-c.rs",
            "Fix: rename `tests/integration/b-c.rs` to `b_c.rs`, and then add `mod b_c;` to",
        ),
        (
            "tests/integration/d-e/mod.rs",
            "Fix: rename `tests/integration/d-e` to `d_e`, and then add `mod d_e;` to",
        ),
    ] {
        let report = try_audit(
            "",
            &[LIBRARY, ("tests/integration/main.rs", TEST), (file, TEST)],
            &[],
        )
        .expect("the guard gives a verdict");
        assert_eq!(report.offenders().len(), 1, "{report}");
        let report = report.to_string();
        assert!(report.contains(fix), "no `{fix}` in:\n{report}");
    }
}

/// The lowest count of members that a correct read of this workspace gives.
const FEWEST_MEMBERS: usize = 100;

#[test]
fn this_workspace_links_one_test_target_for_each_package() {
    let report = audit(&repository_root()).expect("the guard gives a verdict");
    assert!(
        report.members_examined() >= FEWEST_MEMBERS,
        "the guard read only {} members",
        report.members_examined()
    );
    assert!(report.is_compliant(), "{report}");
}

#[test]
fn each_entry_of_the_allow_list_names_the_issue_that_removes_it() {
    for AllowedPackage { package, reason } in ALLOWED_SPLIT_TESTS {
        assert!(
            reason.contains("issue #"),
            "`{package}` has no issue: {reason}"
        );
    }
}
