//! The status of each run of `wb`: what `wb --status` shows.
//!
//! The status reads each run file of two directories ([`crate::ledger`]): the
//! state directory of the user, and the system directory of the runs of root.
//! Each user can read the system directory. A run of root shows `root wb pid`
//! where a run of the user shows `wb pid`. The status asks the kernel which
//! recorded processes still exist. A recorded
//! process whose pid has another start time is gone. The status never shows
//! it as a process of the run.
//!
//! ```text
//! node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED
//!   pid 4250 (node): stopped
//!   pid 4251 (node): running
//!   pid 4252 (node): stopped
//!   2 processes of this run are still stopped. To resume them: wb --release node
//! ```
//!
//! An orphaned run of root names the command with `sudo`:
//!
//! ```text
//! node: limit 1.00 cores (100%), root wb pid 4242 is gone: ORPHANED
//!   pid 4250 (node): stopped
//!   1 process of this run is still stopped. To resume it: sudo wb --release node
//! ```

use std::fmt;
use std::io;
#[cfg(target_os = "macos")]
use std::io::Write;
use std::path::Path;
#[cfg(target_os = "macos")]
use std::process::ExitCode;

use crate::ledger::{self, Owner, SkipRecord, Unreadable};
use crate::limit::Cores;
#[cfg(target_os = "macos")]
use crate::macos::MacKernel;
use crate::release::release_command;
use crate::scan::Kernel;
use crate::snapshot::Snapshot;

/// The text when no run file exists.
pub const NOTHING_LIMITED: &str = "wb limits nothing.";

/// The end of the header of a run whose `wb` still runs.
const WB_RUNS: &str = "runs";
/// The end of the header of a run whose `wb` is gone.
pub(crate) const WB_GONE: &str = "is gone: ORPHANED";
/// The line of an orphaned run that has no stopped process.
const NONE_STOPPED: &str = "  no process of this run is still stopped";
/// The start of the line for a run file that the reader could not read.
pub(crate) const UNREADABLE: &str = "cannot read the run file";
/// The state of a process that is stopped.
const STOPPED: &str = "stopped";
/// The state of a process that is not stopped.
const RUNNING: &str = "running";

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
    /// Who runs the run.
    pub owner: Owner,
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

/// Reads each run file of `user_dir` and of `system_dir`, and asks `kernel`
/// which recorded processes still exist.
///
/// A run file of `system_dir` belongs to a run of root. When both paths are
/// equal, the function reads that directory once, as `user_dir`. The runs of
/// both directories come in the order of the start of the run.
///
/// # Errors
///
/// Returns the error of the kernel when it gives no process list, and the
/// error of the file system when a directory exists and cannot be listed. The
/// text of that error names the directory.
pub fn gather(user_dir: &Path, system_dir: &Path, kernel: &mut impl Kernel) -> io::Result<Status> {
    let snapshot = kernel.snapshot()?;
    let mut status = Status::default();
    // Each run with its start time, so that the sort does not need a field
    // that the caller never reads.
    let mut runs: Vec<(u64, RunStatus)> = Vec::new();
    let mut directories = vec![(user_dir, Owner::User)];
    if system_dir != user_dir {
        directories.push((system_dir, Owner::Root));
    }
    for (directory, owner) in directories {
        let files = ledger::read_runs(directory)
            .map_err(|error| ledger::listing_error(directory, &error))?;
        for result in files {
            let file = match result {
                Ok(file) => file,
                Err(unreadable) => {
                    status.unreadable.push(unreadable);
                    continue;
                }
            };
            runs.push(run_status(file, owner, &snapshot, kernel));
        }
    }
    runs.sort_by_key(|(started, run)| (*started, run.wb_pid));
    status.runs = runs.into_iter().map(|(_, run)| run).collect();
    Ok(status)
}

