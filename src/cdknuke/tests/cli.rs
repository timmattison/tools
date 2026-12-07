//! Tests that run the built `cdknuke` binary: the help of the options that
//! `cdknuke` shares with `rr` and `nodenuke`, a dry run, a real run, and
//! `--worktrees`, and `--hidden`.
//!
//! Each run takes `--no-root` and runs in a temporary directory of its own, so
//! nothing that `cdknuke` removes exists outside that directory.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use repowalker::cleanup::{DRY_RUN_END, DRY_RUN_START, FLAG_HELP, WOULD_REMOVE};

/// The path of the binary that cargo built for these tests.
const BIN: &str = env!("CARGO_BIN_EXE_cdknuke");

/// The terminal width that each run states, so that the layout of the help
/// text does not change with the window of the person who runs the tests.
const COLUMNS: &str = "100";

/// The variable that makes `clap` paint its help on any output. Each run sets
/// it, so that each run reads the painted output that the pre-commit hook
/// reads. See "Colored Output in Tests" in CLAUDE.md.
const CLICOLOR_FORCE: &str = "CLICOLOR_FORCE";

/// The value of [`CLICOLOR_FORCE`] that turns the paint on.
const PAINT: &str = "1";

/// The files of a project with two CDK apps. The `cdk.out` of `infra` holds a
/// nested `cdk.out`, which a real run removes with the outer one, thus a dry
/// run must not name it. Each `cdk.json` stays.
const PROJECT_FILES: [&str; 5] = [
    "infra/cdk.json",
    "infra/cdk.out/manifest.json",
    "infra/cdk.out/asset.1234/cdk.out/manifest.json",
    "services/api/cdk.json",
    "services/api/cdk.out/tree.json",
];

/// The paths that a run on [`PROJECT_FILES`] removes.
const PROJECT_REMOVALS: [&str; 2] = ["infra/cdk.out", "services/api/cdk.out"];

/// The `cdk.out` of a linked worktree below the start directory, and of an app
/// beside it.
const WORKTREE_FILES: [&str; 2] = ["app/cdk.out/manifest.json", "wt/cdk.out/manifest.json"];

/// The `cdk.out` of an app, and a `cdk.out` beside it inside a hidden
/// directory.
const HIDDEN_FILES: [&str; 2] = ["app/cdk.out/manifest.json", ".hidden/cdk.out/manifest.json"];

/// The `.git` file that makes `wt` a linked worktree.
const WORKTREE_GIT_FILE: &str = "wt/.git";

/// Runs the binary in `dir` with `args`.
fn run_in(dir: &Path, args: &[&str]) -> Output {
    childenv::fixture_command(BIN)
        .args(args)
        .current_dir(dir)
        .env("COLUMNS", COLUMNS)
        .env(CLICOLOR_FORCE, PAINT)
        .output()
        .expect("the cdknuke binary starts")
}

/// The visible glyphs of `bytes`.
fn glyphs(bytes: &[u8]) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(bytes))
}

