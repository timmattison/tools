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

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::limit::Cores;
use crate::limiter::Journal;
use crate::meter::{ProcessKey, StartTime};
use crate::rules::Skip;
use crate::scan::Kernel;

/// The count of entries below which `tidy` never rewrites the file.
const COMPACT_MIN_ENTRIES: usize = 1024;

/// The directory of `wb` in the data directory of the user.
const STATE_DIR_APP: &str = "wb";
/// The directory of the run files in the directory of `wb`.
const STATE_DIR_RUNS: &str = "runs";

/// The extension of a run file.
const RUN_FILE_EXTENSION: &str = "jsonl";
/// The extension that the temporary file of a write adds to the name of the
/// run file.
const TEMPORARY_SUFFIX: &str = ".tmp";

/// The error text for a run file that holds no line.
const EMPTY_REASON: &str = "the run file is empty";
/// The error text for a run file whose first line is not a valid `run` line.
const FIRST_LINE_REASON: &str = "the first line is not a valid run line";
/// The error text for a run file that is not UTF-8.
const NOT_UTF8_REASON: &str = "the run file is not UTF-8 text";

/// One line of a run file. The file format lives in this type only.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Line {
    /// The first line.
    Run {
        wb_pid: u32,
        wb_started_micros: u64,
        name: String,
        limit_cores: f64,
        run_started_micros: u64,
    },
    /// A process that `wb` stopped.
    Stop {
        pid: u32,
        started_micros: u64,
        name: String,
    },
    /// A process that `wb` skipped.
    Skip {
        pid: u32,
        started_micros: Option<u64>,
        name: String,
        reason: String,
    },
}

impl Line {
    /// Makes the first line of a run.
    fn from_run(run: &RunRecord) -> Self {
        Self::Run {
            wb_pid: run.wb.pid,
            wb_started_micros: run.wb.started.unix_micros(),
            name: run.name.clone(),
            limit_cores: run.limit.get(),
            run_started_micros: run.run_started_micros,
        }
    }

    /// Tells whether the process of a stop line or a skip line still exists.
    /// The first line has no process, thus it is always alive.
    fn is_alive(&self, alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool) -> bool {
        match self {
            Self::Run { .. } => true,
            Self::Stop {
                pid,
                started_micros,
                ..
            } => alive(*pid, Some(StartTime::from_unix_micros(*started_micros))),
            Self::Skip {
                pid,
                started_micros,
                ..
            } => alive(*pid, started_micros.map(StartTime::from_unix_micros)),
        }
    }

    /// Gives the text of the line, with its line break.
    fn to_text(&self) -> io::Result<String> {
        let mut text = serde_json::to_string(self).map_err(io::Error::other)?;
        text.push('\n');
        Ok(text)
    }
}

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
    dirs::data_dir().map(|data| data.join(STATE_DIR_APP).join(STATE_DIR_RUNS))
}

/// The directory of the run files of a root run. Each user can read it.
pub const SYSTEM_STATE_DIR: &str = "/Library/Application Support/wb/runs";

/// Gives the directory of the run files of a root run, which each user can
/// read: [`SYSTEM_STATE_DIR`].
#[must_use]
pub fn system_state_dir() -> PathBuf {
    PathBuf::from(SYSTEM_STATE_DIR)
}

/// Who runs a run of `wb`. The owner decides which directory holds the run
/// file of the run, and which command releases it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Owner {
    /// A normal user runs `wb`. The run file is in the directory of the user.
    User,
    /// Root runs `wb`. The run file is in the system directory, and only root
    /// can release the run.
    Root,
}

impl Owner {
    /// Gives the owner of a run of `wb` whose effective user ID is
    /// `effective_uid`: root for the user ID 0, else a user.
    #[must_use]
    pub fn from_effective_uid(effective_uid: u32) -> Self {
        if effective_uid == crate::rules::ROOT_UID {
            Self::Root
        } else {
            Self::User
        }
    }

    /// Gives the words that name the `wb` of a run in a line of text:
    /// `wb` for a user, `root wb` for root.
    #[must_use]
    pub fn wb_label(self) -> &'static str {
        match self {
            Self::User => "wb",
            Self::Root => "root wb",
        }
    }
}

/// Gives the error of a command that cannot list the run files of `dir`.
/// The text names the directory.
#[must_use]
pub fn listing_error(dir: &Path, error: &io::Error) -> io::Error {
    io::Error::other(format!(
        "cannot read the run files in {}: {error}",
        dir.display()
    ))
}