/// Makes the status of one run file, with the start time of the run.
fn run_status(
    file: ledger::RunFile,
    owner: Owner,
    snapshot: &Snapshot,
    kernel: &mut impl Kernel,
) -> (u64, RunStatus) {
    let wb_runs = kernel
        .task(file.run.wb.pid)
        .is_some_and(|task| task.started == file.run.wb.started);
    let mut processes = Vec::new();
    for stop in &file.stops {
        let key = stop.key;
        if !ledger::still_exists(kernel, key.pid, Some(key.started)) {
            continue;
        }
        if let Some(row) = snapshot.get(key.pid) {
            processes.push(ProcessState {
                pid: key.pid,
                name: stop.name.clone(),
                stopped: row.stopped,
            });
        }
    }
    processes.sort_by_key(|process| process.pid);
    let mut skipped: Vec<SkipRecord> = file
        .skips
        .iter()
        .filter(|skip| ledger::still_exists(kernel, skip.pid, skip.started))
        .cloned()
        .collect();
    skipped.sort_by_key(|skip| skip.pid);
    (
        file.run.run_started_micros,
        RunStatus {
            name: file.run.name,
            limit: file.run.limit,
            wb_pid: file.run.wb.pid,
            owner,
            wb_runs,
            processes,
            skipped,
        },
    )
}

/// Reads the real kernel, prints the status of the runs of `user_dir` and of
/// `system_dir` on standard output, and gives the exit code of the status.
///
/// An error prints its reason on standard error, and gives the exit code 1.
/// A standard output with no reader is not an error: the exit code stays the
/// code of the status.
#[cfg(target_os = "macos")]
#[must_use]
pub fn run(user_dir: &Path, system_dir: &Path) -> ExitCode {
    let status = MacKernel::new().and_then(|mut kernel| gather(user_dir, system_dir, &mut kernel));
    match status {
        Ok(status) => match writeln!(io::stdout().lock(), "{status}") {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
                eprintln!("wb: {error}");
                ExitCode::from(EXIT_ATTENTION)
            }
            _ => ExitCode::from(status.exit_code()),
        },
        Err(error) => {
            eprintln!("wb: {error}");
            ExitCode::from(EXIT_ATTENTION)
        }
    }
}

impl RunStatus {
    /// Adds the lines of the run to `lines`.
    fn push_lines(&self, lines: &mut Vec<String>) {
        let wb_state = if self.wb_runs { WB_RUNS } else { WB_GONE };
        lines.push(format!(
            "{}: limit {}, {} pid {} {wb_state}",
            self.name,
            self.limit,
            self.owner.wb_label(),
            self.wb_pid
        ));
        for process in &self.processes {
            let state = if process.stopped { STOPPED } else { RUNNING };
            lines.push(format!("  pid {} ({}): {state}", process.pid, process.name));
        }
        for skip in &self.skipped {
            lines.push(format!(
                "  skipped pid {} ({}): {}",
                skip.pid, skip.name, skip.reason
            ));
        }
        if !self.wb_runs {
            lines.push(self.orphan_summary());
        }
    }

    /// The process IDs of the processes of the run that are stopped now.
    fn stopped_pids(&self) -> Vec<u32> {
        self.processes
            .iter()
            .filter(|process| process.stopped)
            .map(|process| process.pid)
            .collect()
    }

    /// The last line of an orphaned run: how many processes are still
    /// stopped, and the command that resumes them.
    fn orphan_summary(&self) -> String {
        let command = release_command(&self.name, self.owner);
        match self.stopped_pids().len() {
            0 => NONE_STOPPED.to_string(),
            1 => format!("  1 process of this run is still stopped. To resume it: {command}"),
            count => format!(
                "  {count} processes of this run are still stopped. To resume them: {command}"
            ),
        }
    }
}

impl Status {
    /// Gives the exit code of `wb --status`: [`EXIT_ATTENTION`] when an
    /// orphaned run has a stopped process or a run file is unreadable, else
    /// [`EXIT_CLEAN`].
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        let orphaned_and_stopped = self
            .runs
            .iter()
            .any(|run| !run.wb_runs && !run.stopped_pids().is_empty());
        if orphaned_and_stopped || !self.unreadable.is_empty() {
            EXIT_ATTENTION
        } else {
            EXIT_CLEAN
        }
    }
}

