//! The release of each limit of `wb`: what `wb --release` does.
//!
//! A release undoes each limit that a run file ([`crate::ledger`]) lists.
//! For a run whose `wb` still runs, the release sends `SIGTERM` to that `wb`
//! and waits until it deletes its run file. A `wb` that ends resumes each
//! process that it stopped. For a run whose `wb` is gone (an orphaned run),
//! the release sends `SIGCONT` to each recorded process that is stopped, and
//! deletes the run file.
//!
//! The release never sends a signal to a pid whose start time differs from
//! the start time in the run file, because that pid is another process now.
//! It never sends a signal to the processes of a run whose `wb` ignores the
//! `SIGTERM`. That `wb` is alive and still limits them.
//!
//! ```text
//! node: wb pid 4242 is gone: ORPHANED
//!   resumed pid 4250 (node)
//!   resumed pid 4252 (node)
//! ```

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::ledger::Unreadable;
use crate::limiter::Control;
use crate::meter::ProcessKey;
use crate::scan::Kernel;

/// The time that `wb --release` waits for a live run to delete its run file
/// after the `SIGTERM`.
pub const RELEASE_WAIT: Duration = Duration::from_secs(5);
/// The time between two checks of the wait.
const WAIT_POLL: Duration = Duration::from_millis(20);

/// The exit code when no recorded process stays stopped.
pub const EXIT_RELEASED: u8 = 0;
/// The exit code when a recorded process stays stopped, a run file is
/// unreadable, or a run file cannot be deleted.
pub const EXIT_ATTENTION: u8 = 1;

/// What the release did with one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The `wb` of the run ended, and it resumed its processes.
    Stopped,
    /// The `wb` of the run was gone, and the release resumed its processes.
    Orphaned,
    /// The `wb` of the run still runs after the `SIGTERM`.
    NotReleased,
}

/// The result of the release for one run file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunRelease {
    /// The name that the run limits.
    pub name: String,
    /// The process ID of `wb`.
    pub wb_pid: u32,
    /// The path of the run file.
    pub path: PathBuf,
    /// What the release did.
    pub outcome: Outcome,
    /// Each process that the release resumed with `SIGCONT` and that runs
    /// now, in the order of the pid.
    pub resumed: Vec<u32>,
    /// Each recorded process that is stopped after the release, in the order
    /// of the pid.
    pub still_stopped: Vec<u32>,
    /// The reason that the release could not delete the run file.
    pub delete_error: Option<String>,
    /// The start time of the run, for the order of the report.
    run_started_micros: u64,
}

/// What `wb --release` found and did.
#[derive(Debug, Default)]
pub struct Release {
    /// The name that the release was limited to.
    name: Option<String>,
    /// Each run that the release acted on.
    runs: Vec<RunRelease>,
    /// Each run file that the reader could not read.
    unreadable: Vec<Unreadable>,
}

impl Release {
    /// Gives each run that the release acted on, in the order of the start of
    /// the run.
    #[must_use]
    pub fn runs(&self) -> &[RunRelease] {
        &self.runs
    }

    /// Tells whether the release found no run and no unreadable file.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.runs.is_empty() && self.unreadable.is_empty()
    }

    /// Gives the exit code of `wb --release`: [`EXIT_ATTENTION`] when a run
    /// has a process that is still stopped or a run file that the release
    /// could not delete, or when a run file is unreadable, else
    /// [`EXIT_RELEASED`].
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        EXIT_RELEASED
    }
}

/// Gives the release as lines, with no line break after the last line.
impl fmt::Display for Release {
    fn fmt(&self, _formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        Ok(())
    }
}

/// Releases each run of `name`, or each run when `name` is `None`.
///
/// # Errors
///
/// Returns the error of the kernel when it gives no process list, and the
/// error of the file system when the state directory cannot be listed.
pub fn release(
    _state_dir: &Path,
    _kernel: &mut impl Control,
    _name: Option<&str>,
    _wait: Duration,
) -> io::Result<Release> {
    Ok(Release::default())
}

/// Releases each run whose `wb` is gone. It never sends a signal to a live
/// `wb`, and it leaves out each unreadable file.
///
/// # Errors
///
/// Returns the error of the kernel when it gives no process list, and the
/// error of the file system when the state directory cannot be listed.
pub fn release_orphans(_state_dir: &Path, _kernel: &mut impl Control) -> io::Result<Release> {
    Ok(Release::default())
}

/// Gives the pid of the first live `wb` that runs a limit of `name`, other
/// than `me`.
///
/// # Errors
///
/// Returns the error of the file system when the state directory cannot be
/// listed.
pub fn live_run_of(
    _state_dir: &Path,
    _kernel: &mut impl Kernel,
    _name: &str,
    _me: ProcessKey,
) -> io::Result<Option<u32>> {
    Ok(None)
}

/// Gives the command that a person pastes to release the runs of `name`.
#[must_use]
pub fn release_command(_name: &str) -> String {
    String::new()
}