/// Tells whether the process `pid` that the ledger recorded still exists.
///
/// With a start time, the kernel must give the same start time for the pid.
/// With no start time (a skip of a process of another user, or of pid 0 or
/// 1, whose task the kernel refuses), the kernel must give a path for the pid.
pub fn still_exists(kernel: &mut impl Kernel, pid: u32, started: Option<StartTime>) -> bool {
    match started {
        Some(started) => kernel.task(pid).is_some_and(|task| task.started == started),
        None => kernel.path(pid).is_some(),
    }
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
    let entries = match fs::read_dir(state_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let mut paths = Vec::new();
    for entry in entries {
        let path = entry?.path();
        if is_run_file_name(&path) {
            paths.push(path);
        }
    }
    paths.sort();
    let mut runs = Vec::new();
    for path in paths {
        match read_run(&path) {
            Err(unreadable) if !path.exists() => drop(unreadable),
            result => runs.push(result),
        }
    }
    Ok(runs)
}

/// Tells whether the name of `path` is the name of a run file: it ends in
/// `.jsonl` and does not start with a dot.
fn is_run_file_name(path: &Path) -> bool {
    let Some(name) = path.file_name().map(|name| name.to_string_lossy()) else {
        return false;
    };
    !name.starts_with('.')
        && path
            .extension()
            .is_some_and(|extension| extension == RUN_FILE_EXTENSION)
}

/// Splits the text of a run file into its complete lines. A last part with
/// no line break is a line that `SIGKILL` cut, thus the function leaves it
/// out.
fn complete_lines(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive('\n')
        .filter_map(|part| part.strip_suffix('\n'))
}

/// Reads one run file.
fn read_run(path: &Path) -> Result<RunFile, Unreadable> {
    let unreadable = |reason: String| Unreadable {
        path: path.to_path_buf(),
        reason,
    };
    let bytes = fs::read(path).map_err(|error| unreadable(error.to_string()))?;
    let text = String::from_utf8(bytes).map_err(|_| unreadable(NOT_UTF8_REASON.to_string()))?;
    let mut lines = complete_lines(&text);
    let first = lines
        .next()
        .ok_or_else(|| unreadable(EMPTY_REASON.to_string()))?;
    let run = match serde_json::from_str::<Line>(first) {
        Ok(Line::Run {
            wb_pid,
            wb_started_micros,
            name,
            limit_cores,
            run_started_micros,
        }) => RunRecord {
            wb: ProcessKey {
                pid: wb_pid,
                started: StartTime::from_unix_micros(wb_started_micros),
            },
            name,
            limit: Cores::new(limit_cores)
                .map_err(|_| unreadable(FIRST_LINE_REASON.to_string()))?,
            run_started_micros,
        },
        _ => return Err(unreadable(FIRST_LINE_REASON.to_string())),
    };
    let mut stops = Vec::new();
    let mut skips = Vec::new();
    for (index, line) in lines.enumerate() {
        let number = index.saturating_add(2);
        match serde_json::from_str::<Line>(line) {
            Ok(Line::Stop {
                pid,
                started_micros,
                name,
            }) => stops.push(StopRecord {
                key: ProcessKey {
                    pid,
                    started: StartTime::from_unix_micros(started_micros),
                },
                name,
            }),
            Ok(Line::Skip {
                pid,
                started_micros,
                name,
                reason,
            }) => skips.push(SkipRecord {
                pid,
                started: started_micros.map(StartTime::from_unix_micros),
                name,
                reason,
            }),
            _ => {
                return Err(unreadable(format!(
                    "line {number} is not a stop line or a skip line"
                )))
            }
        }
    }
    Ok(RunFile {
        path: path.to_path_buf(),
        run,
        stops,
        skips,
    })
}

/// The writer of one run file.
#[derive(Debug)]
pub struct Ledger {
    /// The path of the run file.
    path: PathBuf,
    /// The run file, open to append.
    file: File,
    /// The first line of the run file.
    run: RunRecord,
    /// Each stop line and skip line of the run file, in order.
    entries: Vec<Line>,
    /// Each key that the ledger wrote a stop line for.
    stopped: HashSet<ProcessKey>,
    /// Each process that the ledger wrote a skip line for.
    skipped: HashSet<SkipKey>,
    /// The count of entries from which `tidy` rewrites the file.
    compact_at: usize,
}

/// The identity of a skipped process: its pid and its start time, when the
/// kernel gave one.
type SkipKey = (u32, Option<StartTime>);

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
        Self::create_with_threshold(state_dir, run, COMPACT_MIN_ENTRIES)
    }

    /// Does the work of [`Ledger::create`], with the count of entries from
    /// which `tidy` rewrites the file. The tests give a small count.
    fn create_with_threshold(
        state_dir: &Path,
        run: RunRecord,
        compact_at: usize,
    ) -> io::Result<Self> {
        create_state_dir(state_dir)?;
        let file_name = format!(
            "{}-{}.{RUN_FILE_EXTENSION}",
            run.wb.pid,
            run.wb.started.unix_micros()
        );
        let path = state_dir.join(&file_name);
        replace_file(&path, &[Line::from_run(&run)])?;
        let file = OpenOptions::new().append(true).open(&path)?;
        Ok(Self {
            path,
            file,
            run,
            entries: Vec::new(),
            stopped: HashSet::new(),
            skipped: HashSet::new(),
            compact_at,
        })
    }

    /// The path of the run file.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The first line of the run file.
    #[must_use]
    pub fn run(&self) -> &RunRecord {
        &self.run
    }

    /// Appends the stop line of `key`, once for each key in the life of the
    /// run. A second call for the same key writes nothing. The caller calls it
    /// before each `SIGSTOP`.
    ///
    /// # Errors
    ///
    /// Returns the error of the write.
    pub fn record_stop(&mut self, key: ProcessKey) -> io::Result<()> {
        if self.stopped.contains(&key) {
            return Ok(());
        }
        self.append(Line::Stop {
            pid: key.pid,
            started_micros: key.started.unix_micros(),
            name: self.run.name.clone(),
        })?;
        self.stopped.insert(key);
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
        if self.skipped.contains(&(pid, started)) {
            return Ok(());
        }
        self.append(Line::Skip {
            pid,
            started_micros: started.map(StartTime::unix_micros),
            name: self.run.name.clone(),
            reason: reason.to_string(),
        })?;
        self.skipped.insert((pid, started));
        Ok(())
    }

    /// Removes the lines of the processes that are gone, when the file holds
    /// many lines. `alive(pid, started)` tells whether a process still
    /// exists.
    ///
    /// # Errors
    ///
    /// Returns the error of the file system.
    pub fn tidy(
        &mut self,
        alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool,
    ) -> io::Result<()> {
        if self.entries.len() < self.compact_at {
            return Ok(());
        }
        let keep: Vec<bool> = self
            .entries
            .iter()
            .map(|line| line.is_alive(alive))
            .collect();
        let mut kept_lines = vec![Line::from_run(&self.run)];
        let mut flags = keep.iter();
        kept_lines.extend(
            self.entries
                .iter()
                .filter(|_| flags.next().copied().unwrap_or(false))
                .cloned(),
        );
        replace_file(&self.path, &kept_lines)?;
        self.file = OpenOptions::new().append(true).open(&self.path)?;
        let mut flags = keep.iter();
        self.entries
            .retain(|_| flags.next().copied().unwrap_or(false));
        self.stopped.clear();
        self.skipped.clear();
        for line in &self.entries {
            match line {
                Line::Stop {
                    pid,
                    started_micros,
                    ..
                } => {
                    self.stopped.insert(ProcessKey {
                        pid: *pid,
                        started: StartTime::from_unix_micros(*started_micros),
                    });
                }
                Line::Skip {
                    pid,
                    started_micros,
                    ..
                } => {
                    self.skipped
                        .insert((*pid, started_micros.map(StartTime::from_unix_micros)));
                }
                Line::Run { .. } => {}
            }
        }
        self.compact_at = COMPACT_MIN_ENTRIES.max(self.entries.len().saturating_mul(2));
        Ok(())
    }

    /// Deletes the run file. A second call, or a file that is already gone,
    /// gives `Ok(())`.
    ///
    /// # Errors
    ///
    /// Returns the error of the file system, except for a file that does not
    /// exist.
    pub fn finish(&mut self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// Appends one line with one write call, and keeps it in memory. A write
    /// that the process makes stays in the kernel when `SIGKILL` ends the
    /// process, thus no `fsync` is necessary.
    fn append(&mut self, line: Line) -> io::Result<()> {
        self.file.write_all(line.to_text()?.as_bytes())?;
        self.entries.push(line);
        Ok(())
    }
}

