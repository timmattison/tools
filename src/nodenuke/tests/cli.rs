//! Tests that run the built `nodenuke` binary: the help of the options that
//! `nodenuke` shares with `rr` and `cdknuke`, a dry run, a real run, and
//! `--hidden`.
//!
//! Each run takes `--no-root` and runs in a temporary directory of its own, so
//! nothing that `nodenuke` removes exists outside that directory.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use repowalker::cleanup::{DRY_RUN_END, DRY_RUN_START, FLAG_HELP, WOULD_REMOVE};

/// The path of the binary that cargo built for these tests.
const BIN: &str = env!("CARGO_BIN_EXE_nodenuke");

/// The terminal width that each run states, so that the layout of the help
/// text does not change with the window of the person who runs the tests.
const COLUMNS: &str = "100";

/// The variable that makes `clap` paint its help on any output. Each run sets
/// it, so that each run reads the painted output that the pre-commit hook
/// reads. See "Colored Output in Tests" in CLAUDE.md.
const CLICOLOR_FORCE: &str = "CLICOLOR_FORCE";

/// The value of [`CLICOLOR_FORCE`] that turns the paint on.
const PAINT: &str = "1";

/// Runs the binary in `dir` with `args`.
fn run_in(dir: &Path, args: &[&str]) -> Output {
    childenv::fixture_command(BIN)
        .args(args)
        .current_dir(dir)
        .env("COLUMNS", COLUMNS)
        .env(CLICOLOR_FORCE, PAINT)
        .output()
        .expect("the nodenuke binary starts")
}

/// The visible glyphs of the standard output of `output`.
fn stdout_of(output: &Output) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(&output.stdout))
}

/// A fixture of a JavaScript project in a temporary directory.
///
/// The `node_modules` holds a nested `node_modules` and a lock file. A real
/// run removes both with the outer directory, thus a dry run must not name
/// them. The tree also holds a file that no run removes in each directory
/// that stays, and a lock file in a hidden directory (`.cache`), which a run
/// finds only with `--hidden`.
struct Project {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Project {
    fn new() -> Self {
        let dir = tempfile::Builder::new()
            .prefix("nodenuke-cli-")
            .tempdir()
            .expect("create a temporary directory");
        // The binary reads its current directory from the operating system,
        // which gives the resolved path. macOS reaches the temporary
        // directory through a symbolic link (`/var` is `/private/var`).
        let root = dir
            .path()
            .canonicalize()
            .expect("resolve the temporary directory");

        for file in [
            "package.json",
            "pnpm-lock.yaml",
            "node_modules/left-pad/index.js",
            "node_modules/left-pad/package-lock.json",
            "node_modules/left-pad/node_modules/right-pad/index.js",
            ".next/build-manifest.json",
            "app/package-lock.json",
            "app/src/index.js",
            ".cache/package-lock.json",
        ] {
            let path = root.join(file);
            fs::create_dir_all(path.parent().expect("each file has a parent"))
                .unwrap_or_else(|e| panic!("create the parent of {file}: {e}"));
            fs::write(&path, "{}\n").unwrap_or_else(|e| panic!("write {file}: {e}"));
        }

        Self { _dir: dir, root }
    }

    /// The paths that a run removes, by their names relative to the root.
    fn expected_removals(&self) -> BTreeSet<PathBuf> {
        [
            "node_modules",
            ".next",
            "pnpm-lock.yaml",
            "app/package-lock.json",
        ]
        .iter()
        .map(|path| self.root.join(path))
        .collect()
    }

    /// Each path in the tree, the root included.
    fn tree(&self) -> BTreeSet<PathBuf> {
        let mut paths = BTreeSet::from([self.root.clone()]);
        let mut pending = vec![self.root.clone()];
        while let Some(dir) = pending.pop() {
            for entry in fs::read_dir(&dir).expect("read a directory of the tree") {
                let path = entry.expect("read an entry of the tree").path();
                if path.is_dir() {
                    pending.push(path.clone());
                }
                paths.insert(path);
            }
        }
        paths
    }

    /// Runs `nodenuke` with `--no-root` and `args` in the root, and gives back
    /// the top of each subtree that the run removed: a path that is gone, and
    /// whose parent stays.
    fn removed_by(&self, args: &[&str]) -> BTreeSet<PathBuf> {
        let before = self.tree();
        self.run(args);
        let after = self.tree();
        before
            .difference(&after)
            .filter(|path| path.parent().is_some_and(|parent| after.contains(parent)))
            .cloned()
            .collect()
    }

    /// Runs `nodenuke` with `--no-root` and `args` in the root.
    fn run(&self, args: &[&str]) -> String {
        let output = run_in(&self.root, &[&["--no-root"], args].concat());
        let stdout = stdout_of(&output);
        assert!(
            output.status.success(),
            "nodenuke {args:?} exits 0: {stdout}{}",
            testcolor::strip_ansi(&String::from_utf8_lossy(&output.stderr))
        );
        stdout
    }
}

/// The paths that a dry run named, in the order that it named them.
fn listed(stdout: &str) -> Vec<PathBuf> {
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix(WOULD_REMOVE))
        .map(PathBuf::from)
        .collect()
}

#[test]
fn help_names_each_shared_option_with_the_shared_text() {
    let project = Project::new();
    let output = run_in(&project.root, &["--help"]);
    let help = stdout_of(&output)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    assert!(output.status.success(), "--help exits 0: {help}");
    for (flag, text) in FLAG_HELP {
        assert!(
            help.contains(&format!("{flag} {text}")),
            "the help gives {flag} with the shared text {text:?}: {help}"
        );
    }
}

#[test]
fn a_dry_run_names_each_top_level_target_once_and_removes_nothing() {
    let project = Project::new();
    let before = project.tree();

    let stdout = project.run(&["--dry-run"]);
    let listed = listed(&stdout);

    assert_eq!(
        listed.iter().cloned().collect::<BTreeSet<_>>(),
        project.expected_removals(),
        "the dry run names each top-level target: {stdout}"
    );
    assert_eq!(
        listed.len(),
        project.expected_removals().len(),
        "the dry run names each target one time: {stdout}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(lines.contains(&DRY_RUN_START), "the start line: {stdout}");
    assert!(lines.contains(&DRY_RUN_END), "the closing line: {stdout}");
    assert_eq!(project.tree(), before, "a dry run removes nothing");
}

#[test]
fn a_real_run_removes_exactly_the_paths_that_the_dry_run_named() {
    let project = Project::new();
    let named: BTreeSet<PathBuf> = listed(&project.run(&["--dry-run"])).into_iter().collect();

    let removed = project.removed_by(&[]);

    assert_eq!(removed, named, "the real run removes the named paths");
    assert_eq!(removed, project.expected_removals());
}

#[test]
fn a_dry_run_with_hidden_names_exactly_what_a_real_run_with_hidden_removes() {
    let project = Project::new();
    let before = project.tree();
    let mut expected = project.expected_removals();
    expected.insert(project.root.join(".cache/package-lock.json"));

    let stdout = project.run(&["--dry-run", "--hidden"]);
    let named: BTreeSet<PathBuf> = listed(&stdout).into_iter().collect();

    assert_eq!(
        named, expected,
        "the dry run names the hidden lock file: {stdout}"
    );
    assert_eq!(project.tree(), before, "a dry run removes nothing");
    assert_eq!(project.removed_by(&["--hidden"]), named);
}
