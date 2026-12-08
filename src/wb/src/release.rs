//! The release of each limit of `wb`: what `wb --release` does.
//!
//! A release undoes each limit that a run file ([`crate::ledger`]) lists.
//! For a run whose `wb` still runs, the release sends `SIGTERM` to that `wb`
//! and waits until it deletes its run file. A `wb` that ends resumes each
//! process that it stopped. For a run whose `wb` is gone (an orphaned run),
//! the release sends `SIGCONT` to each recorded process that is stopped, and
//! deletes the run file.
//!
//! The release reads two directories: the state directory of the user, and
//! the system directory of the runs of root. Each owner releases only its
//! own directory. Only root releases a run of root. A release that does not
//! run as root sends no signal for such a run. It says that the run needs
//! root, names the command with `sudo`, and keeps the run file.
//!
//! Root does not release the state directory of the user, because each
//! process of the user can write a run file there. A forged run file can
//! make root send a signal to any process. Root sends no signal for such a
//! run. It says that only the user can release it, names the command, and
//! keeps the run file.
//!
//! The release never sends a signal to a pid whose start time differs from
//! the start time in the run file, because that pid is another process now.
//! It never sends a signal to the processes of a run whose `wb` ignores the
//! `SIGTERM`. That `wb` is alive and still limits them.
//!
//! The two releases of one state: the `wb` of `node` (a user) and the `wb`
//! of `other` (root) are gone.
//!
//! ```text
//! $ wb --release
//! node: wb pid 4242 is gone: ORPHANED
//!   resumed pid 4250 (node)
//! other: root wb pid 4300: NOT RELEASED, because only root can release it. To release it: sudo wb --release other
//! $ sudo wb --release
//! node: wb pid 4242: NOT RELEASED, because only its user can release it. To release it: wb --release node
//! other: root wb pid 4300 is gone: ORPHANED
//!   resumed pid 4310 (other)
//! ```

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsStr;
use std::fmt;
use std::fs;
use std::io;
#[cfg(target_os = "macos")]
use std::io::Write;
use std::path::{Path, PathBuf};
#[cfg(target_os = "macos")]
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use crate::ledger::{self, Ledger, Owner, RunFile, RunRecord, Unreadable};
use crate::limiter::{Control, Signal};
#[cfg(target_os = "macos")]
use crate::macos::MacKernel;
use crate::meter::ProcessKey;
#[cfg(target_os = "macos")]
use crate::name::ProcessName;
use crate::scan::Kernel;
use crate::status::{NOTHING_LIMITED, UNREADABLE, WB_GONE};

/// The time that `wb --release` waits for a live run to delete its run file
/// after the `SIGTERM`.
pub const RELEASE_WAIT: Duration = Duration::from_secs(5);
/// The time between two checks of the wait.
const WAIT_POLL: Duration = Duration::from_millis(20);

/// The exit code when no recorded process stays stopped, and no run stays
/// because only the other owner can release it.
pub const EXIT_RELEASED: u8 = 0;
/// The exit code when a recorded process stays stopped, a run file is
/// unreadable, a run file cannot be deleted, the process list is unreadable,
/// or a run stays because only the other owner can release it.
pub const EXIT_ATTENTION: u8 = 1;

/// The line of an orphaned run that had no stopped process.
const NONE_STOPPED: &str = "  no process of this run was stopped";
/// The start of each line that says the release could not read the process
/// list.
const CANNOT_READ_LIST: &str = "cannot read the process list";
/// The end of the line of a process that is still stopped.
const STILL_STOPPED: &str = "still stopped";
/// The end of the line that names the run file that `wb` keeps.
const KEEPS_BECAUSE: &str = "because a process of this run is still stopped";

/// The start of the command that a person pastes to release the runs.
const RELEASE_FLAG: &str = "wb --release";
/// The start of the command that releases a run of root.
pub(crate) const SUDO: &str = "sudo";

/// What the release did with one run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The `wb` of the run ended, and it resumed its processes.
    Stopped,
    /// The `wb` of the run was gone, and the release resumed its processes.
    Orphaned,
    /// The `wb` of the run still runs after the `SIGTERM`.
    NotReleased,
    /// The run belongs to root, and the release does not run as root. The
    /// release sent no signal and kept the run file.
    NeedsRoot,
    /// The run belongs to a user, and root runs the release. The release
    /// sent no signal and kept the run file, because each process of the
    /// user can write the directory of that run file.
    NeedsUser,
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
    /// Who runs the run.
    pub owner: Owner,
    /// What the release did.
    pub outcome: Outcome,
    /// Each process that the release resumed with `SIGCONT`, in the order of
    /// the pid. When the process list after the signals is readable, each
    /// such process runs now.
    pub resumed: Vec<u32>,
    /// Each recorded process that is stopped after the release, in the order
    /// of the pid.
    pub still_stopped: Vec<u32>,
    /// The reason that the release could not delete the run file.
    pub delete_error: Option<String>,
    /// The reason that the release could not read the process list.
    pub list_error: Option<String>,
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
    /// has a process that is still stopped, a run file that the release
    /// could not delete, or a process list that the release could not read,
    /// or when a run file is unreadable, or when a run of root needs root, or
    /// when a run of a user stays because root ran the release, else [`EXIT_RELEASED`].
    #[must_use]
    pub fn exit_code(&self) -> u8 {
        let attention = self.runs.iter().any(|run| {
            !run.still_stopped.is_empty()
                || run.delete_error.is_some()
                || run.list_error.is_some()
                || matches!(run.outcome, Outcome::NeedsRoot | Outcome::NeedsUser)
        });
        if attention || !self.unreadable.is_empty() {
            EXIT_ATTENTION
        } else {
            EXIT_RELEASED
        }
    }
}

/// Gives the release as lines, with no line break after the last line.
impl fmt::Display for Release {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_empty() {
            return match &self.name {
                None => formatter.write_str(NOTHING_LIMITED),
                Some(name) => write!(formatter, "wb limits nothing named {name}."),
            };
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

impl RunRelease {
    /// Adds the lines of the run to `lines`.
    fn push_lines(&self, lines: &mut Vec<String>) {
        let name = &self.name;
        let pid = self.wb_pid;
        let wb = self.owner.wb_label();
        match self.outcome {
            Outcome::Orphaned => {
                lines.push(format!("{name}: {wb} pid {pid} {WB_GONE}"));
                for resumed in &self.resumed {
                    lines.push(format!("  resumed pid {resumed} ({name})"));
                }
                self.push_still_stopped(lines);
                if !self.still_stopped.is_empty() {
                    lines.push(format!(
                        "  wb keeps the run file {}, {KEEPS_BECAUSE}",
                        self.path.display()
                    ));
                }
                if let Some(error) = &self.delete_error {
                    lines.push(format!(
                        "  cannot delete the run file {}: {error}",
                        self.path.display()
                    ));
                }
                if let Some(error) = &self.list_error {
                    lines.push(format!(
                        "  {CANNOT_READ_LIST}, thus wb keeps the run file {}: {error}",
                        self.path.display()
                    ));
                }
                if self.resumed.is_empty()
                    && self.still_stopped.is_empty()
                    && self.delete_error.is_none()
                    && self.list_error.is_none()
                {
                    lines.push(NONE_STOPPED.to_string());
                }
            }
            Outcome::Stopped => lines.push(format!(
                "{name}: {wb} pid {pid} stopped, and it resumed its processes"
            )),
            Outcome::NotReleased => {
                lines.push(format!(
                    "{name}: {wb} pid {pid} still runs after SIGTERM: NOT RELEASED"
                ));
                self.push_still_stopped(lines);
                if let Some(error) = &self.list_error {
                    lines.push(format!("  {CANNOT_READ_LIST}: {error}"));
                }
            }
            Outcome::NeedsRoot => lines.push(format!(
                "{name}: {wb} pid {pid}: NOT RELEASED, because only root can release it. To \
                 release it: {}",
                release_command(name, Owner::Root)
            )),
            Outcome::NeedsUser => lines.push(format!(
                "{name}: {wb} pid {pid}: NOT RELEASED, because only its user can release it. \
                 To release it: {}",
                release_command(name, Owner::User)
            )),
        }
    }

