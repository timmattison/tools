//! The list that `cwt` prints shows the state of the files of each worktree at
//! the end of its row. These tests run the real binary against real
//! repositories.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.

use std::ffi::OsStr;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use tempfile::TempDir;

use crate::support::{
    add_worktree, cwt, cwt_with_env, git, make_repo, path_with_first, pin_git_config, real_git,
    row_of, Family,
};
use gitscratch::testing::DetachedGitDirRepo;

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

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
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
    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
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

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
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

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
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

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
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
    assert_eq!(
        crate::support::stdout(&quiet),
        crate::support::stdout(&output)
    );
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

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
    let row = row_of(&output, &inside);
    assert!(row.ends_with("[inside] status unknown"), "row was {row:?}");
}

/// A `git` that never answers a `status` and runs the real `git` otherwise.
const SLOW_STATUS_GIT: &str = r#"#!/bin/sh
case " $* " in
  *" status "*) exec sleep 120 ;;
esac
exec '@REAL@' "$@"
"#;

#[test]
fn a_status_that_does_not_answer_in_time_shows_status_unknown_and_ends_the_run() {
    let (_tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    let wrapper = TempDir::new().expect("failed to create the wrapper directory");
    gitscratch::testing::executable::write_executable(
        wrapper.path().join("git"),
        SLOW_STATUS_GIT.replace("@REAL@", &real_git().display().to_string()),
    )
    .expect("failed to write the git wrapper");
    let path = path_with_first(&[wrapper.path()]);

    let started = std::time::Instant::now();
    let output = cwt_with_env(
        &repo,
        &[],
        &[
            ("PATH", path.to_str().expect("PATH is not UTF-8")),
            ("CWT_STATUS_TIMEOUT", "1"),
        ],
    );

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
    assert!(
        started.elapsed() < testwait::EVENT_BOUND,
        "the run took {:?}",
        started.elapsed()
    );
    assert!(row_of(&output, &repo).ends_with("[main] status unknown"));
    assert_eq!(
        stderr_lines(&output),
        [format!(
            "Warning: could not read the status of {}: git did not answer in 1s",
            repo.display()
        )]
    );
}

#[test]
fn a_bad_status_limit_warns_once_and_the_list_still_prints() {
    let (_tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");

    let output = cwt_with_env(&repo, &[], &[("CWT_STATUS_TIMEOUT", "abc")]);

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
    let lines = stderr_lines(&output);
    let own: Vec<&String> = lines
        .iter()
        .filter(|line| line.contains("CWT_STATUS_TIMEOUT"))
        .collect();
    assert_eq!(own.len(), 1, "{lines:?}");
    assert!(own[0].contains("\"abc\""), "{lines:?}");
    assert!(row_of(&output, &repo).starts_with("> "));
}

#[test]
fn a_status_limit_that_is_not_utf_8_warns_once() {
    let (_tmp, root) = scratch();
    make_repo(&root, "main");
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_cwt"));
    command
        .current_dir(&root)
        .env("CWT_STATUS_TIMEOUT", OsStr::from_bytes(b"3\xff"));
    let output = pin_git_config(&mut command).output().expect("no cwt");
    let lines = stderr_lines(&output);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("CWT_STATUS_TIMEOUT"), "{lines:?}");
}

#[test]
fn only_the_list_reads_the_state_of_the_files() {
    let (_tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    for (index, branch) in ["feature-a", "feature-b"].iter().enumerate() {
        add_worktree(&repo, &format!("../one-worktrees/w{index}"), branch);
    }
    let here = root.join("one-worktrees/w0");
    let no_main = root.join("no-main");
    make_repo(&no_main, "trunk");

    let cases: [(&std::path::Path, &[&str], i32); 7] = [
        (&here, &["w1"], 0),
        (&here, &["-f"], 0),
        (&here, &["-p"], 0),
        (&here, &["-m"], 0),
        (&here, &["no-such-worktree"], 3),
        (&here, &["feature"], 6),
        (&no_main, &["-m"], 3),
    ];
    for (dir, args, exit_code) in cases {
        let shim = gitscratch::testing::git_shim::GitShim::new(&[]);
        let path = shim.path_variable();
        let output = cwt_with_env(
            dir,
            args,
            &[("PATH", path.to_str().expect("PATH is not UTF-8"))],
        );
        assert_eq!(
            crate::support::code(&output),
            exit_code,
            "cwt {args:?}: {}",
            crate::support::combined(&output)
        );
        let reads = shim
            .calls()
            .iter()
            .filter(|call| call.has_arguments(&["status"]))
            .count();
        assert_eq!(reads, 0, "cwt {args:?} ran git status");
    }

    // The positive control: the list reads each worktree one time.
    let shim = gitscratch::testing::git_shim::GitShim::new(&[]);
    let path = shim.path_variable();
    let output = cwt_with_env(
        &here,
        &[],
        &[("PATH", path.to_str().expect("PATH is not UTF-8"))],
    );
    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
    let calls = shim.calls();
    for worktree in [repo, here, root.join("one-worktrees/w1")] {
        let own = calls
            .iter()
            .filter(|call| {
                call.has_arguments(&["status"])
                    && call.has_arguments(&["-C", &worktree.display().to_string()])
            })
            .count();
        assert_eq!(own, 1, "git status calls for {}", worktree.display());
    }
}

/// Sets the modification time of the file `name` of `dir` to a date in 2001,
/// and leaves its text as it is.
fn make_stale(dir: &Path, name: &str) {
    let file = std::fs::File::options()
        .write(true)
        .open(dir.join(name))
        .expect("failed to open a file");
    file.set_modified(std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000_000))
        .expect("failed to set the modification time");
}

/// The bytes of the index of the worktree at `dir`.
fn index_bytes(dir: &Path) -> Vec<u8> {
    let path = git(
        dir,
        &["rev-parse", "--path-format=absolute", "--git-path", "index"],
    );
    let path = String::from_utf8_lossy(&path.stdout).trim().to_string();
    std::fs::read(path).expect("failed to read the index")
}

#[test]
fn the_list_does_not_write_the_index() {
    let (_tmp, root) = scratch();
    let repo = root.join("one");
    make_repo(&repo, "main");
    add_worktree(&repo, "../one-worktrees/linked", "linked");
    let linked = root.join("one-worktrees/linked");
    let dirs = [&repo, &linked];
    for dir in dirs {
        make_stale(dir, "README.md");
    }
    let before: Vec<Vec<u8>> = dirs.iter().map(|dir| index_bytes(dir)).collect();

    let output = cwt(&repo, &[]);

    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );
    assert!(row_of(&output, &repo).ends_with("[main]"));
    assert!(row_of(&output, &linked).ends_with("[linked]"));
    let after: Vec<Vec<u8>> = dirs.iter().map(|dir| index_bytes(dir)).collect();
    assert_eq!(before, after, "the list wrote an index");

    // The positive control: a plain `git status` refreshes each index, so the
    // setup above does make an index that a careless read would write.
    for (dir, bytes) in dirs.iter().zip(&before) {
        git(dir, &["status"]);
        assert_ne!(
            &index_bytes(dir),
            bytes,
            "git status left {} alone",
            dir.display()
        );
    }
}

#[test]
fn the_help_describes_the_marks_the_unknown_status_and_the_time_limit() {
    let (_tmp, root) = scratch();
    let output = cwt(&root, &["--help"]);
    assert!(
        output.status.success(),
        "{}",
        crate::support::combined(&output)
    );

    let help = crate::support::stdout(&output);
    for text in [
        "!N",
        "●N",
        "○N",
        "?N",
        "status unknown",
        "CWT_STATUS_TIMEOUT",
    ] {
        assert!(
            help.contains(text),
            "the help does not hold {text:?}:\n{help}"
        );
    }
}
