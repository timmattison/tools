//! What `stopsignals` does in a process that starts with a real disposition.
//!
//! A disposition belongs to a whole process, and `cargo test` runs the tests of
//! one binary on many threads. Each test here thus starts a child and asserts
//! on what the child reports. The child is this test binary again: [`child`]
//! does nothing in a usual run, and does its work when the variable
//! [`MODE_VARIABLE`] selects a mode.

#![cfg(unix)]

use std::ffi::c_int;
use std::io::Write;
use std::os::unix::process::CommandExt;
use std::process::{ExitStatus, Stdio};

use libc::{SIGHUP, SIGINT, SIGTERM};
use stopsignals::testing::start_with_dispositions;

/// The variable that selects what [`child`] does.
const MODE_VARIABLE: &str = "STOPSIGNALS_TEST_MODE";

/// The mode that reports `signals_to_read()`.
const LIST: &str = "list";

/// The text before each report of a child. The test harness writes lines of
/// its own to the same stream.
const REPORT: &str = "stopsignals-child: ";

/// The seconds after which the kernel ends a child that hangs.
const ALARM_SECONDS: u32 = 60;

/// What a child did.
struct Ended {
    /// How the child ended.
    status: ExitStatus,
    /// Each report of the child, in order.
    reports: Vec<String>,
}

/// Runs a child in `mode`, with each signal of `ignored` set to ignore.
fn run(mode: &str, ignored: &[c_int]) -> Ended {
    let mut command = child_command(mode);
    start_with_dispositions(&mut command, ignored);
    finish(command)
}

/// Gives the command that starts this test binary as a child in `mode`.
fn child_command(mode: &str) -> std::process::Command {
    let mut command =
        childenv::fixture_command(std::env::current_exe().expect("the path of this test binary"));
    command
        .args(["--exact", "child", "--test-threads=1", "--nocapture"])
        .env(MODE_VARIABLE, mode)
        .stdin(Stdio::null());
    command
}

/// Runs `command` to its end, and reads the reports of the child.
fn finish(mut command: std::process::Command) -> Ended {
    let output = command.output().expect("start the child");
    let reports = String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix(REPORT))
        .map(str::to_owned)
        .collect();
    Ended {
        status: output.status,
        reports,
    }
}

/// Writes one report. The new line before it ends the line that the harness
/// started with the name of the test.
fn report(text: &str) {
    let mut out = std::io::stdout().lock();
    write!(out, "\n{REPORT}{text}\n").expect("write the report");
    out.flush().expect("flush the report");
}

/// Writes `signals` as numbers with a space between them.
fn numbers(signals: &[c_int]) -> String {
    signals
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join(" ")
}

/// The child of each test here. A run with no mode does nothing.
#[test]
fn child() {
    let Ok(mode) = std::env::var(MODE_VARIABLE) else {
        return;
    };
    // SAFETY: `alarm` takes one integer and sets only the timer of this process.
    unsafe { libc::alarm(ALARM_SECONDS) };
    match mode.as_str() {
        LIST => report(&numbers(&stopsignals::signals_to_read())),
        other => panic!("unknown mode {other}"),
    }
}

#[test]
fn with_no_ignored_signal_each_stop_signal_is_read() {
    let ended = run(LIST, &[]);
    assert_eq!(ended.reports, [numbers(&[SIGHUP, SIGINT, SIGTERM])]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

/// `nohup` starts its child with SIGHUP set to ignore.
#[test]
fn a_hangup_that_the_parent_ignores_is_not_read() {
    let ended = run(LIST, &[SIGHUP]);
    assert_eq!(ended.reports, [numbers(&[SIGINT, SIGTERM])]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

#[test]
fn a_child_with_each_stop_signal_ignored_reads_nothing() {
    let ended = run(LIST, &[SIGHUP, SIGINT, SIGTERM]);
    assert_eq!(ended.reports, [""]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

/// A shell sets SIGINT to ignore for a job in the background, and `nohup` sets
/// SIGHUP to ignore. A test run under one of them gives that state to each
/// child, so the helper must put each stop signal back to its default action.
#[test]
fn a_child_starts_from_the_default_action_whatever_its_parent_ignores() {
    let mut command = child_command(LIST);
    // SAFETY: the closure runs in the child between the fork and the exec.
    // `signal` is async-signal-safe, and the closure allocates nothing.
    unsafe {
        command.pre_exec(|| {
            for signal in [SIGHUP, SIGINT, SIGTERM] {
                if libc::signal(signal, libc::SIG_IGN) == libc::SIG_ERR {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    start_with_dispositions(&mut command, &[]);

    let ended = finish(command);
    assert_eq!(ended.reports, [numbers(&[SIGHUP, SIGINT, SIGTERM])]);
}
