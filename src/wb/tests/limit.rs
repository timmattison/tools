//! Tests that run the limit of the built `wb` binary on this Mac.
//!
//! Each `wb` gets `--exit-after`, and each helper stops at the end of file on
//! its standard input or at its deadline, so that a test that fails leaves no
//! process that runs. A drop of a [`Watched`] process continues it and kills
//! it, also when `wb` left it stopped.
//!
//! The busy helpers measure their CPU time with their own `getrusage`, not
//! with code of `wb`. Load lowers the use of a busy process, thus each test
//! of the CPU use checks only an upper bound.

#![cfg(target_os = "macos")]

mod support;

use std::env;
use std::ffi::c_int;
use std::io::{self, Write};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::process::{self, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use support::{
    helper_command, link_this_binary, orphan_the_run, pid_of, run_files, test_directory, time_of,
    unique_name, Event, Watched, BIN, BUSY_HELPER, DEADLINE_VARIABLE, EVENT_TIMEOUT,
    HELPER_VARIABLE, IDLE_HELPER,
};
use wb::ledger::{self, Ledger, RunRecord};
use wb::limit::Cores;
use wb::limiter::STOP_GAP;
use wb::meter::{ProcessKey, StartTime};

/// The variable that gives the warm-up time of [`helper_measured`], in
/// milliseconds: the time before its window starts.
const WARMUP_VARIABLE: &str = "WB_TEST_WARMUP_MS";

/// The variable that gives the length of the window of [`helper_measured`],
/// in milliseconds.
const WINDOW_VARIABLE: &str = "WB_TEST_WINDOW_MS";

/// The name of the helper test that keeps one core busy, and measures its own
/// CPU time over a window.
const MEASURED_HELPER: &str = "helper_measured";

/// The prefix of the line that [`helper_measured`] writes.
const MEASURED_PREFIX: &str = "wb-measured ";

/// The time between the start of a measured helper and the start of its
/// window. `wb` starts before the helpers, and this time lets it find them.
const WARMUP: Duration = Duration::from_secs(1);

/// The length of the window of a measured helper.
const WINDOW: Duration = Duration::from_secs(5);

/// The bound that each `wb` of these tests gets, in seconds. It is longer than
/// the waits of one test together, so no `wb` ends by itself in a wait.
const EXIT_AFTER: &str = "600";

/// The deadline of a helper of these tests. It is long for the same reason as
/// [`EXIT_AFTER`].
const HELPER_DEADLINE: Duration = Duration::from_secs(600);

/// The time that a test keeps `wb` stopped from outside while the group runs.
/// It is shorter than [`STOP_GAP`], thus only the `SIGCONT` restarts the
/// limit, and not the gap between two ticks.
const OUTSIDE_STOP: Duration = Duration::from_millis(500);
const _: () = assert!(OUTSIDE_STOP.as_millis() < STOP_GAP.as_millis());

/// The count of the times that a test stops `wb` from outside. A limit that
/// does not restart at `SIGCONT` adds the CPU time of each run to one debt.
/// At 0.005 cores, ten runs of [`OUTSIDE_STOP`] make a debt longer than
/// [`EVENT_TIMEOUT`] when the busy member gets more than about 7% of a core.
/// One run makes such a debt only above about 60% of a core.
const OUTSIDE_STOPS: u32 = 10;

/// A limit so small that a group that ran for one scan stays stopped for
/// many seconds: 0.01% is 0.0001 cores, thus 1 ms of CPU time is a stop of
/// 10 s.
const TINY_LIMIT: [&str; 2] = ["-p", "0.01"];

/// The helper that keeps one core busy, and writes the CPU time that it used
/// over its window, from its own `getrusage`, with the wall time of the
/// window: `wb-measured <CPU microseconds> <wall microseconds>`.
///
/// It writes through `io::stdout`, not `println!`, because the test harness
/// captures the output of `println!`.
#[test]
#[ignore = "the tests of the limit start this helper in a child process"]
fn helper_measured() {
    if env::var_os(HELPER_VARIABLE).is_none() {
        return;
    }
    let warmup = millis_of(WARMUP_VARIABLE);
    let window = millis_of(WINDOW_VARIABLE);
    thread::spawn(|| {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        process::exit(0);
    });
    let started = Instant::now();
    spin_until(started + warmup);
    let (cpu_before, window_start) = (own_cpu(), Instant::now());
    spin_until(window_start + window);
    let (cpu_after, window_end) = (own_cpu(), Instant::now());
    let mut out = io::stdout().lock();
    writeln!(
        out,
        "{MEASURED_PREFIX}{} {}",
        cpu_after.saturating_sub(cpu_before).as_micros(),
        window_end.duration_since(window_start).as_micros()
    )
    .expect("write the measurement");
    out.flush().expect("flush the measurement");
}

/// Reads a count of milliseconds from the variable `name`.
fn millis_of(name: &str) -> Duration {
    let text = env::var(name).unwrap_or_else(|_| panic!("the variable {name}"));
    Duration::from_millis(text.parse().unwrap_or_else(|_| panic!("{name}={text}")))
}

/// Keeps the core busy until `deadline`.
fn spin_until(deadline: Instant) {
    let mut spins = 0_u64;
    while Instant::now() < deadline {
        spins = std::hint::black_box(spins.wrapping_add(1));
    }
}

/// Gives the CPU time of this process from `getrusage`.
fn own_cpu() -> Duration {
    let mut usage = MaybeUninit::<libc::rusage>::zeroed();
    // SAFETY: `usage` is valid for writes.
    let status = unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) };
    assert_eq!(status, 0, "getrusage: {}", io::Error::last_os_error());
    // SAFETY: the call succeeded, thus it filled `usage`.
    let usage = unsafe { usage.assume_init() };
    time_of(usage.ru_utime) + time_of(usage.ru_stime)
}

