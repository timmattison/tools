//! Tests that run the built `wb` binary with a command line that ends before
//! the first scan: the help, the version, and each usage error.
//!
//! These tests run on each platform. The tests that scan the processes of
//! this Mac are in `tests/dry-run.rs` (the dry run) and `tests/limit.rs`
//! (the limit).

use std::process::Output;

/// The path of the binary that cargo built for these tests.
const BIN: &str = env!("CARGO_BIN_EXE_wb");

/// The terminal width that each run states, so that the layout of the help
/// text does not change with the window of the person who runs the tests.
const COLUMNS: &str = "100";

/// The variable that makes `clap` paint its help and its errors on any output.
/// Each run sets it, so that each run reads the painted output that the
/// pre-commit hook reads. See "Colored Output in Tests" in CLAUDE.md.
const CLICOLOR_FORCE: &str = "CLICOLOR_FORCE";

/// The value of [`CLICOLOR_FORCE`] that turns the paint on.
const PAINT: &str = "1";

/// The exit code that clap gives for a usage error.
const USAGE_ERROR: i32 = 2;

/// Runs the binary with `args` and returns what it wrote and how it ended.
fn run(args: &[&str]) -> Output {
    childenv::fixture_command(BIN)
        .args(args)
        .env("COLUMNS", COLUMNS)
        .env(CLICOLOR_FORCE, PAINT)
        .output()
        .expect("the wb binary starts")
}

/// Gives the glyphs of `bytes` with each run of white space made one space, so
/// that a line break in the help text does not split a phrase.
fn one_line(bytes: &[u8]) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(bytes))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Asserts that `args` is a usage error, and returns the error text.
fn usage_error(args: &[&str]) -> String {
    let output = run(args);
    let stderr = one_line(&output.stderr);
    assert_eq!(
        output.status.code(),
        Some(USAGE_ERROR),
        "{args:?} is a usage error: {stderr}"
    );
    assert!(output.stdout.is_empty(), "{args:?} writes no report");
    stderr
}

#[test]
fn help_names_the_argument_and_each_flag() {
    let output = run(&["--help"]);
    let stdout = one_line(&output.stdout);

    assert!(output.status.success(), "--help exits 0: {stdout}");
    assert!(
        !stdout.contains("exit-after"),
        "the help hides the flag of the tests: {stdout}"
    );
    for part in [
        "Usage: wb",
        "<NAME>",
        "--cores <CORES>",
        "--percent <PERCENT>",
        "--dry-run",
        "150 is 1.5 cores",
        "as `top` shows it",
        "At most 31 bytes",
    ] {
        assert!(stdout.contains(part), "the help gives {part:?}: {stdout}");
    }
}

#[test]
fn version_gives_the_name_the_release_and_the_build() {
    let output = run(&["--version"]);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(output.status.success(), "--version exits 0: {stdout}");
    let opening = format!("wb {} (", env!("CARGO_PKG_VERSION"));
    let rest = stdout
        .trim_end()
        .strip_prefix(&opening)
        .unwrap_or_else(|| panic!("the version line names the tool: {stdout:?}"));
    let (hash, state) = rest
        .strip_suffix(')')
        .and_then(|inner| inner.split_once(", "))
        .unwrap_or_else(|| panic!("the version line has a hash and a state: {stdout:?}"));
    assert!(
        hash.len() == 7 || ["dev", "unknown"].contains(&hash),
        "a short hash, or dev in a build that is not a release build: {hash:?}"
    );
    assert!(
        ["clean", "dirty", "unknown"].contains(&state),
        "a state: {state:?}"
    );
}

#[test]
fn each_invalid_value_of_a_flag_is_a_usage_error_that_says_why() {
    for (args, why) in [
        (["node", "-c", "0", "--dry-run"], "above zero"),
        (["node", "-c", "-1", "--dry-run"], "above zero"),
        (["node", "-p", "-150", "--dry-run"], "above zero"),
        (["node", "-c", "nan", "--dry-run"], "finite"),
        (["node", "-p", "inf", "--dry-run"], "finite"),
        (["node", "-c", "one", "--dry-run"], "not a number"),
    ] {
        let stderr = usage_error(&args);
        assert!(stderr.contains(why), "{args:?} says {why:?}: {stderr}");
    }
}

#[test]
fn both_flags_and_no_flag_are_usage_errors() {
    usage_error(&["node", "-c", "1", "-p", "100", "--dry-run"]);
    usage_error(&["node", "--dry-run"]);
}

#[test]
fn exit_after_takes_whole_seconds_above_zero() {
    for value in ["0", "1.5", "soon"] {
        let stderr = usage_error(&["node", "-c", "1", "--exit-after", value]);
        assert!(
            stderr.contains("--exit-after"),
            "the error names it: {stderr}"
        );
    }
}