    /// Adds one line for each process that is still stopped to `lines`.
    fn push_still_stopped(&self, lines: &mut Vec<String>) {
        for pid in &self.still_stopped {
            lines.push(format!("  pid {pid} ({}): {STILL_STOPPED}", self.name));
        }
    }
}

/// Reads the real kernel, releases the runs of `name` (each run when `name`
/// is `None`) in the directory of `owner`, and reports each such run of the
/// other directory, as [`release_dirs`] says. `owner` is the owner of this
/// process. It prints the report on standard output, and gives the exit code
/// of the release.
///
/// An error prints its reason on standard error, and gives
/// [`EXIT_ATTENTION`]. A standard output with no reader is not an error: the
/// exit code stays the code of the release.
#[cfg(target_os = "macos")]
#[must_use]
pub fn run(
    user_dir: &Path,
    system_dir: &Path,
    owner: Owner,
    name: Option<&ProcessName>,
) -> ExitCode {
    let name = name.map(ToString::to_string);
    let report = MacKernel::new().and_then(|mut kernel| {
        release_dirs(
            user_dir,
            system_dir,
            owner,
            &mut kernel,
            name.as_deref(),
            RELEASE_WAIT,
        )
    });
    match report {
        Ok(report) => match writeln!(io::stdout().lock(), "{report}") {
            Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
                eprintln!("wb: {error}");
                ExitCode::from(EXIT_ATTENTION)
            }
            _ => ExitCode::from(report.exit_code()),
        },
        Err(error) => {
            eprintln!("wb: {error}");
            ExitCode::from(EXIT_ATTENTION)
        }
    }
}

/// Releases each run of `name`, or each run when `name` is `None`.
///
/// A process list that the kernel does not give is not an error. The run
/// keeps its run file, it carries the reason, and the release goes on with
/// the next run.
///
/// # Errors
///
/// Returns the error of the file system when the state directory cannot be
/// listed.
pub fn release(
    state_dir: &Path,
    kernel: &mut impl Control,
    name: Option<&str>,
    wait: Duration,
) -> io::Result<Release> {
    let select = name.map_or(Select::All, Select::Name);
    release_selected(state_dir, kernel, &select, wait)
}

/// Releases each run of `name`, or each run when `name` is `None`, in the
/// directory that `owner` can release. The report holds the runs of both
/// directories in the order of the start of the run.
///
/// `owner` is the owner of the process that releases. Each owner releases
/// only its own directory. For the other directory, the function sends no
/// signal and changes no file. The report gives each run there that the name
/// picks as [`Outcome::NeedsRoot`] for a user, or as [`Outcome::NeedsUser`]
/// for root, and the run file stays.
///
/// Root does not release the user directory, because each process of the
/// user can write a run file there. A forged run file can make root send a
/// signal to any process.
///
/// When both paths are equal, the function reads that directory once. A user
/// releases it as the directory of the user. Root releases it as the system
/// directory.
///
/// # Errors
///
/// Returns the error of the file system when a directory exists and cannot
/// be listed. Its text names the directory.
pub fn release_dirs(
    user_dir: &Path,
    system_dir: &Path,
    owner: Owner,
    kernel: &mut impl Control,
    name: Option<&str>,
    wait: Duration,
) -> io::Result<Release> {
    let select = name.map_or(Select::All, Select::Name);
    let (own_dir, other_dir) = match owner {
        Owner::User => (user_dir, system_dir),
        Owner::Root => (system_dir, user_dir),
    };
    let mut report = release_selected(own_dir, kernel, &select, wait)
        .map_err(|error| ledger::listing_error(own_dir, &error))?;
    for run in &mut report.runs {
        run.owner = owner;
    }
    if other_dir == own_dir {
        return Ok(report);
    }
    let kept = report_kept(other_dir, &select, other_owner(owner))
        .map_err(|error| ledger::listing_error(other_dir, &error))?;
    report.runs.extend(kept.runs);
    report.unreadable.extend(kept.unreadable);
    report.sort();
    Ok(report)
}

/// Gives the owner that the release of `owner` leaves alone.
fn other_owner(owner: Owner) -> Owner {
    match owner {
        Owner::User => Owner::Root,
        Owner::Root => Owner::User,
    }
}

/// Reports each run file of `dir` that `select` picks as a run that only
/// `owner` can release. It sends no signal and changes no file. It lists
/// each unreadable file that `select` lists.
fn report_kept(dir: &Path, select: &Select<'_>, owner: Owner) -> io::Result<Release> {
    let outcome = match owner {
        Owner::Root => Outcome::NeedsRoot,
        Owner::User => Outcome::NeedsUser,
    };
    let mut report = Release::default();
    for result in ledger::read_runs(dir)? {
        match result {
            Err(unreadable) if select.lists_unreadable(&unreadable.path) => {
                report.unreadable.push(unreadable);
            }
            Ok(file) if select.selects(&file) => report.runs.push(RunRelease {
                name: file.run.name,
                wb_pid: file.run.wb.pid,
                path: file.path,
                owner,
                outcome,
                resumed: Vec::new(),
                still_stopped: Vec::new(),
                delete_error: None,
                list_error: None,
                run_started_micros: file.run.run_started_micros,
            }),
            _ => {}
        }
    }
    Ok(report)
}

/// Which run files of a directory a release acts on.
#[derive(Debug, Clone, Copy)]
enum Select<'a> {
    /// Each run file.
    All,
    /// Each run file of the process name.
    Name(&'a str),
    /// The one run file with this file name.
    File(&'a OsStr),
}

impl Select<'_> {
    /// The name that the report shows, or `None` when it shows no name.
    fn report_name(&self) -> Option<String> {
        match self {
            Self::Name(name) => Some((*name).to_string()),
            Self::All | Self::File(_) => None,
        }
    }

    /// Tells whether the release acts on the readable run file `file`.
    fn selects(&self, file: &RunFile) -> bool {
        match self {
            Self::All => true,
            Self::Name(name) => file.run.name == *name,
            Self::File(file_name) => file.path.file_name() == Some(*file_name),
        }
    }

    /// Tells whether the report lists the unreadable path `path`. A name
    /// cannot be read from such a file, thus `All` and `Name` list it.
    fn lists_unreadable(&self, path: &Path) -> bool {
        match self {
            Self::All | Self::Name(_) => true,
            Self::File(file_name) => path.file_name() == Some(*file_name),
        }
    }
}

/// Does the work of [`release`] for the run files that `select` names.
fn release_selected(
    state_dir: &Path,
    kernel: &mut impl Control,
    select: &Select<'_>,
    wait: Duration,
) -> io::Result<Release> {
    let mut report = Release {
        name: select.report_name(),
        ..Release::default()
    };
    // Each run that the release acts on, by the path of its run file.
    let mut wanted: BTreeMap<PathBuf, RunRecord> = BTreeMap::new();
    // Each run whose `wb` got the `SIGTERM`.
    let mut signaled: BTreeMap<PathBuf, ProcessKey> = BTreeMap::new();
    for result in ledger::read_runs(state_dir)? {
        match result {
            Err(unreadable) if select.lists_unreadable(&unreadable.path) => {
                report.unreadable.push(unreadable);
            }
            Err(_) => {}
            Ok(file) if select.selects(&file) => {
                let wb = file.run.wb;
                if ledger::still_exists(kernel, wb.pid, Some(wb.started)) {
                    // The result does not matter. The wait and the second
                    // read show what the `wb` did.
                    let _ = kernel.signal(wb.pid, Signal::Terminate);
                    signaled.insert(file.path.clone(), wb);
                }
                wanted.insert(file.path, file.run);
            }
            Ok(_) => {}
        }
    }
    wait_for_runs(kernel, &signaled, wait);
    let mut seen = BTreeSet::new();
    for result in ledger::read_runs(state_dir)? {
        match result {
            Err(unreadable) if wanted.contains_key(&unreadable.path) => {
                seen.insert(unreadable.path.clone());
                report.unreadable.push(unreadable);
            }
            Ok(file) if wanted.contains_key(&file.path) => {
                seen.insert(file.path.clone());
                report.runs.push(release_file(kernel, &file));
            }
            _ => {}
        }
    }
    for (path, run) in wanted {
        if !seen.contains(&path) && signaled.contains_key(&path) {
            report.runs.push(RunRelease {
                name: run.name,
                wb_pid: run.wb.pid,
                path,
                owner: Owner::User,
                outcome: Outcome::Stopped,
                resumed: Vec::new(),
                still_stopped: Vec::new(),
                delete_error: None,
                list_error: None,
                run_started_micros: run.run_started_micros,
            });
        }
    }
    report.sort();
    Ok(report)
}

/// Releases the one run file `run_file`, with the code of [`release`].
///
/// The guardian of `wb` calls it when `wb` ends, for the run file of that
/// `wb`. If the `wb` of the file still runs, it gets `SIGTERM`, and the
/// function waits up to `wait`. If that `wb` is gone, the run is released
/// as an orphan. A missing file gives an empty report, and no signal. No
/// other run file of the directory is touched or reported. An unreadable
/// `run_file` is in the report, and an unreadable other file is not.
///
/// # Errors
///
/// Returns the error of the file system when the directory of `run_file`
/// cannot be listed.
pub fn release_run_file(
    run_file: &Path,
    kernel: &mut impl Control,
    wait: Duration,
) -> io::Result<Release> {
    let Some(file_name) = run_file.file_name() else {
        return Ok(Release::default());
    };
    let directory = run_file
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    release_selected(directory, kernel, &Select::File(file_name), wait)
}

/// Waits until each run of `signaled` has no run file or no live `wb`, or
/// until `wait` is over.
fn wait_for_runs(
    kernel: &mut impl Kernel,
    signaled: &BTreeMap<PathBuf, ProcessKey>,
    wait: Duration,
) {
    let mut open: Vec<(&PathBuf, &ProcessKey)> = signaled.iter().collect();
    let deadline = Instant::now().checked_add(wait);
    loop {
        open.retain(|(path, wb)| {
            path.exists() && ledger::still_exists(kernel, wb.pid, Some(wb.started))
        });
        if open.is_empty() {
            return;
        }
        let left = match deadline {
            Some(deadline) => deadline.saturating_duration_since(Instant::now()),
            None => WAIT_POLL,
        };
        if left.is_zero() {
            return;
        }
        thread::sleep(left.min(WAIT_POLL));
    }
}

/// Releases one run file that the second read found: a run whose `wb` still
/// runs is not released, and a run whose `wb` is gone is an orphan.
///
/// A process list that the kernel does not give leaves the run not released,
/// with the reason in `list_error`.
fn release_file(kernel: &mut impl Control, file: &RunFile) -> RunRelease {
    let wb = file.run.wb;
    if !ledger::still_exists(kernel, wb.pid, Some(wb.started)) {
        return release_orphan(kernel, file);
    }
    let mut still_stopped = BTreeSet::new();
    let mut list_error = None;
    match kernel.snapshot() {
        Ok(snapshot) => {
            let keys: BTreeSet<ProcessKey> = file.stops.iter().map(|stop| stop.key).collect();
            for key in &keys {
                if ledger::still_exists(kernel, key.pid, Some(key.started))
                    && snapshot.get(key.pid).is_some_and(|row| row.stopped)
                {
                    still_stopped.insert(key.pid);
                }
            }
        }
        Err(error) => list_error = Some(error.to_string()),
    }
    RunRelease {
        name: file.run.name.clone(),
        wb_pid: wb.pid,
        path: file.path.clone(),
        owner: Owner::User,
        outcome: Outcome::NotReleased,
        resumed: Vec::new(),
        still_stopped: still_stopped.into_iter().collect(),
        delete_error: None,
        list_error,
        run_started_micros: file.run.run_started_micros,
    }
}

impl Release {
    /// Puts the runs in the order of their start, and then of the pid of
    /// `wb`.
    fn sort(&mut self) {
        self.runs
            .sort_by_key(|run| (run.run_started_micros, run.wb_pid));
    }
}

/// Resumes each recorded process of a run whose `wb` is gone, and deletes
/// the run file when no process stays stopped.
///
/// The function sends `SIGCONT` only to a pid that has the recorded start
/// time and that is stopped. A refused signal is not an error: the process
/// shows as still stopped.
///
/// A process list that the kernel does not give is not an error either. If
/// the list before the signals fails, the function sends no signal. If the
/// list after the signals fails, it reports each accepted signal as a resume.
/// In both cases it keeps the run file and gives the reason in `list_error`.
fn release_orphan(kernel: &mut impl Control, file: &RunFile) -> RunRelease {
    let keys: BTreeSet<ProcessKey> = file.stops.iter().map(|stop| stop.key).collect();
    let orphan = |resumed: Vec<u32>,
                  still_stopped: Vec<u32>,
                  delete_error: Option<String>,
                  list_error: Option<String>| RunRelease {
        name: file.run.name.clone(),
        wb_pid: file.run.wb.pid,
        path: file.path.clone(),
        owner: Owner::User,
        outcome: Outcome::Orphaned,
        resumed,
        still_stopped,
        delete_error,
        list_error,
        run_started_micros: file.run.run_started_micros,
    };
    let before = match kernel.snapshot() {
        Ok(before) => before,
        Err(error) => return orphan(Vec::new(), Vec::new(), None, Some(error.to_string())),
    };
    let mut sent = BTreeSet::new();
    for key in &keys {
        if !ledger::still_exists(kernel, key.pid, Some(key.started)) {
            continue;
        }
        if !before.get(key.pid).is_some_and(|row| row.stopped) {
            continue;
        }
        if kernel.signal(key.pid, Signal::Continue).is_ok() {
            sent.insert(key.pid);
        }
    }
    let after = match kernel.snapshot() {
        Ok(after) => after,
        Err(error) => {
            return orphan(
                sent.into_iter().collect(),
                Vec::new(),
                None,
                Some(error.to_string()),
            )
        }
    };
    let mut still_stopped = BTreeSet::new();
    for key in &keys {
        if ledger::still_exists(kernel, key.pid, Some(key.started))
            && after.get(key.pid).is_some_and(|row| row.stopped)
        {
            still_stopped.insert(key.pid);
        }
    }
    let resumed = sent.difference(&still_stopped).copied().collect();
    let mut delete_error = None;
    if still_stopped.is_empty() {
        match fs::remove_file(&file.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                delete_error = Some(error.to_string());
            }
            _ => {}
        }
    }
    orphan(
        resumed,
        still_stopped.into_iter().collect(),
        delete_error,
        None,
    )
}