/// Gives the system directory of a run whose state directory is `state_dir`: a
/// directory of its own beside it, so that no test reads the real one.
fn system_state_dir_of(state_dir: &Path) -> PathBuf {
    state_dir.with_file_name("system")
}

/// Starts `wb` with a limit of the processes of `name`, bound by
/// [`EXIT_AFTER`]. The run file goes into `state_dir`.
fn start_limit(state_dir: &Path, name: &str, limit: &[&str]) -> Watched {
    start_limit_ignoring(state_dir, name, limit, &[])
}

/// Starts `wb` as [`start_limit`] does, with each signal of `ignored` set to
/// ignore.
fn start_limit_ignoring(
    state_dir: &Path,
    name: &str,
    limit: &[&str],
    ignored: &[c_int],
) -> Watched {
    let mut command = childenv::fixture_command(BIN);
    command
        .arg(name)
        .args(limit)
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--system-state-dir")
        .arg(system_state_dir_of(state_dir))
        .args(["--exit-after", EXIT_AFTER])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Watched::start_ignoring(command, ignored)
}

/// The time that a test waits for a file to appear.
const FILE_TIMEOUT: Duration = testwait::EVENT_BOUND;

/// The time between two reads while a test waits for a file.
const FILE_POLL: Duration = Duration::from_millis(10);

/// Gives the permission bits of `path`.
fn mode_of(path: &Path) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path)
        .unwrap_or_else(|error| panic!("metadata of {}: {error}", path.display()))
        .permissions()
        .mode()
        & 0o777
}

/// The run file of a run under `umask 077` has the mode 644, and each
/// directory that the run made has the mode 755, so that each user can read
/// the run.
#[test]
fn a_run_under_a_private_umask_makes_a_readable_run_file_and_readable_directories() {
    let directory = test_directory();
    let root = directory.path();
    let state = root.join("a").join("b").join("state");
    let mut command = childenv::fixture_command("/bin/sh");
    command
        .args(["-c", "umask 077 && exec \"$0\" \"$@\"", BIN])
        .arg(unique_name(false))
        .args(["-c", "1"])
        .arg("--state-dir")
        .arg(&state)
        .arg("--system-state-dir")
        .arg(root.join("system"))
        .args(["--exit-after", EXIT_AFTER])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let wb = Watched::start(command);

    let deadline = Instant::now() + FILE_TIMEOUT;
    let mut files = run_files(&state);
    while files.is_empty() && Instant::now() < deadline {
        thread::sleep(FILE_POLL);
        files = run_files(&state);
    }
    let file = files.first().expect("wb made a run file in time");

    assert_eq!(mode_of(file), 0o644, "the run file");
    for made in [root.join("a"), root.join("a").join("b"), state] {
        assert_eq!(mode_of(&made), 0o755, "{}", made.display());
    }
    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
}

/// Starts the helper test `helper` from `program`, a link of this test
/// binary.
fn start_helper(program: &Path, helper: &str) -> Watched {
    let mut command = helper_command(program, helper);
    command
        .env(DEADLINE_VARIABLE, HELPER_DEADLINE.as_millis().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Watched::start(command)
}

/// Starts [`helper_measured`] from `program`, a link of this test binary.
fn start_measured(program: &Path) -> Watched {
    let mut command = helper_command(program, MEASURED_HELPER);
    command
        .env(DEADLINE_VARIABLE, HELPER_DEADLINE.as_millis().to_string())
        .env(WARMUP_VARIABLE, WARMUP.as_millis().to_string())
        .env(WINDOW_VARIABLE, WINDOW.as_millis().to_string())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    Watched::start(command)
}

/// Gives the CPU use, in cores, that the measured helper `helper` wrote.
fn cores_of(helper: &Watched) -> f64 {
    let line = helper.line_with(MEASURED_PREFIX, WARMUP + WINDOW + EVENT_TIMEOUT);
    let mut numbers = line.split(' ').map(|number| {
        number
            .parse::<u64>()
            .unwrap_or_else(|_| panic!("a count of microseconds: {line:?}"))
    });
    let cpu = Duration::from_micros(numbers.next().expect("the CPU time"));
    let wall = Duration::from_micros(numbers.next().expect("the wall time"));
    assert!(wall >= WINDOW, "the window of {line:?}");
    cpu.as_secs_f64() / wall.as_secs_f64()
}

/// Runs `count` busy processes under `wb` with the limit `limit`, and asserts
/// that together they used at most `most` cores over [`WINDOW`].
fn assert_group_use(limit: &[&str], count: usize, most: f64) {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&directory.path().join("state"), &name, limit);
    let helpers: Vec<Watched> = (0..count).map(|_| start_measured(&program)).collect();

    let each: Vec<f64> = helpers.iter().map(cores_of).collect();
    let together: f64 = each.iter().sum();
    assert!(
        together <= most,
        "{count} busy processes under {limit:?} used {together:.3} cores together, and the bound \
         is {most}: {each:.3?}"
    );
    drop(helpers);
    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
}

