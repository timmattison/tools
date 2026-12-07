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
use std::io::{self, BufRead, BufReader, Write};
use std::mem::{self, MaybeUninit};
use std::path::{Path, PathBuf};
use std::process::{self, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use support::{
    helper_command, link_this_binary, test_directory, time_of, unique_name, BIN, BUSY_HELPER,
    DEADLINE_VARIABLE, HELPER_VARIABLE, IDLE_HELPER,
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

/// The bound that each `wb` of these tests gets, in seconds.
const EXIT_AFTER: &str = "60";

/// The deadline of a helper of these tests.
const HELPER_DEADLINE: Duration = Duration::from_secs(60);

/// The time that a test waits for an event of a child. A loaded machine can
/// delay one.
const EVENT_TIMEOUT: Duration = Duration::from_secs(30);

/// The time that a test keeps `wb` stopped from outside while the group runs.
/// It is shorter than [`STOP_GAP`], thus only the `SIGCONT` restarts the
/// limit, and not the gap between two ticks.
const OUTSIDE_STOP: Duration = Duration::from_millis(500);
const _: () = assert!(OUTSIDE_STOP.as_millis() < STOP_GAP.as_millis());

/// The count of the times that a test stops `wb` from outside. A limit that
/// does not restart at `SIGCONT` adds the CPU time of each run to one debt.
/// At 0.01 cores, ten runs of [`OUTSIDE_STOP`] make a debt longer than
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

/// What the wait of a child reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Event {
    /// The child stopped.
    Stopped,
    /// The child continued.
    ///
    /// On macOS, a `SIGCONT` does not wake a `waitpid` that sleeps. The wait
    /// sees the continue only when a different child of the test process
    /// changes state, and the next stop of the child clears it. Thus a test
    /// must not wait for this event of a child that `wb` stops again. Two
    /// stops prove the continue between them.
    Continued,
    /// The child ended, with its exit code when it exited.
    Ended(Option<i32>),
}

/// A child process of a test, with a thread that waits on it.
///
/// The thread reports each stop, each continue, and the end, and it never
/// continues the child. A drop continues and kills a child that did not end.
struct Watched {
    /// The process ID.
    pid: libc::pid_t,
    /// The pipe to the standard input. A drop closes it.
    input: Option<ChildStdin>,
    /// The events of the wait, in order.
    events: Receiver<Event>,
    /// The lines of the standard output, when the command gave a pipe.
    lines: Option<Receiver<String>>,
    /// Whether the wait reaped the child.
    ended: Arc<AtomicBool>,
    /// The thread that waits on the child.
    waiter: Option<JoinHandle<()>>,
}

impl Watched {
    /// Starts `command` with a pipe to its standard input.
    fn start(mut command: Command) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .spawn()
            .expect("start the child");
        let pid = libc::pid_t::try_from(child.id()).expect("a process ID fits in pid_t");
        let input = child.stdin.take();
        let lines = child.stdout.take().map(|stdout| {
            let (sender, lines) = mpsc::channel();
            thread::spawn(move || {
                for line in BufReader::new(stdout).lines() {
                    let Ok(line) = line else { break };
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
            lines
        });
        // The wait thread reaps the child. A drop of `Child` reaps nothing.
        drop(child);
        let (sender, events) = mpsc::channel();
        let ended = Arc::new(AtomicBool::new(false));
        let reaped = Arc::clone(&ended);
        let waiter = thread::spawn(move || loop {
            let mut status = 0;
            // SAFETY: `status` is valid for writes, and this thread is the one
            // reaper of the child.
            let waited =
                unsafe { libc::waitpid(pid, &raw mut status, libc::WUNTRACED | libc::WCONTINUED) };
            let event = if waited == -1 {
                if io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {
                    continue;
                }
                Event::Ended(None)
            } else if libc::WIFSTOPPED(status) {
                Event::Stopped
            } else if libc::WIFCONTINUED(status) {
                Event::Continued
            } else {
                Event::Ended(libc::WIFEXITED(status).then(|| libc::WEXITSTATUS(status)))
            };
            if matches!(event, Event::Ended(_)) {
                reaped.store(true, Ordering::SeqCst);
                let _ = sender.send(event);
                return;
            }
            let _ = sender.send(event);
        });
        Self {
            pid,
            input,
            events,
            lines,
            ended,
            waiter: Some(waiter),
        }
    }

    /// Waits for the first event that is `wanted`, and gives each event
    /// before it.
    ///
    /// # Panics
    ///
    /// Panics when no such event comes within [`EVENT_TIMEOUT`], or when the
    /// child ends first.
    fn wait_for(&self, wanted: Event) -> Vec<Event> {
        let deadline = Instant::now() + EVENT_TIMEOUT;
        let mut before = Vec::new();
        loop {
            let event = match self
                .events
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(event) => event,
                Err(RecvTimeoutError::Timeout) => {
                    panic!(
                        "no {wanted:?} of pid {} within {EVENT_TIMEOUT:?}: {before:?}",
                        self.pid
                    )
                }
                Err(RecvTimeoutError::Disconnected) => {
                    panic!("pid {} gave no {wanted:?}: {before:?}", self.pid)
                }
            };
            let matched = match (wanted, event) {
                (Event::Ended(_), Event::Ended(_)) => true,
                _ => wanted == event,
            };
            if matched {
                if let Event::Ended(code) = event {
                    before.push(Event::Ended(code));
                }
                return before;
            }
            if let Event::Ended(_) = event {
                panic!("pid {} ended before {wanted:?}: {before:?}", self.pid);
            }
            before.push(event);
        }
    }

    /// Waits until the child ends, and gives its exit code.
    fn wait_for_end(&self) -> Option<i32> {
        match self.wait_for(Event::Ended(None)).last() {
            Some(Event::Ended(code)) => *code,
            _ => None,
        }
    }

    /// Gives each event that arrived and that no wait read yet.
    fn pending_events(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }

    /// Sends `signal` to the child.
    fn signal(&self, signal: c_int) {
        assert!(!self.ended.load(Ordering::SeqCst), "pid {} ended", self.pid);
        // SAFETY: the wait thread did not reap the child, so its process ID is
        // still its own.
        let sent = unsafe { libc::kill(self.pid, signal) };
        assert_eq!(sent, 0, "send {signal}: {}", io::Error::last_os_error());
    }

    /// Tells whether the kernel shows the child as stopped.
    fn is_stopped(&self) -> bool {
        let size =
            c_int::try_from(mem::size_of::<libc::proc_bsdshortinfo>()).expect("a small structure");
        let mut info = MaybeUninit::<libc::proc_bsdshortinfo>::zeroed();
        // SAFETY: the call writes at most `size` bytes into `info`.
        let filled = unsafe {
            libc::proc_pidinfo(
                self.pid,
                libc::PROC_PIDT_SHORTBSDINFO,
                0,
                info.as_mut_ptr().cast(),
                size,
            )
        };
        assert_eq!(filled, size, "read the state of pid {}", self.pid);
        // SAFETY: the call filled the whole structure, which holds only
        // integers and arrays of `c_char`.
        let info = unsafe { info.assume_init() };
        info.pbsi_status == libc::SSTOP
    }

    /// Gives the first line of the standard output that starts with
    /// `prefix`, without the prefix.
    fn line_with(&self, prefix: &str, timeout: Duration) -> String {
        let lines = self.lines.as_ref().expect("the child has a pipe");
        let deadline = Instant::now() + timeout;
        loop {
            match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(line) => {
                    if let Some(rest) = line.strip_prefix(prefix) {
                        return rest.to_owned();
                    }
                }
                Err(error) => panic!("no line {prefix:?} of pid {}: {error}", self.pid),
            }
        }
    }
}

impl Drop for Watched {
    fn drop(&mut self) {
        drop(self.input.take());
        if !self.ended.load(Ordering::SeqCst) {
            // SAFETY: the wait thread did not reap the child, so its process
            // ID is still its own.
            unsafe {
                libc::kill(self.pid, libc::SIGCONT);
                libc::kill(self.pid, libc::SIGKILL);
            }
        }
        if let Some(waiter) = self.waiter.take() {
            let _ = waiter.join();
        }
    }
}

/// Starts `wb` with a limit of the processes of `name`, bound by
/// [`EXIT_AFTER`]. The run file goes into `state_dir`.
fn start_limit(state_dir: &Path, name: &str, limit: &[&str]) -> Watched {
    let mut command = childenv::fixture_command(BIN);
    command
        .arg(name)
        .args(limit)
        .arg("--state-dir")
        .arg(state_dir)
        .args(["--exit-after", EXIT_AFTER])
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Watched::start(command)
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
    let wb = start_limit(&directory.path().join("state"), &name, &["-p", "1"]);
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
    // At 0.01 cores, a stop that holds the use of one scan period lasts about
    // 1 s, thus a second stop comes soon. A debt of the runs while wb was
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

/// Makes the command of `wb --status`. It reads `state_dir` when it is given.
fn status_command(state_dir: Option<&Path>) -> process::Command {
    let mut command = childenv::fixture_command(BIN);
    command.arg("--status").env("COLUMNS", STATUS_COLUMNS);
    if let Some(state_dir) = state_dir {
        command.arg("--state-dir").arg(state_dir);
    }
    command
}

/// Runs `wb --status` for `state_dir`.
fn run_status(state_dir: &Path) -> process::Output {
    status_command(Some(state_dir))
        .output()
        .expect("the wb binary starts")
}

/// Gives the glyphs of the standard output of `output`.
fn glyphs_of(output: &process::Output) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(&output.stdout))
}

