//! Tests that run the dry run of the built `wb` binary on this Mac.
//!
//! Each test gives its processes a name that no other test uses: a hard link
//! of this test binary, or of `wb`, in a temporary directory of
//! `CARGO_TARGET_TMPDIR`. A process gets its name from the file that it runs,
//! thus the link names the process.
//!
//! A busy process is this test binary, run with the ignored test
//! [`helper_busy`]. A test that measures no CPU use runs [`helper_idle`],
//! which uses no CPU. Each helper stops at its deadline, or at the end of file
//! on its standard input. When a test fails and drops its pipe, each helper
//! thus stops. `wb` stops at its next report when its standard output has no
//! reader.

#![cfg(target_os = "macos")]

use std::env;
use std::fs;
use std::io::{self, BufRead, BufReader, Read};
use std::mem::MaybeUninit;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{self, Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The path of the `wb` binary that cargo built for these tests.
const BIN: &str = env!("CARGO_BIN_EXE_wb");

/// The directory that cargo gives integration tests for temporary files.
const TARGET_TMPDIR: &str = env!("CARGO_TARGET_TMPDIR");

/// The variable that makes this test binary act as a helper. A helper test
/// that runs with no such variable does nothing.
const HELPER_VARIABLE: &str = "WB_TEST_HELPER";

/// The variable that gives the deadline of a helper, in milliseconds.
const DEADLINE_VARIABLE: &str = "WB_TEST_DEADLINE_MS";

/// The variable that names the program that [`helper_parent`] starts.
const CHILD_PROGRAM_VARIABLE: &str = "WB_TEST_CHILD_PROGRAM";

/// The variable that gives the arguments that [`helper_parent`] gives its
/// child, divided by [`ARGUMENT_SEPARATOR`].
const CHILD_ARGS_VARIABLE: &str = "WB_TEST_CHILD_ARGS";

/// The variable that makes [`helper_parent`] start its child in a new
/// process group, as a job-control shell starts a job.
const CHILD_NEW_GROUP_VARIABLE: &str = "WB_TEST_CHILD_NEW_GROUP";

/// The separator of the arguments in [`CHILD_ARGS_VARIABLE`].
const ARGUMENT_SEPARATOR: char = '\u{1f}';

/// The name of the helper test that keeps one core busy.
const BUSY_HELPER: &str = "helper_busy";

/// The name of the helper test that only waits. A test that does not
/// measure CPU use runs it, so that the test run keeps no core busy.
const IDLE_HELPER: &str = "helper_idle";

/// The name of the helper test that starts one child and waits.
const PARENT_HELPER: &str = "helper_parent";

/// The deadline of a helper when a test gives none. Each helper also stops
/// at the end of file on its standard input, which comes first in a test
/// that passes.
const DEFAULT_HELPER_DEADLINE: Duration = Duration::from_secs(30);

/// The time that a test waits for the first line of a report and, because a
/// report ends at the first line of the next report, also the time that it
/// waits for that next line. A report comes each second, and a loaded machine
/// can delay one.
const REPORT_TIMEOUT: Duration = Duration::from_secs(20);

/// The prefix of each line of a report that names a skipped process.
const SKIPPED_PREFIX: &str = "  skipped pid ";

/// The reason that a report gives for pid 0 and pid 1.
const REASON_SYSTEM: &str = "wb never touches pid 0 or pid 1";

/// The reason that a report gives for `wb` itself.
const REASON_WB: &str = "this is wb itself";

/// The reason that a report gives for an ancestor of `wb`.
const REASON_ANCESTOR: &str = "an ancestor of wb, and a stop of it can freeze the terminal of wb";

/// The reason that a report gives for a process of another user.
const REASON_ANOTHER_USER: &str = "a process of another user";

/// The reason that a report gives for a stopped process.
const REASON_STOPPED: &str = "stopped when wb found it, and wb did not stop it";

/// The count of each name that this process made, so that two names of one
/// test process differ.
static NAMES_MADE: AtomicU32 = AtomicU32::new(0);

/// Makes a name that no other test uses: `w`, the pid of this test process,
/// a count, and the low bits of the clock, in hexadecimal.
///
/// The name has 13 bytes, or 15 bytes when `full_short_name` is true. A
/// short name of 15 bytes is the length at which the kernel cuts it.
fn unique_name(full_short_name: bool) -> String {
    let count = NAMES_MADE.fetch_add(1, Ordering::Relaxed) & 0xfff;
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.subsec_nanos());
    let pid = process::id() & 0xf_ffff;
    if full_short_name {
        format!("w{pid:05x}{count:03x}{:06x}", nanos & 0xff_ffff)
    } else {
        format!("w{pid:05x}{count:03x}{:04x}", nanos & 0xffff)
    }
}