/// A tree of files in a temporary directory.
struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    /// Writes each of `files`, by its name relative to the root.
    fn with_files(files: &[&str]) -> Self {
        let dir = tempfile::Builder::new()
            .prefix("cdknuke-cli-")
            .tempdir()
            .expect("create a temporary directory");
        // The binary reads its current directory from the operating system,
        // which gives the resolved path. macOS reaches the temporary
        // directory through a symbolic link (`/var` is `/private/var`).
        let root = dir
            .path()
            .canonicalize()
            .expect("resolve the temporary directory");
        let fixture = Self { _dir: dir, root };
        for file in files {
            fixture.write(file, "{}\n");
        }
        fixture
    }

    fn write(&self, file: &str, contents: &str) {
        let path = self.root.join(file);
        fs::create_dir_all(path.parent().expect("each file has a parent"))
            .unwrap_or_else(|e| panic!("create the parent of {file}: {e}"));
        fs::write(&path, contents).unwrap_or_else(|e| panic!("write {file}: {e}"));
    }

    /// The paths of `names`, which are relative to the root.
    fn paths(&self, names: &[&str]) -> BTreeSet<PathBuf> {
        names.iter().map(|name| self.root.join(name)).collect()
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

    /// Runs `cdknuke` with `--no-root` and `args` in the root.
    fn run(&self, args: &[&str]) -> String {
        let output = run_in(&self.root, &[&["--no-root"], args].concat());
        let stdout = glyphs(&output.stdout);
        assert!(
            output.status.success(),
            "cdknuke {args:?} exits 0: {stdout}{}",
            glyphs(&output.stderr)
        );
        stdout
    }

    /// Runs `cdknuke` with `args`, and gives back the top of each subtree
    /// that the run removed: a path that is gone, and whose parent stays.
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
    let fixture = Fixture::with_files(&[]);
    let output = run_in(&fixture.root, &["--help"]);
    let help = glyphs(&output.stdout)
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
fn a_dry_run_names_each_top_level_cdk_out_once_and_removes_nothing() {
    let fixture = Fixture::with_files(&PROJECT_FILES);
    let before = fixture.tree();

    let stdout = fixture.run(&["--dry-run"]);
    let listed = listed(&stdout);

    assert_eq!(
        listed.iter().cloned().collect::<BTreeSet<_>>(),
        fixture.paths(&PROJECT_REMOVALS),
        "the dry run names each top-level cdk.out: {stdout}"
    );
    assert_eq!(
        listed.len(),
        PROJECT_REMOVALS.len(),
        "the dry run names each cdk.out one time: {stdout}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(lines.contains(&DRY_RUN_START), "the start line: {stdout}");
    assert!(lines.contains(&DRY_RUN_END), "the closing line: {stdout}");
    assert_eq!(fixture.tree(), before, "a dry run removes nothing");
}

#[test]
fn a_dry_run_that_finds_no_cdk_out_prints_both_dry_run_lines() {
    let fixture = Fixture::with_files(&["infra/cdk.json"]);

    let stdout = fixture.run(&["--dry-run"]);

    assert!(
        listed(&stdout).is_empty(),
        "the dry run names no path: {stdout}"
    );
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(lines.contains(&DRY_RUN_START), "the start line: {stdout}");
    assert!(lines.contains(&DRY_RUN_END), "the closing line: {stdout}");
}

#[test]
fn a_real_run_removes_exactly_the_paths_that_the_dry_run_named() {
    let fixture = Fixture::with_files(&PROJECT_FILES);
    let named: BTreeSet<PathBuf> = listed(&fixture.run(&["--dry-run"])).into_iter().collect();

    let removed = fixture.removed_by(&[]);

    assert_eq!(removed, named, "the real run removes the named paths");
    assert_eq!(removed, fixture.paths(&PROJECT_REMOVALS));
}

#[test]
fn a_run_without_worktrees_skips_the_cdk_out_of_a_linked_worktree() {
    let fixture = Fixture::with_files(&WORKTREE_FILES);
    fixture.write(WORKTREE_GIT_FILE, "gitdir: /nowhere/.git/worktrees/wt\n");

    assert_eq!(fixture.removed_by(&[]), fixture.paths(&["app/cdk.out"]));
}

#[test]
fn a_run_with_worktrees_removes_the_cdk_out_of_a_linked_worktree() {
    let fixture = Fixture::with_files(&WORKTREE_FILES);
    fixture.write(WORKTREE_GIT_FILE, "gitdir: /nowhere/.git/worktrees/wt\n");

    assert_eq!(
        fixture.removed_by(&["--worktrees"]),
        fixture.paths(&["app/cdk.out", "wt/cdk.out"])
    );
}

#[test]
fn a_dry_run_with_worktrees_names_exactly_what_a_real_run_with_worktrees_removes() {
    let fixture = Fixture::with_files(&WORKTREE_FILES);
    fixture.write(WORKTREE_GIT_FILE, "gitdir: /nowhere/.git/worktrees/wt\n");
    let before = fixture.tree();

    let named: BTreeSet<PathBuf> = listed(&fixture.run(&["--dry-run", "--worktrees"]))
        .into_iter()
        .collect();

    assert_eq!(named, fixture.paths(&["app/cdk.out", "wt/cdk.out"]));
    assert_eq!(fixture.tree(), before, "a dry run removes nothing");
    assert_eq!(fixture.removed_by(&["--worktrees"]), named);
}

#[test]
fn a_run_without_hidden_skips_a_cdk_out_in_a_hidden_directory() {
    let fixture = Fixture::with_files(&HIDDEN_FILES);

    let named: BTreeSet<PathBuf> = listed(&fixture.run(&["--dry-run"])).into_iter().collect();

    assert_eq!(named, fixture.paths(&["app/cdk.out"]));
    assert_eq!(fixture.removed_by(&[]), fixture.paths(&["app/cdk.out"]));
}

#[test]
fn a_dry_run_with_hidden_names_exactly_what_a_real_run_with_hidden_removes() {
    let fixture = Fixture::with_files(&HIDDEN_FILES);
    let before = fixture.tree();

    let named: BTreeSet<PathBuf> = listed(&fixture.run(&["--dry-run", "--hidden"]))
        .into_iter()
        .collect();

    assert_eq!(named, fixture.paths(&["app/cdk.out", ".hidden/cdk.out"]));
    assert_eq!(fixture.tree(), before, "a dry run removes nothing");
    assert_eq!(fixture.removed_by(&["--hidden"]), named);
}
