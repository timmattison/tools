//! The helpers of the end-to-end tests that start a real daemon.
//!
//! A [`Fixture`] owns one `LG_DIR` and one lock. The lock is one mutex for the
//! whole test binary, so one daemon test runs at a time and at most 2 busy
//! threads of lg run at the same moment. The drop of the fixture stops every
//! request and waits until the daemon is gone.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::Value;

/// The time that a wait gives to a condition before the test fails.
pub const WAIT_BOUND: Duration = testwait::EVENT_BOUND;

/// The pause between two looks at a condition.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// The life limit that each `lg` call of a test carries, in seconds. A daemon
/// that a test leaves behind ends by itself after this time. The limit is longer
/// than [`WAIT_BOUND`], so no daemon ends by itself while a test waits for it.
pub const LIFE_LIMIT: &str = "300";

/// The `--timeout` of a request that must last for the whole of its test, in
/// seconds. It is longer than [`WAIT_BOUND`] for the same reason.
pub const REQUEST_TIMEOUT: &str = "300";

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// One lock for the whole test binary.
static TEST_LOCK: Mutex<()> = Mutex::new(());

/// A directory for lg, and the lock that keeps the daemon tests in line.
pub struct Fixture {
    /// The `LG_DIR` of the test. lg makes it, unless the test does.
    pub dir: PathBuf,
    _guard: MutexGuard<'static, ()>,
}

impl Fixture {
    /// Takes the lock and picks a new path. The directory does not exist yet.
    pub fn new() -> Self {
        let guard = TEST_LOCK.lock().unwrap_or_else(PoisonError::into_inner);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos());
        let dir = PathBuf::from(format!(
            "/tmp/lg-{}-{nanos}-{}",
            std::process::id(),
            COUNTER.fetch_add(1, Ordering::Relaxed)
        ));
        Self { dir, _guard: guard }
    }

    /// Makes the directory with mode 1777, as lg does.
    pub fn make_dir(&self) {
        fs::create_dir(&self.dir).expect("the fixture directory must be made");
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o1777))
            .expect("the mode of the fixture directory must be set");
    }

    /// Gives a command for `lg` with this fixture directory, the life limit,
    /// and no standard input.
    pub fn command(&self, args: &[&str]) -> Command {
        self.command_of(Path::new(env!("CARGO_BIN_EXE_lg")), args)
    }

    /// Gives a command for the lg binary at `program`, with the same
    /// environment as [`Fixture::command`].
    pub fn command_of(&self, program: &Path, args: &[&str]) -> Command {
        let mut command = childenv::fixture_command(program);
        command
            .args(args)
            .env("LG_DIR", &self.dir)
            .env("LG_LIFE_LIMIT", LIFE_LIMIT)
            .stdin(Stdio::null());
        command
    }

    /// Runs `lg` with `args` and waits for it.
    pub fn lg(&self, args: &[&str]) -> Output {
        self.command(args).output().expect("lg must start")
    }

    /// Runs `lg` with `args` and the extra variables, and waits for it.
    pub fn lg_with_env(&self, args: &[&str], extra_env: &[(&str, &str)]) -> Output {
        let mut command = self.command(args);
        command.envs(extra_env.iter().copied());
        command.output().expect("lg must start")
    }

    /// Runs `lg --json` and gives the document.
    pub fn json(&self) -> Value {
        let output = self.lg(&["--json"]);
        assert_eq!(code(&output), 0, "lg --json failed: {}", stderr(&output));
        serde_json::from_slice(&output.stdout).expect("lg --json must print JSON")
    }

    /// Gives the PID of the daemon, from `lg --json`.
    pub fn daemon_pid(&self) -> i32 {
        let document = self.json();
        let pid = document["daemon_pid"]
            .as_i64()
            .expect("a daemon must run: daemon_pid is not a number");
        i32::try_from(pid).expect("the PID must fit")
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // The daemon, when one runs. A failed call here only means that
        // none runs.
        let pid = self
            .command(&["--json"])
            .output()
            .ok()
            .and_then(|output| serde_json::from_slice::<Value>(&output.stdout).ok())
            .and_then(|document| document["daemon_pid"].as_i64())
            .and_then(|pid| i32::try_from(pid).ok());
        let _ = self.command(&["--stop", "--all"]).output();
        if let Some(pid) = pid {
            // A daemon that does not leave in time ends with its life limit.
            let _ = wait_until(WAIT_BOUND, || process_is_gone(pid));
        }
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Gives the exit code of a finished process, or -1 when a signal ended it.
pub fn code(output: &Output) -> i32 {
    output.status.code().unwrap_or(-1)
}

/// Gives the text of standard output.
pub fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Gives the text of standard error.
pub fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// Looks at `condition` every 50 ms until it is true or `bound` ends. Gives
/// true when the condition became true.
pub fn wait_until(bound: Duration, mut condition: impl FnMut() -> bool) -> bool {
    let end = Instant::now() + bound;
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= end {
            return false;
        }
        thread::sleep(POLL_PAUSE);
    }
}

/// Runs a tool of the system and gives its standard output.
pub fn tool_stdout(program: &str, args: &[&str]) -> String {
    let output = childenv::fixture_command(program)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap_or_else(|error| panic!("{program} must start: {error}"));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// Tells if the process is gone: `ps` gives no state, or a zombie, or a
/// process that exits.
pub fn process_is_gone(pid: i32) -> bool {
    let state = tool_stdout("ps", &["-p", &pid.to_string(), "-o", "stat="]);
    let state = state.trim();
    state.is_empty() || state.starts_with('Z') || state.starts_with('E')
}

/// Gives the count of busy threads of a daemon: its OS threads minus the
/// main thread.
#[cfg(target_os = "macos")]
pub fn busy_threads(pid: i32) -> usize {
    let listing = tool_stdout("ps", &["-M", "-p", &pid.to_string()]);
    // The first line is the header, and the next lines are the threads.
    listing.lines().count().saturating_sub(2)
}

/// Gives the count of busy threads of a daemon: its OS threads minus the
/// main thread.
#[cfg(not(target_os = "macos"))]
pub fn busy_threads(pid: i32) -> usize {
    fs::read_dir(format!("/proc/{pid}/task"))
        .map_or(0, Iterator::count)
        .saturating_sub(1)
}

/// Gives the PIDs of the processes whose command holds `daemon --dir <dir>`.
pub fn daemons_of(dir: &std::path::Path) -> Vec<i32> {
    let needle = format!("daemon --dir {}", dir.display());
    tool_stdout("ps", &["-A", "-o", "pid=,command="])
        .lines()
        .filter(|line| line.contains(&needle))
        .filter_map(|line| line.split_whitespace().next()?.parse().ok())
        .collect()
}