#[test]
fn three_busy_processes_under_one_core_use_at_most_1_25_cores() {
    assert_group_use(&["-c", "1"], 3, 1.25);
}

#[test]
fn two_busy_processes_under_50_percent_use_at_most_0_65_cores() {
    assert_group_use(&["-p", "50"], 2, 0.65);
}

/// A busy member stops the group under a tiny limit for seconds. A member that
/// starts in that time is stopped at once: before the group runs again.
///
/// The busy member starts before `wb`, thus `wb` counts its CPU time from its
/// first scan, and the first stop holds the use of one full scan period. A
/// member that started after `wb` counts all of its CPU time, which is close
/// to zero when `wb` scans just after the exec, and that stop can end before
/// the second member starts.
#[test]
fn a_member_that_starts_while_the_group_is_stopped_is_stopped_at_once() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let first = start_helper(&program, BUSY_HELPER);
    let wb = start_limit(&directory.path().join("state"), &name, &TINY_LIMIT);
    first.wait_for(Event::Stopped);

    let second = start_helper(&program, IDLE_HELPER);
    second.wait_for(Event::Stopped);
    assert!(
        first.is_stopped(),
        "the group stayed stopped until the new member stopped"
    );
    assert_eq!(
        first.pending_events(),
        Vec::new(),
        "the first member did not run"
    );

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
    assert!(
        !first.is_stopped(),
        "wb resumed the first member at its exit"
    );
    assert!(
        !second.is_stopped(),
        "wb resumed the second member at its exit"
    );
}

/// Runs a busy member under a tiny limit, sends `signal` to `wb` after `wb`
/// stopped the member, and asserts that `wb` resumed the member before it
/// exited.
fn assert_signal_resumes(signal: c_int) {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&directory.path().join("state"), &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);
    assert!(busy.is_stopped());

    wb.signal(signal);
    assert_eq!(
        wb.wait_for_end(),
        Some(0),
        "wb exits 0 after signal {signal}"
    );
    assert!(
        !busy.is_stopped(),
        "the process that wb stopped is still stopped after signal {signal}"
    );
}

#[test]
fn sigint_resumes_each_process_that_wb_stopped() {
    assert_signal_resumes(libc::SIGINT);
}

#[test]
fn sigterm_resumes_each_process_that_wb_stopped() {
    assert_signal_resumes(libc::SIGTERM);
}

#[test]
fn sighup_resumes_each_process_that_wb_stopped() {
    assert_signal_resumes(libc::SIGHUP);
}

#[test]
fn sigquit_resumes_each_process_that_wb_stopped() {
    assert_signal_resumes(libc::SIGQUIT);
}

/// `nohup` starts `wb` with `SIGHUP` set to ignore, so the hangup of a closed
/// terminal has no effect. A `wb` that ends limits nothing, thus the stop of a
/// member that starts after the hangup shows that `wb` still runs.
#[test]
fn a_hangup_that_the_parent_ignores_does_not_stop_wb() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit_ignoring(
        &directory.path().join("state"),
        &name,
        &TINY_LIMIT,
        &[libc::SIGHUP],
    );
    let first = start_helper(&program, BUSY_HELPER);
    first.wait_for(Event::Stopped);

    wb.signal(libc::SIGHUP);
    let second = start_helper(&program, IDLE_HELPER);
    second.wait_for(Event::Stopped);
    assert!(first.is_stopped(), "the hangup did not resume the group");

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0), "wb exits 0 after SIGTERM");
    assert!(!first.is_stopped(), "wb resumed the first member");
    assert!(!second.is_stopped(), "wb resumed the second member");
}