/// Releases each run whose `wb` is gone. It never sends a signal to a live
/// `wb`, and it leaves out each unreadable file.
///
/// A process list that the kernel does not give is not an error. The run
/// carries the reason, and the release goes on with the next run.
///
/// # Errors
///
/// Returns the error of the file system when the state directory cannot be
/// listed.
pub fn release_orphans(state_dir: &Path, kernel: &mut impl Control) -> io::Result<Release> {
    let mut report = Release::default();
    for result in ledger::read_runs(state_dir)? {
        let Ok(file) = result else { continue };
        let wb = file.run.wb;
        if !ledger::still_exists(kernel, wb.pid, Some(wb.started)) {
            report.runs.push(release_orphan(kernel, &file));
        }
    }
    report.sort();
    Ok(report)
}

/// Gives the pid of the first live `wb` that runs a limit of `name`, other
/// than `me`. [`claim`] is the one caller, because it needs a [`Ledger`], and
/// a ledger exists only after its run file does.
///
/// # Errors
///
/// Returns the error of the file system when the state directory cannot be
/// listed.
fn live_run_of(
    state_dir: &Path,
    kernel: &mut impl Kernel,
    name: &str,
    me: ProcessKey,
) -> io::Result<Option<u32>> {
    for result in ledger::read_runs(state_dir)? {
        let Ok(file) = result else { continue };
        let wb = file.run.wb;
        if file.run.name == name
            && wb != me
            && ledger::still_exists(kernel, wb.pid, Some(wb.started))
        {
            return Ok(Some(wb.pid));
        }
    }
    Ok(None)
}

