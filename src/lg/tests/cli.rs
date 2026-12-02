//! End-to-end tests of the command line of lg.
//!
//! Each run gets an `LG_DIR` that does not exist, as a guard: no test here
//! contacts a daemon or touches `/var/tmp/lg`.

#![cfg(unix)]

use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Runs the binary with a unique missing `LG_DIR`.
fn lg(args: &[&str]) -> Output {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = format!(
        "/tmp/lg-cli-{}-{nanos}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    );
    let mut command: Command = childenv::fixture_command(env!("CARGO_BIN_EXE_lg"));
    command
        .args(args)
        .env("LG_DIR", &dir)
        .env("LG_LIFE_LIMIT", "60")
        .stdin(Stdio::null());
    let output = command.output().expect("lg must start");
    assert!(
        !std::path::Path::new(&dir).exists(),
        "a usage test made {dir}"
    );
    output
}

fn assert_usage_error(args: &[&str]) {
    let output = lg(args);
    assert_eq!(
        output.status.code(),
        Some(2),
        "{args:?} must exit 2, stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn a_count_of_zero_is_a_usage_error() {
    assert_usage_error(&["-c", "0"]);
}

#[test]
fn a_timeout_of_zero_is_a_usage_error() {
    assert_usage_error(&["--timeout", "0"]);
}

#[test]
fn a_pid_of_zero_is_a_usage_error() {
    assert_usage_error(&["--pid", "0"]);
}

#[test]
fn all_without_stop_is_a_usage_error() {
    assert_usage_error(&["--all"]);
}

#[test]
fn json_with_a_count_is_a_usage_error() {
    assert_usage_error(&["--json", "-c", "1"]);
}

#[test]
fn stop_with_a_count_is_a_usage_error() {
    assert_usage_error(&["--stop", "-c", "1"]);
}

#[test]
fn stop_with_a_name_and_a_pid_is_a_usage_error() {
    assert_usage_error(&["--stop", "--name", "x", "--pid", "1"]);
}

#[test]
fn stop_all_with_a_name_is_a_usage_error() {
    assert_usage_error(&["--stop", "--all", "--name", "x"]);
}

#[test]
fn an_empty_name_is_a_usage_error() {
    assert_usage_error(&["--name", ""]);
}

#[test]
fn a_name_with_a_space_is_a_usage_error() {
    assert_usage_error(&["--name", "a b"]);
}

#[test]
fn version_starts_with_the_name_and_the_version() {
    let output = lg(&["--version"]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.starts_with("lg 0.1.0 ("), "{text}");
}

#[test]
fn help_lists_the_exit_codes() {
    let output = lg(&["--help"]);
    assert_eq!(output.status.code(), Some(0));
    let text = String::from_utf8_lossy(&output.stdout);
    for code in ["0", "1", "2", "3"] {
        assert!(
            text.lines()
                .any(|l| l.trim_start().starts_with(&format!("{code}  "))),
            "no line for exit code {code}: {text}"
        );
    }
}