#[test]
fn a_name_over_31_bytes_is_a_usage_error_that_gives_the_limit() {
    let long = "n".repeat(32);
    let stderr = usage_error(&[&long, "-c", "1", "--dry-run"]);
    assert!(stderr.contains("at most 31 bytes"), "the limit: {stderr}");
}

#[test]
fn an_empty_name_is_a_usage_error() {
    let stderr = usage_error(&["", "-c", "1", "--dry-run"]);
    assert!(stderr.contains("empty"), "the reason: {stderr}");
}

/// On a platform other than macOS, a valid command line gets the message
/// that `wb` supports only macOS, and the exit code 1: the dry run and the
/// limit.
#[cfg(not(target_os = "macos"))]
#[test]
fn another_platform_gets_the_macos_only_message() {
    for args in [&["node", "-c", "1", "--dry-run"][..], &["node", "-c", "1"]] {
        let output = run(args);
        let stderr = one_line(&output.stderr);
        assert_eq!(output.status.code(), Some(1), "{args:?} exits 1: {stderr}");
        assert_eq!(stderr, "wb supports only macOS.", "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
    }
}

#[test]
fn help_shows_status_and_hides_the_state_directory_flag() {
    let output = run(&["--help"]);
    let stdout = one_line(&output.stdout);

    assert!(output.status.success(), "--help exits 0: {stdout}");
    assert!(
        stdout.contains("--status"),
        "the help gives --status: {stdout}"
    );
    assert!(
        stdout.contains("--release"),
        "the help gives --release: {stdout}"
    );
    assert!(
        !stdout.contains("state-dir"),
        "the help hides the flag of the tests: {stdout}"
    );
}

/// With a state directory and a system directory that do not exist,
/// `wb --status` limits nothing. The test gives both directories, so that a
/// run file in the real system directory does not change the result. On
/// macOS only, because another platform prints the macOS-only message.
#[cfg(target_os = "macos")]
#[test]
fn status_with_no_state_directory_says_that_wb_limits_nothing() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let missing = directory.path().join("missing");
    let output = childenv::fixture_command(BIN)
        .arg("--status")
        .arg("--state-dir")
        .arg(&missing)
        .arg("--system-state-dir")
        .arg(directory.path().join("system"))
        .env("COLUMNS", COLUMNS)
        .output()
        .expect("the wb binary starts");
    let stdout = testcolor::strip_ansi(&String::from_utf8_lossy(&output.stdout));

    assert_eq!(output.status.code(), Some(0), "{stdout}");
    assert_eq!(stdout.trim_end(), wb::status::NOTHING_LIMITED);
    assert!(output.stderr.is_empty(), "no error text");
}

/// The refusal that `wb` gives for a name on the protected list.
#[cfg(target_os = "macos")]
const WINDOW_SERVER_REFUSAL: &str = "wb: WindowServer is a protected system process, thus wb does \
                                     not limit it. To limit it anyway, give --allow-system. wb \
                                     --help shows the protected list.\n";

/// A name on the protected list gets exit 2 and the refusal. No run file is
/// made, thus no limit starts and no signal goes out.
#[cfg(target_os = "macos")]
#[test]
fn a_protected_name_is_refused_before_wb_touches_anything() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let state = directory.path().join("state");
    let output = childenv::fixture_command(BIN)
        .args(["WindowServer", "-p", "1", "--exit-after", "3"])
        .arg("--state-dir")
        .arg(&state)
        .output()
        .expect("the wb binary starts");

    assert_eq!(output.status.code(), Some(USAGE_ERROR));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        WINDOW_SERVER_REFUSAL
    );
    assert!(output.stdout.is_empty(), "no report");
    assert!(!state.exists(), "no run file was made");
}

/// The dry run refuses a protected name too.
#[cfg(target_os = "macos")]
#[test]
fn the_dry_run_of_a_protected_name_is_refused() {
    let output = childenv::fixture_command(BIN)
        .args(["WindowServer", "-p", "1", "--dry-run", "--exit-after", "3"])
        .output()
        .expect("the wb binary starts");

    assert_eq!(output.status.code(), Some(USAGE_ERROR));
    assert_eq!(
        String::from_utf8_lossy(&output.stderr),
        WINDOW_SERVER_REFUSAL
    );
    assert!(output.stdout.is_empty(), "no report");
}

/// `--allow-system` lifts the refusal.
#[cfg(target_os = "macos")]
#[test]
fn allow_system_lifts_the_refusal_of_a_protected_name() {
    let output = childenv::fixture_command(BIN)
        .args([
            "logd",
            "-c",
            "1",
            "--dry-run",
            "--allow-system",
            "--exit-after",
            "2",
        ])
        .output()
        .expect("the wb binary starts");

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
