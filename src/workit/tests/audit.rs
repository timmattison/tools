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

    /// The command that runs `workit` in the tree.
    fn command(&self, args: &[&str]) -> Command {
        let mut command: Command = childenv::fixture_command(env!("CARGO_BIN_EXE_workit"));
        command
            .args(args)
            .current_dir(&self.root)
            .env("CARGO_TERM_COLOR", "always")
            .env("FORCE_COLOR", "1")
            .env("CLICOLOR_FORCE", "1")
            // The git child applies the `insteadOf` rules of each file that it
            // reads to the name of the repository.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null");
        command
    }

    /// Runs `workit` in the tree.
    fn run(&self, args: &[&str]) -> Run {
        let output = self.command(args).output().expect("workit starts");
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
fn a_binary_with_a_harness_of_its_own_needs_no_test() {
    let bin = |name: &str, harness: bool| {
        format!("[[bin]]\nname = \"{name}\"\npath = \"src/{name}.rs\"\nharness = {harness}\n")
    };
    let package = |bins: &str| {
        Fixture::clean()
            .write("repo/a/Cargo.toml", &package_with(bins))
            .write("repo/a/src/one.rs", "fn main() {}\n")
            .write("repo/a/src/two.rs", "fn main() {}\n")
    };
    package(&bin("one", false)).assert_clean("harness = false");
    package(&bin("one", true)).assert_finding("harness = true", ("a", "bin-harness", 1));

    let run = package(&format!("{}{}", bin("one", false), bin("two", true))).audit();
    let detail = |finding: &Value| (finding["finding"].clone(), finding["detail"].clone());
    let findings = run.json()["repositories"][0]["findings"].clone();
    assert_eq!(
        findings
            .as_array()
            .expect("an array")
            .iter()
            .map(detail)
            .collect::<Vec<_>>(),
        [
            ("bin-harness".into(), "two".into()),
            ("many-bins".into(), "one, two".into())
        ],
        "{}",
        run.stdout
    );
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
fn an_error_of_cargo_gives_a_next_step_that_is_correct_for_each_cause() {
    // The cause can also be the toolchain, and cargo then names no manifest.
    let run = Fixture::clean()
        .write("repo/Cargo.toml", "[")
        .run(&["audit", REPOSITORY]);
    assert!(
        run.stderr
            .contains("Correct the cause that cargo gives, and then run the audit again."),
        "{}",
        run.stderr
    );
}

#[test]
fn a_reader_that_closes_the_output_does_not_hide_an_error() {
    let fixture = Fixture::clean().write("repo/broken/Cargo.toml", "[workspace");
    // The reader is gone before the run starts, thus each write fails.
    let (reader, writer) = std::io::pipe().expect("a pipe is made");
    drop(reader);
    let output = fixture
        .command(&["audit", REPOSITORY])
        .stdout(writer)
        .output()
        .expect("workit starts");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(2), "{stderr}");
    assert!(stderr.contains("repo/broken/Cargo.toml"), "{stderr:?}");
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

/// The manifest of a workspace with the member `sub/m`, and with the directory
/// `excluded` outside of it.
fn root_above_sub(excluded: &str) -> String {
    format!(
        "[workspace]\nmembers = [\"a\", \"sub/m*\"]\nexclude = [\"{excluded}\"]\nresolver = \"2\"\n\n\
         [profile.dev]\ndebug = \"line-tables-only\"\n"
    )
}

/// A repository whose directory `sub` holds the members `members` of the root
/// workspace, and also the workspace `excluded`, which the root excludes.
fn workspaces_below_sub(excluded: &str, members: &[&str]) -> Fixture {
    let fixture = Fixture::clean()
        .write("repo/Cargo.toml", &root_above_sub(excluded))
        .write(
            &format!("repo/{excluded}/Cargo.toml"),
            &format!(
                "{}\n[workspace]\n\n[profile.dev]\ndebug = \"line-tables-only\"\n",
                PACKAGE.replace("\"a\"", "\"own\"")
            ),
        )
        .write(&format!("repo/{excluded}/src/lib.rs"), "")
        .git(REPOSITORY, &["init", "--quiet"]);
    members.iter().fold(fixture, |fixture, member| {
        fixture
            .write(
                &format!("repo/sub/{member}/Cargo.toml"),
                &PACKAGE.replace("\"a\"", &format!("\"{member}\"")),
            )
            .write(&format!("repo/sub/{member}/src/lib.rs"), "")
    })
}

/// Asserts that `run` gave exactly one error that names the root `root`.
fn assert_one_error_that_names_the_root(run: &Run, root: &std::path::Path) {
    assert_eq!(run.code, Some(2), "{}{}", run.stdout, run.stderr);
    let root = root.display().to_string();
    let errors: Vec<_> = run
        .stderr
        .lines()
        .filter(|line| line.contains("workit audit"))
        .collect();
    assert_eq!(errors.len(), 1, "{}", run.stderr);
    assert!(
        errors.iter().all(|line| line.contains(&root)),
        "{}",
        run.stderr
    );
}

#[test]
fn members_of_a_workspace_above_are_an_error_next_to_a_different_workspace() {
    for members in [&["m"][..], &["m", "m2"][..]] {
        let fixture = workspaces_below_sub("sub/own", members);
        let run = fixture.run(&["audit", "repo/sub"]);
        assert_one_error_that_names_the_root(&run, &fixture.root.join(REPOSITORY));
        assert!(run.stdout.contains("not complete"), "{}", run.stdout);
        assert!(!run.stdout.contains("clean"), "{}", run.stdout);
    }
}

#[test]
fn an_error_for_members_does_not_touch_a_different_repository_below() {
    let fixture =
        workspaces_below_sub("sub/other", &["m"]).git("repo/sub/other", &["init", "--quiet"]);

    let run = fixture.run(&["audit", "repo/sub"]);
    assert_one_error_that_names_the_root(&run, &fixture.root.join(REPOSITORY));
    assert!(run.stdout.contains("clean: 1 workspace"), "{}", run.stdout);
    assert!(!run.stdout.contains("not complete"), "{}", run.stdout);
}

#[test]
fn each_argument_with_members_of_a_workspace_above_gets_an_error_that_names_the_root() {
    let fixture = Fixture::clean()
        .write(
            "repo/Cargo.toml",
            &ROOT_MANIFEST.replace("[\"a\"]", "[\"a\", \"b\"]"),
        )
        .write("repo/b/Cargo.toml", &PACKAGE.replace("\"a\"", "\"b\""))
        .write("repo/b/src/lib.rs", "");
    let root = fixture.root.join(REPOSITORY).display().to_string();

    let run = fixture.run(&["audit", "repo/a", "repo/b", "repo/b"]);
    assert_eq!(run.code, Some(2), "{}{}", run.stdout, run.stderr);
    let errors: Vec<_> = run
        .stderr
        .lines()
        .filter(|line| line.starts_with("error: "))
        .collect();
    assert_eq!(errors.len(), 2, "{}", run.stderr);
    for (error, directory) in errors.iter().zip(["repo/a", "repo/b"]) {
        assert!(error.contains(directory), "{directory}: {error}");
        assert!(error.contains(&root), "{directory}: {error}");
    }
}

#[test]
fn each_repository_with_a_member_of_a_workspace_above_is_not_complete() {
    let own = format!(
        "{}\n[workspace]\n\n[profile.dev]\ndebug = \"line-tables-only\"\n",
        PACKAGE.replace("\"a\"", "\"own\"")
    );
    let mut fixture = Fixture::empty().write(
        "repo/Cargo.toml",
        "[workspace]\nmembers = [\"sub/r1/m1\", \"sub/r2/m2\"]\n\
         exclude = [\"sub/r1/own\", \"sub/r2/own\"]\nresolver = \"2\"\n",
    );
    for (repository, member) in [("r1", "m1"), ("r2", "m2")] {
        let directory = format!("repo/sub/{repository}");
        fixture = fixture
            .write(
                &format!("{directory}/{member}/Cargo.toml"),
                &PACKAGE.replace("\"a\"", &format!("\"{member}\"")),
            )
            .write(&format!("{directory}/{member}/src/lib.rs"), "")
            .write(&format!("{directory}/own/Cargo.toml"), &own)
            .write(&format!("{directory}/own/src/lib.rs"), "")
            .git(&directory, &["init", "--quiet"]);
    }

    let run = fixture.run(&["audit", "repo/sub"]);
    assert_one_error_that_names_the_root(&run, &fixture.root.join(REPOSITORY));
    assert_eq!(
        run.stdout.matches("not complete").count(),
        2,
        "{}",
        run.stdout
    );
    assert!(!run.stdout.contains("clean"), "{}", run.stdout);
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
        .write("repo/.hidden/Cargo.toml", "[")
        .write("repo/linked/Cargo.toml", "[");
    fixture.assert_clean("the main checkout");

    // The worktree itself is a correct argument.
    let run = fixture
        .write("repo/linked/Cargo.toml", ROOT_MANIFEST)
        .run(&["audit", "repo/linked"]);
    assert_eq!(run.code, Some(0), "{}{}", run.stdout, run.stderr);
}

#[test]
fn the_exclude_file_of_one_checkout_excludes_nothing() {
    let run = Fixture::clean()
        .git(REPOSITORY, &["init", "--quiet"])
        .write("repo/.git/info/exclude", "/tools/\n")
        .write("repo/tools/Cargo.toml", "[")
        .audit();
    assert_eq!(run.code, Some(2), "{}", run.stdout);
}

#[test]
fn a_gitignore_outside_a_git_repository_excludes_nothing() {
    let run = Fixture::clean()
        .write(".gitignore", "/repo/\n")
        .run(&["audit", "--json", "."]);
    assert_eq!(run.repositories(), [REPOSITORY]);
    assert_eq!(run.code, Some(0), "{}{}", run.stdout, run.stderr);
}

#[cfg(unix)]
#[test]
fn the_walk_follows_no_symbolic_link_and_the_error_says_so() {
    let fixture = Fixture::clean().write("links/README.md", "");
    std::os::unix::fs::symlink(
        fixture.root.join(REPOSITORY),
        fixture.root.join("links/repo"),
    )
    .expect("the link is made");

    let run = fixture.run(&["audit", "links"]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    for skipped in ["a symbolic link", "a .gitignore of a git repository"] {
        assert!(run.stderr.contains(skipped), "{skipped}: {}", run.stderr);
    }

    // The link itself is a correct argument.
    let run = fixture.run(&["audit", "links/repo"]);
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
fn the_name_of_a_repository_comes_from_the_url_that_git_uses() {
    let run = Fixture::clean()
        .git(REPOSITORY, &["init", "--quiet"])
        .git(REPOSITORY, &["remote", "add", "origin", "short:crab"])
        .git(
            REPOSITORY,
            &["config", "url.https://github.com/octo/.insteadOf", "short:"],
        )
        .audit();
    assert_eq!(run.repositories(), ["octo/crab"]);
}

#[test]
fn a_directory_that_two_arguments_hold_is_audited_one_time() {
    let fixture = Fixture::clean().write("empty/README.md", "");
    // The second pair has a member below its root, and the third one has a
    // directory with no manifest.
    for [above, below] in [
        [".", REPOSITORY],
        [REPOSITORY, "repo/a"],
        [REPOSITORY, "repo/a/src"],
    ] {
        for directories in [[above, below], [below, above]] {
            let run = fixture.run(&["audit", "--json", directories[0], directories[1]]);
            assert_eq!(run.repositories(), [REPOSITORY], "{directories:?}");
            assert_eq!(run.code, Some(0), "{directories:?}: {}", run.stdout);
        }
    }

    // No other argument read an empty directory that the run names two times.
    let run = fixture.run(&["audit", "empty", "empty"]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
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
    assert_eq!(
        script.audit().json()["repositories"][0]["findings"][0]["detail"],
        "build.rs"
    );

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
        (
            "a level-1 section",
            "# Recorded exceptions\n\n### `a`: a stamp\n".to_owned(),
        ),
        (
            "code in the reason",
            records("### `b`: the build script runs `a`"),
        ),
        (
            "code in the reason, with no colon",
            records("### `b` runs `a`"),
        ),
    ] {
        fixture = fixture.write("repo/docs/build-cache.md", &text);
        fixture.assert_finding(case, ("a", "build-script", 1));
    }
    for entry in [
        "### `a`: a stamp",
        "### a: a stamp",
        "### `b` and `a`: a stamp",
        "### `a` runs `b`",
    ] {
        fixture = fixture.write("repo/docs/build-cache.md", &records(entry));
        fixture.assert_clean(entry);
    }
}

#[test]
fn the_fix_of_a_build_script_gives_the_form_of_a_record() {
    let form = "### `<package>`: <reason>";
    let fixture = Fixture::clean().write("repo/a/build.rs", "fn main() {}\n");
    let run = fixture.run(&["audit", REPOSITORY]);
    assert!(run.stdout.contains(form), "{}", run.stdout);
    assert!(
        run.stdout.contains("## Recorded exceptions"),
        "{}",
        run.stdout
    );

    // The audit accepts a record of that form.
    let record = form
        .replace("<package>", "a")
        .replace("<reason>", "a stamp");
    fixture
        .write("repo/docs/build-cache.md", &records(&record))
        .assert_clean(&record);
}

#[test]
fn a_member_that_cargo_builds_for_the_host_gets_the_build_override() {
    let low = "[profile.dev]\ndebug = 0\n[profile.dev.package.\"*\"]\ndebug = 0\n";
    let high = format!("{low}[profile.dev.build-override]\ndebug = true\n");
    // The package `a` is only a library.
    assert_debug_info(&high, &[]);

    let build_script = Fixture::clean()
        .write("repo/a/build.rs", "fn main() {}\n")
        .write("repo/docs/build-cache.md", &records("### `a`: a stamp"));
    let proc_macro = Fixture::clean().write(
        "repo/a/Cargo.toml",
        &package_with("[lib]\nproc-macro = true\n"),
    );
    for (case, fixture) in [
        ("a build script", build_script),
        ("a proc macro", proc_macro),
    ] {
        let fixture = fixture.write("repo/Cargo.toml", &root_with(&high));
        fixture.assert_finding(case, ("Cargo.toml", WORKSPACE, 1));
        let own = format!("{high}[profile.dev.package.a]\ndebug = 0\n");
        fixture
            .write("repo/Cargo.toml", &root_with(&own))
            .assert_clean("a section of its own");
    }
}

#[test]
fn a_section_for_a_different_version_is_not_for_the_member() {
    let others = "[profile.dev.package.\"*\"]\ndebug = false\n";
    let section = |spec: &str, debug: &str| {
        format!("{others}[profile.dev.package.\"{spec}\"]\ndebug = {debug}\n")
    };
    // The package `a` has the version 0.1.0.
    for spec in [
        "a@9.9.9",
        "a@0.10",
        "a:0.1.1",
        "https://example.com/a#9.9.9",
        "https://example.com/repository#a@9.9.9",
    ] {
        assert_debug_info(&section(spec, "false"), &[("Cargo.toml", WORKSPACE, 1)]);
    }
    for spec in [
        "a@0.1.0",
        "a@0.1",
        "a@0",
        "a:0.1.0",
        "a@0.1.0+build",
        "https://example.com/a#0.1.0",
    ] {
        assert_debug_info(&section(spec, "false"), &[]);
    }
    // No member has this version, thus the section is for a dependency.
    let low = "[profile.dev]\ndebug = 0\n";
    assert_debug_info(
        &format!("{low}{}", section("a@9.9.9", "true")),
        &[("a", DEPENDENCIES, 1)],
    );

    for (version, spec, is_for_member) in [
        ("0.10.0", "a@0.1", false),
        ("0.1.0-alpha", "a@0.1", false),
        ("0.1.0-alpha", "a@0.1.0", false),
        ("0.1.0-alpha", "a@0.1.0-alpha", true),
        ("0.1.0+build", "a@0.1.0", true),
    ] {
        let run = Fixture::clean()
            .write("repo/a/Cargo.toml", &PACKAGE.replace("0.1.0", version))
            .write("repo/Cargo.toml", &root_with(&section(spec, "false")))
            .audit();
        let expected: &[_] = if is_for_member {
            &[]
        } else {
            &[("Cargo.toml".to_owned(), WORKSPACE.to_owned(), 1)]
        };
        assert_eq!(run.findings(), expected, "{version} {spec}: {}", run.stdout);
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

/// The path of the hook, relative to the repository.
const HOOK: &str = ".husky/pre-commit";

/// The baseline with the hook `hook` and the files `files` of the repository.
fn with_hook(hook: &str, files: &[(&str, &str)]) -> Fixture {
    files.iter().fold(
        Fixture::clean().write("repo/.husky/pre-commit", hook),
        |fixture, (path, content)| fixture.write(&format!("{REPOSITORY}/{path}"), content),
    )
}

/// Asserts the findings of a hook.
fn assert_hook(hook: &str, files: &[(&str, &str)], expected: &[(&str, &str, u64)]) {
    let run = with_hook(hook, files).audit();
    let expected: Vec<_> = expected
        .iter()
        .map(|(file, finding, count)| ((*file).to_owned(), (*finding).to_owned(), *count))
        .collect();
    assert_eq!(run.findings(), expected, "{hook}: {}", run.stdout);
    let code = i32::from(!expected.is_empty());
    assert_eq!(run.code, Some(code), "{hook}: {}", run.stdout);
}

const SLOW: &str = "slow-pre-commit";
const NOT_READ: &str = "pre-commit-not-read";

#[test]
fn a_hook_that_tests_or_builds_is_a_finding() {
    for hook in [
        "cargo test\n",
        "cargo t\n",
        "cargo 2>&1 test\n",
        "cargo build --workspace\n",
        "cargo b\n",
        "cargo nextest run\n",
        "cargo bench\n",
        "cargo llvm-cov --workspace\n",
        "cargo hack test\n",
        "cargo hack --each-feature build\n",
        "cargo hack --feature-powerset --depth 2 test\n",
        "cargo hack --features one test\n",
        "cargo +nightly miri test\n",
        "cargo +nightly --locked test\n",
        "cargo --color never test\n",
        "~/.cargo/bin/cargo test\n",
        "$HOME/.cargo/bin/cargo test\n",
        "\"${CARGO_HOME}/bin/cargo\" test\n",
        "cargo $CARGO_FLAGS test\n",
        "cargo \"+$TOOLCHAIN\" test\n",
        "cargo --color=$C test\n",
        "set -e\ncargo fmt --check && cargo test\n",
        "if true; then cargo test; fi\n",
        "FOO=1 env -u BAR timeout 60 cargo test\n",
        "without_git_environment cargo test\n",
        "checks() {\n  cargo test\n}\nchecks\n",
        "output=\"$(cargo test 2>&1)\"\n",
        "echo `cargo build`\n",
        "bash -c 'cargo test'\n",
        "cat <<EOF\n$(cargo test)\nEOF\n",
        "cat <<'EOF'\ntext\nEOF\ncargo test\n",
        "sh -c \"cd $DIR && cargo test\"\n",
        "sh -c \"cargo '$FLAGS' test\"\n",
        "sh -c \"'$HOME/.cargo/bin/cargo' test\"\n",
        "sh -c \"echo é 日本 $X; cargo test\"\n",
        "bash -euc \"cargo test $X\"\n",
        "eval \"cargo test\"\n",
        "eval cargo test\n",
        "builtin eval \"cargo test\"\n",
        "trap 'cargo test' EXIT\n",
        "trap -- 'cargo test' EXIT\n",
        "bash <<EOF\ncargo test\nEOF\n",
        "bash <<'EOF'\ncargo test\nEOF\n",
        "bash -s <<EOF\ncargo test\nEOF\n",
        "bash -s one two <<EOF\ncargo test\nEOF\n",
        "pnpm exec bash <<EOF\ncargo test\nEOF\n",
        "echo text | bash <<EOF\ncargo test\nEOF\n",
        "sh <<< \"cargo test\"\n",
        "sh -c \"echo $(cargo test)\"\n",
        "echo in any case in CI\ncargo test\n",
        "x=\"${X:-$(cargo test)}\"\n",
        "x=${X:-${Y:-`cargo test`}}\n",
        "echo $(( $(cargo test 2>&1 | wc -l) + 0 ))\n",
        "sh -c \"echo ${X:-$(cargo test)}\"\n",
        "docker compose run --rm test cargo test\n",
        "sudo -u git cargo test\n",
        "[[ -n \"$(cargo test)\" ]]\n",
        "[[ $a == x && ! ( $b == y || `cargo test` =~ ok ) ]]\n",
    ] {
        assert_hook(hook, &[], &[(HOOK, SLOW, 1)]);
    }
    assert_hook("cargo build\ncargo test\n", &[], &[(HOOK, SLOW, 2)]);
}

#[test]
fn a_hook_with_fast_checks_is_clean() {
    for hook in [
        "",
        "#!/usr/bin/env sh\nset -eu\ncargo fmt --all -- --check\ncargo clippy -- -D warnings\n",
        "# cargo test\n",
        "echo \"running cargo test\"\n",
        "echo running cargo test\n",
        "cargo run --bin test\n",
        "cargo hack --each-feature check\n",
        "cargo hack clippy $FLAGS\n",
        "cargo clippy -p node --all-targets -- -D warnings\n",
        "cargo check -p node --features full\n",
        "cargo check --package python -p sh\n",
        "cargo machete crates/node src/full\n",
        "command -v cargo-machete >/dev/null || exit 1\n",
        "git diff --cached --name-only | grep -E '\\.rs$'\n",
        "pnpm install\npnpm exec eslint .\n",
        ". \"$HOME/.nvm/nvm.sh\"\n",
        ". \"$(dirname -- \"$0\")/_/husky.sh\"\n",
        "shellcheck scripts/fast.sh\n",
        "cat <<EOF\ndon't skip\nEOF\n",
        "cat <<'EOF'\nrun `cargo test` first\nEOF\ncargo fmt --check\n",
        "cat <<-EOF\n\tdon't skip\n\tEOF\n",
        "cat <<\\EOF\n$(cargo test)\nEOF\n",
        "git grep -F '$(cargo test)'\n",
        "cargo $FLAGS fmt --check\n",
        "\"$HOME/.cargo/bin/cargo\" fmt\n",
        "command -v cargo\n",
        "cargo 2 >/dev/null test\n",
        "trap 'rm -f \"$tmp\"' EXIT\n",
        "trap - EXIT\n",
        "sh -c \"cargo fmt $FLAGS\"\n",
        "command -v bash\n",
        "git diff --name-only | grep -q x\n",
        "cat <<EOF\ncargo test\nEOF\n",
        "grep -q x <<< \"$staged\"\n",
        "case \"$x\" in\n  bash|zsh) cargo fmt ;;\n  fish|sh) ;;\nesac\n",
        "git diff | grep -q x\nbash\n",
        "bash --version\n",
        "node --version\n",
        "command -v node jq\n",
        "./node_modules/.bin/eslint .\n",
        "\"${CARGO_HOME}/bin/cargo\" fmt --check\n",
        "uv run ruff check .\n",
        "uv sync\n",
        "bash -o pipefail scripts/clean.sh\n",
        "cd \"$d\" && cargo fmt --check\n",
        "cd \"$d\" && pnpm install\n",
        "cd \"$d\" && pnpm exec eslint .\n",
        "case \"$1\" in\n  \"$X\"|scripts/gone) ;;\nesac\n",
        "staged_path_matches() {\n    grep -qE -- \"$1\" <<EOF\n$staged_paths\nEOF\n}\n\
         if staged_path_matches '\\.rs$|(^|/)Cargo\\.(toml|lock)$'; then\n    cargo fmt --check\nfi\n",
        "step() { echo \"== $1\"; }\nstep \"see docs/build.sh\"\n",
        "log() { echo \"$@\"; }\nlog \"scripts/gone.sh is slow\"\n",
        "say() { echo \"$@\"; }\nsay cargo test failed\n",
        "command echo cargo test\n",
        "setsid echo cargo test\n",
        "sudo -E shellcheck scripts/fast.sh\n",
        "nice -n 5 shellcheck scripts/fast.sh\n",
        "git ls-files | xargs grep -l x scripts/fast.sh\n",
        "cargo fmt -- --check\n",
        "mytool --output out/report.txt\n",
        "mytool ./src/lib.rs\n",
        "[[ \"$a\" == x && \"$b\" == y ]] && cargo fmt --check\n",
        "(( $n > 0 )) && cargo fmt --check\n",
        "staged=($(git diff --cached --name-only))\n",
        "files=(\"$a\")\n",
        "shell_files=(scripts/*.sh)\n",
        "msg+=\"$x\"\n",
        "base=\"${BASE:-$(git merge-base origin/main HEAD)}\"\n",
        "sh -c \"echo ${x//\\\"/_}\"\n",
        "[[ \"$msg\" == *'`cargo test`'* ]] && echo x\n",
        "[[ \"$diff\" == *'```'* ]] && echo x\n",
        "[[ $a =~ ^(feat|fix)(\\(.+\\))?!?:\\ .+$ && ! $b =~ [\\'\\\"] ]] || exit 1\n",
    ] {
        let files = [
            ("scripts/fast.sh", "cargo test\n"),
            ("scripts/clean.sh", "cargo fmt --check\n"),
            ("src/lib.rs", "#![deny(unsafe_code)]\n"),
        ];
        assert_hook(hook, &files, &[]);
    }
}

#[test]
fn a_shell_script_that_the_hook_starts_is_read() {
    let script = [("scripts/checks.sh", "#!/usr/bin/env bash\ncargo test\n")];
    for hook in [
        "./scripts/checks.sh --skip-audit\n",
        "scripts/checks.sh\n",
        "bash scripts/checks.sh\n",
        "bash -eu scripts/checks.sh\n",
        ". scripts/checks.sh\n",
        "source ./scripts/checks.sh\n",
        "exec ./scripts/checks.sh\n",
        "\"$(dirname \"$0\")/../scripts/checks.sh\"\n",
        "\"$(git rev-parse --show-toplevel)/scripts/checks.sh\"\n",
        "root=\"$(pwd)\"\n\"$root/scripts/checks.sh\"\n",
        "cd scripts && ./checks.sh\n",
        "run() { \"$@\"; }\nrun ./scripts/checks.sh\n",
        "cd \"$(dirname \"$0\")/..\" && ./scripts/checks.sh\n",
        "(cd web && true)\n./scripts/checks.sh\n",
        "function run { \"$@\"; }\nrun ./scripts/checks.sh\n",
        "function run\n{\n  \"$@\"\n}\nrun ./scripts/checks.sh\n",
        "setsid ./scripts/checks.sh\n",
        "stdbuf -oL ./scripts/checks.sh\n",
        "/usr/bin/setsid ./scripts/checks.sh\n",
        "mise exec -- bash scripts/checks.sh\n",
        "find . -name x -exec ./scripts/checks.sh {} \\;\n",
        "cargo run -- ./scripts/checks.sh\n",
        ": \"${OUT:=$(./scripts/checks.sh)}\"\n",
    ] {
        assert_hook(hook, &script, &[("scripts/checks.sh", SLOW, 1)]);
    }
    // A script with no extension has its language in its first line.
    assert_hook(
        "./checks\n",
        &[("checks", "#!/bin/sh\ncargo build\n")],
        &[("checks", SLOW, 1)],
    );
    // `run` is a subcommand of `uv` and of `deno`, and also a name of a script.
    for hook in [
        "./scripts/run\n",
        "bash scripts/run\n",
        "cd scripts && sh run\n",
    ] {
        assert_hook(
            hook,
            &[("scripts/run", "cargo test\n")],
            &[("scripts/run", SLOW, 1)],
        );
    }
    // A script can have the name of a program that only reads files.
    for hook in ["./scripts/test\n", "setsid ./scripts/test\n"] {
        assert_hook(
            hook,
            &[("scripts/test", "#!/bin/sh\ncargo test\n")],
            &[("scripts/test", SLOW, 1)],
        );
    }
    // The same is true for a program that starts commands, and for each builtin.
    for name in [
        "env", "time", "bash", "node", "pnpm", "cargo", "echo", "cd", "eval",
    ] {
        let script = format!("scripts/{name}");
        for start in ["./", "bash ", "setsid ./"] {
            assert_hook(
                &format!("{start}{script}\n"),
                &[(&script, "#!/bin/sh\ncargo test\n")],
                &[(&script, SLOW, 1)],
            );
        }
    }
    // A script with no extension, behind a program that the audit does not know.
    assert_hook(
        "setsid ./checks\n",
        &[("checks", "#! /bin/sh\ncargo build\n")],
        &[("checks", SLOW, 1)],
    );
    // A script that starts itself ends the walk.
    assert_hook(
        "./a.sh\n",
        &[("a.sh", "./b.sh\n"), ("b.sh", "./a.sh\ncargo test\n")],
        &[("b.sh", SLOW, 1)],
    );
}

#[test]
fn a_script_of_package_json_is_read() {
    let package = |script: &str| format!("{{\"scripts\": {{\"check\": \"{script}\"}}}}");
    for hook in [
        "pnpm check\n",
        "pnpm run check\n",
        "npm run check --silent\n",
        "yarn check\n",
        "bun run check\n",
    ] {
        assert_hook(
            hook,
            &[("package.json", &package("tsc && cargo test"))],
            &[("package.json", SLOW, 1)],
        );
    }
    assert_hook("pnpm check\n", &[("package.json", &package("tsc"))], &[]);
    for hook in [
        "pnpm --dir web check\n",
        "pnpm --dir=web check\n",
        "pnpm -C web run check\n",
        "npm --prefix web run check\n",
        "yarn --cwd web check\n",
        "cd web && pnpm check\n",
    ] {
        assert_hook(
            hook,
            &[("web/package.json", &package("cargo test"))],
            &[("web/package.json", SLOW, 1)],
        );
    }
    // npm, pnpm and yarn run `precheck` before `check`, and `postcheck` after it.
    for name in ["precheck", "postcheck"] {
        let scripts = format!("{{\"check\": \"tsc\", \"{name}\": \"./slow.sh\"}}");
        assert_hook(
            "pnpm check\n",
            &[
                ("package.json", &format!("{{\"scripts\": {scripts}}}")),
                ("slow.sh", "cargo test\n"),
            ],
            &[("slow.sh", SLOW, 1)],
        );
    }
    // A script of a dependency is not a script of the repository.
    for hook in [
        "./node_modules/x/run.sh\n",
        "cd node_modules/x && ./run.sh\n",
    ] {
        assert_hook(hook, &[("node_modules/x/run.sh", "cargo test\n")], &[]);
    }
}

#[test]
fn a_script_that_is_not_shell_is_not_read_and_never_clean() {
    let script = [("scripts/checks.ts", "run('cargo test');\n")];
    for hook in [
        "./scripts/checks.ts\n",
        "node scripts/checks.ts\n",
        "npx tsx scripts/checks.ts\n",
        "pnpm exec tsx scripts/checks.ts --all\n",
        "node --import tsx scripts/checks.ts\n",
        "bun scripts/checks.ts\n",
        "deno run -A scripts/checks.ts\n",
    ] {
        assert_hook(hook, &script, &[("scripts/checks.ts", NOT_READ, 1)]);
    }
    assert_hook(
        "pnpm check\n",
        &[
            (
                "package.json",
                "{\"scripts\": {\"check\": \"node checks.js\"}}",
            ),
            ("checks.js", ""),
        ],
        &[("checks.js", NOT_READ, 1)],
    );
    assert_hook(
        "./checks\n",
        &[("checks", "#!/usr/bin/env node\n")],
        &[("checks", NOT_READ, 1)],
    );
}

#[test]
fn a_command_that_the_audit_cannot_follow_is_not_read_and_never_clean() {
    for hook in [
        "echo 'an open quote\n",
        "./scripts/gone.sh\n",
        "\"$SCRIPTS/gone.sh\"\n",
        "bash scripts/gone\n",
        "./scripts/gone\n",
        "\"$SCRIPTS/checks\"\n",
        "./scripts/ci-$NAME.sh\n",
        "sh \"$SCRIPT\"\n",
        ". \"$FILE\"\n",
        "bash -x gone\n",
        "node gone\n",
        "nice -n 5 ./scripts/gone\n",
        "uv run scripts/gone.py\n",
        "python3 -m scripts.checks\n",
        "uv run -m scripts.checks\n",
        "uv run gone.py\n",
        "deno run -A gone.ts\n",
        "deno eval 'run()'\n",
        "pnpm --filter web check\n",
        "pnpm -r run check\n",
        "cargo \"$SUBCOMMAND\"\n",
        "cargo hack \"$SUBCOMMAND\"\n",
        "$RUNNER test\n",
        "exec \"${COMMAND[@]}\"\n",
        "${PREFIX}cargo test\n",
        "cargo \"$SUBCOMMAND\" 2>/dev/null\n",
        "cargo() { command cargo \"$@\"; }\n",
        "sh -c \"$1\"\n",
        "eval \"$(fnm env)\"\n",
        "trap \"$HANDLER\" EXIT\n",
        "sh -c \"'$RUNNER' test\"\n",
        "sh -c \"'${RUNNER##*/}' test\"\n",
        "bash -c \"cd web && '$PNPM' check\"\n",
        "bash -c \"cargo '$SUBCOMMAND'\"\n",
        "trap \"'$RUNNER' test\" EXIT\n",
        "eval \"'$RUNNER' test\"\n",
        "bash <<EOF\n'$RUNNER' test\nEOF\n",
        "run() { eval \"$*\"; }\nrun '$RUNNER' test\n",
        "run() { sh -c \"exec '$1' test\"; }\nrun cargo\n",
        "echo 'cargo test' | sh\n",
        "echo 'cargo test' |\n  sh\n",
        "echo 'cargo test' | (sh)\n",
        "case $x in a) echo 'cargo test' | sh ;; esac\n",
        "sh < checks\n",
        "node -e 'run()'\n",
        "node --eval='run()'\n",
        "python3 -c 'run()'\n",
        "perl -pe 's/a/b/' x\n",
        "python3 <<EOF\nrun()\nEOF\n",
        "run() { exec \"$@\"; }\nrun ./scripts/gone\n",
        "function run { ./scripts/gone; }\n",
    ] {
        assert_hook(hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    assert_hook(
        "pnpm check\n",
        &[("package.json", "{")],
        &[("package.json", NOT_READ, 1)],
    );
}

/// A `package.json` with the fast script `check`.
const FAST_PACKAGE: &str = r#"{"scripts": {"check": "tsc"}}"#;

/// A `package.json` with the slow script `check`.
const SLOW_PACKAGE: &str = r#"{"scripts": {"check": "cargo test"}}"#;

/// A fast package at the top and a slow one in `web`, thus the wrong file shows
/// as a wrong result. The two shell scripts differ in the same way.
const TWO_DIRECTORIES: [(&str, &str); 4] = [
    ("package.json", FAST_PACKAGE),
    ("web/package.json", SLOW_PACKAGE),
    ("checks.sh", "cargo fmt --check\n"),
    ("web/checks.sh", "cargo test\n"),
];

#[test]
fn a_package_script_is_read_in_the_directory_of_the_command() {
    for hook in [
        "(cd web && tsc)\npnpm check\n",
        "(cd web && case $1 in (a) ;; esac)\npnpm check\n",
        "cd \"$(git rev-parse --show-toplevel)\" && pnpm check\n",
        "cd web && cd \"$(git rev-parse --show-toplevel)\" && pnpm check\n",
        "cd web && cd \"$(dirname \"$0\")\" && pnpm check\n",
        "cd \"$(dirname -- \"$0\")/..\" && pnpm check\n",
        "cd \"$(git rev-parse --show-toplevel 2>/dev/null)\" && pnpm check\n",
    ] {
        assert_hook(hook, &TWO_DIRECTORIES, &[]);
    }
    assert_hook(
        "(cd web && tsc)\npnpm check\n",
        &SLOW_AT_THE_TOP,
        &[("package.json", SLOW, 1)],
    );
    for hook in [
        "(cd web && pnpm check)\n",
        "cd web\ncase \"$1\" in\n  a|b) ;;\nesac\npnpm check\n",
        "cd web && cd \"$PWD\" && pnpm check\n",
        "cd web && cd \"$(pwd)\" && pnpm check\n",
        "cd -P web && pnpm check\n",
        "pushd web && pnpm check\n",
        "cd \"$(dirname \"$0\")/../web\" && pnpm check\n",
        "cd \"$(git rev-parse --show-toplevel)/web\" && pnpm check\n",
        "sh -c \"cd '$PWD/web' && pnpm check\"\n",
        "sh -c \"cd '$ROOT/web' && pnpm check\"\n",
    ] {
        assert_hook(hook, &TWO_DIRECTORIES, &[("web/package.json", SLOW, 1)]);
    }
    assert_hook(
        "pnpm --dir web exec ./checks.sh\n",
        &TWO_DIRECTORIES,
        &[("web/checks.sh", SLOW, 1)],
    );
}

#[test]
fn a_script_is_read_in_each_directory_that_it_starts_in() {
    let hook = "(cd web && ../run.sh)\n./run.sh\n";
    let packages = [
        ("package.json", SLOW_PACKAGE),
        ("web/package.json", FAST_PACKAGE),
    ];
    let with_script = |script| [packages[0], packages[1], ("run.sh", script)];
    assert_hook(
        hook,
        &with_script("pnpm check\n"),
        &[("package.json", SLOW, 1)],
    );
    // Each directory gives the same command again.
    assert_hook(hook, &with_script("cargo test\n"), &[("run.sh", SLOW, 1)]);
    // A script that starts itself from a different directory ends the walk.
    assert_hook(
        "./a.sh\n",
        &[
            (
                "a.sh",
                "cargo test\ncd \"$(git rev-parse --show-toplevel)/web\" && ../a.sh\n",
            ),
            ("web/package.json", FAST_PACKAGE),
        ],
        &[("a.sh", SLOW, 1)],
    );
}

/// A slow package at the top and a fast one in `web`.
const SLOW_AT_THE_TOP: [(&str, &str); 2] = [
    ("package.json", SLOW_PACKAGE),
    ("web/package.json", FAST_PACKAGE),
];

#[test]
fn a_function_is_read_in_the_directory_of_its_call() {
    // No command calls the function, thus its `cd` does not run.
    assert_hook(
        "in_web() { cd web; }\npnpm check\n",
        &SLOW_AT_THE_TOP,
        &[("package.json", SLOW, 1)],
    );
    for hook in [
        "in_web() { cd web; }\nin_web\npnpm check\n",
        "check() { pnpm check; }\ncd web\ncheck\n",
    ] {
        assert_hook(hook, &TWO_DIRECTORIES, &[("web/package.json", SLOW, 1)]);
    }
    assert_hook(
        "check() { cargo test; }\ncheck\ncd web\ncheck\n",
        &TWO_DIRECTORIES,
        &[(HOOK, SLOW, 1)],
    );
    // The body of a function can call one that has its definition below.
    assert_hook(
        "main() { run ./scripts/gone; }\nrun() { \"$@\"; }\nmain\n",
        &[],
        &[(HOOK, NOT_READ, 1)],
    );
    // The audit does not ask which definition the shell reads.
    assert_hook(
        "if true; then\n  run() { cargo test; }\nelse\n  run() { cargo build; }\nfi\nrun\n",
        &[],
        &[(HOOK, SLOW, 2)],
    );
    // A function that calls itself ends the walk.
    for hook in ["f() { f() { f; }; f; }\nf\n", "f() { cd ..; f; }\nf\n"] {
        assert_hook(hook, &[], &[]);
    }
}

#[test]
fn a_package_manager_runs_the_program_and_not_a_function_with_its_name() {
    let hook = |command: &str| format!("cargo() {{ echo skip; }}\n{command}\n");
    // The shell runs the function, and its arguments are data.
    assert_hook(&hook("cargo test"), &[], &[]);
    for command in ["pnpm exec cargo test", "pnpm cargo test"] {
        assert_hook(&hook(command), &[], &[(HOOK, SLOW, 1)]);
    }
}

#[test]
fn a_cd_that_runs_in_the_shell_of_the_hook_changes_its_directory() {
    let script = ("env.sh", "cd web\n");
    let [top, web, ..] = TWO_DIRECTORIES;
    for hook in [
        "eval \"cd web\"\npnpm check\n",
        "command cd web\npnpm check\n",
        ". ./env.sh\npnpm check\n",
    ] {
        assert_hook(hook, &[top, web, script], &[("web/package.json", SLOW, 1)]);
    }
    // A child process does not change the directory of the hook.
    for hook in ["./env.sh\npnpm check\n", "env cd web\npnpm check\n"] {
        assert_hook(hook, &[top, web, script], &[]);
    }
    // `command git` is the program, and not the function that holds it.
    assert_hook(
        "git() { command git \"$@\"; }\ngit status\npnpm check\n",
        &TWO_DIRECTORIES,
        &[],
    );
}

#[test]
fn a_cd_in_a_branch_makes_the_directory_after_it_unknown() {
    for hook in [
        "if true; then cd web; fi\npnpm check\n",
        "case $x in a) cd web ;; esac\npnpm check\n",
        "for x in a; do cd web; done\npnpm check\n",
    ] {
        assert_hook(hook, &TWO_DIRECTORIES, &[(HOOK, NOT_READ, 1)]);
    }
    // Each branch starts in the directory before the `if`.
    assert_hook(
        "if true; then cd web; pnpm check; else pnpm check; fi\n",
        &SLOW_AT_THE_TOP,
        &[("package.json", SLOW, 1)],
    );
    assert_hook(
        "if true; then (cd web && tsc); fi\npnpm check\n",
        &TWO_DIRECTORIES,
        &[],
    );
}

#[test]
fn the_words_after_a_script_that_runs_its_arguments_are_read() {
    let checks = ("scripts/checks.sh", "cargo test\n");
    for script in ["exec \"$@\"\n", "main() { \"$@\"; }\nmain \"$@\"\n"] {
        let files = [
            ("scripts/with-env.sh", script),
            ("package.json", SLOW_PACKAGE),
            checks,
        ];
        for (hook, expected) in [
            (
                "./scripts/with-env.sh pnpm check\n",
                ("package.json", SLOW, 1),
            ),
            (
                "./scripts/with-env.sh ./scripts/checks.sh\n",
                (checks.0, SLOW, 1),
            ),
            (
                "bash scripts/with-env.sh ./scripts/gone\n",
                (HOOK, NOT_READ, 1),
            ),
        ] {
            assert_hook(hook, &files, &[expected]);
        }
    }
    let package = r#"{"scripts": {"with-env": "dotenv -e .env --"}}"#;
    for hook in [
        "sh -c '\"$@\"' x ./scripts/checks.sh\n",
        "bash -s ./scripts/checks.sh <<'EOF'\nexec \"$@\"\nEOF\n",
        "pnpm with-env ./scripts/checks.sh\n",
    ] {
        assert_hook(
            hook,
            &[("package.json", package), checks],
            &[(checks.0, SLOW, 1)],
        );
    }
    // `shift` removes the first word, thus the audit does not read it.
    assert_hook(
        "retry() { shift; \"$@\"; }\nretry 3 ./scripts/gone\n",
        &[],
        &[(HOOK, NOT_READ, 1)],
    );
    // `shift` removes a label, also one with the name of a program.
    assert_hook(
        "./scripts/step.sh test pnpm check\n",
        &[
            ("scripts/step.sh", "shift\nexec \"$@\"\n"),
            ("package.json", SLOW_PACKAGE),
        ],
        &[("package.json", SLOW, 1)],
    );
    assert_hook(
        "retry() { shift 2; \"$@\"; }\nretry 3 test ./scripts/checks.sh\n",
        &[checks],
        &[(checks.0, SLOW, 1)],
    );
    // A `shift` in a sourced file, or before it, also counts.
    for (function, sourced) in [
        (". ./scripts/step.sh", "shift\n\"$@\"\n"),
        ("shift; . ./scripts/step.sh", "\"$@\"\n"),
        (". ./scripts/step.sh; \"$@\"", "shift\n"),
    ] {
        assert_hook(
            &format!("step() {{ {function}; }}\nstep test ./scripts/checks.sh\n"),
            &[("scripts/step.sh", sourced), checks],
            &[(checks.0, SLOW, 1)],
        );
    }
    // `"$@"` is one word and many arguments, thus `shift` does not remove it.
    for (functions, call) in [
        (
            "step() { shift; \"$@\"; }\nmain() { step \"$@\"; }",
            "main build ./scripts/checks.sh",
        ),
        (
            "step() { shift; \"$@\"; }\nmain() { step label \"$@\"; }",
            "main ./scripts/checks.sh",
        ),
        (
            "step() { shift 2; \"$@\"; }\nmain() { step label \"$@\"; }",
            "main build ./scripts/checks.sh",
        ),
    ] {
        let hook = format!("{functions}\n{call}\n");
        assert_hook(&hook, &[checks], &[(checks.0, SLOW, 1)]);
    }
    // `"$*"` is exactly one word, thus `shift` removes it.
    for (step, call) in [
        ("echo \"== $1\"; shift; \"$@\"", "step \"$*\" \"$@\""),
        ("shift; \"$@\"", "step \"${*}\" \"$@\""),
        ("\"${@:2}\"", "step \"$*\" \"$@\""),
        ("shift 2; \"$@\"", "step 3 \"$*\" \"$@\""),
    ] {
        assert_hook(
            &format!("step() {{ {step}; }}\nrun() {{ {call}; }}\nrun pnpm check\n"),
            &[("package.json", SLOW_PACKAGE)],
            &[("package.json", SLOW, 1)],
        );
    }
    // With no words of its own, a sourced file has the arguments of its caller.
    assert_hook(
        "run() { . ./scripts/run.sh; }\nrun ./scripts/checks.sh\n",
        &[("scripts/run.sh", "\"$@\"\n"), checks],
        &[(checks.0, SLOW, 1)],
    );
    // A function that calls itself can also run the words of that call.
    assert_hook(
        "run() { if test -n \"$CI\"; then \"$@\"; else run ./scripts/checks.sh; fi; }\nrun\n",
        &[checks],
        &[(checks.0, SLOW, 1)],
    );
    // Each definition that a command can call counts.
    for (first, second) in [("\"$@\"", "echo skip"), ("echo skip", "\"$@\"")] {
        assert_hook(
            &format!(
                "if test -n \"$CI\"; then\n  run() {{ {first}; }}\nelse\n  run() {{ {second}; }}\nfi\nrun ./scripts/checks.sh\n"
            ),
            &[checks],
            &[(checks.0, SLOW, 1)],
        );
    }
    // The words that a script puts after its arguments name its own directory.
    let script = "\"$@\" \"$(dirname \"$0\")/checks.sh\"\n";
    assert_hook(
        "./scripts/run.sh bash\n",
        &[("scripts/run.sh", script), checks],
        &[(HOOK, NOT_READ, 1), (checks.0, SLOW, 1)],
    );
    // The words run where the script runs them.
    assert_hook(
        "in_web() { (cd web && \"$@\"); }\nin_web pnpm check\n",
        &TWO_DIRECTORIES,
        &[("web/package.json", SLOW, 1)],
    );
    assert_hook(
        "run() { \"$@\"; }\nrun cd web\npnpm check\n",
        &TWO_DIRECTORIES,
        &[(HOOK, NOT_READ, 1)],
    );
    // A script that a package manager starts can run its own functions.
    let in_web = "in_web() { (cd web && \"$@\"); }";
    let script = format!("{in_web}\n\"$@\"\n");
    let mut files = TWO_DIRECTORIES.to_vec();
    files.push(("scripts/pm.sh", &script));
    for start in [
        "pnpm exec ./scripts/pm.sh",
        "pnpm exec bash scripts/pm.sh",
        "yarn exec ./scripts/pm.sh",
        &format!("pnpm exec sh -c '{in_web}; \"$@\"' x"),
    ] {
        assert_hook(
            &format!("{start} in_web pnpm check\n"),
            &files,
            &[("web/package.json", SLOW, 1)],
        );
    }
}

#[test]
fn each_spelling_of_the_arguments_is_read() {
    // The part starts after the arguments that `shift` removed.
    assert_hook(
        "step() { shift; \"${@:2}\"; }\nstep test eslint cargo test\n",
        &[],
        &[(HOOK, SLOW, 1)],
    );
    // A new shell and `eval` get one text, and not the arguments.
    for (body, call) in [
        ("sh -c \"$*\"", "run cargo test"),
        ("sh -c \"exec \\\"$@\\\"\"", "run cargo test"),
        ("eval \"$@\"", "run \"cargo test\""),
        ("bash <<< \"$*\"", "run cargo test"),
        ("${@:-cargo test}", "run"),
        ("\"${@: -1}\"", "run x ./scripts/gone"),
        ("\"${@:0}\"", "run"),
        ("\"${@:1:1}\" fmt", "run cargo"),
    ] {
        let hook = format!("run() {{ {body}; }}\n{call}\n");
        assert_hook(&hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    // The function and the call each give a part of the command.
    for body in [
        "\"$@\" test",
        "$@ --locked test",
        "\"$@\" --color never test",
        "\"$@\" +nightly test",
        "\"$@\" hack test",
        "setsid \"$@\" test",
    ] {
        let hook = format!("run() {{ {body}; }}\nrun cargo\n");
        assert_hook(&hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    for body in ["\"$@\" check", "\"$@\" run check"] {
        let hook = format!("run() {{ {body}; }}\nrun pnpm\n");
        let files = [("package.json", SLOW_PACKAGE)];
        assert_hook(&hook, &files, &[(HOOK, NOT_READ, 1)]);
    }
    // With no arguments, the variable is the name of a program.
    assert_hook(
        "run() { \"$@\" \"$SUBCOMMAND\"; }\nrun cargo\n",
        &[],
        &[(HOOK, NOT_READ, 2)],
    );
    // The audit does not ask if the other part is data.
    for (body, call) in [
        ("find . -name x -exec \"$@\" {} +", "run cargo fmt"),
        ("\"$@\" .", "run eslint"),
        ("\"$@\" -- \"$@\"", "run cargo fmt"),
    ] {
        let hook = format!("run() {{ {body}; }}\n{call}\n");
        assert_hook(&hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
}

#[test]
fn the_arguments_of_cargo_can_hold_the_separator() {
    let script = [("scripts/checks.sh", "cargo test\n")];
    let xtask = "xtask() { cargo run -q -p xtask \"$@\"; }\n";
    // The call gives the `--`, thus cargo can run the words after it.
    for hook in [
        format!("{xtask}xtask -- ./scripts/checks.sh\n"),
        format!("{xtask}xtask -- bash scripts/checks.sh\n"),
        format!("{xtask}xtask -- test\n"),
        format!("{xtask}main() {{ xtask \"$@\"; }}\nmain -- ./scripts/checks.sh\n"),
        "xtask() { shift; cargo run -p xtask \"$@\"; }\nxtask label -- ./scripts/checks.sh\n"
            .to_owned(),
        "xtask() { cargo run $@; }\nxtask \"-- cargo test\"\n".to_owned(),
        "xtask() { test \"$1\" = -q && shift; cargo run \"$@\"; }\nxtask -- ./scripts/checks.sh\n"
            .to_owned(),
    ] {
        assert_hook(&hook, &script, &[(HOOK, NOT_READ, 1)]);
    }
    // The function reads the words after its own `--`.
    assert_hook(
        "xtask() { cargo run \"$@\" --quiet -- ./scripts/checks.sh; }\nxtask -p xtask\n",
        &script,
        &[("scripts/checks.sh", SLOW, 1)],
    );
    assert_hook(
        "xtask() { cargo run \"$@\" -- cargo test; }\nxtask -- -q\n",
        &[],
        &[(HOOK, SLOW, 1), (HOOK, NOT_READ, 1)],
    );
    for hook in [
        // A `shift` removes the `--`.
        "xtask() { shift; cargo run \"$@\"; }\nxtask -- -q\n".to_owned(),
        // A word before the `--` can be the name of a crate.
        format!("{xtask}xtask ./scripts/checks.sh\n"),
        "lint() { cargo clippy -p \"$@\"; }\nlint node\n".to_owned(),
        // With no `--`, cargo runs none of the words.
        "lint() { cargo clippy $@; }\nlint --features \"a b\"\n".to_owned(),
        "lint() { test \"$1\" = -q && shift; cargo clippy \"$@\"; }\nlint --all-targets\n"
            .to_owned(),
    ] {
        assert_hook(&hook, &script, &[]);
    }
}

#[test]
fn a_command_with_the_arguments_counts_one_time() {
    for hook in [
        "run() { \"$@\"; }\nrun cargo test\n",
        // The call of the function in its own body is not one more use.
        "retry() { \"$@\" || retry \"$@\"; }\nretry cargo test\n",
        "retry() { n=$1; shift; \"$@\" || retry 2 \"$@\"; }\nretry 3 cargo test\n",
        // A call from a second function is not one more use.
        "a() { \"$@\" || b \"$@\"; }\nb() { a \"$@\"; }\na cargo test\n",
        "a() { \"$@\" || b \"$@\"; }\nb() { a \"$@\"; }\nb cargo test\n",
    ] {
        assert_hook(hook, &[], &[(HOOK, SLOW, 1)]);
    }
    // The words run only in `web`, where the script is fast.
    assert_hook(
        "in_web() { (cd web && \"$@\") || in_web \"$@\"; }\nin_web pnpm check\n",
        &SLOW_AT_THE_TOP,
        &[],
    );
}

#[test]
fn sources_that_call_each_other_are_read_again() {
    let slow = [(HOOK, SLOW, 1)];
    for hook in [
        "a() { \"$@\" || b \"$@\"; }\nb() { a \"$@\"; }\na cargo fmt\nb cargo test\n",
        "retry() { \"$@\" || again \"$@\"; }\nagain() { sleep 1; retry \"$@\"; }\n\
         retry cargo fmt\nagain cargo test\n",
        // `d` uses the outcome of `c` again in the middle of the read of `a`.
        "a() { \"$@\" || c \"$@\" || d \"$@\"; }\nc() { a \"$@\"; }\nd() { c \"$@\"; }\n\
         a cargo fmt\nd cargo test\n",
        // `c` depends on `b`, and `b` then depends on `a`.
        "a() { b echo; d echo; \"$@\"; }\nb() { \"$@\"; c \"$@\"; a \"$@\"; }\nc() { b \"$@\"; }\n\
         d() { c \"$@\"; }\na cargo fmt\nd cargo test\n",
        // `b` depends on `a` through `c`.
        "a() { \"$@\"; b \"$@\"; }\nb() { c \"$@\"; }\nc() { a \"$@\"; }\n\
         a cargo fmt\nb cargo test\n",
        // The call of `c`, which depends on no open read, comes after that of `a`.
        "a() { \"$@\"; b \"$@\"; }\nb() { a \"$@\"; c; }\nc() { cargo fmt; }\n\
         a cargo fmt\nb cargo test\n",
        // The second read of `b` replaces the first one.
        "a() { \"$@\"; b \"$@\"; }\nb() { cargo test; a \"$@\"; }\na cargo fmt\nb cargo fmt\n",
        // The two that call each other are in the middle of the read of `a`.
        "a() { b echo; c \"$@\"; }\nb() { \"$@\"; c \"$@\"; }\nc() { b \"$@\"; }\na cargo test\n",
        "a() { a echo; b echo; c \"$@\"; }\nb() { \"$@\"; c \"$@\"; }\nc() { b \"$@\"; }\n\
         a cargo test\n",
    ] {
        assert_hook(hook, &[], &slow);
    }
    let scripts = [
        ("scripts/a.sh", "\"$@\" || ./scripts/b.sh \"$@\"\n"),
        ("scripts/b.sh", "./scripts/a.sh \"$@\"\n"),
    ];
    assert_hook(
        "./scripts/a.sh cargo fmt\n./scripts/b.sh cargo test\n",
        &scripts,
        &slow,
    );
    // The words run only in `web`.
    let in_web = "a() { (cd web && \"$@\") || b \"$@\"; }\nb() { a \"$@\"; }\n\
                  a cargo fmt\nb pnpm check\n";
    assert_hook(in_web, &TWO_DIRECTORIES, &[("web/package.json", SLOW, 1)]);
    assert_hook(in_web, &SLOW_AT_THE_TOP, &[]);
    // Each function calls each other one. A read for each path through the
    // calls does not end.
    let functions = 1..=30;
    let all_call_all: String = functions
        .clone()
        .map(|function| {
            let own = if function == 1 { "\"$@\"; " } else { "" };
            let calls: String = functions
                .clone()
                .filter(|other| *other != function)
                .map(|other| format!("f{other} \"$@\"; "))
                .collect();
            format!("f{function}() {{ {own}{calls}}}\n")
        })
        .collect();
    let hook = format!("{all_call_all}f1 cargo fmt\nf30 cargo test\n");
    assert_hook(&hook, &[], &slow);
}

#[test]
fn a_command_in_two_parts_is_not_read_and_never_clean() {
    let script = [("scripts/run.sh", "\"$@\" cargo test\n")];
    // The function reads its own part, and the call refuses the other part.
    for hook in [
        "run() { \"$@\" cargo test; }\nrun nice\n",
        "run() { setsid \"$@\" cargo test; }\nrun nice\n",
    ] {
        assert_hook(hook, &[], &[(HOOK, SLOW, 1), (HOOK, NOT_READ, 1)]);
    }
    assert_hook(
        "run() { . ./scripts/run.sh; }\nrun nice\n",
        &script,
        &[(HOOK, NOT_READ, 1), (script[0].0, SLOW, 1)],
    );
    // The function gives a part of the command in the call of itself.
    assert_hook(
        "run() { if test -n \"$CI\"; then \"$@\"; else run pnpm \"$@\"; fi; }\nrun check\n",
        &[("package.json", SLOW_PACKAGE)],
        &[(HOOK, NOT_READ, 1)],
    );
    // With no call, or with no words in it, the function has no arguments.
    for hook in [
        "run() { \"$@\" cargo test; }\n",
        "run() { \"$@\" cargo test; }\nrun\n",
        "run() { setsid \"$@\" cargo test; }\nrun\n",
        "\"$@\" cargo test\n",
    ] {
        assert_hook(hook, &[], &[(HOOK, SLOW, 1)]);
    }
    assert_hook(
        "run() { (cd web && \"$@\" checks); }\nchecks() { pnpm check; }\nrun\n",
        &TWO_DIRECTORIES,
        &[("web/package.json", SLOW, 1)],
    );
    for (hook, count) in [
        // With no arguments, the variable is the name of a program.
        (
            "each() { for f in $FILES; do \"$@\" \"$f\"; done; }\neach shellcheck\n",
            2,
        ),
        ("lint() { nice \"$@\" lint; }\nlint -n 5\n", 1),
        // The code after `-m` is not shell.
        (
            "run() { uv run \"$@\" -m scripts.checks; }\nrun --quiet\n",
            2,
        ),
        (
            "run() { nohup --x ./scripts/gone \"$@\"; }\nrun cargo fmt\n",
            1,
        ),
    ] {
        assert_hook(hook, &[], &[(HOOK, NOT_READ, count)]);
    }
}

#[test]
fn a_command_that_calls_its_function_again_ends_the_audit() {
    let files = [
        ("package.json", FAST_PACKAGE),
        ("web/package.json", FAST_PACKAGE),
        ("again.sh", "\"$@\" ./again.sh\n"),
    ];
    // The audit does not ask if the words of the call can run a function.
    for (hook, expected) in [
        ("lint() { \"$@\" lint; }\nlint pnpm\n", Some(1)),
        ("tsc() { \"$@\" tsc --noEmit; }\ntsc pnpm\n", Some(1)),
        ("lint() { \"$@\" lint; }\nlint pnpm exec\n", Some(1)),
        ("lint() { \"$@\" lint; }\nlint \"$PM\"\n", Some(1)),
        (
            "build() { \"$@\" build; }\nbuild \"${CARGO:-cargo}\"\n",
            Some(1),
        ),
        // The text of a new shell can have a function of its own.
        (
            "pnpm exec sh -c 'run() { \"$@\"; }; run $RUNNER test'\n",
            Some(1),
        ),
        ("run() { \"$@\" run; }\nrun run\n", Some(1)),
        ("run() { \"$@\" run; }\nrun eval\n", Some(1)),
        // With no words, these calls do not end, but they run nothing.
        ("run() { \"$@\" run; }\nrun\n", None),
        ("./again.sh\n", None),
        ("run() { (cd web && \"$@\" run); \"$@\" run; }\nrun\n", None),
    ] {
        let expected: Vec<_> = expected
            .map(|count| (HOOK, NOT_READ, count))
            .into_iter()
            .collect();
        assert_hook(hook, &files, &expected);
    }
    // Calls in the words of a call end.
    assert_hook(
        "run() { \"$@\"; }\nrun run run cargo test\n",
        &[],
        &[(HOOK, SLOW, 1)],
    );
    // A function with one line for each package of a repository.
    let packages: Vec<_> = (1..=20).map(|n| format!("d{n}/package.json")).collect();
    let files: Vec<_> = packages
        .iter()
        .map(|package| (package.as_str(), FAST_PACKAGE))
        .collect();
    let lines: String = (1..=20)
        .map(|n| format!("  (cd d{n} && \"$@\" lint)\n"))
        .collect();
    assert_hook(
        &format!("lint() {{\n{lines}}}\nlint $PM\n"),
        &files,
        &[(HOOK, NOT_READ, 1)],
    );
}

#[test]
fn an_input_of_the_function_is_a_part_of_its_command() {
    let sourced = [("scripts/run.sh", "\"$@\"\n")];
    for (function, call, rule) in [
        ("run() { \"$@\" <<< \"cargo test\"; }", "run bash", NOT_READ),
        (
            "run() { setsid \"$@\" <<< \"cargo test\"; }",
            "run bash",
            NOT_READ,
        ),
        (
            "run() {\n\"$@\" <<EOF\ncargo test\nEOF\n}",
            "run bash",
            NOT_READ,
        ),
        (
            "run() { echo \"cargo test\" | \"$@\"; }",
            "run bash",
            NOT_READ,
        ),
        (
            "run() { . ./scripts/run.sh <<< \"cargo test\"; }",
            "run bash",
            NOT_READ,
        ),
        // With no input in the function, the command has the input of the call.
        ("run() { \"$@\"; }", "run bash <<< \"cargo test\"", SLOW),
    ] {
        let hook = format!("{function}\n{call}\n");
        assert_hook(&hook, &sourced, &[(HOOK, rule, 1)]);
    }
}

#[test]
fn eval_reads_the_arguments_of_its_function() {
    // `eval` and `trap` run their text in the shell of the function.
    for body in [
        "eval \"mytool $@\"",
        "eval \"sudo -E $@\"",
        "trap \"mytool $@\" EXIT",
        "eval \"$*\"",
    ] {
        let hook = format!("run() {{ {body}; }}\nrun cargo test\n");
        assert_hook(&hook, &[], &[(HOOK, SLOW, 1)]);
    }
    // The shell splits such a word, or reads it as shell text.
    for hook in [
        "run() { $@; }\nrun \"cargo test\"\n",
        "run() { setsid $@; }\nrun \"cargo test\"\n",
        "run() { eval \"$*\"; }\nrun \"cd web && cargo test\"\n",
        "step() { $@; }\nmain() { step \"$@\"; }\nmain \"cargo test\"\n",
        "run() { eval \"$*\"; }\nrun echo ';' cargo test\n",
        "run() { eval \"$@\"; }\nrun 'true;cargo' test\n",
    ] {
        assert_hook(hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    // The space can come before an expansion.
    assert_hook(
        "run() { $@; }\nrun \"cargo test $PWD/scripts/fast.sh\"\n",
        &[("scripts/fast.sh", "cargo fmt\n")],
        &[(HOOK, NOT_READ, 1)],
    );
    for (body, call) in [
        ("eval \"$*\"", "run cargo fmt"),
        ("sh -c \"echo $*\"", "run cargo test"),
        ("eval \"echo $@\"", "run cargo test"),
    ] {
        assert_hook(&format!("run() {{ {body}; }}\n{call}\n"), &[], &[]);
    }
}

#[test]
fn the_words_after_a_shift_that_can_run_or_not_are_not_read() {
    let in_branch = "run() { if test \"$1\" = -q; then shift; fi; \"$@\"; }";
    for function in [
        in_branch,
        "run() { test \"$1\" = -q && shift; \"$@\"; }",
        "run() { while test \"$1\" = -q; do shift; done; \"$@\"; }",
        "run() { shift \"$n\"; \"$@\"; }",
        "run() { [ $# -gt 2 ] && shift; setsid \"$@\"; }",
    ] {
        let hook = format!("{function}\nrun cargo fmt\n");
        assert_hook(&hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    // Nobody knows how many arguments such a word is.
    for word in ["\"${CMD[@]}\"", "$CMD"] {
        let hook = format!("step() {{ shift; \"$@\"; }}\nstep {word}\n");
        assert_hook(&hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    // `"$@"` inside a longer word is also many words.
    for label in ["\"== $@\"", "\"${@:1:1}\""] {
        let hook =
            format!("step() {{ shift; \"$@\"; }}\nrun() {{ step {label}; }}\nrun cargo fmt\n");
        assert_hook(&hook, &[], &[(HOOK, NOT_READ, 1)]);
    }
    // A word in quotes is one argument.
    for label in ["\"$label\"", "'costs $5'"] {
        let hook = format!("step() {{ shift; \"$@\"; }}\nstep {label} cargo fmt\n");
        assert_hook(&hook, &[], &[]);
    }
    // The caller gets the unknown number, and it has no words.
    assert_hook(
        &format!("{in_branch}\nmain() {{ run \"$@\"; }}\nmain\n"),
        &[],
        &[],
    );
    // With no words, there is nothing to read.
    assert_hook(&format!("{in_branch}\nrun\n"), &[], &[]);
    // Inside the chain and the subshell, the `shift` is known.
    for function in [
        "step() { label=$1 && shift && \"$@\"; }",
        "step() { (shift; \"$@\"); }",
    ] {
        assert_hook(
            &format!("{function}\nstep fmt/clippy cargo fmt\n"),
            &[],
            &[],
        );
    }
}

#[test]
fn the_words_after_a_script_that_does_not_run_them_are_data() {
    let package = r#"{"scripts": {"lint": "eslint"}}"#;
    let to_unknown = "mytool \"$@\"\n";
    for (hook, script) in [
        ("./scripts/lint.sh \"$file\" src/gone/x\n", to_unknown),
        ("./scripts/lint.sh scripts/slow.sh\n", "eslint \"$@\"\n"),
        ("sh -c 'mytool \"$@\"' _ \"$file\"\n", ""),
        ("lint() { mytool \"$@\"; }\nlint \"$file\"\n", ""),
        (
            "retry() { \"$@\" || retry \"$@\"; }\nretry pnpm lint\npnpm lint\n",
            "",
        ),
        (
            "walk() { for f in \"$1\"/*; do walk \"$f\"; done; }\nwalk src\n",
            "",
        ),
        ("pnpm lint scripts/slow.sh\n", ""),
    ] {
        let files = [
            ("package.json", package),
            ("scripts/lint.sh", script),
            ("scripts/slow.sh", "cargo test\n"),
        ];
        assert_hook(hook, &files, &[]);
    }
}

#[test]
fn a_command_that_selects_a_different_package_is_not_read_and_never_clean() {
    for hook in [
        "yarn workspace web check\n",
        "yarn workspaces run check\n",
        "npm run check -w web\n",
        "npm run check --workspace=web\n",
        "npm run check --prefix web\n",
        "npm run check --prefix=\"$d\"\n",
        "npm run gone --prefix web\n",
        "npm -w web run check\n",
        "pnpm check --filter web\n",
    ] {
        assert_hook(hook, &TWO_DIRECTORIES, &[(HOOK, NOT_READ, 1)]);
    }
}

#[test]
fn a_package_manager_names_its_script_after_its_options() {
    assert_hook(
        "pnpm --reporter silent check\n",
        &[("package.json", SLOW_PACKAGE)],
        &[("package.json", SLOW, 1)],
    );
    assert_hook(
        "cd web && pnpm -w check\n",
        &SLOW_AT_THE_TOP,
        &[("package.json", SLOW, 1)],
    );
    assert_hook(
        "pnpm -C web exec ./checks.sh\n",
        &TWO_DIRECTORIES,
        &[("web/checks.sh", SLOW, 1)],
    );
}

#[test]
fn the_arguments_name_the_script_of_a_package_manager() {
    for (function, call) in [
        ("run() { pnpm --dir \"$@\"; }", "run web check"),
        ("run() { pnpm --dir \"$@\" exec tsc; }", "run web check"),
        ("run() { nice pnpm \"$@\"; }", "run -C web check"),
        (
            "run() { cd web; pnpm --reporter silent \"$@\"; }",
            "run check",
        ),
        ("run() { yarn workspace \"$@\"; }", "run web check"),
        ("run() { pnpm \"$@\"; }", "run check"),
        ("run() { pnpm exec \"$@\" run; }", "run -s"),
    ] {
        let hook = format!("{function}\n{call}\n");
        assert_hook(&hook, &TWO_DIRECTORIES, &[(HOOK, NOT_READ, 1)]);
    }
    // The function names the program, thus the arguments are data.
    for (function, call) in [
        ("run() { pnpm eslint \"$@\"; }", "run web"),
        (
            "run() { test \"$1\" = -q && shift; pnpm eslint \"$@\"; }",
            "run src",
        ),
    ] {
        assert_hook(&format!("{function}\n{call}\n"), &TWO_DIRECTORIES, &[]);
    }
    // With no arguments, the word after them is the script.
    assert_hook(
        "run() { cd web; pnpm \"$@\" check; }\nrun\n",
        &TWO_DIRECTORIES,
        &[("web/package.json", SLOW, 1)],
    );
}

#[test]
fn each_command_that_runs_the_script_test_is_read() {
    let package = r#"{"scripts": {"t": "tsc", "test": "cargo test"}}"#;
    let files = [("package.json", package)];
    for hook in [
        "npm t\n",
        "npm tst\n",
        "npm it\n",
        "npm install-test\n",
        "npm cit\n",
        "npm sit\n",
        "npm clean-install-test\n",
        "npm install-ci-test\n",
        "pnpm t\n",
        "pnpm --reporter silent t\n",
    ] {
        assert_hook(hook, &files, &[("package.json", SLOW, 1)]);
    }
    // After `run`, the word is the name of a script. Yarn has no short name.
    for hook in ["npm run t\n", "pnpm run t\n", "yarn t\n"] {
        assert_hook(hook, &files, &[]);
    }
}

#[test]
fn a_program_of_a_dependency_is_read_with_its_arguments() {
    let files = [
        ("package.json", FAST_PACKAGE),
        ("scripts/checks.ts", "run('cargo test');\n"),
    ];
    assert_hook(
        "pnpm tsx scripts/checks.ts\n",
        &files,
        &[("scripts/checks.ts", NOT_READ, 1)],
    );
    for hook in [
        "pnpm tsc --noEmit\n",
        "pnpm vitest run -w\n",
        "npm run check -- -w web\n",
        "yarn eslint .\n",
    ] {
        assert_hook(hook, &files, &[]);
    }
}

#[test]
fn a_command_in_an_unknown_directory_is_not_read_and_never_clean() {
    for hook in [
        "d=web\ncd \"$d\" && pnpm check\n",
        "pnpm --dir \"$d\" run check\n",
        "pnpm --dir \"$d\" exec ./checks.sh\n",
        "cd web && cd - && pnpm check\n",
        "cd && pnpm check\n",
        "pushd web && popd && pnpm check\n",
        "cd gone && pnpm check\n",
        "cd \"$d\" && ./checks.sh\n",
        "cd \"$(cd \"$(dirname \"$0\")/../web\" && pwd)\" && pnpm check\n",
        "cd \"$(cd \"$(git rev-parse --show-toplevel)/web\" && pwd)\" && pnpm check\n",
        "cd \"$d/\" && pnpm check\n",
        "cd \"$d/..\" && pnpm check\n",
    ] {
        assert_hook(hook, &TWO_DIRECTORIES, &[(HOOK, NOT_READ, 1)]);
    }
}

#[test]
fn a_detail_holds_no_line_break() {
    // A lone backquote does not parse, and the parser text holds the whole body.
    let hook = "cat <<EOF\nfirst line\na lone ` mark\nEOF\n";
    let run = with_hook(hook, &[]).audit();
    assert_eq!(
        run.findings(),
        [(HOOK.to_owned(), NOT_READ.to_owned(), 1)],
        "{}",
        run.stdout
    );
    let document = run.json();
    let detail = document["repositories"][0]["findings"][0]["detail"]
        .as_str()
        .expect("a detail");
    assert!(!detail.contains('\n'), "{detail:?}");
}

#[cfg(unix)]
#[test]
fn a_hook_that_the_audit_cannot_open_is_not_read_and_never_clean() {
    let fixture = with_hook("cargo fmt --check\n", &[]);
    let hook = fixture.root.join(REPOSITORY).join(HOOK);
    fs::remove_file(&hook).expect("the hook is removed");
    std::os::unix::fs::symlink("gone", &hook).expect("the link is made");
    fixture.assert_finding("a link to no file", (HOOK, NOT_READ, 1));
}

/// One entry of the file of accepted findings.
fn entry(repository: &str, package: &str, finding: &str) -> String {
    format!(
        "[[allow]]\nrepository = \"{repository}\"\npackage = \"{package}\"\n\
         finding = \"{finding}\"\nreason = \"a fixture\"\n\n"
    )
}

/// The baseline with two test targets in the package `a`.
fn two_test_targets() -> Fixture {
    Fixture::clean()
        .write("repo/a/tests/one.rs", "")
        .write("repo/a/tests/two.rs", "")
}

/// Runs the audit of `repo` with the accepted findings `allow`.
fn audit_with(fixture: Fixture, allow: &str) -> Run {
    fixture.write("allow.toml", allow).run(&[
        "audit",
        "--json",
        "--allow",
        "allow.toml",
        REPOSITORY,
    ])
}

#[test]
fn an_entry_hides_its_finding_and_no_other_one() {
    let run = audit_with(two_test_targets(), &entry("repo", "a", "test-targets"));
    assert_eq!(run.findings(), [], "{}", run.stdout);
    assert_eq!(run.json()["repositories"][0]["accepted"], 1);
    assert_eq!(run.code, Some(0), "{}", run.stdout);

    let more = two_test_targets().write("repo/a/build.rs", "fn main() {}\n");
    let run = audit_with(more, &entry("repo", "a", "test-targets"));
    assert_eq!(run.findings(), [("a".into(), "build-script".into(), 1)]);
    assert_eq!(run.code, Some(1), "{}", run.stdout);
}

#[test]
fn an_entry_names_its_repository_by_the_origin() {
    let fixture = two_test_targets()
        .git(REPOSITORY, &["init", "--quiet"])
        .git(
            REPOSITORY,
            &["remote", "add", "origin", "https://github.com/octo/crab"],
        );
    let run = audit_with(fixture, &entry("octo/crab", "a", "test-targets"));
    assert_eq!(run.findings(), [], "{}", run.stdout);
    assert_eq!(run.code, Some(0), "{}", run.stdout);
}

#[test]
fn an_entry_that_matches_no_finding_is_a_finding() {
    for (package, finding) in [("a", "many-bins"), ("gone", "test-targets")] {
        let run = audit_with(Fixture::clean(), &entry("repo", package, finding));
        assert_eq!(
            run.findings(),
            [(package.into(), "stale-allow".into(), 1)],
            "{}",
            run.stdout
        );
        assert_eq!(run.code, Some(1), "{}", run.stdout);
    }
}

#[test]
fn an_entry_of_a_repository_that_the_run_did_not_audit_is_a_note() {
    let allow = entry("octo/other", "x", "many-bins");
    let run = audit_with(Fixture::clean(), &allow);
    assert_eq!(run.findings(), [], "{}", run.stdout);
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    let notes = run.lines_of("notes");
    for part in ["octo/other", "x", "many-bins"] {
        assert!(notes.contains(part), "{part}: {notes}");
    }

    let run = Fixture::clean().write("allow.toml", &allow).run(&[
        "audit",
        "--allow",
        "allow.toml",
        REPOSITORY,
    ]);
    assert_eq!(run.code, Some(0), "{}", run.stdout);
    assert!(run.stderr.contains("octo/other"), "{}", run.stderr);
}

#[test]
fn an_entry_of_a_repository_that_the_run_read_in_part_is_a_note() {
    // The entry can be correct for the part that the run did not read.
    let fixture = Fixture::clean()
        .git(REPOSITORY, &["init", "--quiet"])
        .write("repo/tools/Cargo.toml", ROOT_MANIFEST)
        .write("repo/tools/a/Cargo.toml", PACKAGE)
        .write("repo/tools/a/src/lib.rs", "")
        .write("allow.toml", &entry("repo", "b", "many-bins"));
    let run = fixture.run(&["audit", "--json", "--allow", "allow.toml", "repo/tools"]);
    assert_eq!(run.findings(), [], "{}", run.stdout);
    assert!(
        run.lines_of("notes").contains("many-bins"),
        "{}",
        run.stdout
    );

    let run = fixture.write("repo/Cargo.toml", "[").run(&[
        "audit",
        "--json",
        "--allow",
        "allow.toml",
        REPOSITORY,
    ]);
    assert_eq!(run.findings(), [], "{}", run.stdout);
    assert!(
        run.lines_of("notes").contains("many-bins"),
        "{}",
        run.stdout
    );
    assert_eq!(run.code, Some(2), "{}", run.stdout);
}

#[test]
fn a_file_of_accepted_findings_that_is_not_correct_is_a_usage_error() {
    let correct = entry("repo", "a", "test-targets");
    for (case, allow) in [
        ("not TOML", "[[allow]".to_owned()),
        ("an unknown finding", entry("repo", "a", "test-target")),
        (
            "a stale entry cannot be accepted",
            entry("repo", "a", "stale-allow"),
        ),
        ("no reason", correct.replace("reason = \"a fixture\"\n", "")),
        ("an empty reason", correct.replace("a fixture", " ")),
        (
            "an unknown key",
            correct.replace("reason", "note = \"\"\nreason"),
        ),
        (
            "an unknown table",
            correct.replace("[[allow]]", "[[allowed]]"),
        ),
        (
            "two entries for one finding",
            format!("{correct}{}", correct.replace("a fixture", "a copy")),
        ),
    ] {
        let run = audit_with(two_test_targets(), &allow);
        assert_eq!(run.code, Some(2), "{case}: {}", run.stdout);
        assert_eq!(run.stdout, "", "{case}");
        assert!(run.stderr.contains("allow.toml"), "{case}: {}", run.stderr);
    }
    let run = Fixture::clean().run(&["audit", "--allow", "gone.toml", REPOSITORY]);
    assert_eq!(run.code, Some(2), "{}", run.stdout);
    assert!(run.stderr.contains("gone.toml"), "{}", run.stderr);
}

/// A directory with no permission. The drop gives the permission back, thus the
/// temporary tree can go also after a failed assertion.
#[cfg(unix)]
struct Locked(PathBuf);

#[cfg(unix)]
impl Locked {
    fn new(path: PathBuf) -> Self {
        fs::create_dir(&path).expect("the directory is created");
        set_mode(&path, 0o000);
        Self(path)
    }
}

#[cfg(unix)]
impl Drop for Locked {
    fn drop(&mut self) {
        set_mode(&self.0, 0o755);
    }
}

#[cfg(unix)]
fn set_mode(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("the mode is set");
}

/// A tree with a directory `u` above the repository `u/repo`, which obeys each
/// rule and holds a directory that the walk cannot read.
#[cfg(unix)]
fn repository_with_a_locked_directory() -> (Fixture, Locked) {
    let fixture = Fixture::empty()
        .write("u/repo/Cargo.toml", ROOT_MANIFEST)
        .write("u/repo/a/Cargo.toml", PACKAGE)
        .write("u/repo/a/src/lib.rs", "")
        .git("u/repo", &["init", "--quiet"]);
    let locked = Locked::new(fixture.root.join("u/repo/locked"));
    (fixture, locked)
}

#[cfg(unix)]
#[test]
fn a_repository_with_a_directory_that_the_walk_cannot_read_is_not_complete() {
    let (fixture, _locked) = repository_with_a_locked_directory();

    let run = fixture.run(&["audit", "u"]);
    assert!(run.stdout.contains("not complete"), "{}", run.stdout);
    assert!(!run.stdout.contains("clean"), "{}", run.stdout);
    assert_eq!(run.code, Some(2), "{}", run.stderr);

    let run = fixture.run(&["audit", "--json", "u"]);
    assert_eq!(
        run.json()["repositories"][0]["complete"],
        false,
        "{}",
        run.stdout
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
}

#[cfg(unix)]
#[test]
fn an_entry_of_a_repository_with_a_directory_that_the_walk_cannot_read_is_a_note() {
    let (fixture, _locked) = repository_with_a_locked_directory();
    let fixture = fixture.write("allow.toml", &entry("repo", "b", "many-bins"));

    let run = fixture.run(&["audit", "--allow", "allow.toml", "u"]);
    assert!(!run.stdout.contains("stale-allow"), "{}", run.stdout);
    assert!(
        run.stderr
            .lines()
            .any(|line| line.starts_with("note: ") && line.contains("many-bins")),
        "{}",
        run.stderr
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
}

#[test]
fn a_member_in_a_nested_repository_that_cannot_be_read_makes_the_audit_not_complete() {
    let fixture = Fixture::clean()
        .write(
            "repo/Cargo.toml",
            &ROOT_MANIFEST.replace("[\"a\"]", "[\"a\", \"vendor/tool\"]"),
        )
        .write(
            "repo/vendor/tool/Cargo.toml",
            &PACKAGE.replace("\"a\"", "\"tool\""),
        )
        .write("repo/vendor/tool/src/main.rs", "mod gone;\nfn main() {}\n")
        .git(REPOSITORY, &["init", "--quiet"])
        .git("repo/vendor/tool", &["init", "--quiet"])
        .write("allow.toml", &entry("repo", "tool", "bin-harness"));

    let run = fixture.run(&["audit", "--allow", "allow.toml", REPOSITORY]);
    assert!(run.stdout.contains("not complete"), "{}", run.stdout);
    assert!(!run.stdout.contains("clean"), "{}", run.stdout);
    // The entry can be correct for the binary that the audit did not read.
    assert!(!run.stdout.contains("stale-allow"), "{}", run.stdout);
    assert_eq!(run.code, Some(2), "{}", run.stderr);
}

#[test]
fn a_remote_that_cannot_be_read_does_not_touch_a_repository_below() {
    let fixture = Fixture::empty()
        .write("outer/Cargo.toml", ROOT_MANIFEST)
        .write("outer/a/Cargo.toml", PACKAGE)
        .write("outer/a/src/lib.rs", "")
        .write("outer/inner/Cargo.toml", ROOT_MANIFEST)
        .write("outer/inner/a/Cargo.toml", PACKAGE)
        .write("outer/inner/a/src/lib.rs", "")
        .git("outer", &["init", "--quiet"])
        .git("outer/inner", &["init", "--quiet"])
        // Git refuses a configuration that does not parse.
        .write("outer/.git/config", "[");

    let run = fixture.run(&["audit", "--json", "outer"]);
    let document = run.json();
    let complete: Vec<_> = document["repositories"]
        .as_array()
        .expect("an array")
        .iter()
        .map(|repository| (repository["repository"].as_str(), &repository["complete"]))
        .collect();
    assert_eq!(
        complete,
        [
            (Some("outer"), &Value::Bool(false)),
            (Some("inner"), &Value::Bool(true))
        ],
        "{}",
        run.stdout
    );
    assert_eq!(run.code, Some(2), "{}", run.stderr);
}
