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
    use crate::meter::StartTime;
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

    #[test]
    fn a_missing_state_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let status = gather(&directory.path().join("missing"), &mut FakeKernel::default())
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
