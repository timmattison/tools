//! The guardian: a copy of `wb` that releases a run file when `wb` ends.
//!
//! A `SIGKILL` of `wb` runs none of its exit code, and the processes that
//! `wb` stopped stay stopped. `wb` thus starts a copy of itself with
//! `--guardian <RUN_FILE>`, in its own process group, with a pipe on its
//! standard input. `wb` keeps the write end of the pipe and never writes to
//! it.
//!
//! When `wb` ends in any way, the kernel closes each descriptor of `wb`, and
//! the write end of the pipe with them. The guardian then reads end of file.
//! No other process holds the write end, thus end of file means that `wb`
//! ended. The guardian then releases its run file with the code of
//! `wb --release` ([`release_run_file`]), and it exits.
//!
//! The guardian ignores the signals that end or stop `wb` ([`IGNORED_SIGNALS`]),
//! because it must outlive `wb`. `SIGKILL` and each signal that it does not
//! ignore end it. If `wb` and the guardian both end before one of them
//! resumes the processes, the processes of `wb` stay stopped, and the run
//! file stays. Two orders of events do this. The guardian ends first, and a
//! `SIGKILL`, a crash, or an abort ends `wb` before `wb` starts a new
//! guardian. Or `wb` ends first, and a `SIGKILL` ends the guardian before
//! [`release_run_file`] is complete. A kill by name, for example
//! `killall -9 wb`, can end both, because the guardian has the name of `wb`.
//! `wb --release` or the next limit run resumes them.
//!
//! `wb` checks its guardian each [`CHECK_PERIOD`] through a [`Watch`]. When
//! the guardian is gone, `wb` starts a new one and says so. When `wb` cannot
//! start it, or cannot check it, the run fails closed.

use std::ffi::c_int;
use std::fmt;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ExitCode, Stdio};
use std::time::{Duration, Instant};

use crate::ledger::Owner;
use crate::macos::{self, MacKernel};
use crate::release::{self, release_run_file};
use crate::startup;

/// The flag that starts the guardian. `wb` gives it to the copy that it
/// starts.
pub const GUARDIAN_FLAG: &str = "--guardian";

/// The guardian that a limit run holds.
///
/// The handle keeps the write end of the pipe on the standard input of the
/// guardian. `wb` never writes to it. A drop of the handle closes the pipe,
/// and the guardian then reads end of file. The kernel closes the pipe in the
/// same way when `wb` ends in any manner, a `SIGKILL` included.
///
/// The drop does not kill the guardian and does not wait for it. The
/// guardian must outlive `wb`, because its work starts when `wb` ends. The
/// guardian is not reaped, and `init` adopts it when `wb` exits.
#[derive(Debug)]
pub struct Guardian {
    /// The guardian process. The handle never waits for it, because the
    /// guardian must run after `wb` ends.
    child: Child,
    /// The write end of the pipe on the standard input of the guardian. The
    /// handle holds it only to keep the pipe open until the drop.
    _input: ChildStdin,
}

impl Guardian {
    /// Starts the guardian for `run_file`: a copy of this program with
    /// [`GUARDIAN_FLAG`] and the path of the run file.
    ///
    /// The guardian gets these settings:
    ///
    /// - It starts through `childenv::command`, thus it inherits no git
    ///   variable of a hook.
    /// - It has a process group of its own, thus the Ctrl-C and the Ctrl-Z of
    ///   the terminal reach `wb` and not the guardian.
    /// - Its standard input is a pipe, which is the signal of the end of `wb`.
    /// - Its standard output is null, because it prints nothing there.
    /// - Its standard error is the standard error of `wb`, thus its report
    ///   reaches the terminal of `wb`.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when the path of this program is
    /// unknown or the process cannot start.
    pub fn start(run_file: &Path) -> io::Result<Self> {
        let program = std::env::current_exe()?;
        let mut child = childenv::command(program)
            .arg(GUARDIAN_FLAG)
            .arg(run_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .process_group(0)
            .spawn()?;
        let Some(input) = child.stdin.take() else {
            return Err(io::Error::other(
                "the guardian has no pipe on its standard input",
            ));
        };
        Ok(Self {
            child,
            _input: input,
        })
    }

    /// Gives the process ID of the guardian.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Tells whether the guardian ended. The check also reaps the guardian,
    /// thus it leaves no zombie.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when the wait fails.
    pub fn is_gone(&mut self) -> io::Result<bool> {
        Ok(self.child.try_wait()?.is_some())
    }
}

/// The time between two checks of the guardian.
pub const CHECK_PERIOD: Duration = Duration::from_secs(1);

/// What a [`Watch`] needs to know about a guardian.
pub trait Ward {
    /// Gives the process ID of the guardian.
    fn pid(&self) -> u32;

