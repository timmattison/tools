//! `workit audit` reports each Cargo workspace that breaks a build rule.
//!
//! Each test builds its own tree in its own temporary directory, and runs the
//! binary on it. The baseline of [`Fixture::clean`] obeys each rule, thus a
//! test changes one thing and expects one finding.
//!
//! Each run gets the variables that make a tool paint its output. Cargo is a
//! child of the audit, thus the audit must read cargo the same with them.

use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

/// The manifest of a workspace with the member `a`, which obeys each rule.
const ROOT_MANIFEST: &str = "[workspace]\nmembers = [\"a\"]\nresolver = \"2\"\n\n\
                             [profile.dev]\ndebug = \"line-tables-only\"\n";

/// The manifest of the package `a`.
const PACKAGE: &str = "[package]\nname = \"a\"\nversion = \"0.1.0\"\nedition = \"2021\"\n";

/// A `[[bin]]` section with no test harness.
const BIN_WITHOUT_HARNESS: &str = "[[bin]]\nname = \"a\"\npath = \"src/main.rs\"\ntest = false\n";

/// The directory of the repository in each fixture.
const REPOSITORY: &str = "repo";

/// A temporary tree with one repository, `repo`.
struct Fixture {
    /// Deletes the tree when it drops.
    _temp: TempDir,
    /// The canonical path of the tree.
    root: PathBuf,
}

/// What one run of the binary gave.
struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

impl Run {
    /// The JSON document on standard output, which holds nothing else.
    fn json(&self) -> Value {
        serde_json::from_str(&self.stdout)
            .unwrap_or_else(|error| panic!("{error}\n{}\n{}", self.stdout, self.stderr))
    }

    /// The package, the ID, and the count of each finding, in output order.
    fn findings(&self) -> Vec<(String, String, u64)> {
        let document = self.json();
        let repositories = document["repositories"].as_array().expect("an array");
        repositories
            .iter()
            .flat_map(|repository| repository["findings"].as_array().expect("an array"))
            .map(|finding| {
                (
                    finding["package"].as_str().expect("a package").to_owned(),
                    finding["finding"].as_str().expect("an ID").to_owned(),
                    finding["count"].as_u64().expect("a count"),
                )
            })
            .collect()
    }

    /// The name of each repository of the document.
    fn repositories(&self) -> Vec<String> {
        self.json()["repositories"]
            .as_array()
            .expect("an array")
            .iter()
            .map(|repository| {
                repository["repository"]
                    .as_str()
                    .expect("a name")
                    .to_owned()
            })
            .collect()
    }