/// Ctrl-Z resumes the group, then stops `wb`. When `wb` continues, the limit
/// continues.
#[test]
fn ctrl_z_resumes_the_group_before_wb_stops_and_the_limit_continues_after() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&directory.path().join("state"), &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    wb.signal(libc::SIGTSTP);
    wb.wait_for(Event::Stopped);
    assert!(
        !busy.is_stopped(),
        "wb resumed the group before it stopped itself"
    );

    wb.signal(libc::SIGCONT);
    wb.wait_for(Event::Continued);
    busy.wait_for(Event::Stopped);
    assert!(busy.is_stopped(), "the limit continued");

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
    assert!(!busy.is_stopped());
}

/// A `SIGSTOP` of `wb` from outside, for example from `kill -STOP`, lets the
/// group run with no limit. When `wb` gets `SIGCONT`, that CPU time is not a
/// debt: the limit continues with a full budget, and its stops stay short.
#[test]
fn a_sigstop_of_wb_from_outside_leaves_no_debt_when_wb_continues() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&directory.path().join("state"), &name, &["-p", "0.5"]);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    for _ in 0..OUTSIDE_STOPS {
        wb.signal(libc::SIGSTOP);
        wb.wait_for(Event::Stopped);
        // The group runs with no limit while wb is stopped.
        busy.signal(libc::SIGCONT);
        thread::sleep(OUTSIDE_STOP);
        let _ = busy.pending_events();

        wb.signal(libc::SIGCONT);
        wb.wait_for(Event::Continued);
        // Only a tick of wb after the SIGCONT stops the member again.
        busy.wait_for(Event::Stopped);
    }
    // At 0.005 cores, a stop that holds the use of one scan period lasts about
    // 2 s, thus a second stop comes soon. A debt of the runs while wb was
    // stopped holds the member stopped past EVENT_TIMEOUT. The wait does not
    // see each `Continued` of the member (see `Event::Continued`), thus the
    // test waits for the second stop.
    busy.wait_for(Event::Stopped);

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
    assert!(!busy.is_stopped());
}

/// Something else stops a member while the group runs. `wb` leaves it
/// stopped while it limits the rest of the group, and at its exit.
#[test]
fn wb_never_sends_sigcont_to_a_process_that_something_else_stopped() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&directory.path().join("state"), &name, &["-p", "50"]);
    // An idle member alone never spends the budget, thus the group runs.
    let other = start_helper(&program, IDLE_HELPER);
    thread::sleep(Duration::from_millis(300));
    other.signal(libc::SIGSTOP);
    other.wait_for(Event::Stopped);

    // A busy member makes wb stop and resume the group. Only wb continues the
    // busy member, thus its second stop proves that wb resumed it. See
    // `Event::Continued` for why the test does not wait for that event.
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);
    busy.wait_for(Event::Stopped);
    assert!(other.is_stopped());
    assert_eq!(other.pending_events(), Vec::new(), "wb resumed it");

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
    assert!(other.is_stopped(), "wb resumed it at its exit");
    assert_eq!(
        other.pending_events(),
        Vec::new(),
        "wb resumed it at its exit"
    );
    assert!(!busy.is_stopped());
}

/// The terminal width that each `wb --status` run states.
const STATUS_COLUMNS: &str = "100";

/// The start time that a forged run file gives to each process: one
/// microsecond after the Unix epoch, which no live process has.
const FORGED_START: u64 = 1;

/// The exit code of `wb --status` when an orphaned run has a stopped process.
const STATUS_ATTENTION: i32 = 1;

/// The reason of the skip of a process that was stopped before `wb` found it.
const STOPPED_BEFORE_WB: &str = "stopped when wb found it, and wb did not stop it";

/// Makes the command of `wb --status`. It reads `state_dir` when it is given,
/// and it reads `system_dir` for the runs of root.
fn status_command(state_dir: Option<&Path>, system_dir: &Path) -> process::Command {
    let mut command = childenv::fixture_command(BIN);
    command
        .arg("--status")
        .arg("--system-state-dir")
        .arg(system_dir)
        .env("COLUMNS", STATUS_COLUMNS);
    if let Some(state_dir) = state_dir {
        command.arg("--state-dir").arg(state_dir);
    }
    command
}

/// Runs `wb --status` for `state_dir`.
fn run_status(state_dir: &Path) -> process::Output {
    status_command(Some(state_dir), &system_state_dir_of(state_dir))
        .output()
        .expect("the wb binary starts")
}

/// Gives the glyphs of the standard output of `output`.
fn glyphs_of(output: &process::Output) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(&output.stdout))
}

/// Makes a forged run file in `state_dir` for a `wb` of pid `wb_pid` that is
/// gone, with the stop records `stops`. Each key has the start time
/// [`FORGED_START`].
fn forge_run(state_dir: &Path, wb_pid: u32, name: &str, stops: &[u32]) {
    let forged = StartTime::from_unix_micros(FORGED_START);
    let run = RunRecord {
        wb: ProcessKey {
            pid: wb_pid,
            started: forged,
        },
        name: name.to_owned(),
        limit: Cores::new(1.0).expect("a valid limit"),
        run_started_micros: FORGED_START,
    };
    let mut ledger = Ledger::create(state_dir, run).expect("create the forged run file");
    for pid in stops {
        let key = ProcessKey {
            pid: *pid,
            started: forged,
        };
        ledger.record_stop(key).expect("record the stop");
    }
}

