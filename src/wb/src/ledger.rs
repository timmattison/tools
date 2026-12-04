//! The ledger of one run of `wb`: a file that lists each process that the run
//! stopped or skipped, so that a user can always find what `wb` limits.
//!
//! Each run of the limit keeps one run file in a state directory. The file
//! holds one JSON object on each line:
//!
//! ```text
//! {"kind":"run","wb_pid":4242,"wb_started_micros":1764800000000000,"name":"node","limit_cores":1.0,"run_started_micros":1764800000123456}
//! {"kind":"stop","pid":4250,"started_micros":1764790000000000,"name":"node"}
//! {"kind":"skip","pid":812,"started_micros":1764780000000000,"name":"node","reason":"a job of the interactive shell zsh (pid 800)"}
//! ```
//!
//! The file format lives in this file only. The domain types of the other
//! modules have no serde code.

use std::io;
use std::path::{Path, PathBuf};

use crate::limit::Cores;
use crate::meter::{ProcessKey, StartTime};
use crate::rules::Skip;
use crate::scan::Kernel;

/// The first line of a run file.
#[derive(Debug, Clone, PartialEq)]
pub struct RunRecord {
    /// The pid and the start time of `wb`.
    pub wb: ProcessKey,
    /// The name that the run limits.
    pub name: String,
    /// The limit of the run.
    pub limit: Cores,
    /// The wall time of the start of the run, in microseconds since the Unix
    /// epoch.
    pub run_started_micros: u64,
}

/// A process that `wb` stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StopRecord {
    /// The process.
    pub key: ProcessKey,
    /// The name of the run.
    pub name: String,
}

/// A process that `wb` skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SkipRecord {
    /// The process ID.
    pub pid: u32,
    /// The start time, when the kernel gave one.
    pub started: Option<StartTime>,
    /// The name of the run.
    pub name: String,
    /// The reason, as a person reads it.
    pub reason: String,
}

/// A run file that the reader could read.
#[derive(Debug, Clone, PartialEq)]
pub struct RunFile {
    /// The path of the file.
    pub path: PathBuf,
    /// The first line.
    pub run: RunRecord,
    /// The processes that the run stopped, in the order of the file.
    pub stops: Vec<StopRecord>,
    /// The processes that the run skipped, in the order of the file.
    pub skips: Vec<SkipRecord>,
}

/// A run file that the reader could not read, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    /// The path of the file.
    pub path: PathBuf,
    /// Why the reader could not read it.
    pub reason: String,
}

/// The directory of the run files when the command line gives none:
/// `dirs::data_dir()/wb/runs`, which is `~/Library/Application Support/wb/runs`
/// on macOS. Gives `None` when no home directory exists.
#[must_use]
pub fn default_state_dir() -> Option<PathBuf> {
    None
}

/// Tells whether the process `pid` that the ledger recorded still exists.
///
/// With a start time, the kernel must give the same start time for the pid.
/// With no start time (a skip of a process of another user, or of pid 0 or
/// 1, whose task the kernel refuses), the kernel must give a path for the pid.
pub fn still_exists(kernel: &mut impl Kernel, pid: u32, started: Option<StartTime>) -> bool {
    let _ = (kernel, pid, started);
    false
}

/// Reads each run file of `state_dir`, in the order of the file name.
///
/// A directory that does not exist gives an empty list. A file that
/// disappears between the list and its read is left out, because its run
/// ended. Only names that end in `.jsonl` and do not start with `.` are run
/// files.
///
/// # Errors
///
/// Returns the error of the file system when the directory exists and cannot
/// be listed.
pub fn read_runs(state_dir: &Path) -> io::Result<Vec<Result<RunFile, Unreadable>>> {
    let _ = state_dir;
    Ok(Vec::new())
}

/// The writer of one run file.
#[derive(Debug)]
pub struct Ledger {
    /// The path of the run file.
    path: PathBuf,
}

impl Ledger {
    /// Creates `state_dir` and its parents when necessary, and writes the run
    /// file with its first line through a temporary file and a rename, so
    /// that a run file always has its first line. Then opens the file to
    /// append.
    ///
    /// # Errors
    ///
    /// Returns the error of the file system.
    pub fn create(state_dir: &Path, run: RunRecord) -> io::Result<Self> {
        let _ = run;
        Ok(Self {
            path: state_dir.to_path_buf(),
        })
    }