/// Makes a temporary directory of its own for one test.
fn test_directory() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("wb-dry-run-")
        .tempdir_in(TARGET_TMPDIR)
        .expect("a temporary directory in CARGO_TARGET_TMPDIR")
}

/// Puts a hard link of `source` with the file name `name` into `directory`,
/// or a copy when the link fails.
fn link(directory: &Path, name: &str, source: &Path) -> PathBuf {
    let target = directory.join(name);
    if fs::hard_link(source, &target).is_err() {
        fs::copy(source, &target).expect("copy the program");
    }
    target
}

/// Puts a hard link of this test binary with the file name `name` into
/// `directory`.
fn link_this_binary(directory: &Path, name: &str) -> PathBuf {
    link(
        directory,
        name,
        &env::current_exe().expect("the path of this test binary"),
    )
}

/// Gives the arguments that make a link of this test binary run the helper
/// test `helper`, and no other test.
fn helper_arguments(helper: &str) -> [&str; 5] {
    ["--exact", helper, "--ignored", "--test-threads=1", "-q"]
}

/// Makes the command that runs the helper test `helper` from `program`, a
/// link of this test binary.
fn helper_command(program: &Path, helper: &str) -> Command {
    let mut command = childenv::fixture_command(program);
    command
        .args(helper_arguments(helper))
        .env(HELPER_VARIABLE, "1");
    command
}

/// Gives the deadline of a helper from its environment.
fn helper_deadline() -> Instant {
    let millis = env::var(DEADLINE_VARIABLE)
        .ok()
        .and_then(|text| text.parse().ok())
        .map_or(DEFAULT_HELPER_DEADLINE, Duration::from_millis);
    Instant::now() + millis
}

/// Waits until standard input reaches its end, or until `deadline`.
fn wait_for_end_of_input(deadline: Instant) {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        let _ = sender.send(());
    });
    let _ = receiver.recv_timeout(deadline.saturating_duration_since(Instant::now()));
}

/// The helper that keeps one core busy until its deadline, or until its
/// standard input reaches its end.
#[test]
#[ignore = "the dry-run tests start this helper in a child process"]
fn helper_busy() {
    if env::var_os(HELPER_VARIABLE).is_none() {
        return;
    }
    let deadline = helper_deadline();
    thread::spawn(|| {
        let _ = io::copy(&mut io::stdin(), &mut io::sink());
        process::exit(0);
    });
    let mut spins = 0_u64;
    while Instant::now() < deadline {
        spins = std::hint::black_box(spins.wrapping_add(1));
    }
}

/// The helper that uses no CPU until its deadline, or until its standard
/// input reaches its end.
#[test]
#[ignore = "the dry-run tests start this helper in a child process"]
fn helper_idle() {
    if env::var_os(HELPER_VARIABLE).is_none() {
        return;
    }
    wait_for_end_of_input(helper_deadline());
}

/// The helper that starts one child, and stops it when its own standard input
/// reaches its end, or at its deadline. The child gets the standard output of
/// the helper.
#[test]
#[ignore = "the dry-run tests start this helper in a child process"]
fn helper_parent() {
    if env::var_os(HELPER_VARIABLE).is_none() {
        return;
    }
    let deadline = helper_deadline();
    let program = env::var_os(CHILD_PROGRAM_VARIABLE).expect("the program of the child");
    let arguments = env::var(CHILD_ARGS_VARIABLE).unwrap_or_default();
    let mut command = childenv::fixture_command(program);
    command
        .args(arguments.split(ARGUMENT_SEPARATOR))
        .stdin(Stdio::piped());
    if env::var_os(CHILD_NEW_GROUP_VARIABLE).is_some() {
        command.process_group(0);
    }
    let mut child = command.spawn().expect("start the child");
    let child_input = child.stdin.take();

    wait_for_end_of_input(deadline);

    drop(child_input);
    let _ = child.kill();
    let _ = child.wait();
}