/// A run creates its run file at its start, records each process before its
/// first stop, and deletes the file at a clean exit.
#[test]
fn a_run_keeps_a_run_file_with_each_stopped_process_and_deletes_it_at_a_clean_exit() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    assert_eq!(run_files(&state).len(), 1, "one run file while wb runs");
    let runs = ledger::read_runs(&state).expect("read the run files");
    assert_eq!(runs.len(), 1);
    let run = runs
        .into_iter()
        .next()
        .and_then(Result::ok)
        .expect("the run file is readable");
    assert_eq!(run.run.wb.pid, pid_of(&wb), "the pid of wb");
    assert_eq!(run.run.name, name);
    let stopped: Vec<u32> = run.stops.iter().map(|stop| stop.key.pid).collect();
    assert_eq!(stopped, vec![pid_of(&busy)], "the process that wb stopped");

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
    assert_eq!(run_files(&state), Vec::<PathBuf>::new(), "a clean exit");
}

/// `wb --status` shows a live run with its stopped processes and its skipped
/// processes.
#[test]
fn status_shows_a_live_run_with_its_stopped_and_its_skipped_processes() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let idle = start_helper(&program, IDLE_HELPER);
    idle.signal(libc::SIGSTOP);
    idle.wait_for(Event::Stopped);
    let wb = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    let output = run_status(&state);
    let text = glyphs_of(&output);
    assert_eq!(output.status.code(), Some(0), "{text}");
    for part in [
        format!("wb pid {} runs", pid_of(&wb)),
        format!("pid {} ({name}): stopped", pid_of(&busy)),
        format!(
            "skipped pid {} ({name}): {STOPPED_BEFORE_WB}",
            pid_of(&idle)
        ),
    ] {
        assert!(text.contains(&part), "the status gives {part:?}: {text}");
    }
    assert!(!text.contains("ORPHANED"), "{text}");

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
}

/// After a `SIGKILL` of `wb` and of its guardian, `wb --status` shows the run
/// as orphaned, lists the stopped process, gives the recovery command, and
/// exits 1.
#[test]
fn status_after_a_sigkill_of_wb_and_its_guardian_shows_the_orphaned_run_and_the_recovery_command() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    orphan_the_run(&wb);
    assert!(
        busy.is_stopped(),
        "the process stays stopped after a SIGKILL of the guardian and of wb"
    );

    let output = run_status(&state);
    let text = glyphs_of(&output);
    assert_eq!(output.status.code(), Some(STATUS_ATTENTION), "{text}");
    for part in [
        "ORPHANED".to_owned(),
        format!("pid {} ({name}): stopped", pid_of(&busy)),
        format!("wb --release {name}"),
    ] {
        assert!(text.contains(&part), "the status gives {part:?}: {text}");
    }
}

/// A recorded pid whose start time differs is gone. `wb --status` never
/// reports it as a process of the run.
#[test]
fn status_never_reports_a_recorded_pid_whose_start_time_differs() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let idle = start_helper(&program, IDLE_HELPER);
    idle.signal(libc::SIGSTOP);
    idle.wait_for(Event::Stopped);
    forge_run(&state, process::id(), &name, &[pid_of(&idle)]);

    let output = run_status(&state);
    let text = glyphs_of(&output);
    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(text.contains("ORPHANED"), "{text}");
    assert!(
        text.contains("no process of this run is still stopped"),
        "{text}"
    );
    assert!(
        !text.contains(&format!("pid {} (", pid_of(&idle))),
        "the process with another start time is not listed: {text}"
    );
}

/// With no `--state-dir`, `wb --status` reads the default directory below
/// `HOME`.
#[test]
fn status_reads_the_default_state_directory_below_home() {
    let home = test_directory();
    let state = home
        .path()
        .join("Library")
        .join("Application Support")
        .join("wb")
        .join("runs");
    let name = unique_name(false);
    let wb_pid = 4_000_000_000;
    forge_run(&state, wb_pid, &name, &[]);

    let output = status_command(None, &home.path().join("system"))
        .env("HOME", home.path())
        .output()
        .expect("the wb binary starts");
    let text = glyphs_of(&output);
    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(
        text.contains(&format!("wb pid {wb_pid} is gone")),
        "the status reads the default directory: {text}"
    );
}

/// `wb --status` reads the system directory too. A run of root in it shows
/// `root wb pid`, and its orphan summary names the release command with
/// `sudo`.
#[test]
fn status_shows_a_run_of_the_system_directory_with_root_wb_and_a_sudo_command() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let system = system_state_dir_of(&state);
    let name = unique_name(false);
    let wb_pid = 4_000_000_000;
    forge_run(&system, wb_pid, &name, &[]);

    let output = run_status(&state);
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    let expected =
        format!("{name}: limit 1.00 cores (100%), root wb pid {wb_pid} is gone: ORPHANED");
    assert!(
        text.contains(&expected),
        "the status gives {expected:?}: {text}"
    );
}

