//! Tests that run the dry run of the built `wb` binary on this Mac.
//!
//! The helpers that these tests share with the tests of the limit are in
//! `tests/support/mod.rs`. `wb` stops at its next report when its standard
//! output has no reader.

#![cfg(target_os = "macos")]

mod support;

use std::env;
use std::io::{self, BufRead, BufReader, Read};
use std::mem::MaybeUninit;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{ChildStdout, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use support::{
    helper_arguments, helper_command, helper_deadline, link, link_this_binary, start_busy,
    start_idle, test_directory, time_of, unique_name, wait_for_end_of_input, Running, BIN,
    HELPER_VARIABLE, IDLE_HELPER,
};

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

/// The name of the helper test that starts one child and waits.
const PARENT_HELPER: &str = "helper_parent";

/// The time that a test waits for the first line of a report and, because a
/// report ends at the first line of the next report, also the time that it
/// waits for that next line. A report comes each second, and a loaded machine
/// can delay one.
const REPORT_TIMEOUT: Duration = testwait::EVENT_BOUND;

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

/// The reason that a report gives for an Apple platform binary.
const REASON_PLATFORM: &str = "an Apple platform binary, which wb limits only with --allow-system";

/// The reason that a report gives for a stopped process.
const REASON_STOPPED: &str = "stopped when wb found it, and wb did not stop it";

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

impl Running {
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

/// Like [`dry_run`], with `--allow-system`.
fn dry_run_allow_system(name: &str) -> (Running, Reports) {
    start_wb(Path::new(BIN), name, &["-c", "1", "--allow-system"])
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

/// The count of the reports that must count both busy processes before the
/// test ends them. Three reports give about 3 s of CPU time to each process.
const BUSY_REPORTS: usize = 3;

/// The CPU use that the reports give agrees with the CPU time that the
/// kernel gives for the busy processes when they end.
///
/// The busy processes run until [`BUSY_REPORTS`] reports counted both of
/// them, and then the test closes their standard input. Thus a stall of `wb`
/// or of a start only makes the test longer.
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
        .map(|_| start_busy(&program, testwait::PARTNER_LIFE))
        .collect();
    // A thread of its own waits on each busy process, so that each wait
    // looks at its child while the child runs. The wait counts each stop that
    // it sees, and each continue, which shows a stop that a SIGCONT ended
    // before the wait saw it. The end of its standard input ends each busy
    // process, thus this thread takes the pipes before the waits start.
    let mut during = Vec::new();
    let finished: Vec<Finished> = thread::scope(|scope| {
        // The pipes live in this closure. When a read of a report panics, the
        // unwind drops them, the busy processes end, and the scope can join
        // its threads.
        let inputs: Vec<_> = busy
            .iter_mut()
            .map(|process| process.input.take())
            .collect();
        let waits: Vec<_> = busy
            .iter_mut()
            .map(|process| scope.spawn(move || process.finish()))
            .collect();
        let give_up = Instant::now() + REPORT_TIMEOUT;
        let mut counted = 0;
        while counted < BUSY_REPORTS && Instant::now() < give_up {
            let report = reports.next();
            counted += usize::from(report.processes == BUSY_COUNT);
            during.push(report);
        }
        drop(inputs);
        waits
            .into_iter()
            .map(|wait| {
                wait.join()
                    .unwrap_or_else(|panic| std::panic::resume_unwind(panic))
            })
            .collect()
    });

    // A quiet report counts only after a busy one: the report after `first`
    // can cover a window that ended before the busy processes started. The
    // busy processes ended before this loop, thus two quiet reports after a
    // busy one show that the reports covered all of their CPU time. With no
    // busy report, the loop stops after REPORT_TIMEOUT, and the assertions
    // fail.
    let give_up = Instant::now() + REPORT_TIMEOUT;
    let mut quiet = 0;
    let mut busy_seen = during.iter().any(|report| report.processes > 0);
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
            "it ended at the end of its standard input: {result:?}"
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
        let (_wb, mut reports) = dry_run_allow_system(name);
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
    let (_wb, mut reports) = dry_run_allow_system("logd");
    let report = reports.next();
    assert!(!report.skipped.is_empty(), "{report:?}");
    for (pid, reason) in &report.skipped {
        assert_eq!(reason, REASON_ANOTHER_USER, "pid {pid}: {report:?}");
    }
    assert_eq!(report.processes, 0, "{report:?}");
}

/// Starts `/bin/sleep`, which outlives each wait of a test for a report.
fn start_sleeper() -> Running {
    let mut command = childenv::fixture_command("/bin/sleep");
    command
        .arg(testwait::PARTNER_LIFE.as_secs().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Running::start(command)
}

/// `/bin/sleep` is an Apple platform binary on each Mac. Other `sleep`
/// processes can exist, thus the test reads only the pid of its own child.
#[test]
fn an_apple_platform_binary_is_skipped_without_allow_system() {
    let sleeper = start_sleeper();

    let (_wb, mut reports) = dry_run("sleep");
    let report = reports.second();
    assert!(
        report
            .skipped
            .contains(&(sleeper.pid(), REASON_PLATFORM.to_owned())),
        "{report:?}"
    );
}

#[test]
fn allow_system_lifts_the_platform_rule() {
    let sleeper = start_sleeper();

    let (_wb, mut reports) = dry_run_allow_system("sleep");
    let report = reports.second();
    assert!(
        report.skipped.iter().all(|(pid, _)| *pid != sleeper.pid()),
        "{report:?}"
    );
    assert!(report.processes >= 1, "{report:?}");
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
