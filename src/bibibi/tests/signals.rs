//! Item 8 of the plan: signals.
//!
//! Each test starts `bibibi` in its own process group and sends one or more
//! signals to the `bibibi` process alone, while a test command runs. One test
//! also closes the read end of the standard error pipe first, as a hangup does
//! when the terminal is gone.
//!
//! The test command is one of two scripts, and each one has a bound of its own.
//! [`STALLING_SCRIPT`] starts a `sleep 600`, so a child that `bibibi` does not
//! stop outlives each wait of the test. The drop of the [`Run`] kills that child.
//! [`SELF_SIGNALLING_SCRIPT`] waits for the release file and also sends signals
//! to itself.
//!
//! Each start of `bibibi` states the disposition of each stop signal. A test
//! run under `nohup` hands an ignored SIGHUP to each child, and a test that does
//! not state the disposition then measures the test run and not `bibibi`.
#![cfg(unix)]

mod support;

use std::ffi::c_int;
use std::fs::{self, File};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::PathBuf;
use std::process::{Child, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use gitscratch::testing::TestRepo;
use stopsignals::testing::start_with_dispositions;
use support::{add_test_commit_with, bibibi_command, linear_history, snapshot, Snapshot};
use tempfile::TempDir;

/// The ceiling on every wait for `bibibi`, so a wedged run fails the test.
const DEADLINE: Duration = testwait::EVENT_BOUND;

/// How long a wait for a process to die lasts.
const DEATH_DEADLINE: Duration = testwait::EVENT_BOUND;

/// How often a wait looks again.
const POLL: Duration = Duration::from_millis(10);

const VALUES: [&str; 10] = [
    "good", "good", "good", "good", "good", "bad", "bad", "bad", "bad", "bad",
];

/// The file that the test script creates when it holds the run.
const MARKER: &str = "marker";

/// The file that gets the pids of the test script.
const PIDS: &str = "pids";

/// The file that tells [`SELF_SIGNALLING_SCRIPT`] to continue.
const RELEASE: &str = "release";

/// The file that gets the standard output of `bibibi`.
const STDOUT: &str = "stdout";

/// The file that gets the standard error of `bibibi`.
const STDERR: &str = "stderr";

/// A stack size in bytes, 2^56, that no address space holds. A `bibibi` that
/// gets it in `RUST_MIN_STACK` cannot start a thread.
const UNMAPPABLE_STACK_BYTES: &str = "72057594037927936";

/// The test script. It answers at once at commits 1 and 10 (the pre-flight)
/// and when the marker exists. Elsewhere, the first time, it starts a
/// `sleep 600`, writes its own pid and the pid of the sleep to the pids file,
/// creates the marker, and waits for the sleep.
const STALLING_SCRIPT: &str = "echo 't.sh ran'
case \"$(cat n.txt)\" in 1|10) grep -qx good value.txt; exit $?;; esac
if [ -e \"$1\" ]; then grep -qx good value.txt; exit $?; fi
sleep 600 &
echo \"$$ $!\" > \"$2\"
: > \"$1\"
wait
grep -qx good value.txt
";

/// The test script of a run whose parent set some signals to ignore. It answers
/// at once at commits 1 and 10 (the pre-flight). Elsewhere, the first time, it
/// writes its own pid to the pids file, creates the marker, and waits for the
/// release file, at most 60 s. Then it sends itself each signal that its
/// arguments name, and decides from `value.txt`.
///
/// The script survives its own signal only when `bibibi` kept that signal
/// ignored, because `exec` keeps an ignored signal and resets a caught one. A
/// script that dies makes a good commit bad, thus the search gives another
/// result.
const SELF_SIGNALLING_SCRIPT: &str = "echo 't.sh ran'
case \"$(cat n.txt)\" in 1|10) grep -qx good value.txt; exit $?;; esac
if [ ! -e \"$1\" ]; then
  echo \"$$\" > \"$2\"
  : > \"$1\"
  i=0
  while [ ! -e \"$3\" ] && [ \"$i\" -lt 1200 ]; do sleep 0.05; i=$((i + 1)); done
fi
shift 3
for signal in \"$@\"; do kill \"-$signal\" $$; done
grep -qx good value.txt
";

/// Owns the `bibibi` process of one test. Its drop kills what the test
/// started, also when an assertion failed.
struct Run {
    child: Child,
    pids: PathBuf,
}

impl Run {
    /// The process ids that the test script wrote, if it wrote them.
    fn script_pids(&self) -> Vec<i32> {
        fs::read_to_string(&self.pids)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|word| word.parse().ok())
            .collect()
    }
}

impl Drop for Run {
    fn drop(&mut self) {
        let group = i32::try_from(self.child.id()).expect("pid fits in i32");
        // SAFETY: `kill` takes two integers and touches no memory. A negative
        // pid names the process group that `process_group(0)` made.
        unsafe {
            libc::kill(-group, libc::SIGKILL);
        }
        for pid in self.script_pids() {
            // SAFETY: as above. A pid that is gone gives an error that is not
            // used here.
            unsafe {
                libc::kill(pid, libc::SIGKILL);
            }
        }
        drop(self.child.kill());
        drop(self.child.wait());
    }
}

/// Wait until `bibibi` ends. Fails the test at the deadline.
fn wait_for_exit(run: &mut Run) -> ExitStatus {
    let start = Instant::now();
    loop {
        if let Some(status) = run.child.try_wait().expect("wait for bibibi") {
            return status;
        }
        assert!(start.elapsed() < DEADLINE, "bibibi did not end");
        thread::sleep(POLL);
    }
}

/// Whether `pid` is a live process. A zombie is a process that died.
fn is_alive(pid: i32) -> bool {
    let output = childenv::fixture_command("ps")
        .args(["-o", "stat=", "-p", &pid.to_string()])
        .output()
        .expect("run ps");
    let state = String::from_utf8_lossy(&output.stdout);
    let state = state.trim();
    !state.is_empty() && !state.starts_with('Z')
}

/// Where the standard error of `bibibi` goes in a scenario.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StderrMode {
    /// A file. The test reads the message from it.
    File,
    /// A pipe whose read end the test closes before it sends the signal, so
    /// the write of the message fails.
    ClosedPipe,
}

/// A `bibibi` run that the test script holds at one step of the search.
///
/// The fields drop in order, thus the processes die before the directories that
/// they use go away.
struct Held {
    run: Run,
    repo: TestRepo,
    /// The id of each commit of the history, in order.
    ids: Vec<String>,
    /// The checkout before the run.
    before: Snapshot,
    /// Holds the files that the test and the test script share.
    scratch: TempDir,
}

impl Held {
    /// Start `bibibi` with each signal of `ignored` set to ignore and each other
    /// stop signal at its default action. Then wait until `script` creates the
    /// marker.
    ///
    /// The arguments of `script` are the paths of the marker, the pids file, and
    /// the release file, and then the number of each signal of `ignored`.
    fn start(script: &str, ignored: &[c_int], mode: StderrMode) -> Self {
        Self::start_with_env(script, ignored, mode, &[])
    }

    /// Do the same as [`Self::start`], with each variable of `envs` set for
    /// `bibibi`.
    fn start_with_env(
        script: &str,
        ignored: &[c_int],
        mode: StderrMode,
        envs: &[(&str, &str)],
    ) -> Self {
        let repo = TestRepo::init();
        let ids = linear_history(&repo, &VALUES);
        add_test_commit_with(&repo, script);
        let before = snapshot(&repo);

        let scratch = TempDir::new().expect("temporary directory");
        let file = |name: &str| scratch.path().join(name);
        let stderr = match mode {
            StderrMode::File => Stdio::from(File::create(file(STDERR)).expect("stderr file")),
            StderrMode::ClosedPipe => Stdio::piped(),
        };

        let mut command =
            bibibi_command(repo.path(), &["--good", &ids[0], "--", "sh", "tests/t.sh"]);
        command
            .args([MARKER, PIDS, RELEASE].map(file))
            .args(ignored.iter().map(ToString::to_string))
            // The scratch worktree goes here, so it goes away with the test when
            // `bibibi` dies with no cleanup.
            .env("TMPDIR", scratch.path())
            .envs(envs.iter().copied())
            .process_group(0)
            .stdin(Stdio::null())
            .stdout(File::create(file(STDOUT)).expect("stdout file"))
            .stderr(stderr);
        start_with_dispositions(&mut command, ignored);
        let run = Run {
            child: command.spawn().expect("start bibibi"),
            pids: file(PIDS),
        };

        let mut held = Self {
            run,
            repo,
            ids,
            before,
            scratch,
        };
        held.wait_for_marker();
        held
    }

    /// Wait until the test script creates the marker. Fails the test at the
    /// deadline, and at once when `bibibi` ends first.
    fn wait_for_marker(&mut self) {
        let marker = self.scratch.path().join(MARKER);
        let start = Instant::now();
        while !marker.exists() {
            if let Some(status) = self.run.child.try_wait().expect("wait for bibibi") {
                panic!(
                    "bibibi ended before the marker appeared: {status:?}, stderr: {}",
                    self.text_of(STDERR)
                );
            }
            assert!(start.elapsed() < DEADLINE, "the marker did not appear");
            thread::sleep(POLL);
        }
    }

    /// The text of the file `name` in the scratch directory. A file that does
    /// not exist has no text.
    fn text_of(&self, name: &str) -> String {
        fs::read_to_string(self.scratch.path().join(name)).unwrap_or_default()
    }

    /// Send `signal` to the `bibibi` process alone.
    fn signal(&self, signal: c_int) {
        let pid = i32::try_from(self.run.child.id()).expect("pid fits in i32");
        // SAFETY: `kill` takes two integers and touches no memory. The pid is
        // the child that this test started and has not yet waited for.
        let sent = unsafe { libc::kill(pid, signal) };
        assert_eq!(sent, 0, "could not send the signal");
    }

    /// Let [`SELF_SIGNALLING_SCRIPT`] continue.
    fn release(&self) {
        File::create(self.scratch.path().join(RELEASE)).expect("release file");
    }

    /// Check that the run did not change the checkout of the user.
    fn assert_checkout_is_unchanged(&self) {
        assert_eq!(
            snapshot(&self.repo),
            self.before,
            "the checkout of the user changed"
        );
    }
}

/// Run the scenario with `signal` and check the result.
fn interrupted_run_cleans_up(signal: c_int, expected_code: i32) {
    run_scenario(signal, expected_code, StderrMode::File);
}

/// Run the scenario with `signal`, standard error as `mode` says, and check
/// the exit code, the checkout, and the processes of the test script.
fn run_scenario(signal: c_int, expected_code: i32, mode: StderrMode) {
    let mut held = Held::start(STALLING_SCRIPT, &[], mode);
    if mode == StderrMode::ClosedPipe {
        drop(held.run.child.stderr.take());
    }
    held.signal(signal);

    let status = wait_for_exit(&mut held.run);
    let stderr = held.text_of(STDERR);

    assert_eq!(
        status.code(),
        Some(expected_code),
        "status: {status:?} (signal {:?}), stderr: {stderr}",
        status.signal()
    );
    if mode == StderrMode::File {
        assert!(
            stderr.contains(&format!("bibibi: a signal ({signal}) stopped the run")),
            "stderr: {stderr}"
        );
    }
    held.assert_checkout_is_unchanged();

    let script_pids = held.run.script_pids();
    assert_eq!(script_pids.len(), 2, "pids: {script_pids:?}");
    for pid in script_pids {
        let start = Instant::now();
        while is_alive(pid) {
            assert!(
                start.elapsed() < DEATH_DEADLINE,
                "process {pid} is still alive"
            );
            thread::sleep(POLL);
        }
    }
}

/// Start `bibibi` with each signal of `ignored` set to ignore, send it each one
/// of them during a step, and check that the run gives its normal result.
fn ignored_signals_leave_the_run_alone(ignored: &[c_int]) {
    let mut held = Held::start(SELF_SIGNALLING_SCRIPT, ignored, StderrMode::File);
    for &signal in ignored {
        held.signal(signal);
    }
    held.release();

    let status = wait_for_exit(&mut held.run);
    let stderr = held.text_of(STDERR);

    assert_eq!(
        status.code(),
        Some(0),
        "a signal that the parent set to ignore changed how the run ended: {status:?}, stderr: {stderr}"
    );
    assert_eq!(
        held.text_of(STDOUT),
        format!("{} commit 6\n", held.ids[5]),
        "a signal that the parent set to ignore changed the result, stderr: {stderr}"
    );
    held.assert_checkout_is_unchanged();
}

#[test]
fn sigint_stops_the_run_with_130_and_cleans_up() {
    interrupted_run_cleans_up(libc::SIGINT, 130);
}

#[test]
fn sigterm_stops_the_run_with_143_and_cleans_up() {
    interrupted_run_cleans_up(libc::SIGTERM, 143);
}

#[test]
fn sighup_stops_the_run_with_129_and_cleans_up() {
    interrupted_run_cleans_up(libc::SIGHUP, 129);
}

#[test]
fn a_hangup_after_the_terminal_is_gone_still_exits_129_and_cleans_up() {
    run_scenario(libc::SIGHUP, 129, StderrMode::ClosedPipe);
}

/// `nohup` starts `bibibi` with SIGHUP set to ignore, so the hangup of a closed
/// terminal must not stop the run or its test command.
#[test]
fn a_hangup_that_nohup_ignores_leaves_the_run_alone() {
    ignored_signals_leave_the_run_alone(&[libc::SIGHUP]);
}

/// A parent can set each stop signal to ignore. Then `bibibi` has no signal to
/// read, and the run is the same as a run that gets no signal.
#[test]
fn a_run_whose_parent_ignores_each_stop_signal_ignores_them_too() {
    ignored_signals_leave_the_run_alone(&stopsignals::STOP_SIGNALS);
}

/// A registration with no reader makes `bibibi` ignore the signal, and then only
/// SIGKILL stops the run. So a signal thread that does not start must leave each
/// signal with its default action. No thread cleans up then.
#[test]
fn a_run_that_cannot_start_its_signal_thread_still_dies_by_the_signal() {
    let mut held = Held::start_with_env(
        STALLING_SCRIPT,
        &[],
        StderrMode::File,
        &[("RUST_MIN_STACK", UNMAPPABLE_STACK_BYTES)],
    );
    held.signal(libc::SIGTERM);

    let status = wait_for_exit(&mut held.run);

    assert_eq!(
        status.signal(),
        Some(libc::SIGTERM),
        "status: {status:?}, stderr: {}",
        held.text_of(STDERR)
    );
}
