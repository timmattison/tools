//! The status of each run of `wb`: what `wb --status` shows.
//!
//! The status reads each run file of the state directory ([`crate::ledger`]),
//! and asks the kernel which recorded processes still exist. A recorded
//! process whose pid has another start time is gone. The status never shows
//! it as a process of the run.
//!
//! ```text
//! node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED
//!   pid 4250 (node): stopped
//!   pid 4251 (node): running
//!   2 processes of this run are still stopped. To resume them: kill -CONT 4250 4252
//! ```

use std::fmt;
use std::io;
use std::path::Path;

use crate::ledger::{SkipRecord, Unreadable};
use crate::limit::Cores;
use crate::scan::Kernel;

/// The text when no run file exists.
pub const NOTHING_LIMITED: &str = "wb limits nothing.";

/// The exit code when nothing needs the attention of the user.
pub const EXIT_CLEAN: u8 = 0;
/// The exit code when an orphaned run has a stopped process, or when a run
/// file is unreadable.
pub const EXIT_ATTENTION: u8 = 1;

/// What `wb --status` found.
#[derive(Debug, Default)]
pub struct Status {
    /// Each run file that the reader could read.
    runs: Vec<RunStatus>,
    /// Each run file that the reader could not read.
    unreadable: Vec<Unreadable>,
}

/// One run file.
#[derive(Debug, Clone, PartialEq)]
pub struct RunStatus {
    /// The name that the run limits.
    pub name: String,
    /// The limit of the run.
    pub limit: Cores,
    /// The process ID of `wb`.
    pub wb_pid: u32,
    /// Whether the kernel gives the recorded start time for the pid of `wb`.
    pub wb_runs: bool,
    /// Each recorded process that `wb` stopped and that still exists, in the
    /// order of the pid.
    pub processes: Vec<ProcessState>,
    /// Each recorded skipped process that still exists, in the order of the
    /// pid.
    pub skipped: Vec<SkipRecord>,
}

/// A process that `wb` stopped at least one time.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessState {
    /// The process ID.
    pub pid: u32,
    /// The name of the run.
    pub name: String,
    /// Whether the process is stopped now.
    pub stopped: bool,
}

/// Reads each run file of `state_dir`, and asks `kernel` which recorded
/// processes still exist.
///
/// # Errors
///
/// Returns the error of the kernel when it gives no process list, and the
/// error of the file system when the state directory cannot be listed.
pub fn gather(state_dir: &Path, kernel: &mut impl Kernel) -> io::Result<Status> {
    let _ = (state_dir, kernel);
    Ok(Status::default())
}

impl Status {
    /// Gives the exit code of `wb --status`: [`EXIT_ATTENTION`] when an
    /// orphaned run has a stopped process or a run file is unreadable, else
    /// [`EXIT_CLEAN`].
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        EXIT_CLEAN
    }
}

/// Gives the status as lines, with no line break after the last line.
impl fmt::Display for Status {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.runs.is_empty() && self.unreadable.is_empty() {
            return formatter.write_str(NOTHING_LIMITED);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{gather, NOTHING_LIMITED};
    use crate::ledger::{Ledger, RunRecord};
    use crate::limit::Cores;
    use crate::meter::{ProcessKey, StartTime};
    use crate::rules::Skip;
    use crate::scan::{Kernel, Task};
    use crate::snapshot::{ProcessRow, Snapshot, Uids};
    use std::collections::{HashMap, HashSet};
    use std::time::Duration;
    use tempfile::TempDir;

    /// A kernel with a process table that a test states.
    #[derive(Default)]
    struct FakeKernel {
        /// The start time of each process that the kernel gives a task for.
        tasks: HashMap<u32, u64>,
        /// The pids that have a row in the snapshot, with their stopped flag.
        rows: HashMap<u32, bool>,
        /// The pids that the kernel gives a path for.
        paths: HashSet<u32>,
    }

    impl Kernel for FakeKernel {
        fn snapshot(&mut self) -> std::io::Result<Snapshot> {
            Ok(self
                .rows
                .iter()
                .map(|(pid, stopped)| ProcessRow {
                    pid: *pid,
                    ppid: 1,
                    pgid: *pid,
                    stopped: *stopped,
                    comm: b"node".to_vec(),
                    uids: Uids::all(501),
                })
                .collect())
        }

        fn task(&mut self, pid: u32) -> Option<Task> {
            self.tasks.get(&pid).map(|started| Task {
                long_name: b"node".to_vec(),
                started: StartTime::from_unix_micros(*started),
                cpu: Duration::ZERO,
            })
        }

        fn path(&mut self, pid: u32) -> Option<Vec<u8>> {
            self.paths.contains(&pid).then(|| b"/bin/node".to_vec())
        }
    }

    /// The pid of `wb` in these tests.
    const WB_PID: u32 = 4242;
    /// The start time of `wb` in these tests.
    const WB_STARTED: u64 = 1_764_800_000_000_000;
    /// The start time of the run in these tests.
    const RUN_STARTED: u64 = 1_764_800_000_123_456;
    /// The name that the run limits.
    const NAME: &str = "node";

    /// Makes a process key.
    fn key(pid: u32, started: u64) -> ProcessKey {
        ProcessKey {
            pid,
            started: StartTime::from_unix_micros(started),
        }
    }

    /// Makes the first line of a run of `wb` with the pid `wb_pid` and the
    /// start time `wb_started`.
    fn run_record(wb_pid: u32, wb_started: u64, run_started: u64) -> RunRecord {
        RunRecord {
            wb: key(wb_pid, wb_started),
            name: NAME.to_string(),
            limit: Cores::new(1.0).expect("one core is a limit"),
            run_started_micros: run_started,
        }
    }

    /// Makes a run file for the usual `wb`.
    fn create_run(state: &std::path::Path) -> Ledger {
        Ledger::create(state, run_record(WB_PID, WB_STARTED, RUN_STARTED)).expect("create")
    }

    /// Makes the shell job skip of the examples.
    fn shell_job() -> Skip {
        Skip::ShellJob {
            shell: "zsh".to_string(),
            shell_pid: 800,
        }
    }

    #[test]
    fn a_live_run_shows_its_processes_and_its_skips() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = create_run(directory.path());
        ledger.record_stop(key(4251, 20)).expect("stop");
        ledger.record_stop(key(4250, 10)).expect("stop");
        ledger
            .record_skip(812, Some(StartTime::from_unix_micros(30)), &shell_job())
            .expect("skip");
        let mut kernel = FakeKernel::default();
        kernel
            .tasks
            .extend([(WB_PID, WB_STARTED), (4250, 10), (4251, 20), (812, 30)]);
        kernel.rows.extend([(4250, true), (4251, false)]);

        let status = gather(directory.path(), &mut kernel).expect("gather");

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 runs\n  pid 4250 (node): stopped\n  \
             pid 4251 (node): running\n  skipped pid 812 (node): a job of the interactive shell \
             zsh (pid 800)"
        );
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn a_missing_state_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let status = gather(
            &directory.path().join("missing"),
            &mut FakeKernel::default(),
        )
        .expect("gather");

        assert_eq!(status.to_string(), NOTHING_LIMITED);
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn an_empty_state_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let status = gather(directory.path(), &mut FakeKernel::default()).expect("gather");

        assert_eq!(status.to_string(), "wb limits nothing.");
        assert_eq!(status.exit_code(), 0);
    }
}