/// Gives the status as lines, with no line break after the last line.
impl fmt::Display for Status {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.runs.is_empty() && self.unreadable.is_empty() {
            return formatter.write_str(NOTHING_LIMITED);
        }
        let mut lines = Vec::new();
        for run in &self.runs {
            run.push_lines(&mut lines);
        }
        for unreadable in &self.unreadable {
            lines.push(format!(
                "{UNREADABLE} {}: {}",
                unreadable.path.display(),
                unreadable.reason
            ));
        }
        formatter.write_str(&lines.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::{gather, Status, NOTHING_LIMITED};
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

        fn signature(&mut self, _pid: u32) -> crate::rules::Signature {
            crate::rules::Signature::NotPlatform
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

    /// Gathers the status of `user_dir` with a system directory that does
    /// not exist.
    fn user_only(user_dir: &std::path::Path, kernel: &mut FakeKernel) -> Status {
        gather(user_dir, &user_dir.join("no-system-directory"), kernel).expect("gather")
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

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 runs\n  pid 4250 (node): stopped\n  \
             pid 4251 (node): running\n  skipped pid 812 (node): a job of the interactive shell \
             zsh (pid 800)"
        );
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn an_orphaned_run_shows_the_count_and_the_command_to_resume() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = create_run(directory.path());
        for (pid, started) in [(4252, 30), (4250, 10), (4251, 20)] {
            ledger.record_stop(key(pid, started)).expect("stop");
        }
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4251, 20), (4252, 30)]);
        kernel
            .rows
            .extend([(4250, true), (4251, false), (4252, true)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED\n  pid 4250 (node): \
             stopped\n  pid 4251 (node): running\n  pid 4252 (node): stopped\n  2 processes of \
             this run are still stopped. To resume them: wb --release node"
        );
        assert_eq!(status.exit_code(), 1);
    }

    #[test]
    fn a_pid_of_wb_with_another_start_time_is_an_orphaned_run() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = create_run(directory.path());
        ledger.record_stop(key(4250, 10)).expect("stop");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(WB_PID, WB_STARTED + 1), (4250, 10)]);
        kernel.rows.extend([(4250, true)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED\n  pid 4250 (node): \
             stopped\n  1 process of this run is still stopped. To resume it: wb --release node"
        );
        assert_eq!(status.exit_code(), 1);
    }

    #[test]
    fn an_orphaned_run_with_no_stopped_process_needs_no_action() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = create_run(directory.path());
        ledger.record_stop(key(4251, 20)).expect("stop");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4251, 20)]);
        kernel.rows.extend([(4251, false)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED\n  pid 4251 (node): \
             running\n  no process of this run is still stopped"
        );
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn a_stop_record_with_another_start_time_or_no_task_does_not_appear() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = create_run(directory.path());
        ledger.record_stop(key(4250, 10)).expect("stop");
        ledger.record_stop(key(4251, 20)).expect("stop");
        let mut kernel = FakeKernel::default();
        // The pid 4250 is a new process with another start time. The pid 4251
        // has a row but no task.
        kernel.tasks.extend([(4250, 11)]);
        kernel.rows.extend([(4250, true), (4251, true)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED\n  no process of this \
             run is still stopped"
        );
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn a_skip_record_with_another_start_time_does_not_appear() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = create_run(directory.path());
        ledger
            .record_skip(812, Some(StartTime::from_unix_micros(30)), &shell_job())
            .expect("skip");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(WB_PID, WB_STARTED), (812, 31)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 runs"
        );
    }

    #[test]
    fn an_unreadable_run_file_gives_its_line_and_the_other_runs_still_appear() {
        let directory = TempDir::new().expect("temp dir");
        let _ledger = create_run(directory.path());
        let broken = directory.path().join("1-1.jsonl");
        std::fs::write(&broken, "not a run line\n").expect("write the broken file");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(WB_PID, WB_STARTED)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            format!(
                "node: limit 1.00 cores (100%), wb pid 4242 runs\ncannot read the run file {}: \
                 the first line is not a valid run line",
                broken.display()
            )
        );
        assert_eq!(status.exit_code(), 1);
    }

    #[test]
    fn runs_come_in_the_order_of_their_start_time() {
        let directory = TempDir::new().expect("temp dir");
        // The file of pid 4242 sorts first by name, but its run started last.
        let _later = Ledger::create(directory.path(), run_record(4242, 1, 200)).expect("create");
        let _earlier = Ledger::create(directory.path(), run_record(5000, 2, 100)).expect("create");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4242, 1), (5000, 2)]);

        let status = user_only(directory.path(), &mut kernel);

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 5000 runs\nnode: limit 1.00 cores (100%), wb \
             pid 4242 runs"
        );
    }

    #[test]
    fn a_missing_state_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let status = gather(
            &directory.path().join("missing"),
            &directory.path().join("also-missing"),
            &mut FakeKernel::default(),
        )
        .expect("gather");

        assert_eq!(status.to_string(), NOTHING_LIMITED);
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn an_empty_state_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let status = user_only(directory.path(), &mut FakeKernel::default());

        assert_eq!(status.to_string(), "wb limits nothing.");
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn a_run_of_the_system_directory_shows_root_wb_and_a_live_run_needs_no_action() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let _ledger = create_run(system.path());
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(WB_PID, WB_STARTED)]);

        let status = gather(user.path(), system.path(), &mut kernel).expect("gather");

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), root wb pid 4242 runs"
        );
        assert_eq!(status.exit_code(), 0);
    }

    #[test]
    fn an_orphaned_run_of_the_system_directory_names_the_release_command_with_sudo() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let mut ledger = create_run(system.path());
        ledger.record_stop(key(4250, 10)).expect("stop");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);

        let status = gather(user.path(), system.path(), &mut kernel).expect("gather");

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), root wb pid 4242 is gone: ORPHANED\n  pid 4250 \
             (node): stopped\n  1 process of this run is still stopped. To resume it: sudo wb \
             --release node"
        );
        assert_eq!(status.exit_code(), 1);
    }

    #[test]
    fn a_user_run_beside_a_root_run_keeps_its_text_and_the_order_is_the_order_of_the_start() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let _root = Ledger::create(system.path(), run_record(4242, 1, 100)).expect("create");
        let _mine = Ledger::create(user.path(), run_record(5000, 2, 200)).expect("create");
        let _root_later = Ledger::create(system.path(), run_record(6000, 3, 300)).expect("create");
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4242, 1), (5000, 2), (6000, 3)]);

        let status = gather(user.path(), system.path(), &mut kernel).expect("gather");

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), root wb pid 4242 runs\nnode: limit 1.00 cores \
             (100%), wb pid 5000 runs\nnode: limit 1.00 cores (100%), root wb pid 6000 runs"
        );
    }

    #[test]
    fn the_same_path_as_both_directories_is_read_once_as_the_user_directory() {
        let directory = TempDir::new().expect("temp dir");
        let _ledger = create_run(directory.path());
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(WB_PID, WB_STARTED)]);

        let status = gather(directory.path(), directory.path(), &mut kernel).expect("gather");

        assert_eq!(
            status.to_string(),
            "node: limit 1.00 cores (100%), wb pid 4242 runs"
        );
    }

    #[test]
    fn a_directory_that_cannot_be_listed_is_an_error_that_names_the_directory() {
        let directory = TempDir::new().expect("temp dir");
        let not_a_directory = directory.path().join("file");
        std::fs::write(&not_a_directory, "x").expect("write");

        let error = gather(
            directory.path(),
            &not_a_directory,
            &mut FakeKernel::default(),
        )
        .expect_err("a file is not a directory");

        assert!(
            error.to_string().starts_with(&format!(
                "cannot read the run files in {}: ",
                not_a_directory.display()
            )),
            "{error}"
        );
    }
}