/// Why a new limit run does not start.
#[derive(Debug)]
pub enum Refusal {
    /// Another live `wb` limits the name. The value is the pid of that `wb`.
    SecondRun(u32),
    /// The run files cannot be read.
    Unreadable(io::Error),
}

/// A refusal of a new limit run, after the delete of its run file.
#[derive(Debug)]
pub struct Refused {
    /// Why the run does not start.
    pub reason: Refusal,
    /// The error of the delete of the run file, when the delete failed.
    pub delete_error: Option<io::Error>,
}

/// Makes sure that no other live `wb` limits the name of `ledger`.
///
/// The check needs the run file of `ledger`, thus it comes after the create.
/// Of two runs of one name that start at the same moment, the run that checks
/// last sees the file of the other. Thus at least one refuses, both can
/// refuse, and never both run. On a refusal, the function deletes the run
/// file of `ledger`.
///
/// # Errors
///
/// Returns [`Refusal::SecondRun`] when another live `wb` limits the name, and
/// [`Refusal::Unreadable`] when the state directory cannot be listed. Each
/// [`Refused`] says if the delete of the run file failed.
pub fn claim(
    state_dir: &Path,
    kernel: &mut impl Kernel,
    ledger: &mut Ledger,
) -> Result<(), Refused> {
    let run = ledger.run();
    let reason = match live_run_of(state_dir, kernel, &run.name, run.wb) {
        Ok(None) => return Ok(()),
        Ok(Some(pid)) => Refusal::SecondRun(pid),
        Err(error) => Refusal::Unreadable(error),
    };
    Err(Refused {
        reason,
        delete_error: ledger.finish().err(),
    })
}

