//! The helpers that the end-to-end tests of `wb` share.
//!
//! Each test gives its processes a name that no other test uses: a hard link
//! of the test binary, or of `wb`, in a temporary directory of
//! `CARGO_TARGET_TMPDIR`. A process gets its name from the file that it runs,
//! thus the link names the process.
//!
//! A busy process is the test binary, run with the ignored test
//! [`helper_busy`]. A test that measures no CPU use runs [`helper_idle`],
//! which uses no CPU. Each helper stops at its deadline, or at the end of file
//! on its standard input. When a test fails and drops its pipe, each helper
//! thus stops.

#![allow(
    dead_code,
    reason = "each test binary that holds this module uses a different part of it"
)]

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{self, Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The path of the `wb` binary that cargo built for these tests.
pub const BIN: &str = env!("CARGO_BIN_EXE_wb");

/// The directory that cargo gives integration tests for temporary files.
pub const TARGET_TMPDIR: &str = env!("CARGO_TARGET_TMPDIR");

/// The variable that makes this test binary act as a helper. A helper test
/// that runs with no such variable does nothing.
pub const HELPER_VARIABLE: &str = "WB_TEST_HELPER";

/// The variable that gives the deadline of a helper, in milliseconds.
pub const DEADLINE_VARIABLE: &str = "WB_TEST_DEADLINE_MS";

/// The name of the helper test that keeps one core busy.
pub const BUSY_HELPER: &str = "support::helper_busy";

/// The name of the helper test that only waits. A test that does not
/// measure CPU use runs it, so that the test run keeps no core busy.
pub const IDLE_HELPER: &str = "support::helper_idle";

/// The deadline of a helper when a test gives none. Each helper also stops
/// at the end of file on its standard input, which comes first in a test
/// that passes.
pub const DEFAULT_HELPER_DEADLINE: Duration = Duration::from_secs(30);

/// The count of each name that this process made, so that two names of one
/// test process differ.
static NAMES_MADE: AtomicU32 = AtomicU32::new(0);

/// Makes a name that no other test uses: `w`, the pid of this test process,
/// a count, and the low bits of the clock, in hexadecimal.
///
/// The name has 13 bytes, or 15 bytes when `full_short_name` is true. A
/// short name of 15 bytes is the length at which the kernel cuts it.
pub fn unique_name(full_short_name: bool) -> String {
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
pub fn test_directory() -> tempfile::TempDir {
    tempfile::Builder::new()
        .prefix("wb-test-")
        .tempdir_in(TARGET_TMPDIR)
        .expect("a temporary directory in CARGO_TARGET_TMPDIR")
}

/// Puts a hard link of `source` with the file name `name` into `directory`,
/// or a copy when the link fails.
pub fn link(directory: &Path, name: &str, source: &Path) -> PathBuf {
    let target = directory.join(name);
    if fs::hard_link(source, &target).is_err() {
        fs::copy(source, &target).expect("copy the program");
    }
    target
}

/// Puts a hard link of this test binary with the file name `name` into
/// `directory`.
pub fn link_this_binary(directory: &Path, name: &str) -> PathBuf {
    link(
        directory,
        name,
        &env::current_exe().expect("the path of this test binary"),
    )
}

/// Gives the arguments that make a link of this test binary run the helper
/// test `helper`, and no other test.
pub fn helper_arguments(helper: &str) -> [&str; 5] {
    ["--exact", helper, "--ignored", "--test-threads=1", "-q"]
}

/// Makes the command that runs the helper test `helper` from `program`, a
/// link of this test binary.
pub fn helper_command(program: &Path, helper: &str) -> Command {
    let mut command = childenv::fixture_command(program);
    command
        .args(helper_arguments(helper))
        .env(HELPER_VARIABLE, "1");
    command
}

/// Gives the deadline of a helper from its environment.
pub fn helper_deadline() -> Instant {
    let millis = env::var(DEADLINE_VARIABLE)
        .ok()
        .and_then(|text| text.parse().ok())
        .map_or(DEFAULT_HELPER_DEADLINE, Duration::from_millis);
    Instant::now() + millis
}

/// Waits until standard input reaches its end, or until `deadline`.
pub fn wait_for_end_of_input(deadline: Instant) {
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
#[ignore = "the end-to-end tests start this helper in a child process"]
pub fn helper_busy() {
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
#[ignore = "the end-to-end tests start this helper in a child process"]
pub fn helper_idle() {
    if env::var_os(HELPER_VARIABLE).is_none() {
        return;
    }
    wait_for_end_of_input(helper_deadline());
}

/// A child process of a test. A drop ends and reaps it, so a test that fails
/// leaves no process.
pub struct Running {
    /// The child.
    pub child: Child,
    /// The pipe to its standard input. A drop closes it.
    pub input: Option<ChildStdin>,
    /// Whether a wait reaped the child.
    pub reaped: bool,
}

impl Running {
    /// Starts `command` with a pipe to its standard input.
    pub fn start(mut command: Command) -> Self {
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
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Gives the process ID as the kernel calls take it.
    pub fn raw_pid(&self) -> libc::pid_t {
        libc::pid_t::try_from(self.pid()).expect("a process ID fits in pid_t")
    }

    /// Takes the standard output of the child.
    pub fn take_stdout(&mut self) -> ChildStdout {
        self.child.stdout.take().expect("the child has a pipe")
    }

    /// Stops the child with `SIGSTOP`, and waits until the kernel reports the
    /// stop.
    pub fn stop(&mut self) {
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
    pub fn continue_child(&self) {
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

/// Converts a `timeval` of a `rusage` to a duration.
pub fn time_of(value: libc::timeval) -> Duration {
    let seconds = u64::try_from(value.tv_sec).expect("a time after zero");
    let micros = u64::try_from(value.tv_usec).expect("a time after zero");
    Duration::from_secs(seconds) + Duration::from_micros(micros)
}

/// Starts a busy process from `program`, a link of this test binary, that
/// stops at `deadline` or at the end of its standard input.
pub fn start_busy(program: &Path, deadline: Duration) -> Running {
    start_helper(program, BUSY_HELPER, deadline)
}

/// Starts a process from `program`, a link of this test binary, that uses no
/// CPU and stops at the end of its standard input.
pub fn start_idle(program: &Path) -> Running {
    start_helper(program, IDLE_HELPER, DEFAULT_HELPER_DEADLINE)
}

/// Starts the helper test `helper` from `program`, a link of this test
/// binary, with the deadline `deadline`.
pub fn start_helper(program: &Path, helper: &str, deadline: Duration) -> Running {
    let mut command = helper_command(program, helper);
    command
        .env(DEADLINE_VARIABLE, deadline.as_millis().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Running::start(command)
}