/// An orphaned run of root that leaves a stopped process asks for `sudo` in
/// the summary of `wb --status`, and the exit code is 1. The test makes the
/// orphan as a user, and moves its run file into the system directory.
#[test]
fn status_names_the_sudo_release_command_for_an_orphaned_run_of_root() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let system = system_state_dir_of(&state);
    let (_wb_pid, name, _busy) = make_orphan(directory.path(), &state);
    std::fs::create_dir_all(&system).expect("create the system directory");
    for file in run_files(&state) {
        let target = system.join(file.file_name().expect("a file name"));
        std::fs::rename(&file, target).expect("move the run file");
    }

    let output = run_status(&state);
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(STATUS_ATTENTION), "{text}");
    for part in [
        "root wb pid ".to_owned(),
        "is gone: ORPHANED".to_owned(),
        format!("To resume it: sudo wb --release {name}"),
    ] {
        assert!(text.contains(&part), "the status gives {part:?}: {text}");
    }
}

/// Runs `wb --release` for `state_dir`, with the name `name` when it is
/// given. The system directory is a directory of its own beside it.
fn run_release(state_dir: &Path, name: Option<&str>) -> process::Output {
    let mut command = childenv::fixture_command(BIN);
    command.arg("--release");
    if let Some(name) = name {
        command.arg(name);
    }
    command
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--system-state-dir")
        .arg(system_state_dir_of(state_dir))
        .env("COLUMNS", STATUS_COLUMNS)
        .output()
        .expect("the wb binary starts")
}

/// `wb --release` stops a live run with `SIGTERM`. That `wb` resumes its
/// processes and deletes its run file.
#[test]
fn release_stops_a_live_run_that_resumes_its_processes_and_deletes_its_file() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    let output = run_release(&state, None);
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    let expected = format!(
        "wb pid {} stopped, and it resumed its processes",
        pid_of(&wb)
    );
    assert!(
        text.contains(&expected),
        "the release gives {expected:?}: {text}"
    );
    assert_eq!(wb.wait_for_end(), Some(0), "wb ended after the SIGTERM");
    assert!(!busy.is_stopped(), "wb resumed the process: {text}");
    assert_eq!(run_files(&state), Vec::<PathBuf>::new(), "{text}");
}

/// `wb --release` resumes each stopped process of an orphaned run, and it
/// deletes the run file.
#[test]
fn release_resumes_each_stopped_process_of_an_orphaned_run_and_deletes_its_file() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);
    orphan_the_run(&wb);
    assert!(
        busy.is_stopped(),
        "the process stays stopped after a SIGKILL of the guardian and of wb"
    );

    let output = run_release(&state, None);
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    for part in [
        "ORPHANED".to_owned(),
        format!("resumed pid {} ({name})", pid_of(&busy)),
    ] {
        assert!(text.contains(&part), "the release gives {part:?}: {text}");
    }
    assert!(
        !busy.is_stopped(),
        "the release resumed the process: {text}"
    );
    assert_eq!(run_files(&state), Vec::<PathBuf>::new(), "{text}");
}

/// A recorded pid whose start time differs is another process now. The
/// release sends it no signal, and it deletes the run file.
#[test]
fn release_never_signals_a_recorded_pid_whose_start_time_differs() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let idle = start_helper(&program, IDLE_HELPER);
    idle.signal(libc::SIGSTOP);
    idle.wait_for(Event::Stopped);
    forge_run(&state, process::id(), &name, &[pid_of(&idle)]);

    let output = run_release(&state, None);
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(idle.is_stopped(), "the release did not continue it: {text}");
    assert!(
        !text.contains(&format!("resumed pid {}", pid_of(&idle))),
        "the release did not resume the other process: {text}"
    );
    assert_eq!(run_files(&state), Vec::<PathBuf>::new(), "{text}");
}

