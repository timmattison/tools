//! Guard tests for `repo_guards::git_env_sweep::audit`.
//!
//! Every test builds a real workspace on disk and feeds it to the real
//! `audit()` — member enumeration, the source walk, and the matcher together,
//! rather than a string predicate in isolation.
//!
//! The fixtures are organised by *syntactic form*, not by the one spelling that
//! prompted the guard. A named removal can arrive as a bare literal, behind a
//! reference, inside a macro body, inside a macro definition, or out of a macro
//! that builds the name, and each of those is a separate way for a matcher to
//! go quiet. The negative half matters as much: a comment, a doc comment, and a
//! string that merely *spells* the call are all prose, and a guard that reads
//! prose as code gets deleted by whoever it blocks first.
//!
//! One form is a defect this matcher does not see: a list of names held in a
//! `const` and applied in a loop, which hands the call a binding rather than a
//! literal. That gap is pinned below, with the rest of the fixtures, and the
//! module doc of `repo_guards::git_env_sweep` states why the guard keeps it.
//!
//! Parallel safety: this workspace's tests share `./target` with the pre-commit
//! hook's own `cargo test`, so two copies of any test here can run at the same
//! moment. Every fixture lives in its own `tempfile::TempDir`, whose name the
//! OS makes unique. Nothing is keyed on a fixed path under the temp dir, the
//! repo, or the home dir.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use repo_guards::git_env_sweep::{self, GitEnvSweepError};
use tempfile::TempDir;

/// Build a workspace on disk holding one member crate, whose `src/lib.rs` is
/// `source`.
fn workspace(source: &str) -> TempDir {
    workspace_at("src/one/src/lib.rs", source)
}

/// Build a workspace on disk holding one member crate, with `source` written to
/// `relative` — a path from the workspace root, so a test can place a file
/// exactly where an exemption names it.
fn workspace_at(relative: &str, source: &str) -> TempDir {
    let dir = TempDir::new().expect("a temp dir");
    let root = dir.path();

    write(root, "Cargo.toml", "[workspace]\nmembers = [\"src/*\"]\n");

    let member = Path::new(relative)
        .parent()
        .and_then(Path::parent)
        .expect("a path of the shape src/<crate>/src/<file>.rs");
    write(
        &root.join(member),
        "Cargo.toml",
        "[package]\nname = \"one\"\nedition = \"2021\"\n",
    );
    write(root, relative, source);

    dir
}

/// Write `contents` to `dir/relative`, creating the parent directories.
fn write(dir: &Path, relative: &str, contents: &str) {
    let path = dir.join(relative);
    let parent = path.parent().expect("a path with a parent");
    fs::create_dir_all(parent)
        .unwrap_or_else(|e| panic!("cannot create {}: {e}", parent.display()));
    fs::write(&path, contents).unwrap_or_else(|e| panic!("cannot write {}: {e}", path.display()));
}

/// The verdict for a one-crate workspace whose only source file is `source`.
fn verdict(source: &str) -> git_env_sweep::Report {
    let ws = workspace(source);
    git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict")
}

/// Every variable the report says is removed by name, across all offenders.
fn named(report: &git_env_sweep::Report) -> Vec<String> {
    report
        .offenders()
        .iter()
        .flat_map(|offender| offender.variables().iter().cloned())
        .collect()
}

// ---------------------------------------------------------------------------
// The forms a named removal arrives in. Each must be reported.
// ---------------------------------------------------------------------------

#[test]
fn a_named_removal_is_reported() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(\"GIT_DIR\");\n}\n",
    );

    assert_eq!(named(&report), ["GIT_DIR".to_owned()], "{report}");
    assert!(!report.is_compliant(), "{report}");
    assert_eq!(
        report.offenders()[0].path(),
        Path::new("src/one/src/lib.rs"),
        "the offender is named by its path relative to the workspace root"
    );
}