    /// Tells whether the guardian ended.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when the check fails.
    fn is_gone(&mut self) -> io::Result<bool>;
}

impl Ward for Guardian {
    fn pid(&self) -> u32 {
        Guardian::pid(self)
    }

    fn is_gone(&mut self) -> io::Result<bool> {
        self.is_gone()
    }
}

/// A guardian that ended, and the new guardian that took its place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Restart {
    /// The process ID of the guardian that ended.
    pub gone: u32,
    /// The process ID of the new guardian.
    pub started: u32,
}

impl fmt::Display for Restart {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "the guardian pid {} is gone, thus wb started a new guardian, pid {}.",
            self.gone, self.started
        )
    }
}

/// Why a [`Watch`] cannot keep a guardian.
#[derive(Debug)]
pub enum GuardianFailure {
    /// The guardian ended, and a new guardian cannot start.
    Restart {
        /// The process ID of the guardian that ended.
        gone: u32,
        /// Why the new guardian cannot start.
        error: io::Error,
    },
    /// The check of the guardian failed.
    Check {
        /// The process ID of the guardian that wb cannot check.
        pid: u32,
        /// Why the check failed.
        error: io::Error,
    },
}

impl GuardianFailure {
    /// Gives the text of the end of a run of `name` that this failure
    /// ended. `unresumed` is the count of the processes that `wb` stopped
    /// and could not resume. `owner` is the owner of the run, which decides
    /// the command that the text names.
    ///
    /// With 0, the text says that `wb` resumed each process. Else it gives
    /// [`unresumed_message`](startup::unresumed_message), which names the
    /// command that resumes them. After a failed restart, no guardian runs
    /// to resume them.
    #[must_use]
    pub fn end_text(&self, name: &str, unresumed: usize, owner: Owner) -> String {
        let outcome = if unresumed == 0 {
            RESUMED_TEXT.to_owned()
        } else {
            startup::unresumed_message(name, unresumed, owner)
        };
        match self {
            Self::Restart { gone, error } => format!(
                "the guardian pid {gone} is gone, and wb cannot start a new guardian: {error}. \
                 {outcome} Start wb again when a new process can start."
            ),
            Self::Check { pid, error } => format!(
                "wb cannot check its guardian pid {pid}: {error}. {outcome} Start wb again."
            ),
        }
    }
}

/// The part of the failure text that says what `wb` did, when it resumed
/// each process that it stopped.
const RESUMED_TEXT: &str = "wb resumed each process that it stopped, because without the \
                            guardian a SIGKILL of wb leaves them stopped.";

/// The guardian of a run, and the time of the next check.
///
/// The watch asks the guardian each [`CHECK_PERIOD`]. When the guardian is
/// gone, the watch starts a new one. A failure to start it is a
/// [`GuardianFailure::Restart`]. The caller then fails closed: it resumes
/// the group and ends the run.
///
/// A check that fails is a [`GuardianFailure::Check`], and the watch starts
/// no new guardian. A new guardian makes `wb` drop the pipe of the old one.
/// An old guardian that still runs then reads end of file, and it releases
/// the run of a `wb` that is alive. A check that cannot tell is thus like a
/// guardian that cannot start: the run fails closed.
#[derive(Debug)]
pub struct Watch<G: Ward> {
    /// The guardian that the run holds.
    guardian: G,
    /// The time before which [`Watch::check`] does nothing.
    next_check: Instant,
}

impl<G: Ward> Watch<G> {
    /// Holds `guardian`. The first check is due at `now`.
    #[must_use]
    pub fn new(guardian: G, now: Instant) -> Self {
        Self {
            guardian,
            next_check: now,
        }
    }

    /// Checks the guardian when the time of the next check came, and gives
    /// the [`Restart`] when it replaced a guardian that was gone.
    ///
    /// Before the time of the next check, it does nothing. At the check, the
    /// next check is due one [`CHECK_PERIOD`] later. `start` runs at most
    /// one time, and only when the guardian is gone. On success the watch
    /// holds the new guardian. The old handle drops: its child is reaped, thus
    /// its closed pipe has no reader.
    ///
    /// # Errors
    ///
    /// Returns a [`GuardianFailure`] when the check fails or the new
    /// guardian cannot start.
    pub fn check(
        &mut self,
        now: Instant,
        start: impl FnOnce() -> io::Result<G>,
    ) -> Result<Option<Restart>, GuardianFailure> {
        if now < self.next_check {
            return Ok(None);
        }
        self.next_check = now.checked_add(CHECK_PERIOD).unwrap_or(now);
        let gone = self.guardian.pid();
        match self.guardian.is_gone() {
            Ok(false) => Ok(None),
            Ok(true) => match start() {
                Ok(guardian) => {
                    let started = guardian.pid();
                    self.guardian = guardian;
                    Ok(Some(Restart { gone, started }))
                }
                Err(error) => Err(GuardianFailure::Restart { gone, error }),
            },
            Err(error) => Err(GuardianFailure::Check { pid: gone, error }),
        }
    }
}

