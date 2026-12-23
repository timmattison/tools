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
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use libc::{SIGHUP, SIGINT, SIGTERM};
use stopsignals::testing::start_with_dispositions;
use stopsignals::PartialFile;

/// The variable that selects what [`child`] does.
const MODE_VARIABLE: &str = "STOPSIGNALS_TEST_MODE";

/// The mode that reports `signals_to_read()`.
const LIST: &str = "list";

/// The mode that registers with `iterator()`, raises each signal of
/// [`RAISE_VARIABLE`], and reports the first signal that arrived, or
/// [`NO_ITERATOR`].
const ITERATOR: &str = "iterator";

/// The mode that registers with `register_flag()`, and reports the flag after
/// each signal of [`RAISE_VARIABLE`].
const FLAG: &str = "flag";

/// The mode that registers with `register_flag_then_exit()`, and reports the
/// flag after each signal of [`RAISE_VARIABLE`].
const FLAG_THEN_EXIT: &str = "flag-then-exit";

/// The mode that does the same as [`FLAG_THEN_EXIT`], but registers with
/// `register_flag_then_exit_with_partial_file()`. The child makes the file of
/// [`FILE_VARIABLE`], thus it is a partial file of the child.
const PARTIAL: &str = "partial";

/// The mode that does the same as [`PARTIAL`], but the child did not make the
/// file.
const PARTIAL_NOT_BEGUN: &str = "partial-not-begun";

/// The mode that does the same as [`PARTIAL`], but the file is complete before
/// the first signal.
const PARTIAL_KEPT: &str = "partial-kept";

/// The mode that waits in `first_stop_signal()`, raises each signal of
/// [`RAISE_VARIABLE`], and reports the signal that the wait gave.
const FIRST: &str = "first";

/// The mode that does the same as [`FIRST`], but stops the wait after
/// [`QUIET`] and then reports [`NO_SIGNAL`].
const FIRST_WITHIN_QUIET: &str = "first-within-quiet";

/// The time that a child waits to see that nothing arrives.
const QUIET: Duration = Duration::from_millis(300);

/// The mode that registers with `StopSignals::register()`, raises each signal
/// of [`RAISE_VARIABLE`], and reports the signal of each of two calls of
/// `recv`.
const EACH: &str = "each";

/// The variable that holds the signals that [`child`] raises, as numbers with
/// a space between them.
const RAISE_VARIABLE: &str = "STOPSIGNALS_TEST_RAISE";

/// The variable that holds the path of the output file of [`child`].
const FILE_VARIABLE: &str = "STOPSIGNALS_TEST_FILE";

/// The report of a child whose `iterator()` gave `None`.
const NO_ITERATOR: &str = "no iterator";

/// The report of a child whose `first_stop_signal()` gave nothing.
const NO_SIGNAL: &str = "no signal";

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

/// Runs a child in `mode`, with each signal of `ignored` set to ignore. The
/// child raises each signal of `raised`, in order.
fn run(mode: &str, ignored: &[c_int], raised: &[c_int]) -> Ended {
    let mut command = child_command(mode);
    command.env(RAISE_VARIABLE, numbers(raised));
    start_with_dispositions(&mut command, ignored);
    finish(command)
}

/// Runs a child in `mode`, as [`run`] does, with an output file. In
/// [`PARTIAL_NOT_BEGUN`] the file is there before the child starts. In each
/// other mode, the child makes it. Gives what the child did, and whether the
/// file is still there.
fn run_over_a_file(mode: &str, ignored: &[c_int], raised: &[c_int]) -> (Ended, bool) {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let path = directory.path().join("output");
    if mode == PARTIAL_NOT_BEGUN {
        std::fs::write(&path, "content").expect("make the output file");
    }
    let mut command = child_command(mode);
    command
        .env(RAISE_VARIABLE, numbers(raised))
        .env(FILE_VARIABLE, &path);
    start_with_dispositions(&mut command, ignored);
    let ended = finish(command);
    (ended, path.exists())
}