#[test]
fn every_named_removal_of_a_builder_chain_is_reported() {
    let report = verdict(
        "pub fn run() -> std::process::Command {\n    \
         let mut command = std::process::Command::new(\"git\");\n    \
         command\n        .env_remove(\"GIT_DIR\")\n        \
         .env_remove(\"GIT_WORK_TREE\")\n        .env_remove(\"GIT_INDEX_FILE\");\n    \
         command\n}\n",
    );

    assert_eq!(
        named(&report),
        [
            "GIT_DIR".to_owned(),
            "GIT_INDEX_FILE".to_owned(),
            "GIT_WORK_TREE".to_owned(),
        ],
        "a chain of removals is a chain of violations, not one: {report}"
    );
}

#[test]
fn a_named_removal_behind_a_reference_is_reported() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(&\"GIT_DIR\");\n}\n",
    );

    assert_eq!(named(&report), ["GIT_DIR".to_owned()], "{report}");
}

#[test]
fn a_named_removal_inside_a_macro_body_is_reported() {
    // The reason this guard reads tokens rather than the syntax tree: `syn`
    // leaves a macro's body as an unparsed stream, so a tree walk sees nothing
    // here at all.
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         assert!({ command.env_remove(\"GIT_DIR\"); true });\n}\n",
    );

    assert_eq!(named(&report), ["GIT_DIR".to_owned()], "{report}");
}

#[test]
fn a_named_removal_inside_a_macro_definition_is_reported() {
    let report = verdict(
        "#[macro_export]\nmacro_rules! scrub {\n    ($command:expr) => {\n        \
         $command.env_remove(\"GIT_DIR\")\n    };\n}\n",
    );

    assert_eq!(
        named(&report),
        ["GIT_DIR".to_owned()],
        "a macro that expands to a named removal writes one at every call site: {report}"
    );
}

#[test]
fn a_named_removal_built_by_a_macro_is_reported() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command, name: &str) {\n    \
         command.env_remove(format!(\"GIT_{name}\"));\n}\n",
    );

    assert_eq!(
        named(&report),
        ["GIT_{name}".to_owned()],
        "a name assembled from a GIT_ literal is still a name, and the literal is what the \
         report quotes back: {report}"
    );
}

#[test]
fn a_named_removal_through_an_associated_function_is_reported() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         std::process::Command::env_remove(command, \"GIT_PREFIX\");\n}\n",
    );

    assert_eq!(
        named(&report),
        ["GIT_PREFIX".to_owned()],
        "the call is the violation, not one spelling of it: {report}"
    );
}

// ---------------------------------------------------------------------------
// What is not a violation. Each of these would be one to a text search.
// ---------------------------------------------------------------------------

#[test]
fn a_removal_of_a_key_read_from_the_environment_is_not_reported() {
    // The shape of the shared sweep. It passes a key it read rather than a
    // name it knows, which is the whole difference between a rule and a list.
    let report = verdict(
        "pub fn sweep(command: &mut std::process::Command) {\n    \
         for (key, _) in std::env::vars_os() {\n        \
         if key.to_string_lossy().starts_with(\"GIT_\") {\n            \
         command.env_remove(&key);\n        }\n    }\n}\n",
    );

    assert!(
        report.is_compliant(),
        "the sweep must not trip the rule it implements: {report}"
    );
}

#[test]
fn a_removal_of_a_variable_that_is_not_gits_is_not_reported() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(\"NO_COLOR\");\n    command.env_remove(\"COLUMNS\");\n}\n",
    );

    assert!(report.is_compliant(), "{report}");
}

#[test]
fn a_named_removal_written_in_a_comment_is_not_reported() {
    let report = verdict(
        "// Once this read command.env_remove(\"GIT_DIR\") and it was wrong.\n\
         /// Replaces `command.env_remove(\"GIT_WORK_TREE\")` with the sweep.\n\
         pub fn run() {}\n",
    );

    assert!(
        report.is_compliant(),
        "prose that names the call is data, not code: {report}"
    );
}

#[test]
fn a_named_removal_inside_a_string_is_not_reported() {
    let report =
        verdict("pub const ADVICE: &str = \"do not write command.env_remove(\\\"GIT_DIR\\\")\";\n");

    assert!(
        report.is_compliant(),
        "the text of a string is one token, not the words it spells: {report}"
    );
}