/// The signals that the guardian ignores.
///
/// `SIGINT`, `SIGTERM`, `SIGHUP`, `SIGQUIT`, and `SIGTSTP` end or suspend
/// `wb`, and the guardian must outlive each of them. `SIGTTOU` is extra: the
/// guardian is in a background process group, and a write to a terminal with
/// `tostop` set stops such a process. A stopped guardian never exits.
pub const IGNORED_SIGNALS: [c_int; 6] = [
    libc::SIGINT,
    libc::SIGTERM,
    libc::SIGHUP,
    libc::SIGQUIT,
    libc::SIGTSTP,
    libc::SIGTTOU,
];

/// Waits for the end of the input, and releases `run_file`.
///
/// The steps run in this order:
///
/// 1. Ignore [`IGNORED_SIGNALS`].
/// 2. Read standard input until end of file or a read error. Both go on to
///    the release, because a guardian that stops early leaves nobody to
///    resume the processes.
/// 3. Release the run file, as `wb --release` does.
/// 4. Write each line of the report to standard error, with the prefix
///    `wb: guardian: `. A write that fails is ignored, because the terminal
///    of `wb` can be gone.
///
/// Gives the exit code of the release, or 1 when a step fails.
#[must_use]
pub fn run(run_file: &Path) -> ExitCode {
    if let Err(error) = macos::ignore_signals(&IGNORED_SIGNALS) {
        say(&error.to_string());
        return ExitCode::FAILURE;
    }
    let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
    let mut kernel = match MacKernel::new() {
        Ok(kernel) => kernel,
        Err(error) => {
            say(&error.to_string());
            return ExitCode::FAILURE;
        }
    };
    match release_run_file(run_file, &mut kernel, release::RELEASE_WAIT) {
        Ok(report) => {
            if !report.is_empty() {
                for line in report.to_string().lines() {
                    say(line);
                }
            }
            ExitCode::from(report.exit_code())
        }
        Err(error) => {
            say(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

/// Writes one line to standard error with the prefix of the guardian, and
/// ignores a failed write.
fn say(line: &str) {
    let _ = writeln!(io::stderr().lock(), "wb: guardian: {line}");
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::VecDeque;
    use std::io;
    use std::rc::Rc;
    use std::time::{Duration, Instant};

    use super::{GuardianFailure, Restart, Ward, Watch, CHECK_PERIOD, IGNORED_SIGNALS};
    use crate::ledger::Owner;

    #[test]
    fn the_guardian_ignores_each_signal_that_stops_wb() {
        for signal in stopsignals::STOP_SIGNALS.into_iter().chain([libc::SIGQUIT]) {
            assert!(
                IGNORED_SIGNALS.contains(&signal),
                "signal {signal} stops wb, and the guardian does not ignore it"
            );
        }
    }

    /// A guardian that gives the answers that a test queued.
    struct Fake {
        /// The process ID of the fake.
        pid: u32,
        /// The answers of the next calls of `is_gone`. An empty queue means
        /// that the guardian runs.
        answers: RefCell<VecDeque<io::Result<bool>>>,
        /// The number of calls of `is_gone`.
        asked: Rc<Cell<u32>>,
    }

    impl Fake {
        fn new(pid: u32, answers: Vec<io::Result<bool>>, asked: &Rc<Cell<u32>>) -> Self {
            Self {
                pid,
                answers: RefCell::new(answers.into()),
                asked: Rc::clone(asked),
            }
        }
    }

    impl Ward for Fake {
        fn pid(&self) -> u32 {
            self.pid
        }

        fn is_gone(&mut self) -> io::Result<bool> {
            self.asked.set(self.asked.get() + 1);
            self.answers.borrow_mut().pop_front().unwrap_or(Ok(false))
        }
    }

    #[test]
    fn before_the_period_ends_the_watch_asks_nothing_and_starts_nothing() {
        let asked = Rc::new(Cell::new(0));
        let t0 = Instant::now();
        let mut watch = Watch::new(Fake::new(10, vec![Ok(false)], &asked), t0);
        assert!(matches!(
            watch.check(t0, || Ok(Fake::new(11, vec![], &asked))),
            Ok(None)
        ));
        assert_eq!(asked.get(), 1);
        let early = t0 + CHECK_PERIOD - Duration::from_millis(1);
        let result = watch.check(early, || panic!("no start before the period ends"));
        assert!(matches!(result, Ok(None)));
        assert_eq!(asked.get(), 1, "no second question");
    }

    #[test]
    fn after_the_period_a_guardian_that_runs_gives_none_and_no_start() {
        let asked = Rc::new(Cell::new(0));
        let t0 = Instant::now();
        let mut watch = Watch::new(Fake::new(10, vec![Ok(false), Ok(false)], &asked), t0);
        let result = watch.check(t0, || panic!("the guardian runs"));
        assert!(matches!(result, Ok(None)));
        let result = watch.check(t0 + CHECK_PERIOD, || panic!("the guardian runs"));
        assert!(matches!(result, Ok(None)));
        assert_eq!(asked.get(), 2);
    }

    #[test]
    fn a_gone_guardian_starts_one_new_guardian_and_the_next_check_asks_it() {
        let asked = Rc::new(Cell::new(0));
        let starts = Cell::new(0);
        let t0 = Instant::now();
        let mut watch = Watch::new(Fake::new(10, vec![Ok(true)], &asked), t0);
        let restart = watch
            .check(t0, || {
                starts.set(starts.get() + 1);
                Ok(Fake::new(11, vec![Ok(true)], &asked))
            })
            .expect("the restart works")
            .expect("a restart");
        assert_eq!(
            restart,
            Restart {
                gone: 10,
                started: 11
            }
        );
        assert_eq!(starts.get(), 1);
        let second = watch
            .check(t0 + CHECK_PERIOD, || Ok(Fake::new(12, vec![], &asked)))
            .expect("the second restart works")
            .expect("a second restart");
        assert_eq!(
            second,
            Restart {
                gone: 11,
                started: 12
            }
        );
    }

    #[test]
    fn a_failed_start_gives_the_restart_failure_with_the_gone_pid() {
        let asked = Rc::new(Cell::new(0));
        let t0 = Instant::now();
        let mut watch = Watch::new(Fake::new(10, vec![Ok(true)], &asked), t0);
        let failure = watch
            .check(t0, || Err(io::Error::other("no process")))
            .expect_err("the start fails");
        assert!(
            matches!(failure, GuardianFailure::Restart { gone: 10, .. }),
            "{failure:?}"
        );
    }

    #[test]
    fn a_failed_check_gives_the_check_failure_and_starts_nothing() {
        let asked = Rc::new(Cell::new(0));
        let t0 = Instant::now();
        let mut watch = Watch::new(
            Fake::new(10, vec![Err(io::Error::other("no answer"))], &asked),
            t0,
        );
        let failure = watch
            .check(t0, || panic!("no start after a failed check"))
            .expect_err("the check fails");
        assert!(
            matches!(failure, GuardianFailure::Check { pid: 10, .. }),
            "{failure:?}"
        );
    }

    #[test]
    fn the_end_text_of_a_root_run_names_the_release_command_with_sudo() {
        assert_eq!(
            GuardianFailure::Check {
                pid: 10,
                error: io::Error::other("no answer")
            }
            .end_text("node", 1, Owner::Root),
            "wb cannot check its guardian pid 10: no answer. 1 process that wb stopped can still \
             be stopped. `sudo wb --release node` resumes it. `wb --status` shows it. Start wb \
             again."
        );
    }

    #[test]
    fn the_texts_of_the_restart_and_of_each_failure_are_exact() {
        assert_eq!(
            Restart {
                gone: 10,
                started: 11
            }
            .to_string(),
            "the guardian pid 10 is gone, thus wb started a new guardian, pid 11."
        );
        assert_eq!(
            GuardianFailure::Restart {
                gone: 10,
                error: io::Error::other("no process")
            }
            .end_text("node", 0, Owner::User),
            "the guardian pid 10 is gone, and wb cannot start a new guardian: no process. wb \
             resumed each process that it stopped, because without the guardian a SIGKILL of wb \
             leaves them stopped. Start wb again when a new process can start."
        );
        assert_eq!(
            GuardianFailure::Check {
                pid: 10,
                error: io::Error::other("no answer")
            }
            .end_text("node", 0, Owner::User),
            "wb cannot check its guardian pid 10: no answer. wb resumed each process that it \
             stopped, because without the guardian a SIGKILL of wb leaves them stopped. Start wb \
             again."
        );
    }
}