/// The limiter writes its journal through the ledger.
impl Journal for Ledger {
    fn record_stop(&mut self, key: ProcessKey) -> io::Result<()> {
        Self::record_stop(self, key)
    }

    fn record_skip(
        &mut self,
        pid: u32,
        started: Option<StartTime>,
        reason: &Skip,
    ) -> io::Result<()> {
        Self::record_skip(self, pid, started, reason)
    }

    fn tidy(&mut self, alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool) -> io::Result<()> {
        Self::tidy(self, alive)
    }

    fn finish(&mut self) -> io::Result<()> {
        Self::finish(self)
    }
}

/// Writes `lines` to a temporary file next to `path`, makes sure that the
/// data is on the disk, and renames the file over `path`. A reader thus sees
/// the old file or the new file, never a part of one.
fn replace_file(path: &Path, lines: &[Line]) -> io::Result<()> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let temporary = path.with_file_name(format!(".{file_name}{TEMPORARY_SUFFIX}"));
    let written = write_new_file(&temporary, lines)
        .and_then(|()| make_readable(&temporary))
        .and_then(|()| fs::rename(&temporary, path));
    if written.is_err() {
        // The first error is the one that matters. A leftover file is harmless
        // because a reader ignores names that start with a dot.
        let _ = fs::remove_file(&temporary);
    }
    written
}