#[test]
fn a_macro_of_the_same_name_is_not_a_call() {
    let report = verdict(
        "macro_rules! env_remove {\n    ($name:expr) => {\n        $name\n    };\n}\n\
         pub fn run() -> &'static str {\n    env_remove!(\"GIT_DIR\")\n}\n",
    );

    assert!(
        report.is_compliant(),
        "a `!` between the name and the arguments makes it a macro, not the method: {report}"
    );
}

#[test]
fn setting_a_git_variable_is_not_a_removal() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env(\"GIT_CONFIG_GLOBAL\", \"/dev/null\");\n}\n",
    );

    assert!(
        report.is_compliant(),
        "pinning a variable is a decision, and only removing one by name is the defect: {report}"
    );
}

// ---------------------------------------------------------------------------
// The known gap. This shape is the defect, and the matcher does not see it.
// ---------------------------------------------------------------------------

/// Pins that a list of names held in a `const` and applied in a loop passes the
/// audit. **That is a gap, not correct behavior.**
///
/// The three names below are the list this workspace kept copying, and the loop
/// is what a person writes who tidies three repeated `env_remove` lines into
/// one. Each pass of the loop hands `env_remove` a binding, so the argument
/// holds no literal and the matcher records nothing.
///
/// To close the gap, the guard has to resolve `LEAKED` to its value, which is
/// dataflow. The cheap substitute — report an array holding two or more `GIT_`
/// literals — was measured against this workspace and refused: it reports 14
/// correct files and no defect at all. The module doc of
/// `repo_guards::git_env_sweep` carries that measurement.
///
/// So this test states the limit rather than approves the shape, and it is what
/// makes the limit an expectation. A later widening of the matcher fails here,
/// which makes the widening a decision somebody takes instead of a silent
/// change.
#[test]
fn the_guard_does_not_see_a_named_list_held_in_a_constant() {
    let report = verdict(
        "pub fn run(command: &mut std::process::Command) {\n    \
         const LEAKED: [&str; 3] = [\"GIT_DIR\", \"GIT_WORK_TREE\", \"GIT_INDEX_FILE\"];\n    \
         for name in LEAKED {\n        command.env_remove(name);\n    }\n}\n",
    );

    assert!(
        report.is_compliant(),
        "the matcher reads the argument of the call, and this one holds a binding: {report}"
    );
    assert!(
        report
            .files()
            .iter()
            .any(|file| file == Path::new("src/one/src/lib.rs")),
        "the audit read the fixture and still found nothing, so this pins the matcher rather \
         than a walk that missed the file: {:?}",
        report.files()
    );
}

// ---------------------------------------------------------------------------
// The exemptions. Keyed on (file, variable), so one excused removal does not
// excuse the file that holds it.
// ---------------------------------------------------------------------------

/// The file both entries of `EXEMPTIONS` name.
const EXEMPT_FILE: &str = "src/gitscratch/src/git.rs";

