//! The list that `cwt` prints shows the state of the files of each worktree at
//! the end of its row. These tests run the real binary against real
//! repositories.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

mod support;

use std::path::Path;

use tempfile::TempDir;

use support::{add_worktree, cwt, git, make_repo, pin_git_config, row_of};

/// A canonical path inside a new temporary directory, with the directory.
fn scratch() -> (TempDir, std::path::PathBuf) {
    let tmp = TempDir::new().expect("failed to create temp dir");
    let root = tmp.path().canonicalize().expect("failed to canonicalize");
    (tmp, root)
}

/// Writes `text` to the file `name` of `dir`.
fn write(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).expect("failed to write a file");
}

/// Merges `branch` into the branch of `dir`, and asserts that the merge stops
/// with a conflict. The `git` helper of `support` asserts success, so this
/// merge runs by hand.
fn merge_with_conflict(dir: &Path, branch: &str) {
    let mut command = childenv::fixture_command("git");
    command
        .args(["merge", "--no-edit", branch])
        .current_dir(dir);
    let output = pin_git_config(&mut command)
        .output()
        .expect("failed to run git");
    assert!(
        !output.status.success(),
        "the merge of {branch} must conflict"
    );
}

/// A repository with one conflicted file, two staged files, one unstaged file,
/// and three untracked files. Returns the root and the directory of the
/// repository. A clean second worktree sits in `one-worktrees/clean`.
fn dirty_repository() -> (TempDir, std::path::PathBuf) {
    let (tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    write(&repo, "tracked.txt", "one\n");
    git(&repo, &["add", "tracked.txt"]);
    git(&repo, &["commit", "--no-verify", "-m", "tracked"]);
    add_worktree(&repo, "../one-worktrees/clean", "clean");

    git(&repo, &["branch", "other"]);
    git(&repo, &["checkout", "other"]);
    write(&repo, "README.md", "other\n");
    git(&repo, &["commit", "--no-verify", "-am", "other"]);
    git(&repo, &["checkout", "main"]);
    write(&repo, "README.md", "main\n");
    git(&repo, &["commit", "--no-verify", "-am", "main"]);
    merge_with_conflict(&repo, "other");

    write(&repo, "staged-a.txt", "a\n");
    write(&repo, "staged-b.txt", "b\n");
    git(&repo, &["add", "staged-a.txt", "staged-b.txt"]);
    write(&repo, "tracked.txt", "two\n");
    for name in ["u1.txt", "u2.txt", "u3.txt"] {
        write(&repo, name, "untracked\n");
    }
    (tmp, repo)
}

#[test]
fn a_dirty_worktree_shows_its_marks_and_a_clean_one_shows_none() {
    let (tmp, repo) = dirty_repository();
    let clean = tmp
        .path()
        .canonicalize()
        .expect("failed to canonicalize")
        .join("one-worktrees/clean");

    let output = cwt(&repo, &[]);

    assert!(output.status.success(), "{}", support::combined(&output));
    assert_eq!(
        row_of(&output, &repo),
        format!("> {} [main] !1 \u{25cf}2 \u{25cb}1 ?3", repo.display())
    );
    assert_eq!(
        row_of(&output, &clean),
        format!("  {} [clean]", clean.display()),
        "a clean row keeps its exact text, with no trailing space"
    );
}
