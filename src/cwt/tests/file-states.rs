//! The list that `cwt` prints shows the state of the files of each worktree at
//! the end of its row. These tests run the real binary against real
//! repositories.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

mod support;

use std::path::Path;

use tempfile::TempDir;

use gitscratch::testing::DetachedGitDirRepo;
use support::{add_worktree, cwt, git, make_repo, pin_git_config, row_of, Family};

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
        format!("> {} [main] !1 ●2 ○1 ?3", repo.display())
    );
    assert_eq!(
        row_of(&output, &clean),
        format!("  {} [clean]", clean.display()),
        "a clean row keeps its exact text, with no trailing space"
    );
}

/// A repository on `main` with one commit, and the row that `cwt` prints for it
/// after `change` ran. `change` gets the directory of the repository.
fn row_after(change: impl FnOnce(&Path)) -> String {
    let (_tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    change(&repo);
    let output = cwt(&repo, &[]);
    assert!(output.status.success(), "{}", support::combined(&output));
    row_of(&output, &repo)
}

#[test]
fn a_file_that_is_staged_and_unstaged_counts_in_both_marks() {
    let row = row_after(|repo| {
        write(repo, "README.md", "staged\n");
        git(repo, &["add", "README.md"]);
        write(repo, "README.md", "unstaged\n");
    });
    assert!(row.ends_with("[main] ●1 ○1"), "row was {row:?}");
}

#[test]
fn a_rename_counts_one_time() {
    let row = row_after(|repo| {
        git(repo, &["mv", "README.md", "renamed.md"]);
    });
    assert!(row.ends_with("[main] ●1"), "row was {row:?}");
}

#[test]
fn an_untracked_path_with_a_newline_counts_one_time() {
    let row = row_after(|repo| write(repo, "two\n? lines.txt", "x\n"));
    assert!(row.ends_with("[main] ?1"), "row was {row:?}");
}

#[test]
fn multibyte_paths_count_with_and_without_core_quote_path() {
    for quote_path in ["true", "false"] {
        let row = row_after(|repo| {
            git(repo, &["config", "core.quotePath", quote_path]);
            for name in [
                "\u{65e5}\u{672c}\u{8a9e}.txt",
                "\u{1f389}.txt",
                "caf\u{e9}.txt",
            ] {
                write(repo, name, "x\n");
            }
        });
        assert!(
            row.ends_with("[main] ?3"),
            "core.quotePath={quote_path}: row was {row:?}"
        );
    }
}

#[test]
fn each_row_of_a_family_shows_the_state_of_its_own_worktree() {
    let family = Family::build();
    write(&family.at("family-worktrees/feature"), "new.txt", "x\n");
    write(&family.at("family/child-a"), "staged.txt", "x\n");
    git(&family.at("family/child-a"), &["add", "staged.txt"]);
    write(
        &family.at("family/child-b-worktrees/beta"),
        "README.md",
        "changed\n",
    );

    let output = cwt(&family.at("family"), &[]);

    assert!(output.status.success(), "{}", support::combined(&output));
    let rows = [
        ("family-worktrees/feature", "[feature] ?1"),
        ("family/child-a", "[main] ●1"),
        ("family/child-b-worktrees/beta", "[beta] ○1"),
    ];
    for (path, end) in rows {
        let row = row_of(&output, &family.at(path));
        assert!(row.ends_with(end), "row of {path} was {row:?}");
    }
    for clean in ["family/child-b", "family/child-a-worktrees/shared"] {
        let row = row_of(&output, &family.at(clean));
        assert!(row.ends_with(']'), "row of {clean} was {row:?}");
    }
}

/// A yadm repository sets `status.showUntrackedFiles=no`. The row must obey
/// it, so a changed tracked file shows and an untracked file does not.
fn assert_yadm_row_hides_untracked_files(repo: &DetachedGitDirRepo) {
    repo.git(&["config", "status.showUntrackedFiles", "no"]);
    write(repo.work_tree(), "dotfile.txt", "changed\n");
    write(repo.work_tree(), "untracked.txt", "x\n");
    let git_dir = repo
        .git_dir()
        .canonicalize()
        .expect("failed to canonicalize");

    let output = cwt(&git_dir, &[]);

    assert!(output.status.success(), "{}", support::combined(&output));
    let row = row_of(&output, &git_dir);
    assert!(row.ends_with("[main] ○1"), "row was {row:?}");
}

#[test]
fn a_nested_yadm_layout_obeys_show_untracked_files() {
    assert_yadm_row_hides_untracked_files(&DetachedGitDirRepo::nested());
}

#[test]
fn a_yadm_layout_beside_its_work_tree_obeys_show_untracked_files() {
    assert_yadm_row_hides_untracked_files(&DetachedGitDirRepo::beside());
}

/// The lines of standard error of a run, as visible glyphs.
fn stderr_lines(output: &std::process::Output) -> Vec<String> {
    testcolor::strip_ansi(&String::from_utf8_lossy(&output.stderr))
        .lines()
        .map(str::to_string)
        .collect()
}

/// A repository `one` on `main` with three more worktrees: `gone` has no
/// directory, `broken` has an index that holds garbage, and `busy` has one
/// untracked file. Returns the paths of the repository and of the three
/// worktrees, in that order.
fn repository_with_unreadable_worktrees() -> (TempDir, [std::path::PathBuf; 4]) {
    let (tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    let mut dirs = vec![repo.clone()];
    for name in ["gone", "broken", "busy"] {
        add_worktree(&repo, &format!("../one-worktrees/{name}"), name);
        dirs.push(root.join("one-worktrees").join(name));
    }
    std::fs::remove_dir_all(&dirs[1]).expect("failed to remove a worktree");
    let index = git(
        &dirs[2],
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    let index = String::from_utf8_lossy(&index.stdout).trim().to_string();
    std::fs::write(&index, "this is not an index\n").expect("failed to write the index");
    write(&dirs[3], "untracked.txt", "x\n");
    let dirs: [std::path::PathBuf; 4] = dirs.try_into().expect("four directories");
    (tmp, dirs)
}

#[test]
fn a_read_that_fails_shows_status_unknown_and_warns_once_for_its_worktree() {
    let (_tmp, [repo, gone, broken, busy]) = repository_with_unreadable_worktrees();

    let output = cwt(&repo, &[]);

    assert!(output.status.success(), "{}", support::combined(&output));
    assert!(row_of(&output, &gone).ends_with("[gone] status unknown"));
    assert!(row_of(&output, &broken).ends_with("[broken] status unknown"));
    assert!(row_of(&output, &busy).ends_with("[busy] ?1"));
    let warnings = stderr_lines(&output);
    assert_eq!(warnings.len(), 2, "{warnings:?}");
    for worktree in [&gone, &broken] {
        let start = format!(
            "Warning: could not read the status of {}: ",
            worktree.display()
        );
        let own = warnings.iter().filter(|line| line.starts_with(&start));
        assert_eq!(own.count(), 1, "{warnings:?}");
    }

    let quiet = cwt(&repo, &["-q"]);
    assert_eq!(stderr_lines(&quiet), Vec::<String>::new());
    assert_eq!(support::stdout(&quiet), support::stdout(&output));
}

#[test]
fn a_worktree_that_lost_its_git_file_does_not_show_the_state_of_the_repository_around_it() {
    let (_tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    add_worktree(&repo, "inside", "inside");
    let inside = repo.join("inside");
    std::fs::remove_file(inside.join(".git")).expect("failed to remove the .git file");
    write(&inside, "left.txt", "x\n");

    let output = cwt(&repo, &[]);

    assert!(output.status.success(), "{}", support::combined(&output));
    let row = row_of(&output, &inside);
    assert!(row.ends_with("[inside] status unknown"), "row was {row:?}");
}