/// Gives the run files in `state_dir`, in the order of their names.
fn run_files(state_dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(state_dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .map(|entry| entry.expect("a directory entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .collect();
    files.sort();
    files
}

/// Gives the pid of `child` as the type of the run file.
fn pid_of(child: &Watched) -> u32 {
    u32::try_from(child.pid).expect("a process ID is not negative")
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

/// After a `SIGKILL` of `wb`, `wb --status` shows the run as orphaned, lists
/// the stopped process, gives the recovery command, and exits 1.
#[test]
fn status_after_a_sigkill_of_wb_shows_the_orphaned_run_and_the_recovery_command() {
    let directory = test_directory();
    let state = directory.path().join("state");
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let wb = start_limit(&state, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);

    wb.signal(libc::SIGKILL);
    assert_eq!(wb.wait_for_end(), None, "a signal ended wb");
    assert!(busy.is_stopped(), "a SIGKILL leaves the process stopped");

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

    let output = status_command(None)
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

/// Runs `wb --release` for `state_dir`, with the name `name` when it is
/// given.
fn run_release(state_dir: &Path, name: Option<&str>) -> process::Output {
    let mut command = childenv::fixture_command(BIN);
    command.arg("--release");
    if let Some(name) = name {
        command.arg(name);
    }
    command
        .arg("--state-dir")
        .arg(state_dir)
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
    wb.signal(libc::SIGKILL);
    assert_eq!(wb.wait_for_end(), None, "a signal ended wb");
    assert!(busy.is_stopped(), "a SIGKILL leaves the process stopped");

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
/// waits until the helper is stopped, then kills the `wb`. It gives the pid of
/// the dead `wb`, the name, and the stopped helper.
fn make_orphan(directory: &Path, state_dir: &Path) -> (u32, String, Watched) {
    let name = unique_name(false);
    let program = link_this_binary(directory, &name);
    let wb = start_limit(state_dir, &name, &TINY_LIMIT);
    let busy = start_helper(&program, BUSY_HELPER);
    busy.wait_for(Event::Stopped);
    wb.signal(libc::SIGKILL);
    assert_eq!(wb.wait_for_end(), None, "a signal ended wb");
    assert!(busy.is_stopped(), "a SIGKILL leaves the process stopped");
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