/// Gives the command that a person pastes to release the runs of `name`.
/// Only root can release a run of root, thus that command starts with `sudo`.
#[must_use]
pub fn release_command(name: &str, owner: Owner) -> String {
    let plain = !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '/'));
    let word = if plain {
        name.to_string()
    } else {
        shellquote::shell_quote(name)
    };
    // A word that starts with `-` is an option for the parser of the
    // command line, thus `--` ends the options first.
    let command = if name.starts_with('-') {
        format!("{RELEASE_FLAG} -- {word}")
    } else {
        format!("{RELEASE_FLAG} {word}")
    };
    match owner {
        Owner::User => command,
        Owner::Root => format!("{SUDO} {command}"),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        claim, live_run_of, release, release_command, release_dirs, release_orphans,
        release_run_file, Outcome, Refusal, Refused, RELEASE_WAIT,
    };
    use crate::ledger::{Ledger, Owner, RunRecord};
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
        /// The number of calls of `snapshot` so far, failed calls included.
        snapshot_calls: usize,
        /// The 0-based indexes of the calls of `snapshot` that fail.
        failing_snapshots: HashSet<usize>,
    }

    impl Kernel for FakeKernel {
        fn snapshot(&mut self) -> std::io::Result<Snapshot> {
            let call = self.snapshot_calls;
            self.snapshot_calls += 1;
            if self.failing_snapshots.contains(&call) {
                return Err(std::io::Error::other("no process list"));
            }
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

        fn signature(&mut self, _pid: u32) -> crate::rules::Signature {
            crate::rules::Signature::NotPlatform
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

    /// Makes a run file for `wb_pid` that limits `name`. Gives its ledger.
    fn create_ledger(state: &Path, name: &str, wb_pid: u32) -> Ledger {
        let record = RunRecord {
            wb: key(wb_pid, WB_STARTED),
            name: name.to_string(),
            limit: Cores::new(1.0).expect("one core is a limit"),
            run_started_micros: RUN_STARTED,
        };
        Ledger::create(state, record).expect("create")
    }

    /// Makes a run file for `wb_pid` that limits `name`, with the stop line
    /// of each key in `stops`. Gives the path of the file.
    fn create_run(state: &Path, name: &str, wb_pid: u32, stops: &[ProcessKey]) -> PathBuf {
        let mut ledger = create_ledger(state, name, wb_pid);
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

    /// Makes `wb` alive in `kernel`. On `SIGTERM` it does `reaction`, with
    /// the run file `path`, and it resumes the pids in `resumed`.
    fn live_wb(kernel: &mut FakeKernel, reaction: OnTerm, path: &Path, resumed: &[u32]) {
        kernel.tasks.insert(WB_PID, WB_STARTED);
        kernel
            .on_term
            .insert(WB_PID, (reaction, path.to_path_buf(), resumed.to_vec()));
    }

    #[test]
    fn a_live_run_gets_the_term_signal_and_ends_by_itself() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        live_wb(&mut kernel, OnTerm::Release, &path, &[4250]);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(WB_PID, Signal::Terminate)]);
        assert!(!path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::Stopped);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 stopped, and it resumed its processes"
        );
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn a_live_run_that_ignores_the_term_signal_is_not_released() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        live_wb(&mut kernel, OnTerm::Ignore, &path, &[]);

        let report = release(directory.path(), &mut kernel, None, Duration::ZERO).expect("release");

        assert_eq!(kernel.log, vec![(WB_PID, Signal::Terminate)]);
        assert!(path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::NotReleased);
        assert_eq!(report.runs()[0].still_stopped, vec![4250]);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 still runs after SIGTERM: NOT RELEASED\n  pid 4250 (node): still \
             stopped"
        );
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn a_live_run_that_ignores_the_term_signal_with_no_stopped_process_is_clean() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, false)]);
        live_wb(&mut kernel, OnTerm::Ignore, &path, &[]);

        let report = release(directory.path(), &mut kernel, None, Duration::ZERO).expect("release");

        assert_eq!(kernel.log, vec![(WB_PID, Signal::Terminate)]);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 still runs after SIGTERM: NOT RELEASED"
        );
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn the_wait_lasts_until_its_deadline_when_the_run_stays() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[]);
        let mut kernel = FakeKernel::default();
        live_wb(&mut kernel, OnTerm::Ignore, &path, &[]);
        let wait = Duration::from_millis(80);

        let start = std::time::Instant::now();
        release(directory.path(), &mut kernel, None, wait).expect("release");

        assert!(start.elapsed() >= wait, "{:?}", start.elapsed());
    }

    #[test]
    fn a_live_run_that_exits_and_keeps_its_file_is_released_as_an_orphan() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        live_wb(&mut kernel, OnTerm::ExitKeepingFile, &path, &[]);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(
            kernel.log,
            vec![(WB_PID, Signal::Terminate), (4250, Signal::Continue)]
        );
        assert!(!path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::Orphaned);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 is gone: ORPHANED\n  resumed pid 4250 (node)"
        );
    }

    #[test]
    fn a_name_limits_the_release_to_the_runs_of_that_name() {
        let directory = TempDir::new().expect("temp dir");
        let node = create_run(directory.path(), "node", 5001, &[key(4250, 10)]);
        let other = create_run(directory.path(), "other", 5002, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20)]);
        kernel.rows.extend([(4250, true), (4260, true)]);

        let report =
            release(directory.path(), &mut kernel, Some("node"), RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!node.exists());
        assert!(other.exists());
        assert_eq!(
            report.to_string(),
            "node: wb pid 5001 is gone: ORPHANED\n  resumed pid 4250 (node)"
        );
    }

    #[test]
    fn one_run_file_releases_only_its_own_run() {
        let directory = TempDir::new().expect("temp dir");
        let mine = create_run(directory.path(), "node", 5001, &[key(4250, 10)]);
        let other = create_run(directory.path(), "other", 5002, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20)]);
        kernel.rows.extend([(4250, true), (4260, true)]);

        let report = release_run_file(&mine, &mut kernel, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!mine.exists());
        assert!(other.exists());
        assert_eq!(report.runs().len(), 1);
        assert_eq!(report.runs()[0].outcome, Outcome::Orphaned);
        assert_eq!(report.runs()[0].wb_pid, 5001);
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn one_run_file_of_a_live_wb_gets_the_term_signal() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        live_wb(&mut kernel, OnTerm::Release, &path, &[4250]);

        let report = release_run_file(&path, &mut kernel, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(WB_PID, Signal::Terminate)]);
        assert!(!path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::Stopped);
    }

    #[test]
    fn a_missing_run_file_gives_an_empty_report_and_no_signal() {
        let directory = TempDir::new().expect("temp dir");
        let other = create_run(directory.path(), "other", 5002, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4260, 20)]);
        kernel.rows.extend([(4260, true)]);

        let report = release_run_file(
            &directory.path().join("0-0.jsonl"),
            &mut kernel,
            RELEASE_WAIT,
        )
        .expect("release");

        assert!(report.is_empty());
        assert!(kernel.log.is_empty());
        assert!(other.exists());
    }

    #[test]
    fn an_unreadable_other_file_is_not_reported_and_an_unreadable_selected_file_is() {
        let directory = TempDir::new().expect("temp dir");
        let broken = directory.path().join("1-1.jsonl");
        std::fs::write(&broken, "not a run line\n").expect("write the broken file");
        let mine = create_run(directory.path(), NAME, WB_PID, &[]);

        let report =
            release_run_file(&mine, &mut FakeKernel::default(), RELEASE_WAIT).expect("release");
        assert!(report.unreadable.is_empty());
        assert_eq!(report.runs().len(), 1);
        assert!(broken.exists());

        let report =
            release_run_file(&broken, &mut FakeKernel::default(), RELEASE_WAIT).expect("release");
        assert!(broken.exists());
        assert!(report.runs().is_empty());
        assert_eq!(report.unreadable.len(), 1);
        assert_eq!(report.unreadable[0].path, broken);
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn an_unreadable_file_is_listed_and_kept_also_with_a_name() {
        let directory = TempDir::new().expect("temp dir");
        let broken = directory.path().join("1-1.jsonl");
        std::fs::write(&broken, "not a run line\n").expect("write the broken file");

        let report = release(
            directory.path(),
            &mut FakeKernel::default(),
            Some("node"),
            RELEASE_WAIT,
        )
        .expect("release");

        assert!(broken.exists());
        assert_eq!(
            report.to_string(),
            format!(
                "cannot read the run file {}: the first line is not a valid run line",
                broken.display()
            )
        );
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn a_missing_or_empty_state_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let missing = directory.path().join("missing");
        for state in [missing.as_path(), directory.path()] {
            let all =
                release(state, &mut FakeKernel::default(), None, RELEASE_WAIT).expect("release");
            let named = release(
                state,
                &mut FakeKernel::default(),
                Some("node"),
                RELEASE_WAIT,
            )
            .expect("release");

            assert_eq!(all.to_string(), "wb limits nothing.");
            assert_eq!(named.to_string(), "wb limits nothing named node.");
            assert_eq!(all.exit_code(), 0);
            assert!(all.is_empty());
        }
    }

    #[test]
    fn release_orphans_leaves_a_live_run_alone() {
        let directory = TempDir::new().expect("temp dir");
        let live = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let orphan = create_run(directory.path(), NAME, 5001, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20)]);
        kernel.rows.extend([(4250, true), (4260, true)]);
        live_wb(&mut kernel, OnTerm::Release, &live, &[4250]);
        std::fs::write(directory.path().join("1-1.jsonl"), "not a run line\n").expect("write");

        let report = release_orphans(directory.path(), &mut kernel).expect("release");

        assert_eq!(kernel.log, vec![(4260, Signal::Continue)]);
        assert!(live.exists());
        assert!(!orphan.exists());
        assert_eq!(
            report.to_string(),
            "node: wb pid 5001 is gone: ORPHANED\n  resumed pid 4260 (node)"
        );
        assert_eq!(report.exit_code(), 0);
    }

    /// Makes two orphaned runs, 5001 and 5002, each with one stopped process.
    /// Gives the kernel and the two run file paths.
    fn two_orphans(state: &Path) -> (FakeKernel, PathBuf, PathBuf) {
        let first = create_run(state, NAME, 5001, &[key(4250, 10)]);
        let second = create_run(state, NAME, 5002, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20)]);
        kernel.rows.extend([(4250, true), (4260, true)]);
        // Calls 0 and 1 are the lists of 5001. Call 2 is the first of 5002.
        kernel.failing_snapshots.insert(2);
        (kernel, first, second)
    }

    #[test]
    fn a_failed_process_list_keeps_the_runs_released_so_far() {
        let directory = TempDir::new().expect("temp dir");
        let (mut kernel, first, second) = two_orphans(directory.path());

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!first.exists());
        assert!(second.exists());
        assert_eq!(report.runs().len(), 2);
        assert_eq!(report.exit_code(), 1);
        assert_eq!(
            report.to_string(),
            format!(
                "node: wb pid 5001 is gone: ORPHANED\n  resumed pid 4250 (node)\nnode: wb pid \
                 5002 is gone: ORPHANED\n  cannot read the process list, thus wb keeps the run \
                 file {}: no process list",
                second.display()
            )
        );
    }

    #[test]
    fn a_failed_process_list_after_the_signals_still_names_the_resumed_process() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        kernel.failing_snapshots.insert(1);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::Orphaned);
        assert_eq!(report.runs()[0].resumed, vec![4250]);
        assert_eq!(report.exit_code(), 1);
        assert_eq!(
            report.to_string(),
            format!(
                "node: wb pid 4242 is gone: ORPHANED\n  resumed pid 4250 (node)\n  cannot read \
                 the process list, thus wb keeps the run file {}: no process list",
                path.display()
            )
        );
    }

    #[test]
    fn a_failed_process_list_of_a_live_run_is_not_released() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        live_wb(&mut kernel, OnTerm::Ignore, &path, &[]);
        kernel.failing_snapshots.insert(0);

        let report = release(directory.path(), &mut kernel, None, Duration::ZERO).expect("release");

        assert_eq!(report.runs()[0].outcome, Outcome::NotReleased);
        assert_eq!(report.exit_code(), 1);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 still runs after SIGTERM: NOT RELEASED\n  cannot read the process \
             list: no process list"
        );
    }

    #[test]
    fn release_orphans_keeps_the_report_when_a_process_list_fails() {
        let directory = TempDir::new().expect("temp dir");
        let (mut kernel, first, second) = two_orphans(directory.path());

        let report = release_orphans(directory.path(), &mut kernel).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!first.exists());
        assert!(second.exists());
        assert_eq!(report.runs().len(), 2);
        assert_eq!(report.exit_code(), 1);
        assert_eq!(
            report.to_string(),
            format!(
                "node: wb pid 5001 is gone: ORPHANED\n  resumed pid 4250 (node)\nnode: wb pid \
                 5002 is gone: ORPHANED\n  cannot read the process list, thus wb keeps the run \
                 file {}: no process list",
                second.display()
            )
        );
    }

    #[test]
    fn live_run_of_finds_another_live_run_of_the_name() {
        let directory = TempDir::new().expect("temp dir");
        create_run(directory.path(), NAME, WB_PID, &[]);
        create_run(directory.path(), NAME, 5001, &[]);
        create_run(directory.path(), NAME, 5002, &[]);
        create_run(directory.path(), "other", 5003, &[]);
        let mut kernel = FakeKernel::default();
        // The run of 5001 is orphaned, because its `wb` has no task.
        kernel
            .tasks
            .extend([(WB_PID, WB_STARTED), (5002, WB_STARTED), (5003, WB_STARTED)]);

        let other_live = live_run_of(directory.path(), &mut kernel, NAME, key(WB_PID, WB_STARTED));
        let me_only = live_run_of(directory.path(), &mut kernel, NAME, key(5002, WB_STARTED));
        let nobody = live_run_of(directory.path(), &mut kernel, "none", key(1, 1));

        assert_eq!(other_live.expect("read"), Some(5002));
        assert_eq!(me_only.expect("read"), Some(WB_PID));
        assert_eq!(nobody.expect("read"), None);
    }

    #[test]
    fn live_run_of_ignores_me_an_orphan_and_a_run_of_another_name() {
        let directory = TempDir::new().expect("temp dir");
        create_run(directory.path(), NAME, WB_PID, &[]);
        create_run(directory.path(), NAME, 5001, &[]);
        create_run(directory.path(), "other", 5003, &[]);
        std::fs::write(directory.path().join("1-1.jsonl"), "not a run line\n").expect("write");
        let mut kernel = FakeKernel::default();
        kernel
            .tasks
            .extend([(WB_PID, WB_STARTED), (5003, WB_STARTED)]);

        let result = live_run_of(directory.path(), &mut kernel, NAME, key(WB_PID, WB_STARTED));

        assert_eq!(result.expect("read"), None);
    }

    #[test]
    fn a_wb_pid_with_another_start_time_gets_no_term_signal_and_its_run_is_an_orphan() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        // The pid of wb is another process now. It has another start time.
        kernel.tasks.insert(WB_PID, WB_STARTED + 1);
        kernel.tasks.insert(4250, 10);
        kernel.rows.extend([(4250, true)]);

        let report = release(directory.path(), &mut kernel, None, RELEASE_WAIT).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!path.exists());
        assert_eq!(report.runs()[0].outcome, Outcome::Orphaned);
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 is gone: ORPHANED\n  resumed pid 4250 (node)"
        );
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn release_orphans_releases_a_run_whose_wb_pid_has_another_start_time() {
        let directory = TempDir::new().expect("temp dir");
        let path = create_run(directory.path(), NAME, WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        // The pid of wb is another process now. It has another start time.
        kernel.tasks.insert(WB_PID, WB_STARTED + 1);
        kernel.tasks.insert(4250, 10);
        kernel.rows.extend([(4250, true)]);

        let report = release_orphans(directory.path(), &mut kernel).expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!path.exists());
        assert_eq!(
            report.to_string(),
            "node: wb pid 4242 is gone: ORPHANED\n  resumed pid 4250 (node)"
        );
    }

    #[test]
    fn live_run_of_ignores_a_run_whose_wb_pid_has_another_start_time() {
        let directory = TempDir::new().expect("temp dir");
        create_run(directory.path(), NAME, WB_PID, &[]);
        let mut kernel = FakeKernel::default();
        // The pid of wb is another process now. It has another start time.
        kernel.tasks.insert(WB_PID, WB_STARTED + 1);

        let result = live_run_of(directory.path(), &mut kernel, NAME, key(5001, WB_STARTED));

        assert_eq!(result.expect("read"), None);
    }

    #[test]
    fn claim_refuses_when_another_live_wb_limits_the_name_and_deletes_its_own_run_file() {
        let directory = TempDir::new().expect("temp dir");
        let other = create_run(directory.path(), NAME, WB_PID, &[]);
        let mut mine = create_ledger(directory.path(), NAME, 5001);
        let mut kernel = FakeKernel::default();
        kernel.tasks.insert(WB_PID, WB_STARTED);
        kernel.tasks.insert(5001, WB_STARTED);

        let result = claim(directory.path(), &mut kernel, &mut mine);

        assert!(
            matches!(
                result,
                Err(Refused {
                    reason: Refusal::SecondRun(WB_PID),
                    delete_error: None
                })
            ),
            "got {result:?}"
        );
        assert!(!mine.path().exists());
        assert!(other.exists());
    }

    #[test]
    fn claim_lets_a_run_start_when_no_other_live_wb_limits_the_name() {
        let directory = TempDir::new().expect("temp dir");
        create_run(directory.path(), NAME, WB_PID, &[]);
        create_run(directory.path(), "other", 5003, &[]);
        let mut mine = create_ledger(directory.path(), NAME, 5001);
        let mut kernel = FakeKernel::default();
        // The run of `WB_PID` is orphaned, because its `wb` has no task.
        kernel.tasks.insert(5001, WB_STARTED);
        kernel.tasks.insert(5003, WB_STARTED);

        let result = claim(directory.path(), &mut kernel, &mut mine);

        assert!(result.is_ok(), "got {result:?}");
        assert!(mine.path().exists());
    }

    #[cfg(unix)]
    #[test]
    fn claim_deletes_its_run_file_when_the_run_files_cannot_be_read() {
        use std::os::unix::fs::PermissionsExt;

        let directory = TempDir::new().expect("temp dir");
        let mut mine = create_ledger(directory.path(), NAME, 5001);
        let mut kernel = FakeKernel::default();
        kernel.tasks.insert(5001, WB_STARTED);
        // Write and search, but no read: the listing fails, the delete works.
        std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o300))
            .expect("chmod");
        let listable = std::fs::read_dir(directory.path()).is_ok();
        let result = if listable {
            None
        } else {
            Some(claim(directory.path(), &mut kernel, &mut mine))
        };
        std::fs::set_permissions(directory.path(), std::fs::Permissions::from_mode(0o700))
            .expect("chmod back");
        let Some(result) = result else {
            eprintln!("skipped: the directory is readable at mode 0300 (running as root)");
            return;
        };

        assert!(
            matches!(
                result,
                Err(Refused {
                    reason: Refusal::Unreadable(_),
                    delete_error: None
                })
            ),
            "got {result:?}"
        );
        assert!(!mine.path().exists());
    }

    #[test]
    fn release_command_quotes_the_name_for_a_shell() {
        assert_eq!(release_command("node", Owner::User), "wb --release node");
        assert_eq!(
            release_command("2.1.332", Owner::User),
            "wb --release 2.1.332"
        );
        assert_eq!(
            release_command("my app", Owner::User),
            "wb --release 'my app'"
        );
        assert_eq!(
            release_command("it's", Owner::User),
            "wb --release 'it'\\''s'"
        );
        assert_eq!(release_command("-x", Owner::User), "wb --release -- -x");
        assert_eq!(
            release_command("-x y", Owner::User),
            "wb --release -- '-x y'"
        );
        assert_eq!(release_command("", Owner::User), "wb --release ''");
    }

    #[test]
    fn release_command_of_root_starts_with_sudo_and_quotes_like_the_user_command() {
        for name in ["node", "2.1.332", "my app", "it's", "-x", "-x y", ""] {
            assert_eq!(
                release_command(name, Owner::Root),
                format!("sudo {}", release_command(name, Owner::User)),
                "{name:?}"
            );
        }
        assert_eq!(
            release_command("node", Owner::Root),
            "sudo wb --release node"
        );
        assert_eq!(
            release_command("my app", Owner::Root),
            "sudo wb --release 'my app'"
        );
    }

    #[test]
    fn the_owner_of_a_user_id_is_root_for_zero_and_a_user_for_each_other() {
        assert_eq!(Owner::from_effective_uid(0), Owner::Root);
        assert_eq!(Owner::from_effective_uid(501), Owner::User);
    }

    /// The line that a release as a user gives for a run of root.
    fn needs_root_line(name: &str, pid: u32) -> String {
        format!(
            "{name}: root wb pid {pid}: NOT RELEASED, because only root can release it. To \
             release it: sudo wb --release {name}"
        )
    }

    #[test]
    fn a_release_as_a_user_sends_no_signal_for_a_root_run_and_keeps_its_file() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let orphan = create_run(system.path(), "node", 5001, &[key(4250, 10)]);
        let live = create_run(system.path(), "other", 5002, &[key(4260, 20)]);
        let mine = create_run(user.path(), "mine", 5003, &[key(4270, 30)]);
        let mut kernel = FakeKernel::default();
        kernel
            .tasks
            .extend([(4250, 10), (4260, 20), (4270, 30), (5002, WB_STARTED)]);
        kernel
            .rows
            .extend([(4250, true), (4260, true), (4270, true)]);
        kernel
            .on_term
            .insert(5002, (OnTerm::Release, live.clone(), vec![4260]));

        let report = release_dirs(
            user.path(),
            system.path(),
            Owner::User,
            &mut kernel,
            None,
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(kernel.log, vec![(4270, Signal::Continue)]);
        assert!(orphan.exists());
        assert!(live.exists());
        assert!(!mine.exists());
        assert_eq!(
            report.to_string(),
            format!(
                "{}\n{}\nmine: wb pid 5003 is gone: ORPHANED\n  resumed pid 4270 (mine)",
                needs_root_line("node", 5001),
                needs_root_line("other", 5002)
            )
        );
        assert_eq!(report.exit_code(), 1);
        assert!(report
            .runs()
            .iter()
            .any(|run| run.outcome == Outcome::NeedsRoot && run.owner == Owner::Root));
    }

    #[test]
    fn a_release_as_a_user_with_a_name_reports_only_the_root_runs_of_that_name() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        create_run(system.path(), "node", 5001, &[key(4250, 10)]);
        create_run(system.path(), "other", 5002, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20)]);
        kernel.rows.extend([(4250, true), (4260, true)]);

        let named = release_dirs(
            user.path(),
            system.path(),
            Owner::User,
            &mut kernel,
            Some("node"),
            RELEASE_WAIT,
        )
        .expect("release");
        let none = release_dirs(
            user.path(),
            system.path(),
            Owner::User,
            &mut kernel,
            Some("absent"),
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(named.to_string(), needs_root_line("node", 5001));
        assert_eq!(named.exit_code(), 1);
        assert_eq!(none.to_string(), "wb limits nothing named absent.");
        assert_eq!(none.exit_code(), 0);
        assert!(kernel.log.is_empty());
    }

    #[test]
    fn a_release_as_a_user_lists_an_unreadable_file_of_the_system_directory() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let broken = system.path().join("1-1.jsonl");
        std::fs::write(&broken, "not a run line\n").expect("write");
        let mut kernel = FakeKernel::default();

        for name in [None, Some("node")] {
            let report = release_dirs(
                user.path(),
                system.path(),
                Owner::User,
                &mut kernel,
                name,
                RELEASE_WAIT,
            )
            .expect("release");
            assert_eq!(
                report.to_string(),
                format!(
                    "cannot read the run file {}: the first line is not a valid run line",
                    broken.display()
                )
            );
            assert_eq!(report.exit_code(), 1);
        }
        assert!(broken.exists());
    }

    /// The line that a release as root gives for a run of the user directory.
    fn needs_user_line(name: &str, pid: u32) -> String {
        format!(
            "{name}: wb pid {pid}: NOT RELEASED, because only its user can release it. To \
             release it: wb --release {name}"
        )
    }

    #[test]
    fn a_release_as_root_releases_only_the_system_directory_and_keeps_each_user_run() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let root_run = create_run(system.path(), "node", 5001, &[key(4250, 10)]);
        let orphan = create_run(user.path(), "mine", 5002, &[key(4260, 20)]);
        // A forged run file: its wb pid names a live process with the exact
        // start time, for example a system daemon.
        let forged = create_run(user.path(), "forged", WB_PID, &[key(4270, 30)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20), (4270, 30)]);
        kernel
            .rows
            .extend([(4250, true), (4260, true), (4270, true)]);
        live_wb(&mut kernel, OnTerm::Release, &forged, &[4270]);

        let report = release_dirs(
            user.path(),
            system.path(),
            Owner::Root,
            &mut kernel,
            None,
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(kernel.log, vec![(4250, Signal::Continue)]);
        assert!(!root_run.exists());
        assert!(orphan.exists());
        assert!(forged.exists());
        assert_eq!(
            report.to_string(),
            format!(
                "{}\nnode: root wb pid 5001 is gone: ORPHANED\n  resumed pid 4250 (node)\n{}",
                needs_user_line("forged", WB_PID),
                needs_user_line("mine", 5002)
            )
        );
        assert_eq!(report.exit_code(), 1);
    }

    #[test]
    fn a_release_as_root_with_a_name_reports_only_the_user_runs_of_that_name() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let mine = create_run(user.path(), "mine", 5001, &[key(4250, 10)]);
        let other = create_run(user.path(), "other", WB_PID, &[key(4260, 20)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10), (4260, 20)]);
        kernel.rows.extend([(4250, true), (4260, true)]);
        live_wb(&mut kernel, OnTerm::Release, &other, &[4260]);

        let named = release_dirs(
            user.path(),
            system.path(),
            Owner::Root,
            &mut kernel,
            Some("mine"),
            RELEASE_WAIT,
        )
        .expect("release");
        let none = release_dirs(
            user.path(),
            system.path(),
            Owner::Root,
            &mut kernel,
            Some("absent"),
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(named.to_string(), needs_user_line("mine", 5001));
        assert_eq!(named.exit_code(), 1);
        assert_eq!(none.to_string(), "wb limits nothing named absent.");
        assert_eq!(none.exit_code(), 0);
        assert!(kernel.log.is_empty());
        assert!(mine.exists());
        assert!(other.exists());
    }

    #[test]
    fn a_release_as_root_lists_an_unreadable_file_of_the_user_directory() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let broken = user.path().join("1-1.jsonl");
        std::fs::write(&broken, "not a run line\n").expect("write");
        let mut kernel = FakeKernel::default();

        for name in [None, Some("node")] {
            let report = release_dirs(
                user.path(),
                system.path(),
                Owner::Root,
                &mut kernel,
                name,
                RELEASE_WAIT,
            )
            .expect("release");
            assert_eq!(
                report.to_string(),
                format!(
                    "cannot read the run file {}: the first line is not a valid run line",
                    broken.display()
                )
            );
            assert_eq!(report.exit_code(), 1);
        }
        assert!(broken.exists());
    }

    #[test]
    fn a_release_as_root_reads_one_directory_once_when_both_paths_are_equal() {
        let directory = TempDir::new().expect("temp dir");
        create_run(directory.path(), "node", 5001, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);

        let report = release_dirs(
            directory.path(),
            directory.path(),
            Owner::Root,
            &mut kernel,
            None,
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(
            report.to_string(),
            "node: root wb pid 5001 is gone: ORPHANED\n  resumed pid 4250 (node)"
        );
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn a_release_as_root_names_root_wb_for_a_live_run_of_the_system_directory() {
        let user = TempDir::new().expect("temp dir");
        let system = TempDir::new().expect("temp dir");
        let path = create_run(system.path(), "node", WB_PID, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);
        live_wb(&mut kernel, OnTerm::Release, &path, &[4250]);

        let report = release_dirs(
            user.path(),
            system.path(),
            Owner::Root,
            &mut kernel,
            None,
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(
            report.to_string(),
            "node: root wb pid 4242 stopped, and it resumed its processes"
        );
    }

    #[test]
    fn a_release_reads_one_directory_once_when_both_paths_are_equal() {
        let directory = TempDir::new().expect("temp dir");
        create_run(directory.path(), "node", 5001, &[key(4250, 10)]);
        let mut kernel = FakeKernel::default();
        kernel.tasks.extend([(4250, 10)]);
        kernel.rows.extend([(4250, true)]);

        let report = release_dirs(
            directory.path(),
            directory.path(),
            Owner::User,
            &mut kernel,
            None,
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(
            report.to_string(),
            "node: wb pid 5001 is gone: ORPHANED\n  resumed pid 4250 (node)"
        );
    }

    #[test]
    fn a_release_with_no_run_in_either_directory_limits_nothing() {
        let directory = TempDir::new().expect("temp dir");
        let report = release_dirs(
            &directory.path().join("user"),
            &directory.path().join("system"),
            Owner::User,
            &mut FakeKernel::default(),
            None,
            RELEASE_WAIT,
        )
        .expect("release");

        assert_eq!(report.to_string(), "wb limits nothing.");
        assert_eq!(report.exit_code(), 0);
    }

    #[test]
    fn a_directory_that_cannot_be_listed_is_an_error_that_names_the_directory() {
        let directory = TempDir::new().expect("temp dir");
        let not_a_directory = directory.path().join("file");
        std::fs::write(&not_a_directory, "x").expect("write");

        for owner in [Owner::User, Owner::Root] {
            let error = release_dirs(
                directory.path(),
                &not_a_directory,
                owner,
                &mut FakeKernel::default(),
                None,
                RELEASE_WAIT,
            )
            .expect_err("a file is not a directory");
            assert_eq!(
                error.to_string(),
                format!(
                    "cannot read the run files in {}: {}",
                    not_a_directory.display(),
                    std::fs::read_dir(&not_a_directory).expect_err("an error")
                )
            );
        }
    }
}