#[test]
fn an_exempt_removal_is_not_reported() {
    let ws = workspace_at(
        EXEMPT_FILE,
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(\"GIT_AUTHOR_DATE\");\n    \
         command.env_remove(\"GIT_COMMITTER_DATE\");\n}\n",
    );

    let report = git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict");

    assert!(report.is_compliant(), "{report}");
    assert!(
        report.unused_exemptions().is_empty(),
        "both entries matched, so neither is stale: {:?}",
        report.unused_exemptions()
    );
}

#[test]
fn a_new_named_removal_in_an_exempt_file_is_reported() {
    let ws = workspace_at(
        EXEMPT_FILE,
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(\"GIT_AUTHOR_DATE\");\n    \
         command.env_remove(\"GIT_COMMITTER_DATE\");\n    \
         command.env_remove(\"GIT_DIR\");\n}\n",
    );

    let report = git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict");

    assert_eq!(
        named(&report),
        ["GIT_DIR".to_owned()],
        "an exemption excuses one variable in one file, never the file: {report}"
    );
}

#[test]
fn an_exemption_that_matches_nothing_is_reported() {
    let report = verdict("pub fn run() {}\n");

    let stale: Vec<&str> = report
        .unused_exemptions()
        .iter()
        .map(|exemption| exemption.variable)
        .collect();
    assert_eq!(
        stale,
        ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"],
        "a workspace holding neither removal leaves both entries unused"
    );
}

// ---------------------------------------------------------------------------
// Refusals. Everything that could shrink the read set is an error rather than
// a clean verdict.
// ---------------------------------------------------------------------------

#[test]
fn a_source_file_that_is_not_rust_refuses() {
    let ws = workspace("pub fn run( {\n");

    let error = git_env_sweep::audit(ws.path()).expect_err("an unparsable file is a refusal");

    assert!(
        matches!(error, GitEnvSweepError::ParseSource { .. }),
        "expected a parse refusal, got {error}"
    );
}

#[test]
fn a_workspace_with_no_rust_refuses() {
    let dir = TempDir::new().expect("a temp dir");
    write(
        dir.path(),
        "Cargo.toml",
        "[workspace]\nmembers = [\"src/*\"]\n",
    );
    write(
        &dir.path().join("src/one"),
        "Cargo.toml",
        "[package]\nname = \"one\"\nedition = \"2021\"\n",
    );
    fs::create_dir_all(dir.path().join("src/one/src")).expect("an empty library tree");

    let error = git_env_sweep::audit(dir.path()).expect_err("an empty read set is a refusal");

    assert!(
        matches!(error, GitEnvSweepError::NoSourceFiles { .. }),
        "expected an empty-read-set refusal, got {error}"
    );
}

#[test]
fn a_member_with_no_src_directory_refuses() {
    let dir = TempDir::new().expect("a temp dir");
    write(
        dir.path(),
        "Cargo.toml",
        "[workspace]\nmembers = [\"src/*\"]\n",
    );
    write(
        &dir.path().join("src/one"),
        "Cargo.toml",
        "[package]\nname = \"one\"\nedition = \"2021\"\n",
    );
    write(
        &dir.path().join("src/one"),
        "tests/cli.rs",
        "fn main() {}\n",
    );

    let error = git_env_sweep::audit(dir.path()).expect_err("an unmodelled layout is a refusal");

    assert!(
        matches!(error, GitEnvSweepError::NoLibraryTree { .. }),
        "expected a layout refusal, got {error}"
    );
}

// ---------------------------------------------------------------------------
// What cargo compiles, which is not every `.rs` file on disk.
// ---------------------------------------------------------------------------

#[test]
fn a_helper_module_under_tests_is_read() {
    let ws = workspace("pub fn run() {}\n");
    write(
        &ws.path().join("src/one/tests/common"),
        "mod.rs",
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(\"GIT_DIR\");\n}\n",
    );

    let report = git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict");

    assert_eq!(
        named(&report),
        ["GIT_DIR".to_owned()],
        "a directory holding a mod.rs is a module of a test target, and cargo compiles it: \
         {report}"
    );
}

#[test]
fn a_test_module_that_no_module_root_holds_is_read() {
    // Cargo compiles a module file wherever its declaration points. A
    // subdirectory with no `mod.rs` and no `main.rs` looks like data, thus only
    // the declaration tells that a file of it is Rust.
    let removal = "pub fn run(command: &mut std::process::Command) {\n    \
                   command.env_remove(\"GIT_DIR\");\n}\n";
    let ws = workspace("pub fn nothing() {}\n");
    let member = ws.path().join("src").join("one");
    write(
        &member,
        "tests/cli.rs",
        "mod support;\n#[path = \"shared/device-turn.rs\"]\nmod device_turn;\n\
         mod unix { mod pty; }\n\
         #[cfg_attr(unix, path = \"shared/os.rs\")]\n\
         #[cfg_attr(windows, path = \"shared/os-windows.rs\")]\n\
         mod os;\n",
    );
    write(&member, "tests/shared/device-turn.rs", removal);
    write(
        &member,
        "tests/support.rs",
        "pub mod pty;\nmod unix { pub mod tty; }\n",
    );
    write(&member, "tests/support/pty.rs", removal);
    write(&member, "tests/support/unix/tty.rs", removal);
    write(&member, "tests/unix/pty.rs", removal);
    write(&member, "tests/shared/os.rs", removal);
    write(&member, "tests/shared/os-windows.rs", removal);

    let report = git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict");
    let offenders: Vec<&Path> = report.offenders().iter().map(|o| o.path()).collect();
    assert_eq!(
        offenders,
        [
            Path::new("src/one/tests/shared/device-turn.rs"),
            Path::new("src/one/tests/shared/os-windows.rs"),
            Path::new("src/one/tests/shared/os.rs"),
            Path::new("src/one/tests/support/pty.rs"),
            Path::new("src/one/tests/support/unix/tty.rs"),
            Path::new("src/one/tests/unix/pty.rs"),
        ],
        "{report}"
    );
}

#[test]
fn a_cfg_attr_of_a_module_that_does_not_parse_refuses() {
    // The walk cannot know which file this declaration names, thus it must not
    // give a verdict.
    let ws = workspace("pub fn nothing() {}\n");
    write(
        &ws.path().join("src/one"),
        "tests/cli.rs",
        "#[cfg_attr(unix, path = )]\nmod os;\n",
    );

    let error = git_env_sweep::audit(ws.path()).expect_err("the audit refuses");

    assert!(
        matches!(error, GitEnvSweepError::ParseSource { .. }),
        "{error}"
    );
}

#[test]
fn a_data_directory_under_tests_is_not_read() {
    // `src/cdva/tests/fixtures/rust` is this shape: Rust that a tool reads as
    // input, two files of which are invalid on purpose. Reading it as source
    // would refuse the whole workspace over a file that cannot spawn anything.
    let ws = workspace("pub fn run() {}\n");
    write(
        &ws.path().join("src/one/tests/fixtures"),
        "invalid.rs",
        "pub fn run( {\n",
    );
    write(
        &ws.path().join("src/one/tests/fixtures"),
        "named.rs",
        "pub fn run(command: &mut std::process::Command) {\n    \
         command.env_remove(\"GIT_DIR\");\n}\n",
    );

    let report = git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict");

    assert!(
        report.is_compliant(),
        "a directory holding neither mod.rs nor main.rs is data, and a removal written into a \
         parser fixture is a fixture rather than a defect: {report}"
    );
    assert!(
        report
            .files()
            .iter()
            .all(|file| !file.starts_with("src/one/tests/fixtures")),
        "nothing under the data directory is read: {:?}",
        report.files()
    );
}

#[test]
fn a_build_script_is_read() {
    let ws = workspace("pub fn run() {}\n");
    write(
        &ws.path().join("src/one"),
        "build.rs",
        "fn main() {\n    let mut command = std::process::Command::new(\"git\");\n    \
         command.env_remove(\"GIT_DIR\");\n}\n",
    );

    let report = git_env_sweep::audit(ws.path()).expect("the audit reaches a verdict");

    assert_eq!(
        named(&report),
        ["GIT_DIR".to_owned()],
        "a build script runs on the build machine, where a leaked GIT_DIR is just as wrong: \
         {report}"
    );
}

// ---------------------------------------------------------------------------
// Scope. A perfect matcher pointed at part of the workspace reports clean for
// the wrong reason, with the same silence as one that works.
// ---------------------------------------------------------------------------

/// Absolute, canonical path to this repository's root, derived from the crate
/// being compiled rather than the working directory, which `cargo test` does
/// not pin.
fn repo_root() -> PathBuf {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    fs::canonicalize(&root)
        .unwrap_or_else(|e| panic!("cannot canonicalize {}: {e}", root.display()))
}

/// The audit of this repository is clean, over a read set no smaller than the
/// set of target roots `cargo metadata` names.
///
/// The floor is ground truth rather than a remembered number. Cargo names every
/// target root it builds, and each of those roots is a file this guard must
/// read, so the read set can never be the smaller of the two. A hand-typed
/// floor measures nothing the workspace can move: it only loosens as the
/// workspace grows, so a walk that later lost half the members still clears it.
///
/// This is not the assertion
/// `the_read_set_holds_every_target_root_cargo_builds` makes, and both earn
/// their place:
///
/// - That test compares the two sets by difference, so it names each root the
///   guard never reads. This test carries a size and no names. The two failure
///   messages therefore answer different questions: which file is invisible,
///   and how large the gap is.
/// - That test reads `source_files` on its own. This test reads the report,
///   which is where every caller takes a verdict from. Today `audit` reports
///   every file `source_files` returns, so the counts are equal and that test
///   covers this one by arithmetic. The two surfaces part company the day
///   `audit` drops a file between the walk and the verdict — an unreadable file
///   skipped rather than refused, for one. That test stays green there, and
///   this one fails.
#[test]
fn this_workspace_removes_no_git_variable_by_name() {
    let root = repo_root();
    let roots = cargo_target_roots(&root).len();

    let report = git_env_sweep::audit(&root).expect("the audit reaches a verdict");
    let examined = report.files_examined();

    assert!(
        examined >= roots,
        "cargo names {roots} target roots, and every one of them is a file this guard must \
         read, so a read set of {examined} files means the walk reached the wrong tree or lost \
         members, and a clean report over a read set that short is clean for the wrong reason: \
         {report}"
    );
    assert!(report.is_compliant(), "{report}");
    assert!(
        report.unused_exemptions().is_empty(),
        "an exemption that matches nothing has outlived the code it excused, and left in place          it widens the guard the day somebody writes that removal again: {:?}",
        report.unused_exemptions()
    );
}

#[test]
fn the_read_set_holds_every_target_root_cargo_builds() {
    let root = repo_root();

    let read: BTreeSet<PathBuf> = git_env_sweep::source_files(&root)
        .expect("the source files are enumerable")
        .into_iter()
        .collect();
    let cargo = cargo_target_roots(&root);

    let unread: Vec<&PathBuf> = cargo.difference(&read).collect();
    assert!(
        unread.is_empty(),
        "cargo compiles these roots and the guard never reads them, so a named removal in one \
         would be invisible: {unread:?}"
    );
    assert!(
        read.len() > cargo.len(),
        "the guard reads modules as well as roots, so its set must be the larger one; \
         read {} files against {} roots",
        read.len(),
        cargo.len()
    );
}

/// Every target root `cargo metadata` reports for the workspace at `repo_root`,
/// relative to it.
///
/// This is the *ground truth* the read set is measured against. Asking cargo is
/// what turns "the guard found nothing wrong" into a claim about the code that
/// exists, rather than about the code the guard happened to open.
fn cargo_target_roots(repo_root: &Path) -> BTreeSet<PathBuf> {
    let output = childenv::fixture_command(env!("CARGO"))
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .current_dir(repo_root)
        .output()
        .unwrap_or_else(|e| {
            panic!(
                "cannot run `cargo metadata` in {}: {e}",
                repo_root.display()
            )
        });

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success(),
        "`cargo metadata` in {} exited with {}:\n{stderr}",
        repo_root.display(),
        output.status
    );

    let metadata: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap_or_else(|e| {
        panic!("cannot parse the output of `cargo metadata` as JSON: {e}\nstderr:\n{stderr}")
    });

    let packages = metadata
        .get("packages")
        .and_then(serde_json::Value::as_array)
        .unwrap_or_else(|| panic!("`cargo metadata` reported no `packages` array"));

    let mut roots = BTreeSet::new();
    for package in packages {
        let targets = package
            .get("targets")
            .and_then(serde_json::Value::as_array)
            .unwrap_or_else(|| panic!("a package in `cargo metadata` has no `targets` array"));
        for target in targets {
            let src = target
                .get("src_path")
                .and_then(serde_json::Value::as_str)
                .unwrap_or_else(|| panic!("a target in `cargo metadata` has no `src_path`"));
            let path = Path::new(src);
            roots.insert(path.strip_prefix(repo_root).unwrap_or(path).to_path_buf());
        }
    }

    assert!(
        !roots.is_empty(),
        "`cargo metadata` reported no target roots for {}",
        repo_root.display()
    );
    roots
}
