//! Tests that run the built `rr` binary: the help of the options that `rr`
//! shares with `nodenuke` and `cdknuke`, and the words of a dry run.
//!
//! A dry run runs no `cargo clean`, thus no test here starts cargo.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Output;

use repowalker::cleanup::{DRY_RUN_END, DRY_RUN_START, FLAG_HELP};

/// The path of the binary that cargo built for these tests.
const BIN: &str = env!("CARGO_BIN_EXE_rr");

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
        .expect("the rr binary starts")
}

/// The visible glyphs of `bytes`, with each run of white space made one space,
/// so that a help line that wraps reads the same as one that does not.
fn one_line(bytes: &[u8]) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(bytes))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// A temporary directory with the given prefix, and its resolved path.
///
/// The binary reads its current directory from the operating system, which
/// gives the resolved path. macOS reaches the temporary directory through a
/// symbolic link (`/var` is `/private/var`), thus the tests compare against
/// the resolved path.
fn temp_dir(prefix: &str) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::Builder::new()
        .prefix(prefix)
        .tempdir()
        .expect("create a temporary directory");
    let root = dir
        .path()
        .canonicalize()
        .expect("resolve the temporary directory");
    (dir, root)
}

#[test]
fn help_names_each_shared_option_with_the_shared_text() {
    let (_dir, root) = temp_dir("rr-help-");
    let output = run_in(&root, &["--help"]);
    let help = one_line(&output.stdout);

    assert!(output.status.success(), "--help exits 0: {help}");
    for (flag, text) in FLAG_HELP {
        assert!(
            help.contains(&format!("{flag} {text}")),
            "the help gives {flag} with the shared text {text:?}: {help}"
        );
    }
}

#[test]
fn a_dry_run_prints_the_shared_lines_and_cleans_nothing() {
    let (_dir, root) = temp_dir("rr-dry-run-");
    let build = root.join("target").join("debug").join("build.bin");
    fs::write(root.join("Cargo.toml"), "[package]\nname = \"fixture\"\n")
        .expect("write Cargo.toml");
    fs::create_dir_all(build.parent().expect("the build file has a parent"))
        .expect("create target/debug");
    fs::write(&build, [0_u8; 64]).expect("write the build file");

    let output = run_in(&root, &["--no-root", "--dry-run"]);
    let stdout = testcolor::strip_ansi(&String::from_utf8_lossy(&output.stdout));
    let lines: Vec<&str> = stdout.lines().collect();

    assert!(output.status.success(), "the dry run exits 0: {stdout}");
    for expected in [
        DRY_RUN_START.to_string(),
        format!("Would clean: {}", root.display()),
        DRY_RUN_END.to_string(),
    ] {
        assert!(
            lines.contains(&expected.as_str()),
            "the dry run prints the line {expected:?}: {stdout}"
        );
    }
    assert!(build.exists(), "a dry run cleans nothing");
}