/// A child process of a test. A drop ends and reaps it, so a test that fails
/// leaves no process.
struct Running {
    /// The child.
    child: Child,
    /// The pipe to its standard input. A drop closes it.
    input: Option<ChildStdin>,
    /// Whether a wait reaped the child.
    reaped: bool,
}

impl Running {
    /// Starts `command` with a pipe to its standard input.
    fn start(mut command: Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .spawn()
            .expect("start the child");
        let input = child.stdin.take();
        Self {
            child,
            input,
            reaped: false,
        }
    }

    /// Gives the process ID of the child.
    fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Gives the process ID as the kernel calls take it.
    fn raw_pid(&self) -> libc::pid_t {
        libc::pid_t::try_from(self.pid()).expect("a process ID fits in pid_t")
    }

    /// Takes the standard output of the child.
    fn take_stdout(&mut self) -> ChildStdout {
        self.child.stdout.take().expect("the child has a pipe")
    }

    /// Closes the standard input of the child, and waits until it ends.
    ///
    /// The wait reports each stop of the child and each continue. A continue
    /// shows a stop that a `SIGCONT` ended before the wait saw it. When the
    /// wait sees a stop, the test continues the child. The count holds the
    /// stops and the continues.
    fn finish(&mut self) -> Finished {
        drop(self.input.take());
        let mut stops = 0;
        loop {
            let mut status = 0;
            let mut usage = MaybeUninit::<libc::rusage>::zeroed();
            // SAFETY: `status` and `usage` are valid for writes, and the child
            // is not reaped, so its process ID is still its own.
            let waited = unsafe {
                libc::wait4(
                    self.raw_pid(),
                    &raw mut status,
                    libc::WUNTRACED | libc::WCONTINUED,
                    usage.as_mut_ptr(),
                )
            };
            if waited == -1 {
                let error = io::Error::last_os_error();
                assert_eq!(error.kind(), io::ErrorKind::Interrupted, "wait4: {error}");
                continue;
            }
            if libc::WIFSTOPPED(status) {
                stops += 1;
                self.continue_child();
                continue;
            }
            if libc::WIFCONTINUED(status) {
                stops += 1;
                continue;
            }
            self.reaped = true;
            // SAFETY: wait4 reaped the child, and filled `usage`.
            let usage = unsafe { usage.assume_init() };
            return Finished {
                cpu: time_of(usage.ru_utime) + time_of(usage.ru_stime),
                stops,
                exit_code: libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status)),
            };
        }
    }

    /// Stops the child with `SIGSTOP`, and waits until the kernel reports the
    /// stop.
    fn stop(&mut self) {
        // SAFETY: the child is not reaped, so its process ID is its own.
        let sent = unsafe { libc::kill(self.raw_pid(), libc::SIGSTOP) };
        assert_eq!(sent, 0, "send SIGSTOP: {}", io::Error::last_os_error());
        let mut status = 0;
        // SAFETY: `status` is valid for writes, and wait4 accepts a null rusage.
        let waited = unsafe {
            libc::wait4(
                self.raw_pid(),
                &raw mut status,
                libc::WUNTRACED,
                std::ptr::null_mut(),
            )
        };
        assert_eq!(waited, self.raw_pid(), "wait4 reports the stop");
        assert!(libc::WIFSTOPPED(status), "the child is stopped");
    }

    /// Continues the child with `SIGCONT`.
    fn continue_child(&self) {
        // SAFETY: the child is not reaped, so its process ID is its own.
        unsafe { libc::kill(self.raw_pid(), libc::SIGCONT) };
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if self.reaped {
            return;
        }
        drop(self.input.take());
        self.continue_child();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How a child ended.
#[derive(Debug)]
struct Finished {
    /// The CPU time that the child used, from the kernel.
    cpu: Duration,
    /// The count of the stops and the continues that the wait saw.
    stops: u32,
    /// The exit code, when the child exited.
    exit_code: Option<i32>,
}

/// Converts a `timeval` of a `rusage` to a duration.
fn time_of(value: libc::timeval) -> Duration {
    let seconds = u64::try_from(value.tv_sec).expect("a time after zero");
    let micros = u64::try_from(value.tv_usec).expect("a time after zero");
    Duration::from_secs(seconds) + Duration::from_micros(micros)
}

/// Starts a busy process from `program`, a link of this test binary, that
/// stops at `deadline` or at the end of its standard input.
fn start_busy(program: &Path, deadline: Duration) -> Running {
    start_helper(program, BUSY_HELPER, deadline)
}

/// Starts a process from `program`, a link of this test binary, that uses no
/// CPU and stops at the end of its standard input.
fn start_idle(program: &Path) -> Running {
    start_helper(program, IDLE_HELPER, DEFAULT_HELPER_DEADLINE)
}

/// Starts the helper test `helper` from `program`, a link of this test
/// binary, with the deadline `deadline`.
fn start_helper(program: &Path, helper: &str, deadline: Duration) -> Running {
    let mut command = helper_command(program, helper);
    command
        .env(DEADLINE_VARIABLE, deadline.as_millis().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Running::start(command)
}

/// Starts [`helper_parent`] from `program`, a link of this test binary. The
/// helper starts `child` with `arguments`.
fn start_parent(
    program: &Path,
    child: &Path,
    arguments: &[&str],
    new_group: bool,
    stdout: Stdio,
) -> Running {
    let mut command = helper_command(program, PARENT_HELPER);
    command
        .env(CHILD_PROGRAM_VARIABLE, child)
        .env(
            CHILD_ARGS_VARIABLE,
            arguments.join(&ARGUMENT_SEPARATOR.to_string()),
        )
        .stdout(stdout)
        .stderr(Stdio::null());
    if new_group {
        command.env(CHILD_NEW_GROUP_VARIABLE, "1");
    }
    Running::start(command)
}

/// Starts `program`, a link of `wb` or `wb` itself, with a dry run of the
/// processes of `name`, and gives its reports.
fn start_wb(program: &Path, name: &str, limit: &[&str]) -> (Running, Reports) {
    let mut command = childenv::fixture_command(program);
    command
        .arg(name)
        .args(limit)
        .arg("--dry-run")
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut wb = Running::start(command);
    let reports = Reports::read(wb.take_stdout(), name);
    (wb, reports)
}

/// Starts `wb` with a dry run of the processes of `name`, and a limit of one
/// core.
fn dry_run(name: &str) -> (Running, Reports) {
    start_wb(Path::new(BIN), name, &["-c", "1"])
}

/// One report, as a test reads it.
#[derive(Debug)]
struct Report {
    /// The first line.
    header: String,
    /// The count of the processes that `wb` limits.
    processes: usize,
    /// Their CPU use, in cores.
    cores: f64,
    /// The length of the window of the report.
    window: Duration,
    /// The pid and the reason of each skipped process.
    skipped: Vec<(u32, String)>,
}

impl Report {
    /// Gives the CPU time of the report, in core seconds: its cores times the
    /// length of its window. A window that a stall of `wb` makes longer than
    /// one second thus keeps all of its CPU time.
    fn core_seconds(&self) -> f64 {
        self.cores * self.window.as_secs_f64()
    }
}

/// The reports of one run of `wb`, from its standard output.
struct Reports {
    /// Each line of the output.
    lines: Receiver<String>,
    /// The name of the processes, which starts the first line of a report.
    name: String,
    /// The first line of the next report, when a read already got it.
    pending: Option<String>,
}

impl Reports {
    /// Reads the lines of `stdout` in a thread of their own.
    fn read(stdout: ChildStdout, name: &str) -> Self {
        let (sender, lines) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
        Self {
            lines,
            name: name.to_owned(),
            pending: None,
        }
    }

    /// Tells whether `line` is the first line of a report.
    fn is_header(&self, line: &str) -> bool {
        line.starts_with(&format!("{}: ", self.name))
    }

    /// Gives the next report. Lines that are not part of a report, for example
    /// the lines of a test harness, do not count.
    ///
    /// A report ends at the first line of the next report, or at the end of
    /// the output. Thus `next` returns when `wb` starts the report after it,
    /// about one second after the report itself. A pause between two lines of
    /// one report, for example when the machine stalls `wb`, does not end it.
    fn next(&mut self) -> Report {
        let deadline = Instant::now() + REPORT_TIMEOUT;
        let header = loop {
            let line = match self.pending.take() {
                Some(line) => line,
                None => self
                    .receive(deadline)
                    .unwrap_or_else(|| panic!("wb ended before a report")),
            };
            if self.is_header(&line) {
                break line;
            }
        };
        let mut report = parse_header(&self.name, &header);
        let deadline = Instant::now() + REPORT_TIMEOUT;
        while let Some(line) = self.receive(deadline) {
            if self.is_header(&line) {
                self.pending = Some(line);
                break;
            }
            if let Some(rest) = line.strip_prefix(SKIPPED_PREFIX) {
                report.skipped.push(parse_skipped(rest));
            }
        }
        report
    }

    /// Gives the next line of the output, or `None` at the end of the output.
    ///
    /// # Panics
    ///
    /// Panics when no line comes before `deadline`.
    fn receive(&self, deadline: Instant) -> Option<String> {
        match self
            .lines
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(line) => Some(line),
            Err(RecvTimeoutError::Timeout) => panic!("no line of wb within {REPORT_TIMEOUT:?}"),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }

    /// Gives the report after the next one. The first report of a run can
    /// cover a window in which a process of the test was still starting.
    fn second(&mut self) -> Report {
        let _ = self.next();
        self.next()
    }
}

/// Reads the first line of a report: `NAME: 2 processes, 1.98 cores (198%)
/// over 1.01 s, limit 1.00 cores (100%)`.
fn parse_header(name: &str, line: &str) -> Report {
    let rest = line
        .strip_prefix(&format!("{name}: "))
        .expect("the line starts with the name");
    let mut parts = rest.split(", ");
    let processes = parts
        .next()
        .and_then(|part| part.split(' ').next())
        .and_then(|count| count.parse().ok())
        .unwrap_or_else(|| panic!("a count of processes: {line:?}"));
    let mut usage = parts
        .next()
        .unwrap_or_else(|| panic!("a use: {line:?}"))
        .split(' ');
    let cores = usage
        .next()
        .and_then(|cores| cores.parse().ok())
        .unwrap_or_else(|| panic!("a count of cores: {line:?}"));
    let window = usage
        .skip_while(|word| *word != "over")
        .nth(1)
        .and_then(|seconds| seconds.parse().ok())
        .and_then(|seconds| Duration::try_from_secs_f64(seconds).ok())
        .unwrap_or_else(|| panic!("the length of the window: {line:?}"));
    assert!(
        parts.next().is_some_and(|part| part.starts_with("limit ")),
        "the line gives the limit: {line:?}"
    );
    Report {
        header: line.to_owned(),
        processes,
        cores,
        window,
        skipped: Vec::new(),
    }
}

/// Reads the rest of a line of a skipped process: `812 (node): reason`.
fn parse_skipped(rest: &str) -> (u32, String) {
    let (pid, after) = rest
        .split_once(' ')
        .unwrap_or_else(|| panic!("a pid: {rest:?}"));
    let (_, reason) = after
        .split_once("): ")
        .unwrap_or_else(|| panic!("a name and a reason: {rest:?}"));
    (
        pid.parse().unwrap_or_else(|_| panic!("a pid: {rest:?}")),
        reason.to_owned(),
    )
}

/// The count of the busy processes of the CPU test.
const BUSY_COUNT: usize = 2;

/// The deadline of the busy processes of the CPU test.
const BUSY_DEADLINE: Duration = Duration::from_millis(3_000);

/// The CPU use that the reports give agrees with the CPU time that the
/// kernel gives for the busy processes when they end.
///
/// Each busy process uses one core when the machine has a free core. On a
/// loaded machine it gets less, thus the test compares the reports with the
/// CPU time that the processes really used. The processes start after `wb`,
/// thus `wb` counts all of their CPU time.
///
/// A loaded machine can also stall `wb`, and a stall makes the window of a
/// report longer than one second. Thus the test adds the core seconds of each
/// report, which are its cores times the length of its window, and not its
/// cores.
#[test]
fn the_dry_run_reports_the_cpu_of_n_busy_processes_and_stops_none() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let (_wb, mut reports) = dry_run(&name);
    let first = reports.next();
    assert_eq!(first.processes, 0, "no busy process yet: {first:?}");

    let mut busy: Vec<Running> = (0..BUSY_COUNT)
        .map(|_| start_busy(&program, BUSY_DEADLINE))
        .collect();
    // The deadline ends each busy process. A thread of its own waits on each
    // busy process, so that each wait looks at its child while the child
    // runs. The wait counts each stop that it sees, and each continue, which
    // shows a stop that a SIGCONT ended before the wait saw it.
    let finished: Vec<Finished> = thread::scope(|scope| {
        let waits: Vec<_> = busy
            .iter_mut()
            .map(|process| scope.spawn(move || process.finish_at_deadline()))
            .collect();
        waits
            .into_iter()
            .map(|wait| {
                wait.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });

    // A quiet report counts only after a busy one: the report after `first`
    // covers a window that ended before the busy processes started. The busy
    // processes ended before this loop, thus two quiet reports after a busy
    // one show that the reports covered all of their CPU time. With no busy
    // report, the loop stops after REPORT_TIMEOUT, and the assertions fail.
    let give_up = Instant::now() + REPORT_TIMEOUT;
    let mut during = Vec::new();
    let mut quiet = 0;
    let mut busy_seen = false;
    while quiet < 2 && (busy_seen || Instant::now() < give_up) {
        let report = reports.next();
        busy_seen |= report.processes > 0;
        quiet = if busy_seen && report.processes == 0 {
            quiet + 1
        } else {
            0
        };
        during.push(report);
    }

    for result in &finished {
        assert_eq!(result.stops, 0, "wb stopped no process: {result:?}");
        assert_eq!(
            result.exit_code,
            Some(0),
            "it ended at its deadline: {result:?}"
        );
    }
    let most = during.iter().map(|report| report.processes).max();
    assert_eq!(most, Some(BUSY_COUNT), "the reports: {during:#?}");

    let used: f64 = finished.iter().map(|result| result.cpu.as_secs_f64()).sum();
    let reported: f64 = during.iter().map(Report::core_seconds).sum();
    let tolerance = 0.2 * used + 0.2;
    assert!(
        (reported - used).abs() <= tolerance,
        "the reports give {reported:.2} core seconds, and the kernel gives {used:.2}: \
         {during:#?}"
    );
}

impl Running {
    /// Waits until the child ends at its own deadline, with its standard
    /// input still open.
    fn finish_at_deadline(&mut self) -> Finished {
        let input = self.input.take();
        let finished = self.finish();
        drop(input);
        finished
    }
}

/// A process matches only on its exact name, also when the name is longer
/// than the 15 bytes of the short name.
#[test]
fn a_long_name_matches_only_the_processes_of_that_name() {
    let directory = test_directory();
    let base = unique_name(true);
    let names = [format!("{base}alpha"), format!("{base}bravo"), base];
    let _processes: Vec<Running> = names
        .iter()
        .map(|name| start_idle(&link_this_binary(directory.path(), name)))
        .collect();

    for name in &names {
        let (_wb, mut reports) = dry_run(name);
        let report = reports.second();
        assert_eq!(report.processes, 1, "{name}: {report:?}");
        assert!(report.skipped.is_empty(), "{name}: {report:?}");
    }
}

#[test]
fn pid_0_and_pid_1_are_skipped() {
    for (name, pid) in [("kernel_task", 0), ("launchd", 1)] {
        let (_wb, mut reports) = dry_run(name);
        let report = reports.next();
        assert!(
            report.skipped.contains(&(pid, REASON_SYSTEM.to_owned())),
            "{name}: {report:?}"
        );
        assert_eq!(report.processes, 0, "{name}: {report:?}");
    }
}

/// `logd` runs as root on each Mac.
#[test]
fn a_process_of_another_user_is_skipped() {
    let (_wb, mut reports) = dry_run("logd");
    let report = reports.next();
    assert!(!report.skipped.is_empty(), "{report:?}");
    for (pid, reason) in &report.skipped {
        assert_eq!(reason, REASON_ANOTHER_USER, "pid {pid}: {report:?}");
    }
    assert_eq!(report.processes, 0, "{report:?}");
}

#[test]
fn wb_itself_is_skipped() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link(directory.path(), &name, Path::new(BIN));
    let (wb, mut reports) = start_wb(&program, &name, &["-c", "1"]);
    let report = reports.next();
    assert_eq!(
        report.skipped,
        vec![(wb.pid(), REASON_WB.to_owned())],
        "{report:?}"
    );
    assert_eq!(report.processes, 0);
}

/// A helper with the name runs `wb` as its child, thus it is the parent of
/// `wb`.
#[test]
fn an_ancestor_of_wb_is_skipped() {
    let directory = test_directory();
    let name = unique_name(false);
    let parent_program = link_this_binary(directory.path(), &name);
    let mut parent = start_parent(
        &parent_program,
        Path::new(BIN),
        &[&name, "-c", "1", "--dry-run"],
        false,
        Stdio::piped(),
    );
    let mut reports = Reports::read(parent.take_stdout(), &name);
    let report = reports.next();
    assert_eq!(
        report.skipped,
        vec![(parent.pid(), REASON_ANCESTOR.to_owned())],
        "{report:?}"
    );
    assert_eq!(report.processes, 0);
}

/// A helper with the name `zsh` starts a process in a new process group,
/// as a job-control shell starts a job. In the group of the helper, the same
/// process is not a job.
#[test]
fn a_job_of_a_shell_is_skipped_and_a_child_in_the_group_of_the_shell_is_not() {
    for new_group in [true, false] {
        let directory = test_directory();
        let shell = link_this_binary(directory.path(), "zsh");
        let name = unique_name(false);
        let child = link_this_binary(directory.path(), &name);
        let parent = start_parent(
            &shell,
            &child,
            &helper_arguments(IDLE_HELPER),
            new_group,
            Stdio::null(),
        );

        let (_wb, mut reports) = dry_run(&name);
        let report = reports.second();
        if new_group {
            let reason = format!("a job of the interactive shell zsh (pid {})", parent.pid());
            assert_eq!(report.skipped.len(), 1, "{report:?}");
            assert_eq!(
                report.skipped.first().map(|(_, why)| why.as_str()),
                Some(reason.as_str()),
                "{report:?}"
            );
            assert_eq!(report.processes, 0, "{report:?}");
        } else {
            assert!(report.skipped.is_empty(), "{report:?}");
            assert_eq!(report.processes, 1, "{report:?}");
        }
    }
}

#[test]
fn a_process_that_is_stopped_when_wb_finds_it_is_skipped() {
    let directory = test_directory();
    let name = unique_name(false);
    let mut stopped = start_idle(&link_this_binary(directory.path(), &name));
    stopped.stop();

    let (_wb, mut reports) = dry_run(&name);
    let report = reports.next();
    assert_eq!(
        report.skipped,
        vec![(stopped.pid(), REASON_STOPPED.to_owned())],
        "{report:?}"
    );
    assert_eq!(report.processes, 0);
}

/// A limit at or above the count of cores of this Mac gets a warning on the
/// error output, and the dry run starts.
#[test]
fn a_limit_with_no_effect_gets_a_warning() {
    let name = unique_name(false);
    let mut command = childenv::fixture_command(BIN);
    command
        .args([name.as_str(), "-c", "100000", "--dry-run"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut wb = Running::start(command);
    let mut stderr = wb.child.stderr.take().expect("a pipe");
    let mut reports = Reports::read(wb.take_stdout(), &name);
    let report = reports.next();
    assert_eq!(report.processes, 0, "{}", report.header);

    drop(wb);
    let mut warning = String::new();
    stderr
        .read_to_string(&mut warning)
        .expect("read the error output");
    assert!(
        warning.contains("is at or above the") && warning.contains("has no effect"),
        "the warning: {warning:?}"
    );
}

/// `--exit-after` ends the dry run by itself, with the exit code 0, also when
/// its standard output has a reader.
#[test]
fn the_dry_run_stops_by_itself_after_exit_after() {
    let name = unique_name(false);
    let started = Instant::now();
    let mut command = childenv::fixture_command(BIN);
    command
        .args([name.as_str(), "-c", "1", "--dry-run", "--exit-after", "2"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut wb = Running::start(command);
    let mut reports = Reports::read(wb.take_stdout(), &name);
    let _ = reports.next();
    let finished = wb.finish();
    assert_eq!(finished.exit_code, Some(0), "{finished:?}");
    assert!(
        started.elapsed() < REPORT_TIMEOUT,
        "the dry run ended after {:?}",
        started.elapsed()
    );
}

/// The names that the tests make are unique and have the lengths that the
/// tests need.
#[test]
fn the_unique_names_have_13_and_15_bytes() {
    let short = unique_name(false);
    let full = unique_name(true);
    assert_eq!(short.len(), 13, "{short}");
    assert_eq!(full.len(), 15, "{full}");
    assert_ne!(short, unique_name(false));
}