#[cfg(test)]
mod tests {
    use super::{release, Outcome, RELEASE_WAIT};
    use crate::ledger::{Ledger, RunRecord};
    use crate::limit::Cores;
    use crate::limiter::{Control, Signal, SignalError};
    use crate::meter::{ProcessKey, StartTime};
    use crate::scan::{Kernel, Task};
    use crate::snapshot::{ProcessRow, Snapshot, Uids};
    use std::collections::{HashMap, HashSet};
    use std::path::{Path, PathBuf};
    use std::time::Duration;
    use tempfile::TempDir;

    /// What a live `wb` does when it gets the `SIGTERM`.
    #[derive(Clone, Copy)]
    enum OnTerm {
        /// It resumes its processes and deletes its run file.
        Release,
        /// It exits and leaves its run file.
        ExitKeepingFile,
        /// It ignores the signal.
        Ignore,
    }

    /// A kernel with a process table that a test states.
    #[derive(Default)]
    struct FakeKernel {
        /// The start time of each process that the kernel gives a task for.
        tasks: HashMap<u32, u64>,
        /// The pids that have a row in the snapshot, with their stopped flag.
        rows: HashMap<u32, bool>,
        /// The pids whose signals the kernel refuses.
        refused: HashSet<u32>,
        /// Each signal that arrived, in order.
        log: Vec<(u32, Signal)>,
        /// What each live `wb` does on `SIGTERM`: the reaction, the run file
        /// that it deletes, and the pids that it resumes.
        on_term: HashMap<u32, (OnTerm, PathBuf, Vec<u32>)>,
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
            self.tasks.contains_key(&pid).then(|| b"/bin/node".to_vec())
        }
    }

    impl Control for FakeKernel {
        fn signal(&mut self, pid: u32, signal: Signal) -> Result<(), SignalError> {
            if self.refused.contains(&pid) {
                return Err(SignalError::Refused(std::io::Error::other("refused")));
            }
            if !self.tasks.contains_key(&pid) {
                return Err(SignalError::Gone);
            }
            self.log.push((pid, signal));
            match signal {
                Signal::Stop => {
                    self.rows.insert(pid, true);
                }
                Signal::Continue => {
                    self.rows.insert(pid, false);
                }
                Signal::Terminate => {
                    let Some((reaction, path, resumed)) = self.on_term.get(&pid).cloned() else {
                        return Ok(());
                    };
                    match reaction {
                        OnTerm::Release => {
                            std::fs::remove_file(path).expect("delete the run file");
                            for resumed_pid in resumed {
                                self.rows.insert(resumed_pid, false);
                            }
                            self.tasks.remove(&pid);
                        }
                        OnTerm::ExitKeepingFile => {
                            self.tasks.remove(&pid);
                        }
                        OnTerm::Ignore => {}
                    }
                }
            }
            Ok(())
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

    /// Makes a run file for `wb_pid` that limits `name`, with the stop line
    /// of each key in `stops`. Gives the path of the file.
    fn create_run(state: &Path, name: &str, wb_pid: u32, stops: &[ProcessKey]) -> PathBuf {
        let record = RunRecord {
            wb: key(wb_pid, WB_STARTED),
            name: name.to_string(),
            limit: Cores::new(1.0).expect("one core is a limit"),
            run_started_micros: RUN_STARTED,
        };
        let mut ledger = Ledger::create(state, record).expect("create");
        for stop in stops {
            ledger.record_stop(*stop).expect("stop");
        }
        ledger.path().to_path_buf()
    }

    #[test]
    fn an_orphaned_run_resumes_each_stopped_process_and_deletes_its_file() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(
            directory.path(),
            NAME,
            WB_PID,
            &[key(4250, 10), key(4251, 20), key(4252, 30)],
        );
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4251, 20), (4252, 30)]);
        kernel
            .rows
            .extend([(4250, true), (4251, false), (4252, true)]);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(
            kernel.log,
            vec![(4250, Signal::Continue), (4252, Signal::Continue)]
        );
        assert!(!path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::Orphaned);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 is gone: ORPHANED\n  resumed pid 4250 (node)\n  resumed pid 4252 \
             (node)"
        );
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn a_recorded_pid_with_another_start_time_gets_no_signal() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        // The pid 4250 is another process now, and it is stopped.
        kernel.tasks.extend([(4250, 11)]);
        kernel.rows.extend([(4250, true)]);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![]);
        assert!(!path.exists());
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 is gone: ORPHANED\n  no process of this run was stopped"
        );
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn a_refused_continue_keeps_the_file_and_names_the_process() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(
            directory.path(),
            NAME,
            WB_PID,
            &[key(4250, 10), key(4252, 30)],
        );
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4252, 30)]);
        kernel.rows.extend([(4250, true), (4252, true)]);
        kernel.refused.insert(4250);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(4252, Signal::Continue)]);
        assert!(path.exists());
        assert_eq!(report.runs()[0].still_stopped, vec![4250]);
        assert_eq!(report.runs()[0].resumed, vec![4252]);
        assert_eq!(
            report.to_string(),
            format!(
                "node: wb pid 4242 is gone: ORPHANED\n  resumed pid 4252 (node)\n  pid 4250 \
                 (node): still stopped\n  wb keeps the run file {}, because a process of this \
                 run is still stopped",
                path.display()
            )
        );
        assert_eq!(report.exit_code(), 1);
    }
}