/// `wb --release NAME` touches only the runs of that name.
#[test]
fn release_with_a_name_does_not_touch_the_runs_of_other_names() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name_a = unique_name(false);
    let name_b = unique_name(false);
    let program_a = link_this_binary(directory.path(), &name_a);
    let program_b = link_this_binary(directory.path(), &name_b);
    let wb_a = start_limit(&state, &name_a, &TINY_LIMIT);
    let wb_b = start_limit(&state, &name_b, &TINY_LIMIT);
    let busy_a = start_helper(&program_a, BUSY_HELPER);
    let busy_b = start_helper(&program_b, BUSY_HELPER);
    busy_a.wait_for(Event::Stopped);
    busy_b.wait_for(Event::Stopped);

    let output = run_release(&state, Some(&name_a));
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    assert_eq!(wb_a.wait_for_end(), Some(0), "wb of the name ended: {text}");
    assert!(!busy_a.is_stopped(), "the process of the name runs: {text}");
    assert!(
        busy_b.is_stopped(),
        "the other process stays stopped: {text}"
    );
    let runs = ledger::read_runs(&state).expect("read the run files");
    assert_eq!(runs.len(), 1, "one run stays: {text}");
    let left = runs
        .into_iter()
        .next()
        .and_then(Result::ok)
        .expect("the run file is readable");
    assert_eq!(left.run.wb.pid, pid_of(&wb_b), "the run of the other name");

    wb_b.signal(libc::SIGTERM);
    assert_eq!(wb_b.wait_for_end(), Some(0));
}

/// Runs a `wb` for `name` with the limit arguments `limit` and the bound
/// `exit_after` in seconds. It waits for the end and gives the output.
fn run_limit(state_dir: &Path, name: &str, limit: &[&str], exit_after: &str) -> process::Output {
    childenv::fixture_command(BIN)
        .arg(name)
        .args(limit)
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--system-state-dir")
        .arg(system_state_dir_of(state_dir))
        .args(["--exit-after", exit_after])
        .env("COLUMNS", STATUS_COLUMNS)
        .output()
        .expect("the wb binary starts")
}

/// Gives the standard error of `output`, with no color codes.
fn stderr_glyphs_of(output: &process::Output) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(&output.stderr))
}

/// A second `wb` for a name that a live `wb` limits exits 2. Its message
/// names the live `wb` and the command that releases the name. The live run
/// keeps its run file, and it is the only run file.
#[test]
fn a_second_run_for_a_name_that_a_live_run_limits_exits_2_and_names_the_live_run() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb1 = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    let output = run_limit(&state, &name, &TINY_LIMIT, "5");
    let text = stderr_glyphs_of(&output);

    assert_eq!(output.status.code(), Some(2), "{text}");
    for part in [
        format!("wb pid {} already limits {name}", pid_of(&wb1)),
        format!("wb --release {name}"),
    ] {
        assert!(text.contains(&part), "the refusal gives {part:?}: {text}");
    }
    let runs = ledger::read_runs(&state).expect("read the run files");
    assert_eq!(runs.len(), 1, "only the live run keeps a file: {text}");
    let left = runs
        .into_iter()
        .next()
        .and_then(Result::ok)
        .expect("the run file is readable");
    assert_eq!(left.run.wb.pid, pid_of(&wb1), "the file of the live run");

    wb1.signal(libc::SIGTERM);
    assert_eq!(wb1.wait_for_end(), Some(0));
}

/// Makes an orphaned run: starts a `wb` for a new name with one busy helper,
/// waits until the helper is stopped, then kills the `wb` and its guardian.
/// It gives the pid of the dead `wb`, the name, and the stopped helper.
fn make_orphan(directory: &Path, state_dir: &Path) -> (u32, String, Watched) {
    let name = unique_name(false);
    let program = link_this_binary(directory, &name);
    let wb = start_limit(state_dir, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);
    orphan_the_run(&wb);
    assert!(
        busy.is_stopped(),
        "the process stays stopped after a SIGKILL of the guardian and of wb"
    );
    (pid_of(&wb), name, busy)
}

/// A new run releases each orphaned run at its start, and prints what it
/// resumed.
#[test]
fn a_new_run_releases_each_orphaned_run_at_start_and_prints_what_it_resumed() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let (old_pid, name_old, busy) = make_orphan(directory.path(), &state);
    let name_new = unique_name(false);

    let output = run_limit(&state, &name_new, &TINY_LIMIT, "1");
    let text = stderr_glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    for part in [
        format!("wb pid {old_pid} is gone: ORPHANED"),
        format!("resumed pid {} ({name_old})", pid_of(&busy)),
    ] {
        assert!(text.contains(&part), "the start gives {part:?}: {text}");
    }
    assert!(
        !busy.is_stopped(),
        "the new run resumed the process: {text}"
    );
    assert_eq!(run_files(&state), Vec::<PathBuf>::new(), "{text}");
}

/// A dry run obeys neither start rule. It is never refused because a live run
/// limits its name, and it releases no orphaned run.
#[test]
fn a_dry_run_is_never_refused_and_releases_no_orphaned_run() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name_live = unique_name(false);
    let program_live = link_this_binary(directory.path(), &name_live);
    let wb_live = start_limit(&state, &name_live, &TINY_LIMIT);
    let busy_live = start_helper(&program_live, BUSY_HELPER);
    busy_live.wait_for(Event::Stopped);
    // The orphan comes after the live run starts, because a real run releases
    // each orphan that exists at its start.
    let (_old_pid, _name_old, busy_old) = make_orphan(directory.path(), &state);

    let output = run_limit(&state, &name_live, &["-p", "0.01", "--dry-run"], "1");
    let text = stderr_glyphs_of(&output);

    assert_eq!(output.status.code(), Some(0), "{text}");
    assert!(busy_old.is_stopped(), "a dry run releases nothing: {text}");
    assert_eq!(run_files(&state).len(), 2, "no run file changed: {text}");

    wb_live.signal(libc::SIGTERM);
    assert_eq!(wb_live.wait_for_end(), Some(0));
}