/// The mode of a run file: each user can read it, and only the owner can
/// write it.
#[cfg(unix)]
const RUN_FILE_MODE: u32 = 0o644;

/// The mode of a directory that `Ledger::create` makes: each user can read
/// it.
#[cfg(unix)]
const STATE_DIR_MODE: u32 = 0o755;

/// The mode that a new temporary file gets when it is made: only the owner can
/// open it. The umask can only remove bits, thus no other user can open the
/// file before [`make_readable`] gives it [`RUN_FILE_MODE`].
#[cfg(unix)]
const PRIVATE_FILE_MODE: u32 = 0o600;

/// The mode that a new directory gets when it is made: only the owner can open
/// it. The umask can only remove bits, thus no other user can open the
/// directory before [`make_traversable`] gives it [`STATE_DIR_MODE`].
#[cfg(unix)]
const PRIVATE_DIR_MODE: u32 = 0o700;

/// Gives the file `path` the mode [`RUN_FILE_MODE`], whatever the umask is.
#[cfg(unix)]
fn make_readable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(RUN_FILE_MODE))
}

/// Does nothing. Only Unix has file modes.
#[cfg(not(unix))]
fn make_readable(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Gives the directory `path` the mode [`STATE_DIR_MODE`], whatever the umask
/// is.
#[cfg(unix)]
fn make_traversable(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(STATE_DIR_MODE))
}

/// Does nothing. Only Unix has directory modes.
#[cfg(not(unix))]
fn make_traversable(_path: &Path) -> io::Result<()> {
    Ok(())
}

/// Makes `state_dir` and each missing parent, from the first directory that
/// exists down. Each directory that this call makes is private when it is
/// made, and then gets the mode 755, whatever the umask is, so that each user
/// can read the run files in it. A directory that exists keeps its mode. A directory that another process
/// makes at the same time is not an error, and this call leaves its mode
/// alone.
fn create_state_dir(state_dir: &Path) -> io::Result<()> {
    let mut missing = Vec::new();
    let mut current = Some(state_dir);
    while let Some(path) = current {
        if path.as_os_str().is_empty() || path.is_dir() {
            break;
        }
        missing.push(path);
        current = path.parent();
    }
    for path in missing.into_iter().rev() {
        match create_private_dir(path) {
            Ok(()) => make_traversable(path)?,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Ok(())
}

/// Makes the directory `path` with the mode [`PRIVATE_DIR_MODE`], less the
/// umask. Its parent must exist.
fn create_private_dir(path: &Path) -> io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(PRIVATE_DIR_MODE);
    }
    builder.create(path)
}