/// Gives the command that starts this test binary as a child in `mode`.
fn child_command(mode: &str) -> Command {
    let mut command =
        childenv::fixture_command(std::env::current_exe().expect("the path of this test binary"));
    command
        .args(["--exact", "child", "--test-threads=1", "--nocapture"])
        .env(MODE_VARIABLE, mode)
        .stdin(Stdio::null());
    command
}

/// Runs `command` to its end, and reads the reports of the child.
fn finish(mut command: Command) -> Ended {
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

/// Gives the signals that the child raises.
fn signals_to_raise() -> Vec<c_int> {
    std::env::var(RAISE_VARIABLE)
        .unwrap_or_default()
        .split_whitespace()
        .map(|number| number.parse().expect("the number of a signal"))
        .collect()
}

/// Sends `signal` to this process. The handler runs before the call returns.
fn raise(signal: c_int) {
    // SAFETY: `raise` takes one integer and touches no memory of this process.
    let failed = unsafe { libc::raise(signal) } != 0;
    assert!(!failed, "raise {signal}");
}

/// Raises each signal of [`RAISE_VARIABLE`], and reports `flag` after each one.
fn raise_and_report(flag: &AtomicBool) {
    for signal in signals_to_raise() {
        raise(signal);
        report(&flag.load(Ordering::SeqCst).to_string());
    }
}

/// Waits in `first_stop_signal()` for one of the signals that this process
/// raises, and gives its number. Gives `None` when `bound` ends first.
fn wait_for_the_first_signal(bound: Option<Duration>) -> Option<c_int> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let mut first = std::pin::pin!(stopsignals::first_stop_signal());
        // The first poll registers the signals. A raise before it ends the
        // process.
        tokio::select! {
            biased;
            early = &mut first => return Some(early.expect("register the signals")),
            () = std::future::ready(()) => {}
        }
        signals_to_raise().into_iter().for_each(raise);
        let arrived = match bound {
            Some(bound) => tokio::time::timeout(bound, first).await.ok()?,
            None => first.await,
        };
        Some(arrived.expect("wait for a signal"))
    })
}

/// Registers with `StopSignals`, raises each signal of [`RAISE_VARIABLE`], and
/// then reports the signal of each of two calls of `recv`. Each raised signal is
/// thus ready before the first call. A call that never returns ends with the
/// alarm of the child.
fn raise_and_receive_two_signals() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let mut signals = stopsignals::StopSignals::register().expect("register the signals");
        signals_to_raise().into_iter().for_each(raise);
        for _ in 0..2 {
            report(&signals.recv().await.to_string());
        }
    });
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
        ITERATOR => match stopsignals::iterator().expect("register the signals") {
            Some(mut signals) => {
                signals_to_raise().into_iter().for_each(raise);
                let first = signals.forever().next().expect("a signal arrives");
                report(&first.to_string());
            }
            None => {
                signals_to_raise().into_iter().for_each(raise);
                report(NO_ITERATOR);
            }
        },
        FLAG => {
            let flag = Arc::new(AtomicBool::new(false));
            stopsignals::register_flag(&flag).expect("register the flag");
            raise_and_report(&flag);
        }
        FLAG_THEN_EXIT => {
            let flag = Arc::new(AtomicBool::new(false));
            stopsignals::register_flag_then_exit(&flag).expect("register the flag");
            raise_and_report(&flag);
        }
        PARTIAL | PARTIAL_NOT_BEGUN | PARTIAL_KEPT => {
            let path = std::env::var_os(FILE_VARIABLE).expect("the path of the output file");
            let partial = PartialFile::new(path.as_ref()).expect("a path with no NUL");
            if mode != PARTIAL_NOT_BEGUN {
                drop(partial.create().expect("make the output file"));
            }
            if mode == PARTIAL_KEPT {
                partial.keep();
            }
            let flag = Arc::new(AtomicBool::new(false));
            stopsignals::register_flag_then_exit_with_partial_file(&flag, &partial)
                .expect("register the flag");
            raise_and_report(&flag);
        }
        FIRST | FIRST_WITHIN_QUIET => {
            let bound = (mode == FIRST_WITHIN_QUIET).then_some(QUIET);
            match wait_for_the_first_signal(bound) {
                Some(signal) => report(&signal.to_string()),
                None => report(NO_SIGNAL),
            }
        }
        EACH => raise_and_receive_two_signals(),
        other => panic!("unknown mode {other}"),
    }
}