/// `wb --release` as a user never releases a run of root. It says so, keeps
/// the run file, and gives the exit code 1.
#[test]
fn release_as_a_user_does_not_release_a_run_of_root_and_keeps_its_file() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let system = system_state_dir_of(&state);
    let name = unique_name(false);
    forge_run(&system, 4_000_000_000, &name, &[]);
    let files = run_files(&system);
    assert_eq!(files.len(), 1, "the forged run file exists");

    let output = run_release(&state, Some(&name));
    let text = glyphs_of(&output);

    assert_eq!(output.status.code(), Some(1), "{text}");
    let expected = format!(
        "{name}: root wb pid 4000000000: NOT RELEASED, because only root can release it. To \
         release it: sudo wb --release {name}"
    );
    assert!(
        text.contains(&expected),
        "the release gives {expected:?}: {text}"
    );
    assert_eq!(run_files(&system), files, "the run file stays");
}

/// The reason that the run file and the line of `wb` give for an Apple
/// platform binary.
const REASON_PLATFORM: &str = "an Apple platform binary, which wb limits only with --allow-system";

/// Tells whether the run file `file` holds a skip line for `pid` with
/// `reason`.
fn holds_skip(file: &Path, pid: u32, reason: &str) -> bool {
    let Ok(text) = std::fs::read_to_string(file) else {
        return false;
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .any(|line| line["kind"] == "skip" && line["pid"] == pid && line["reason"] == reason)
}

/// Starts `/bin/sleep`, which outlives each wait of the test of the skip.
fn start_sleeper() -> Watched {
    let mut command = childenv::fixture_command("/bin/sleep");
    command
        .arg(testwait::PARTNER_LIFE.as_secs().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Watched::start(command)
}

/// Waits until a run file of `state` holds the protection skip of `pid`. It
/// gives `false` when no such line comes within [`FILE_TIMEOUT`].
fn wait_for_platform_skip(state: &Path, pid: u32) -> bool {
    let deadline = Instant::now() + FILE_TIMEOUT;
    loop {
        if run_files(state)
            .iter()
            .any(|file| holds_skip(file, pid, REASON_PLATFORM))
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(FILE_POLL);
    }
}

/// `/bin/sleep` is an Apple platform binary on each Mac. Other `sleep`
/// processes can exist, thus the test reads only the lines of its own
/// children. A limit of 1 core never stops an idle `sleep`.
///
/// The test starts the second sleeper after the run file holds the skip of the
/// first one. Thus the skip line of the second sleeper proves that `wb`
/// scanned again while the first one was alive, and the count of one line for
/// the first one covers more than one scan.
#[test]
fn a_protection_skip_is_in_the_run_file_and_on_stderr_once() {
    let first = start_sleeper();

    let directory = test_directory();
    let state = directory.path().join("state");
    let mut command = childenv::fixture_command(BIN);
    command
        .args(["sleep", "-c", "1"])
        .arg("--state-dir")
        .arg(&state)
        .arg("--system-state-dir")
        .arg(system_state_dir_of(&state))
        .args(["--exit-after", EXIT_AFTER])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let mut wb = command.spawn().expect("start wb");

    let mut sleepers = vec![first];
    let missing = loop {
        let Some(pid) = sleepers.last().map(pid_of) else {
            break None;
        };
        if !wait_for_platform_skip(&state, pid) {
            break Some(pid);
        }
        if sleepers.len() == 2 {
            break None;
        }
        sleepers.push(start_sleeper());
    };
    if let Some(pid) = missing {
        let _ = wb.kill();
        let output = wb.wait_with_output().expect("reap wb");
        panic!("the run file holds no skip line for pid {pid}: {output:?}");
    }
    let wb_pid = libc::pid_t::try_from(wb.id()).expect("a process ID fits in pid_t");
    // SAFETY: the test did not reap `wb`, so its process ID is still its own.
    let sent = unsafe { libc::kill(wb_pid, libc::SIGTERM) };
    assert_eq!(sent, 0, "send SIGTERM: {}", io::Error::last_os_error());
    let output = wb.wait_with_output().expect("wait for wb");

    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stderr = String::from_utf8_lossy(&output.stderr);
    for sleeper in &sleepers {
        let pid = pid_of(sleeper);
        let line = format!("wb: skipped pid {pid} (sleep): {REASON_PLATFORM}");
        let count = stderr.lines().filter(|text| *text == line).count();
        assert_eq!(count, 1, "pid {pid}: {stderr}");
    }
}
