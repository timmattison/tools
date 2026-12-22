//! What ends `beta record`, and what it saves then.

use crate::terminal::{Hangup, Run, READY};

/// A program that waits, with a child in its process group. The `sleep` ends by
/// itself, so a failed test leaves nothing behind for long.
const WAITING: &str = r#"#!/bin/sh
sleep 300 &
echo "$$ $!" > "$0.pids"
echo READY
wait
"#;

/// Starts a recording of [`WAITING`], and waits until the program runs.
fn start_waiting() -> Run {
    let mut run = Run::start(WAITING, Hangup::Default);
    run.wait_for(READY);
    run
}

/// Asserts that the run exits with `code`, that it saved the output of
/// [`WAITING`], and that no process of the program stays.
fn assert_stopped(mut run: Run, code: i32) {
    run.assert_exit_code(code);
    assert!(run.recorded_output().contains(READY));
    run.assert_no_program_stays();
}

/// A closed terminal window, a dropped SSH session, and a killed tmux pane send
/// SIGHUP, and the terminal is gone immediately after it.
#[test]
fn a_hangup_saves_the_recording_and_ends_the_program() {
    let mut run = start_waiting();
    run.signal(libc::SIGHUP);
    run.close_terminal();
    assert_stopped(run, 129);
}

#[test]
fn a_sigterm_saves_the_recording_and_ends_the_program() {
    let run = start_waiting();
    run.signal(libc::SIGTERM);
    assert_stopped(run, 143);
}

/// The Ctrl-C key does not send this signal, because `beta record` sets the
/// terminal to raw mode. A `kill -INT` from a different process sends it.
#[test]
fn a_sigint_saves_the_recording_and_ends_the_program() {
    let run = start_waiting();
    run.signal(libc::SIGINT);
    assert_stopped(run, 130);
}