    /// The strings of the array `key` of the document, one on each line.
    fn lines_of(&self, key: &str) -> String {
        self.json()[key]
            .as_array()
            .expect("an array")
            .iter()
            .map(|line| line.as_str().expect("a string"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

impl Fixture {
    /// A tree with no file.
    fn empty() -> Self {
        let temp = TempDir::new().expect("a temporary directory is created");
        let root = fs::canonicalize(temp.path()).expect("the directory has a canonical path");
        Self { _temp: temp, root }
    }

    /// A tree with a repository that obeys each rule.
    fn clean() -> Self {
        let fixture = Self::empty();
        fixture
            .write("repo/Cargo.toml", ROOT_MANIFEST)
            .write("repo/a/Cargo.toml", PACKAGE)
            .write("repo/a/src/lib.rs", "")
    }

    /// Writes one file, and makes its directory.
    fn write(self, path: &str, content: &str) -> Self {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().expect("the file has a parent"))
            .expect("the directory of the file is created");
        fs::write(path, content).expect("the file is written");
        self
    }

    /// Writes each of `files`.
    fn write_all(self, files: &[(&str, &str)]) -> Self {
        files.iter().fold(self, |fixture, (path, content)| {
            fixture.write(path, content)
        })
    }

    /// Runs git in the directory `cwd` of the tree, with an identity and a home
    /// of its own.
    fn git(self, cwd: &str, args: &[&str]) -> Self {
        let output = childenv::fixture_command("git")
            .args(["-c", "user.name=workit test"])
            .args(["-c", "user.email=workit-test@example.invalid"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(self.root.join(cwd))
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .output()
            .expect("git starts");
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        self
    }

    /// Runs `workit` in the tree.
    fn run(&self, args: &[&str]) -> Run {
        let mut command: Command = childenv::fixture_command(env!("CARGO_BIN_EXE_workit"));
        let output = command
            .args(args)
            .current_dir(&self.root)
            .env("CARGO_TERM_COLOR", "always")
            .env("FORCE_COLOR", "1")
            .env("CLICOLOR_FORCE", "1")
            .output()
            .expect("workit starts");
        Run {
            code: output.status.code(),
            stdout: String::from_utf8(output.stdout).expect("the output is UTF-8"),
            stderr: String::from_utf8(output.stderr).expect("the errors are UTF-8"),
        }
    }

    /// Runs `workit audit --json repo`.
    fn audit(&self) -> Run {
        self.run(&["audit", "--json", REPOSITORY])
    }

    /// Asserts that the audit gives exactly the finding `expected`, with exit
    /// code 1.
    fn assert_finding(&self, case: &str, expected: (&str, &str, u64)) {
        let run = self.audit();
        let (package, finding, count) = expected;
        assert_eq!(
            run.findings(),
            [(package.to_owned(), finding.to_owned(), count)],
            "{case}: {}",
            run.stdout
        );
        assert_eq!(run.code, Some(1), "{case}: {}", run.stdout);
    }

    /// Asserts that the audit gives no finding, with exit code 0.
    fn assert_clean(&self, case: &str) {
        let run = self.audit();
        assert_eq!(run.findings(), [], "{case}: {}", run.stdout);
        assert_eq!(run.code, Some(0), "{case}: {}", run.stdout);
    }
}

/// The manifest of the package `a`, with more sections.
fn package_with(sections: &str) -> String {
    format!("{PACKAGE}\n{sections}")
}

#[test]
fn a_workspace_that_obeys_each_rule_is_clean() {
    let fixture = Fixture::clean();
    fixture.assert_clean("the baseline");

    let run = fixture.run(&["audit", REPOSITORY]);
    assert_eq!(run.code, Some(0), "{}", run.stderr);
    assert!(run.stdout.contains("clean"), "{}", run.stdout);
}

#[test]
fn a_second_test_target_is_a_finding() {
    let one = Fixture::clean().write("repo/a/tests/one.rs", "");
    one.assert_clean("one test target");
    one.write("repo/a/tests/two.rs", "")
        .assert_finding("two test targets", ("a", "test-targets", 2));
}

#[test]
fn a_harness_of_a_binary_with_no_test_is_a_finding() {
    let harness = Fixture::clean().write_all(&[
        ("repo/a/src/main.rs", "mod inner;\nfn main() {}\n"),
        ("repo/a/src/inner.rs", ""),
    ]);
    harness.assert_finding("no test", ("a", "bin-harness", 1));
    let tested = harness.write("repo/a/src/inner.rs", "#[test]\nfn works() {}\n");
    tested.assert_clean("a test in a module");
    tested
        .write("repo/a/src/inner.rs", "")
        .write("repo/a/Cargo.toml", &package_with(BIN_WITHOUT_HARNESS))
        .assert_clean("test = false");
}

#[test]
fn a_crate_type_that_writes_an_archive_is_a_finding() {
    let library = |crate_types: &str| {
        Fixture::clean().write(
            "repo/a/Cargo.toml",
            &package_with(&format!("[lib]\ncrate-type = [{crate_types}]\n")),
        )
    };
    library("\"staticlib\", \"cdylib\", \"rlib\"")
        .assert_finding("two crate types", ("a", "unused-crate-type", 2));
    library("\"cdylib\"").assert_finding("cdylib alone", ("a", "unused-crate-type", 1));
    library("\"rlib\"").assert_clean("rlib");
}

#[test]
fn a_second_binary_is_a_finding() {
    let one = Fixture::clean()
        .write("repo/a/Cargo.toml", &package_with(BIN_WITHOUT_HARNESS))
        .write("repo/a/src/main.rs", "fn main() {}\n");
    one.assert_clean("one binary");
    let second = "[[bin]]\nname = \"b\"\npath = \"src/b.rs\"\ntest = false\n";
    one.write(
        "repo/a/Cargo.toml",
        &package_with(&format!("{BIN_WITHOUT_HARNESS}{second}")),
    )
    .write("repo/a/src/b.rs", "fn main() {}\n")
    .assert_finding("two binaries", ("a", "many-bins", 2));
}

#[test]
fn the_table_of_a_repository_gives_the_package_the_finding_and_the_count() {
    let run = Fixture::clean()
        .write("repo/a/tests/one.rs", "")
        .write("repo/a/tests/two.rs", "")
        .run(&["audit", REPOSITORY]);
    assert_eq!(run.code, Some(1), "{}", run.stderr);
    assert!(run.stdout.starts_with("repo"), "{}", run.stdout);
    let row = run
        .stdout
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .find(|words| words.first() == Some(&"a"))
        .unwrap_or_else(|| panic!("a row of the package: {}", run.stdout));
    assert_eq!(row.get(..3), Some(["a", "test-targets", "2"].as_slice()));
    assert!(!run.stdout.contains("clean"), "{}", run.stdout);
    assert!(!run.stdout.contains('\u{1b}'), "{}", run.stdout);
}

#[test]
fn a_json_run_prints_one_document_and_nothing_else() {
    let run = Fixture::clean()
        .write("broken/Cargo.toml", "[package\n")
        .run(&["audit", "--json", "."]);
    assert_eq!(run.code, Some(2));
    assert_eq!(run.stderr, "");
    assert_eq!(run.repositories(), [REPOSITORY]);
    let errors = run.lines_of("errors");
    assert!(errors.contains("broken/Cargo.toml"), "{errors}");
    assert!(!errors.contains('\u{1b}'), "{errors:?}");
}

#[test]
fn a_manifest_that_does_not_parse_is_an_error_and_never_clean() {
    // Cargo names a member relative to the root of the workspace.
    for (path, named) in [
        ("repo/Cargo.toml", "repo/Cargo.toml"),
        ("repo/a/Cargo.toml", "a/Cargo.toml"),
    ] {
        let run = Fixture::clean()
            .write(path, "[package\n")
            .run(&["audit", REPOSITORY]);
        assert_eq!(run.code, Some(2), "{path}: {}", run.stdout);
        assert!(!run.stdout.contains("clean"), "{path}: {}", run.stdout);
        assert!(run.stderr.contains(named), "{path}: {}", run.stderr);
        // One fault gives one error, also when it is in the root manifest.
        let errors = run.stderr.lines().filter(|line| line.starts_with("error:"));
        assert_eq!(errors.count(), 1, "{path}: {}", run.stderr);
    }
}

#[test]
fn a_source_file_that_does_not_parse_is_an_error_and_never_clean() {
    let run = Fixture::clean()
        .write("repo/a/src/main.rs", "fn {")
        .run(&["audit", REPOSITORY]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    assert!(!run.stdout.contains("clean"), "{}", run.stdout);
    assert!(run.stderr.contains("main.rs:1"), "{}", run.stderr);
}

#[test]
fn a_directory_with_no_workspace_is_an_error() {
    let fixture = Fixture::clean().write("empty/README.md", "");
    for directory in ["empty", "gone"] {
        // The other directory has a workspace, and the audit still reports it.
        let run = fixture.run(&["audit", directory, REPOSITORY]);
        assert_eq!(run.code, Some(2), "{directory}: {}", run.stdout);
        assert!(run.stderr.contains(directory), "{}", run.stderr);
        assert!(run.stdout.contains(REPOSITORY), "{}", run.stdout);
    }
}

#[test]
fn a_directory_below_the_root_manifest_is_an_error_that_names_the_root() {
    let fixture = Fixture::clean();
    let run = fixture.run(&["audit", "repo/a"]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    let root = fixture.root.join(REPOSITORY);
    assert!(
        run.stderr.contains(&root.display().to_string()),
        "{}",
        run.stderr
    );
}

#[test]
fn an_audit_with_no_directory_or_with_a_scan_option_is_a_usage_error() {
    let fixture = Fixture::clean();
    for args in [&["audit"][..], &["--dry-run", "audit", REPOSITORY][..]] {
        let run = fixture.run(args);
        assert_eq!(run.code, Some(2), "{args:?}: {}", run.stdout);
        assert_eq!(run.stdout, "", "{args:?}");
    }
}

#[test]
fn the_walk_skips_what_is_not_source_of_the_repository() {
    let fixture = Fixture::clean()
        .write("repo/.gitignore", "/generated/\n")
        .git(REPOSITORY, &["init", "--quiet"])
        .git(REPOSITORY, &["add", "."])
        .git(REPOSITORY, &["commit", "--quiet", "-m", "fixture"])
        .git(
            REPOSITORY,
            &["worktree", "add", "--quiet", "-b", "linked", "linked"],
        )
        // Each of these does not parse, thus a walk that reads it fails.
        .write("repo/generated/Cargo.toml", "[")
        .write("repo/target/package/Cargo.toml", "[")
        .write("repo/node_modules/x/Cargo.toml", "[")
        .write("repo/linked/Cargo.toml", "[");
    fixture.assert_clean("the main checkout");

    // The worktree itself is a correct argument.
    let run = fixture
        .write("repo/linked/Cargo.toml", ROOT_MANIFEST)
        .run(&["audit", "repo/linked"]);
    assert_eq!(run.code, Some(0), "{}{}", run.stdout, run.stderr);
}

#[test]
fn a_repository_has_the_name_of_its_origin_and_one_table_for_all_workspaces() {
    let run = Fixture::clean()
        .write("repo/tools/Cargo.toml", ROOT_MANIFEST)
        .write("repo/tools/a/Cargo.toml", PACKAGE)
        .write("repo/tools/a/src/lib.rs", "")
        .write("repo/tools/a/tests/one.rs", "")
        .write("repo/tools/a/tests/two.rs", "")
        .git(REPOSITORY, &["init", "--quiet"])
        .git(
            REPOSITORY,
            &["remote", "add", "origin", "git@github.com:octo/crab.git"],
        )
        .audit();
    assert_eq!(run.repositories(), ["octo/crab"]);
    assert_eq!(
        run.json()["repositories"][0]["workspaces"],
        serde_json::json!(["Cargo.toml", "tools/Cargo.toml"])
    );
    assert_eq!(
        run.json()["repositories"][0]["findings"][0]["manifest"],
        "tools/Cargo.toml"
    );
    assert_eq!(run.findings(), [("a".into(), "test-targets".into(), 2)]);
}

#[test]
fn a_directory_that_two_arguments_hold_is_audited_one_time() {
    let run = Fixture::clean().run(&["audit", "--json", ".", REPOSITORY]);
    assert_eq!(run.repositories(), [REPOSITORY]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);
}

/// The root manifest of the baseline, with the profile sections `profiles`.
fn root_with(profiles: &str) -> String {
    format!("[workspace]\nmembers = [\"a\"]\nresolver = \"2\"\n\n{profiles}")
}

/// Asserts the findings of the profile sections `profiles`.
fn assert_debug_info(profiles: &str, expected: &[(&str, &str, u64)]) {
    let run = Fixture::clean()
        .write("repo/Cargo.toml", &root_with(profiles))
        .audit();
    let expected: Vec<_> = expected
        .iter()
        .map(|(package, finding, count)| ((*package).to_owned(), (*finding).to_owned(), *count))
        .collect();
    assert_eq!(run.findings(), expected, "{profiles}: {}", run.stdout);
    let code = i32::from(!expected.is_empty());
    assert_eq!(run.code, Some(code), "{profiles}: {}", run.stdout);
}

const DEPENDENCIES: &str = "debug-info-dependencies";
const WORKSPACE: &str = "debug-info-workspace";

#[test]
fn full_debug_info_of_the_dependencies_is_a_finding_of_its_own() {
    let lines = "debug = \"line-tables-only\"";
    // The workspace crate has line tables in each case.
    let workspace = format!("[profile.dev]\n{lines}\n");
    assert_debug_info(&workspace, &[]);
    for more in [
        "[profile.dev.package.\"*\"]\ndebug = true\n",
        "[profile.dev.build-override]\ndebug = 2\n",
        "[profile.test.package.\"*\"]\ndebug = \"limited\"\n",
    ] {
        assert_debug_info(
            &format!("{workspace}{more}"),
            &[("Cargo.toml", DEPENDENCIES, 1)],
        );
    }
    for spec in [
        "serde",
        "serde@1.0.0",
        "serde:1.0.0",
        "https://github.com/rust-lang/crates.io-index#serde@1.0.0",
        "https://github.com/serde-rs/serde#1.0.0",
    ] {
        assert_debug_info(
            &format!("{workspace}[profile.dev.package.\"{spec}\"]\ndebug = \"full\"\n"),
            &[("serde", DEPENDENCIES, 1)],
        );
    }
    // Two versions of one package: the low setting does not hide the high one.
    let first = "[profile.dev.package.\"serde@1.0.0\"]\ndebug = true\n";
    let second = "[profile.dev.package.\"serde@2.0.0\"]\ndebug = false\n";
    assert_debug_info(
        &format!("{workspace}{first}{second}"),
        &[("serde", DEPENDENCIES, 1)],
    );
}

#[test]
fn full_debug_info_of_the_workspace_crates_is_a_finding_of_its_own() {
    // The dependencies have line tables in each case.
    let dependencies = "[profile.dev.package.\"*\"]\ndebug = \"line-tables-only\"\n";
    assert_debug_info(dependencies, &[("Cargo.toml", WORKSPACE, 1)]);
    for value in ["false", "0", "\"none\"", "\"line-directives-only\""] {
        assert_debug_info(&format!("[profile.dev]\ndebug = {value}\n"), &[]);
    }
    for value in ["true", "1", "2", "\"limited\"", "\"full\""] {
        assert_debug_info(
            &format!("{dependencies}[profile.dev]\ndebug = {value}\n"),
            &[("Cargo.toml", WORKSPACE, 1)],
        );
    }
    assert_debug_info(
        &format!("{dependencies}[profile.dev.package.a]\ndebug = 0\n"),
        &[],
    );
    assert_debug_info(
        &format!("{dependencies}[profile.dev]\ndebug = 0\n[profile.dev.package.a]\ndebug = true\n"),
        &[("a", WORKSPACE, 1)],
    );
}

#[test]
fn a_root_manifest_with_no_debug_setting_gives_both_findings() {
    assert_debug_info(
        "",
        &[
            ("Cargo.toml", DEPENDENCIES, 1),
            ("Cargo.toml", WORKSPACE, 1),
        ],
    );
    // `cargo test` builds with the test profile, which inherits from dev.
    assert_debug_info(
        "[profile.dev]\ndebug = 0\n[profile.test]\ndebug = true\n",
        &[
            ("Cargo.toml", DEPENDENCIES, 1),
            ("Cargo.toml", WORKSPACE, 1),
        ],
    );
}

/// A record file with `entry` in the section of the exceptions.
fn records(entry: &str) -> String {
    format!(
        "# Build cache\n\n## Recorded exceptions\n\n{entry}\n\nText.\n\n## Measurements\n\nText.\n"
    )
}

#[test]
fn a_build_script_with_no_recorded_exception_is_a_finding() {
    let script = Fixture::clean().write("repo/a/build.rs", "fn main() {}\n");
    script.assert_finding("no record file", ("a", "build-script", 1));

    let mut fixture = script;
    for (case, text) in [
        ("another package", records("### `b`: a stamp")),
        ("a longer name", records("### `a-b`: a stamp")),
        ("only the text names it", records("### `b`: a stamp\n\n`a`")),
        (
            "another section",
            records("### `b`: a stamp").replace("## Measurements", "## Notes\n\n### `a`: a stamp"),
        ),
        ("a code block", records("```\n### `a`: a stamp\n```")),
    ] {
        fixture = fixture.write("repo/docs/build-cache.md", &text);
        fixture.assert_finding(case, ("a", "build-script", 1));
    }
    for entry in [
        "### `a`: a stamp",
        "### a: a stamp",
        "### `b` and `a`: a stamp",
    ] {
        fixture = fixture.write("repo/docs/build-cache.md", &records(entry));
        fixture.assert_clean(entry);
    }
}

#[test]
fn a_build_script_has_its_record_at_the_top_of_the_repository() {
    Fixture::clean()
        .git(REPOSITORY, &["init", "--quiet"])
        .write("repo/tools/Cargo.toml", ROOT_MANIFEST)
        .write("repo/tools/a/Cargo.toml", PACKAGE)
        .write("repo/tools/a/src/lib.rs", "")
        .write("repo/tools/a/build.rs", "fn main() {}\n")
        .write("repo/docs/build-cache.md", &records("### `a`: a stamp"))
        .assert_clean("a workspace below the top");
}