    /// The path of the run file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Appends the stop line of `key`, once for each key in the life of the
    /// run. A second call for the same key writes nothing. The caller calls it
    /// before each `SIGSTOP`.
    ///
    /// # Errors
    ///
    /// Returns the error of the write.
    pub fn record_stop(&mut self, key: ProcessKey) -> io::Result<()> {
        let _ = key;
        Ok(())
    }

    /// Appends the skip line of the process `pid` (start time `started` when
    /// the kernel gave one), once for each (pid, started) in the life of the
    /// run. A later call with another reason writes nothing.
    ///
    /// # Errors
    ///
    /// Returns the error of the write.
    pub fn record_skip(
        &mut self,
        pid: u32,
        started: Option<StartTime>,
        reason: &Skip,
    ) -> io::Result<()> {
        let _ = (pid, started, reason);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{read_runs, Ledger, RunFile, RunRecord, SkipRecord, StopRecord};
    use crate::limit::Cores;
    use crate::meter::{ProcessKey, StartTime};
    use crate::rules::Skip;
    use tempfile::TempDir;

    /// The pid of `wb` in these tests.
    const WB_PID: u32 = 4242;
    /// The start time of `wb` in these tests.
    const WB_STARTED: u64 = 1_764_800_000_000_000;
    /// The start time of the run in these tests.
    const RUN_STARTED: u64 = 1_764_800_000_123_456;
    /// The name that the run limits.
    const NAME: &str = "node";

    /// Makes the first line of a run.
    fn run_record() -> RunRecord {
        RunRecord {
            wb: key(WB_PID, WB_STARTED),
            name: NAME.to_string(),
            limit: Cores::new(1.0).expect("one core is a limit"),
            run_started_micros: RUN_STARTED,
        }
    }

    /// Makes a process key.
    fn key(pid: u32, started: u64) -> ProcessKey {
        ProcessKey {
            pid,
            started: StartTime::from_unix_micros(started),
        }
    }

    #[test]
    fn a_run_file_gives_back_what_the_ledger_wrote() {
        let directory = TempDir::new().expect("temp dir");
        let state = directory.path().join("a").join("b").join("runs");
        let mut ledger = Ledger::create(&state, run_record()).expect("create");
        ledger
            .record_stop(key(4250, 1_764_790_000_000_000))
            .expect("stop");
        ledger
            .record_skip(
                812,
                Some(StartTime::from_unix_micros(1_764_780_000_000_000)),
                &Skip::ShellJob {
                    shell: "zsh".to_string(),
                    shell_pid: 800,
                },
            )
            .expect("skip");
        ledger
            .record_skip(1, None, &Skip::System)
            .expect("skip without a start time");

        assert_eq!(ledger.path(), state.join("4242-1764800000000000.jsonl"));
        let text = std::fs::read_to_string(ledger.path()).expect("read the file");
        let expected = concat!(
            r#"{"kind":"run","wb_pid":4242,"wb_started_micros":1764800000000000,"name":"node","limit_cores":1.0,"run_started_micros":1764800000123456}"#,
            "\n",
            r#"{"kind":"stop","pid":4250,"started_micros":1764790000000000,"name":"node"}"#,
            "\n",
            r#"{"kind":"skip","pid":812,"started_micros":1764780000000000,"name":"node","reason":"a job of the interactive shell zsh (pid 800)"}"#,
            "\n",
            r#"{"kind":"skip","pid":1,"started_micros":null,"name":"node","reason":"wb never touches pid 0 or pid 1"}"#,
            "\n",
        );
        assert_eq!(text, expected);

        let runs = read_runs(&state).expect("read the runs");
        let expected_file = RunFile {
            path: ledger.path().to_path_buf(),
            run: run_record(),
            stops: vec![StopRecord {
                key: key(4250, 1_764_790_000_000_000),
                name: NAME.to_string(),
            }],
            skips: vec![
                SkipRecord {
                    pid: 812,
                    started: Some(StartTime::from_unix_micros(1_764_780_000_000_000)),
                    name: NAME.to_string(),
                    reason: "a job of the interactive shell zsh (pid 800)".to_string(),
                },
                SkipRecord {
                    pid: 1,
                    started: None,
                    name: NAME.to_string(),
                    reason: "wb never touches pid 0 or pid 1".to_string(),
                },
            ],
        };
        assert_eq!(runs, vec![Ok(expected_file)]);
    }
}