/// Writes a new file with `lines`, and makes sure that the data is on the
/// disk. A file that this call makes gets the mode [`PRIVATE_FILE_MODE`], less
/// the umask.
fn write_new_file(path: &Path, lines: &[Line]) -> io::Result<()> {
    let mut options = OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(PRIVATE_FILE_MODE);
    }
    let mut file = options.open(path)?;
    for line in lines {
        file.write_all(line.to_text()?.as_bytes())?;
    }
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use super::{
        default_state_dir, read_runs, still_exists, Ledger, RunFile, RunRecord, SkipRecord,
        StopRecord,
    };
    use crate::limit::Cores;
    use crate::meter::{ProcessKey, StartTime};
    use crate::rules::Skip;
    use crate::scan::{Kernel, Task};
    use crate::snapshot::Snapshot;
    use std::collections::{HashMap, HashSet};
    use std::time::Duration;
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

    /// Reads the run file of `ledger` back.
    fn read_back(ledger: &Ledger) -> RunFile {
        let state = ledger.path().parent().expect("the file has a directory");
        read_runs(state)
            .expect("read the runs")
            .remove(0)
            .expect("the run file is readable")
    }

    #[test]
    fn a_key_gets_one_stop_line() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = Ledger::create(directory.path(), run_record()).expect("create");
        ledger.record_stop(key(4250, 10)).expect("first stop");
        ledger.record_stop(key(4250, 10)).expect("second stop");
        ledger
            .record_stop(key(4250, 11))
            .expect("same pid, other start time");

        let file = read_back(&ledger);
        let keys: Vec<ProcessKey> = file.stops.iter().map(|stop| stop.key).collect();
        assert_eq!(keys, vec![key(4250, 10), key(4250, 11)]);
    }

    #[test]
    fn a_process_gets_one_skip_line_with_its_first_reason() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = Ledger::create(directory.path(), run_record()).expect("create");
        let started = Some(StartTime::from_unix_micros(10));
        ledger
            .record_skip(812, started, &Skip::Stopped)
            .expect("first skip");
        ledger
            .record_skip(812, started, &Skip::AnotherUser)
            .expect("second skip");
        ledger
            .record_skip(812, None, &Skip::AnotherUser)
            .expect("skip with no start time");

        let file = read_back(&ledger);
        let reasons: Vec<(Option<StartTime>, String)> = file
            .skips
            .iter()
            .map(|skip| (skip.started, skip.reason.clone()))
            .collect();
        assert_eq!(
            reasons,
            vec![
                (started, Skip::Stopped.to_string()),
                (None, Skip::AnotherUser.to_string()),
            ]
        );
    }

    /// The count of entries from which `tidy` rewrites, in the tests.
    const THRESHOLD: usize = 4;

    /// Makes a ledger with three stop entries (pids 10, 11 and 12) and one
    /// skip entry (pid 20), and so at the threshold.
    fn ledger_at_threshold(directory: &TempDir) -> Ledger {
        let mut ledger = Ledger::create_with_threshold(directory.path(), run_record(), THRESHOLD)
            .expect("create");
        ledger.record_stop(key(10, 1)).expect("stop 10");
        ledger.record_stop(key(11, 1)).expect("stop 11");
        ledger
            .record_skip(20, Some(StartTime::from_unix_micros(1)), &Skip::Stopped)
            .expect("skip 20");
        ledger.record_stop(key(12, 1)).expect("stop 12");
        ledger
    }

    /// Lists the names of the files in the directory of `ledger`.
    fn file_names(ledger: &Ledger) -> Vec<String> {
        let state = ledger.path().parent().expect("the file has a directory");
        let mut names: Vec<String> = std::fs::read_dir(state)
            .expect("list the directory")
            .map(|entry| {
                entry
                    .expect("entry")
                    .file_name()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        names.sort();
        names
    }

    #[test]
    fn tidy_rewrites_nothing_below_the_threshold() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = Ledger::create_with_threshold(directory.path(), run_record(), THRESHOLD)
            .expect("create");
        ledger.record_stop(key(10, 1)).expect("stop 10");
        ledger.record_stop(key(11, 1)).expect("stop 11");
        ledger.record_stop(key(12, 1)).expect("stop 12");
        let before = std::fs::read(ledger.path()).expect("read the file");

        ledger.tidy(&mut |_, _| false).expect("tidy");

        assert_eq!(std::fs::read(ledger.path()).expect("read the file"), before);
    }

    #[test]
    fn tidy_at_the_threshold_keeps_the_live_entries() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = ledger_at_threshold(&directory);
        let mut asked = Vec::new();

        ledger
            .tidy(&mut |pid, started| {
                asked.push((pid, started.map(StartTime::unix_micros)));
                pid == 11 || pid == 20
            })
            .expect("tidy");

        assert_eq!(
            asked,
            vec![(10, Some(1)), (11, Some(1)), (20, Some(1)), (12, Some(1))]
        );
        let text = std::fs::read_to_string(ledger.path()).expect("read the file");
        let kinds: Vec<(String, u64)> = text
            .lines()
            .map(|line| {
                let value: serde_json::Value = serde_json::from_str(line).expect("json line");
                (
                    value["kind"].as_str().expect("kind").to_string(),
                    value["pid"].as_u64().unwrap_or(0),
                )
            })
            .collect();
        assert_eq!(
            kinds,
            vec![
                ("run".to_string(), 0),
                ("stop".to_string(), 11),
                ("skip".to_string(), 20),
            ]
        );
        assert_eq!(file_names(&ledger), vec!["4242-1764800000000000.jsonl"]);
    }

    #[test]
    fn appends_after_a_tidy_go_into_the_new_file() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = ledger_at_threshold(&directory);
        ledger
            .tidy(&mut |pid, _| pid == 11 || pid == 20)
            .expect("tidy");

        ledger.record_stop(key(13, 1)).expect("stop 13");
        ledger.record_stop(key(10, 1)).expect("stop 10 again");
        ledger.record_stop(key(11, 1)).expect("stop 11 again");

        let file = read_back(&ledger);
        let pids: Vec<u32> = file.stops.iter().map(|stop| stop.key.pid).collect();
        assert_eq!(pids, vec![11, 13, 10]);
        assert_eq!(file.skips.len(), 1);
    }

    #[test]
    fn tidy_raises_the_threshold_above_the_kept_entries() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = ledger_at_threshold(&directory);
        ledger.tidy(&mut |_, _| true).expect("tidy that keeps all");
        let before = std::fs::read(ledger.path()).expect("read the file");

        ledger.tidy(&mut |_, _| false).expect("tidy again");

        assert_eq!(std::fs::read(ledger.path()).expect("read the file"), before);
    }

    #[test]
    fn finish_deletes_the_run_file_and_a_second_finish_is_ok() {
        let directory = TempDir::new().expect("temp dir");
        let mut ledger = Ledger::create(directory.path(), run_record()).expect("create");
        ledger.record_stop(key(10, 1)).expect("stop");

        ledger.finish().expect("finish");
        assert!(!ledger.path().exists());
        ledger.finish().expect("second finish");

        assert_eq!(file_names(&ledger), Vec::<String>::new());
    }

    /// A valid first line, with its line break.
    const RUN_LINE: &str = concat!(
        r#"{"kind":"run","wb_pid":1,"wb_started_micros":2,"name":"node","limit_cores":1.0,"run_started_micros":3}"#,
        "\n"
    );
    /// A valid stop line, with its line break.
    const STOP_LINE: &str =
        "{\"kind\":\"stop\",\"pid\":10,\"started_micros\":1,\"name\":\"node\"}\n";

    /// Writes a file of the given name and bytes into `directory`.
    fn write_file(directory: &TempDir, name: &str, bytes: &[u8]) -> std::path::PathBuf {
        let path = directory.path().join(name);
        std::fs::write(&path, bytes).expect("write the file");
        path
    }

    /// Reads the runs of `directory`, and gives the only one.
    fn only_run(directory: &TempDir) -> Result<RunFile, super::Unreadable> {
        let mut runs = read_runs(directory.path()).expect("read the runs");
        assert_eq!(runs.len(), 1);
        runs.remove(0)
    }

    #[test]
    fn a_missing_directory_gives_no_runs() {
        let directory = TempDir::new().expect("temp dir");
        let runs = read_runs(&directory.path().join("missing")).expect("read the runs");
        assert!(runs.is_empty());
    }

    #[test]
    fn only_run_files_are_read() {
        let directory = TempDir::new().expect("temp dir");
        write_file(&directory, ".x.jsonl.tmp", RUN_LINE.as_bytes());
        write_file(&directory, ".hidden.jsonl", RUN_LINE.as_bytes());
        write_file(&directory, "notes.txt", RUN_LINE.as_bytes());
        let path = write_file(&directory, "1-2.jsonl", RUN_LINE.as_bytes());

        let file = only_run(&directory).expect("readable");

        assert_eq!(file.path, path);
    }

    #[test]
    fn a_cut_last_line_is_left_out() {
        let directory = TempDir::new().expect("temp dir");
        let cut = format!("{RUN_LINE}{STOP_LINE}{{\"kind\":\"stop\",\"pid\":11,\"star");
        write_file(&directory, "1-2.jsonl", cut.as_bytes());

        let file = only_run(&directory).expect("readable");

        assert_eq!(file.stops.len(), 1);
        assert_eq!(file.stops[0].key.pid, 10);
    }

    #[test]
    fn a_broken_file_is_unreadable_with_its_path() {
        let cases: Vec<(&str, Vec<u8>, &str)> = vec![
            ("empty", Vec::new(), "the run file is empty"),
            (
                "only a cut line",
                RUN_LINE.trim_end().as_bytes().to_vec(),
                "the run file is empty",
            ),
            (
                "first line is a stop line",
                STOP_LINE.as_bytes().to_vec(),
                "the first line is not a valid run line",
            ),
            (
                "first line is not json",
                b"hello\n".to_vec(),
                "the first line is not a valid run line",
            ),
            (
                "limit is zero",
                RUN_LINE.replace("1.0", "0.0").into_bytes(),
                "the first line is not a valid run line",
            ),
            (
                "limit is negative",
                RUN_LINE.replace("1.0", "-1.0").into_bytes(),
                "the first line is not a valid run line",
            ),
            (
                "bad middle line",
                format!("{RUN_LINE}{STOP_LINE}not json\n{STOP_LINE}").into_bytes(),
                "line 3",
            ),
            (
                "second run line",
                format!("{RUN_LINE}{RUN_LINE}").into_bytes(),
                "line 2",
            ),
            (
                "unknown field",
                format!(
                    "{RUN_LINE}{}",
                    STOP_LINE.replace("\"pid\"", "\"extra\":1,\"pid\"")
                )
                .into_bytes(),
                "line 2",
            ),
            (
                "not UTF-8",
                vec![0xff, 0xfe, b'\n'],
                "the run file is not UTF-8 text",
            ),
        ];
        for (label, bytes, reason) in cases {
            let directory = TempDir::new().expect("temp dir");
            let path = write_file(&directory, "1-2.jsonl", &bytes);

            let unreadable = only_run(&directory).expect_err(label);

            assert_eq!(unreadable.path, path, "{label}");
            assert!(
                unreadable.reason.contains(reason),
                "{label}: {}",
                unreadable.reason
            );
        }
    }

    #[test]
    fn runs_come_in_the_order_of_the_file_name() {
        let directory = TempDir::new().expect("temp dir");
        let names = [
            "9-9.jsonl",
            "1-1.jsonl",
            "5-5.jsonl",
            "3-3.jsonl",
            "7-7.jsonl",
        ];
        for name in names {
            write_file(&directory, name, RUN_LINE.as_bytes());
        }

        let runs = read_runs(directory.path()).expect("read the runs");

        let found: Vec<String> = runs
            .into_iter()
            .map(|run| {
                run.expect("readable")
                    .path
                    .file_name()
                    .expect("name")
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        assert_eq!(
            found,
            vec![
                "1-1.jsonl",
                "3-3.jsonl",
                "5-5.jsonl",
                "7-7.jsonl",
                "9-9.jsonl"
            ]
        );
    }

    /// A kernel with a fixed table of tasks and paths.
    #[derive(Default)]
    struct FakeKernel {
        /// The start time of each process that the kernel gives a task for.
        tasks: HashMap<u32, u64>,
        /// The pids that the kernel gives a path for.
        paths: HashSet<u32>,
    }

    impl Kernel for FakeKernel {
        fn snapshot(&mut self) -> std::io::Result<Snapshot> {
            Ok(Snapshot::from_iter(Vec::new()))
        }

        fn task(&mut self, pid: u32) -> Option<Task> {
            self.tasks.get(&pid).map(|started| Task {
                long_name: NAME.as_bytes().to_vec(),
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

    #[test]
    fn a_process_exists_when_the_start_time_is_the_same() {
        let mut kernel = FakeKernel::default();
        kernel.tasks.insert(10, 5);
        let at = |micros: u64| Some(StartTime::from_unix_micros(micros));

        assert!(still_exists(&mut kernel, 10, at(5)));
        assert!(!still_exists(&mut kernel, 10, at(6)));
        assert!(!still_exists(&mut kernel, 11, at(5)));
    }

    #[test]
    fn a_process_with_no_start_time_exists_when_the_kernel_gives_a_path() {
        let mut kernel = FakeKernel::default();
        kernel.paths.insert(10);

        assert!(still_exists(&mut kernel, 10, None));
        assert!(!still_exists(&mut kernel, 11, None));
    }

    #[test]
    fn the_default_state_dir_is_the_runs_directory_of_wb_in_the_data_directory() {
        assert_eq!(
            default_state_dir(),
            dirs::data_dir().map(|data| data.join("wb").join("runs"))
        );
    }

    /// Gives the permission bits of `path`.
    #[cfg(unix)]
    fn mode_of(path: &std::path::Path) -> u32 {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(path)
            .expect("metadata")
            .permissions()
            .mode()
            & 0o777
    }

    #[cfg(unix)]
    #[test]
    fn a_rewrite_leaves_the_run_file_readable_by_each_user() {
        use std::os::unix::fs::PermissionsExt;
        let directory = TempDir::new().expect("temp dir");
        let path = directory.path().join("4242-1.jsonl");
        std::fs::write(&path, "old\n").expect("write the old file");
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).expect("chmod");

        super::replace_file(&path, &[super::Line::from_run(&run_record())]).expect("replace");

        assert_eq!(mode_of(&path), 0o644);
    }

    #[cfg(unix)]
    #[test]
    fn a_state_directory_that_exists_keeps_its_mode() {
        use std::os::unix::fs::PermissionsExt;
        let directory = TempDir::new().expect("temp dir");
        let state = directory.path().join("state");
        std::fs::create_dir(&state).expect("create the directory");
        std::fs::set_permissions(&state, std::fs::Permissions::from_mode(0o700)).expect("chmod");

        Ledger::create(&state, run_record()).expect("create");

        assert_eq!(mode_of(&state), 0o700);
    }

    /// The variable that names the directory of [`umask_zero_helper`].
    #[cfg(unix)]
    const UMASK_ZERO_DIR_VARIABLE: &str = "WB_TEST_UMASK_ZERO_DIR";

    /// The full name of [`umask_zero_helper`], for `--exact`.
    #[cfg(unix)]
    const UMASK_ZERO_HELPER: &str = "ledger::tests::umask_zero_helper";

    /// The temporary file that [`umask_zero_helper`] writes, and does not
    /// give a mode.
    #[cfg(unix)]
    const TEMPORARY_FILE: &str = ".4242-1.jsonl.tmp";

    /// The directory that [`umask_zero_helper`] makes, and does not give a
    /// mode.
    #[cfg(unix)]
    const NEW_DIRECTORY: &str = "new";

    /// The run file that [`umask_zero_helper`] writes through
    /// `replace_file`.
    #[cfg(unix)]
    const RUN_FILE: &str = "4242-2.jsonl";

    /// The directory that [`umask_zero_helper`] makes through
    /// `create_state_dir`, below the directory of the helper.
    #[cfg(unix)]
    const STATE_DIRECTORY: [&str; 2] = ["a", "state"];

    /// The body of
    /// `under_umask_0_no_other_user_can_open_a_new_file_or_directory_before_the_chmod`.
    /// It runs in a copy of this test binary, because the umask belongs to the
    /// whole process, and the tests of one binary run on parallel threads.
    #[cfg(unix)]
    #[test]
    #[ignore = "a helper: a test of this module runs it in a copy of this binary under umask 0"]
    fn umask_zero_helper() {
        let directory = std::path::PathBuf::from(
            std::env::var_os(UMASK_ZERO_DIR_VARIABLE).expect("the directory of the helper"),
        );
        let lines = [super::Line::from_run(&run_record())];
        super::write_new_file(&directory.join(TEMPORARY_FILE), &lines).expect("write the file");
        super::create_private_dir(&directory.join(NEW_DIRECTORY)).expect("make the directory");
        super::replace_file(&directory.join(RUN_FILE), &lines).expect("replace the run file");
        super::create_state_dir(
            &STATE_DIRECTORY
                .iter()
                .fold(directory, |path, name| path.join(name)),
        )
        .expect("make the state directory");
    }

    /// Under umask 0, the mode that a call gives to `open` or to `mkdir` is the
    /// mode of the new file or directory. The temporary run file and each new
    /// directory exist before the chmod that gives them 644 and 755. If another
    /// user can open one of them in that window, that user can keep the
    /// descriptor after the chmod and the rename, and change the run file.
    #[cfg(unix)]
    #[test]
    fn under_umask_0_no_other_user_can_open_a_new_file_or_directory_before_the_chmod() {
        let directory = TempDir::new().expect("temp dir");
        let output = childenv::fixture_command("/bin/sh")
            .args(["-c", "umask 0 && exec \"$0\" \"$@\""])
            .arg(std::env::current_exe().expect("the path of this test binary"))
            .args([
                "--exact",
                UMASK_ZERO_HELPER,
                "--ignored",
                "--nocapture",
                "--color",
                "never",
            ])
            .env(UMASK_ZERO_DIR_VARIABLE, directory.path())
            .stdin(std::process::Stdio::null())
            .output()
            .expect("start the helper");
        assert!(
            output.status.success(),
            "the helper failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );

        for made in [TEMPORARY_FILE, NEW_DIRECTORY] {
            let mode = mode_of(&directory.path().join(made));
            assert!(
                mode & 0o077 == 0,
                "another user can open {made}: its mode is {mode:04o}"
            );
        }
        let run_file = mode_of(&directory.path().join(RUN_FILE));
        assert_eq!(format!("{run_file:04o}"), "0644", "the run file");
        let mut state = directory.path().to_path_buf();
        for name in STATE_DIRECTORY {
            state.push(name);
            let mode = mode_of(&state);
            assert_eq!(format!("{mode:04o}"), "0755", "{}", state.display());
        }
    }
}