#[test]
fn with_no_ignored_signal_each_stop_signal_is_read() {
    let ended = run(LIST, &[], &[]);
    assert_eq!(ended.reports, [numbers(&[SIGHUP, SIGINT, SIGTERM])]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

/// `nohup` starts its child with SIGHUP set to ignore.
#[test]
fn a_hangup_that_the_parent_ignores_is_not_read() {
    let ended = run(LIST, &[SIGHUP], &[]);
    assert_eq!(ended.reports, [numbers(&[SIGINT, SIGTERM])]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

#[test]
fn a_child_with_each_stop_signal_ignored_reads_nothing() {
    let ended = run(LIST, &[SIGHUP, SIGINT, SIGTERM], &[]);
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

#[test]
fn the_iterator_gives_each_stop_signal() {
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        let ended = run(ITERATOR, &[], &[signal]);
        assert_eq!(ended.reports, [signal.to_string()], "signal {signal}");
        assert!(ended.status.success(), "{:?}", ended.status);
    }
}

/// The hangup arrives first and has no effect. The SIGTERM after it is the
/// first signal that the iterator gives.
#[test]
fn the_iterator_does_not_give_a_hangup_that_the_parent_ignores() {
    let ended = run(ITERATOR, &[SIGHUP], &[SIGHUP, SIGTERM]);
    assert_eq!(ended.reports, [SIGTERM.to_string()]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

#[test]
fn there_is_no_iterator_when_the_parent_ignores_each_stop_signal() {
    let all = [SIGHUP, SIGINT, SIGTERM];
    let ended = run(ITERATOR, &all, &all);
    assert_eq!(ended.reports, [NO_ITERATOR]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

#[test]
fn each_stop_signal_sets_the_flag_and_a_second_one_does_not_end_the_process() {
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        let ended = run(FLAG, &[], &[signal, signal]);
        assert_eq!(ended.reports, ["true", "true"], "signal {signal}");
        assert!(ended.status.success(), "{:?}", ended.status);
    }
}

#[test]
fn a_hangup_that_the_parent_ignores_does_not_set_the_flag() {
    let ended = run(FLAG, &[SIGHUP], &[SIGHUP, SIGINT]);
    assert_eq!(ended.reports, ["false", "true"]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

/// The second signal ends the process with the status of its own number. Both
/// orders of two different signals show that the flag is one for all of them.
#[test]
fn the_first_signal_sets_the_flag_and_a_second_one_exits_with_its_status() {
    for (first, second) in [
        (SIGHUP, SIGHUP),
        (SIGINT, SIGINT),
        (SIGTERM, SIGTERM),
        (SIGHUP, SIGTERM),
        (SIGTERM, SIGINT),
    ] {
        let ended = run(FLAG_THEN_EXIT, &[], &[first, second]);
        assert_eq!(ended.reports, ["true"], "signal {first}, then {second}");
        assert_eq!(
            ended.status.code(),
            Some(stopsignals::exit_status(second)),
            "signal {first}, then {second}: {:?}",
            ended.status
        );
    }
}

/// Two hangups that the parent ignores count as no signal at all, thus the
/// first SIGTERM after them only sets the flag.
#[test]
fn a_hangup_that_the_parent_ignores_is_not_the_first_signal() {
    let ended = run(
        FLAG_THEN_EXIT,
        &[SIGHUP],
        &[SIGHUP, SIGHUP, SIGTERM, SIGTERM],
    );
    assert_eq!(ended.reports, ["false", "false", "true"]);
    assert_eq!(
        ended.status.code(),
        Some(stopsignals::exit_status(SIGTERM)),
        "{:?}",
        ended.status
    );
}

/// A second hangup is the end of a terminal, and no person sees the file that
/// stays. A second SIGINT or SIGTERM is the choice of a person.
#[test]
fn only_a_second_hangup_removes_the_partial_file() {
    for (first, second, stays) in [
        (SIGHUP, SIGHUP, false),
        (SIGINT, SIGHUP, false),
        (SIGTERM, SIGHUP, false),
        (SIGHUP, SIGINT, true),
        (SIGHUP, SIGTERM, true),
        (SIGINT, SIGINT, true),
        (SIGTERM, SIGTERM, true),
    ] {
        let (ended, there) = run_over_a_file(PARTIAL, &[], &[first, second]);
        assert_eq!(ended.reports, ["true"], "signal {first}, then {second}");
        assert_eq!(
            ended.status.code(),
            Some(stopsignals::exit_status(second)),
            "signal {first}, then {second}: {:?}",
            ended.status
        );
        assert_eq!(there, stays, "signal {first}, then {second}");
    }
}

/// The tool removes the file itself after a first signal.
#[test]
fn a_first_signal_only_sets_the_flag_and_leaves_the_partial_file() {
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        let (ended, there) = run_over_a_file(PARTIAL, &[], &[signal]);
        assert_eq!(ended.reports, ["true"], "signal {signal}");
        assert!(ended.status.success(), "{:?}", ended.status);
        assert!(there, "signal {signal}");
    }
}

#[test]
fn a_second_hangup_leaves_a_file_that_is_not_a_partial_file_of_the_run() {
    for mode in [PARTIAL_NOT_BEGUN, PARTIAL_KEPT] {
        let (ended, there) = run_over_a_file(mode, &[], &[SIGHUP, SIGHUP]);
        assert_eq!(
            ended.status.code(),
            Some(stopsignals::exit_status(SIGHUP)),
            "{mode}: {:?}",
            ended.status
        );
        assert!(there, "{mode}");
    }
}

#[test]
fn two_hangups_that_the_parent_ignores_leave_the_partial_file() {
    let (ended, there) = run_over_a_file(PARTIAL, &[SIGHUP], &[SIGHUP, SIGHUP]);
    assert_eq!(ended.reports, ["false", "false"]);
    assert!(ended.status.success(), "{:?}", ended.status);
    assert!(there);
}

#[test]
fn the_wait_gives_the_number_of_each_stop_signal() {
    for signal in [SIGHUP, SIGINT, SIGTERM] {
        let ended = run(FIRST, &[], &[signal]);
        assert_eq!(ended.reports, [signal.to_string()], "signal {signal}");
        assert!(ended.status.success(), "{:?}", ended.status);
    }
}

#[test]
fn the_wait_does_not_end_at_a_hangup_that_the_parent_ignores() {
    let ended = run(FIRST, &[SIGHUP], &[SIGHUP, SIGTERM]);
    assert_eq!(ended.reports, [SIGTERM.to_string()]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

#[test]
fn the_wait_never_ends_when_the_parent_ignores_each_stop_signal() {
    let all = [SIGHUP, SIGINT, SIGTERM];
    let ended = run(FIRST_WITHIN_QUIET, &all, &all);
    assert_eq!(ended.reports, [NO_SIGNAL]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

/// Both signals are ready at the first call. The second call must give the one
/// that the first call did not give.
#[test]
fn two_signals_that_are_ready_at_the_same_time_are_both_received() {
    let ended = run(EACH, &[], &[SIGINT, SIGTERM]);
    assert_eq!(ended.reports, [SIGINT.to_string(), SIGTERM.to_string()]);
    assert!(ended.status.success(), "{:?}", ended.status);
}

#[test]
fn a_hangup_that_the_parent_ignores_is_not_received() {
    let ended = run(EACH, &[SIGHUP], &[SIGHUP, SIGINT, SIGTERM]);
    assert_eq!(ended.reports, [SIGINT.to_string(), SIGTERM.to_string()]);
    assert!(ended.status.success(), "{:?}", ended.status);
}
