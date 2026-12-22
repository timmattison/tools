//! The limit: one tick of the control loop each 10 ms, until a signal or the
//! time of the hidden `--exit-after` stops it.
//!
//! - `SIGINT`, `SIGTERM`, `SIGHUP`, and `SIGQUIT` stop the loop. `wb` sends
//!   `SIGCONT` to each process that it stopped, then exits 0. A `SIGINT`, a
//!   `SIGTERM`, or a `SIGHUP` that the parent set to ignore stays ignored.
//! - `SIGTSTP` (Ctrl-Z) makes `wb` resume the group, then stop itself. When
//!   `wb` continues, the limit continues with a full budget. A process that
//!   refuses its `SIGCONT` stays held: the ticks after `fg` and the release
//!   at the end of the run try it again, and the exit summary names it while
//!   it stays stopped.
//! - After a stop that `wb` cannot catch, the limit also continues with a
//!   full budget. `wb` sees the end of such a stop in one of two ways: a
//!   `SIGCONT` (`kill -STOP`, then `kill -CONT`), or a gap of more than
//!   [`STOP_GAP`](crate::limiter::STOP_GAP) between two ticks (a debugger
//!   on macOS resumes `wb` with no `SIGCONT`). While `wb` is stopped, each process that it stopped stays
//!   stopped, and each other member runs with no limit.
//! - A panic unwinds through the drop of the [`Limiter`], which resumes the
//!   group.
//!
//! Two rules apply at the start of a run, in this order:
//!
//! 1. The run releases each orphaned run, and prints what it resumed.
//! 2. The run refuses to start when another live `wb` limits the same name.
//!    It exits with [`EXIT_SECOND_RUN`](crate::startup::EXIT_SECOND_RUN), and
//!    its message names the live `wb` and `wb --release <NAME>`.
//!
//! Each run keeps a run file in the state directory. The run creates it
//! before it sends a signal, and deletes it after it resumed each process. A
//! run that cannot resume a process keeps its file.
//!
//! A `SIGKILL` of `wb` runs none of this code. `wb` thus starts its guardian
//! after it claims the name and before it stops a process. The guardian is a
//! copy of `wb` in its own process group, and it reads the end of a pipe that
//! the kernel closes when `wb` ends. It then resumes each process that `wb`
//! stopped. It deletes the run file only when each resume succeeded. `wb`
//! never limits its guardian.
//!
//! When `wb` cannot start its guardian, it fails closed: it deletes its run
//! file, prints [`guardian_start_failure`](startup::guardian_start_failure),
//! and exits 1 before it stops any process.
//!
//! `wb` checks its guardian each second. When the guardian is gone, `wb`
//! starts a new one and prints a line that says so. During a run, `wb` fails
//! closed when it cannot start the new guardian, and when it cannot check the
//! guardian: it resumes the group, prints the reason, and exits 1. It deletes
//! its run file only when each resume succeeded. Else the file stays, and the
//! reason names `wb --release <NAME>`.
//!
//! The first time that `wb` skips a process for a protection rule (see
//! [`Skip::is_protection`]), it prints one line on standard error: `wb:
//! skipped pid <PID> (<NAME>): <reason>`. A process gets at most one such
//! line in the life of the run. The run file gets each skip.
//!
//! `wb` registers its handlers before its first scan, thus no signal of the
//! list can end `wb` with its default action while `wb` holds a process.
//!
//! Each line goes to standard error through a [`Console`]:
//!
//! - Before its first tick, the run writes the start line: the name, the
//!   limit, and how to stop `wb`: Ctrl-C, or a `kill -QUIT` command when the
//!   parent of `wb` set `SIGINT` to ignore.
//! - When standard error is a terminal, the run writes the status line again
//!   in place each [`STATUS_PERIOD`], cut to the width of the terminal. Each
//!   other line erases the status line first. A pipe gets no status line.
//! - At its end, the run erases the status line, and writes the exit summary:
//!   the count of the processes that it resumed, and then each one that the
//!   process list still shows as stopped, or a line that says that none is.
//!   An end on an error of a tick, or of the stop of `wb` at Ctrl-Z, writes
//!   the exit summary too, and the error after it.

use std::collections::BTreeSet;
use std::io::{self, IsTerminal, Write};
use std::path::Path;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use signal_hook::consts::{SIGCONT, SIGINT, SIGQUIT, SIGTSTP};
use termbar::TerminalWidth;

use crate::console::{exit_summary, start_line, status_text, Console, StopWay, STATUS_PERIOD};
use crate::guardian::{Guardian, GuardianFailure, Watch};
use crate::ledger::{Ledger, Owner, RunRecord};
use crate::limit::Cores;
use crate::limiter::{Journal, Limiter, ResumeFailure};
use crate::macos::{self, MacKernel};
use crate::meter::{ProcessKey, StartTime};
use crate::name::ProcessName;
use crate::release::{self, Refusal};
use crate::rules::{Policy, Skip};
use crate::scan::{Kernel, Scanner, SCAN_PERIOD};
use crate::startup;

/// Runs the limit of the processes of `name` to `limit`, and gives the exit
/// code. `exit_after` is the time after which `wb` stops by itself. The run
/// keeps its run file in `state_dir`.
///
/// A stop by a signal or by `exit_after` is a normal end. A second live run
/// for the same name prints the refusal, and gives the exit code
/// [`EXIT_SECOND_RUN`](startup::EXIT_SECOND_RUN). Another error prints its
/// reason, and gives the exit code 1. So does a process that `wb` stopped and
/// could not resume.
#[must_use]
pub fn run(
    name: ProcessName,
    limit: Cores,
    policy: Policy,
    exit_after: Option<Duration>,
    state_dir: &Path,
) -> ExitCode {
    match limit_until_end(name, limit, policy, exit_after, state_dir) {
        Ok(()) => ExitCode::SUCCESS,
        Err(RunError::SecondRun(text)) => {
            eprintln!("{text}");
            ExitCode::from(startup::EXIT_SECOND_RUN)
        }
        Err(RunError::Failed(error)) => {
            eprintln!("wb: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Why a run ends before its normal end.
#[derive(Debug)]
enum RunError {
    /// Another live run limits the same name. The text is the refusal.
    SecondRun(String),
    /// Each other error.
    Failed(io::Error),
}

impl From<io::Error> for RunError {
    /// Wraps an error that is not a second run.
    fn from(error: io::Error) -> Self {
        Self::Failed(error)
    }
}

/// How the loop of a run ended.
#[derive(Debug)]
enum LoopEnd {
    /// A signal that stops `wb` (see [`Flags::stop`]) or `exit_after` stopped
    /// the loop.
    Stopped,
    /// The guardian is gone and cannot start again, or `wb` cannot check it.
    Guardian(GuardianFailure),
    /// A tick failed, or the stop of `wb` at Ctrl-Z failed.
    Failed(io::Error),
}

/// The flags that the handlers of the signals set.
#[derive(Debug)]
struct Flags {
    /// A signal that stops `wb` arrived: one of
    /// [`stopsignals::STOP_SIGNALS`], or `SIGQUIT`. `wb` resumes the group,
    /// then exits.
    stop: Arc<AtomicBool>,
    /// `SIGTSTP` arrived, and the loop did not stop `wb` for it yet.
    suspend: Arc<AtomicBool>,
    /// `SIGCONT` arrived: `wb` continued after a stop, and the loop did not
    /// restart the limit for it yet.
    resumed: Arc<AtomicBool>,
}

impl Flags {
    /// Registers the handlers of the signals.
    ///
    /// `stopsignals` leaves a stop signal that the parent set to ignore as it
    /// is, thus a run under `nohup` survives a closed terminal. `SIGQUIT`, the
    /// Ctrl-\\ of a terminal, is not one of its signals, and its default action
    /// ends `wb` with no resume. Thus `wb` registers it here.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when a handler cannot be registered.
    fn register() -> io::Result<Self> {
        let stop = Arc::new(AtomicBool::new(false));
        stopsignals::register_flag(&stop)?;
        #[expect(
            clippy::disallowed_methods,
            reason = "SIGQUIT is not a signal of stopsignals, and its default action ends wb with no resume"
        )]
        signal_hook::flag::register(SIGQUIT, Arc::clone(&stop))?;
        let suspend = Arc::new(AtomicBool::new(false));
        #[expect(
            clippy::disallowed_methods,
            reason = "SIGTSTP suspends wb, thus it is not a stop signal"
        )]
        signal_hook::flag::register(SIGTSTP, Arc::clone(&suspend))?;
        let resumed = Arc::new(AtomicBool::new(false));
        #[expect(
            clippy::disallowed_methods,
            reason = "SIGCONT continues wb, thus it is not a stop signal"
        )]
        signal_hook::flag::register(SIGCONT, Arc::clone(&resumed))?;
        Ok(Self {
            stop,
            suspend,
            resumed,
        })
    }
}

/// Ticks until a signal or `exit_after` stops the loop, then resumes the
/// group.
fn limit_until_end(
    name: ProcessName,
    limit: Cores,
    policy: Policy,
    exit_after: Option<Duration>,
    state_dir: &Path,
) -> Result<(), RunError> {
    let flags = Flags::register()?;
    if let Err(error) = macos::set_interactive_qos() {
        eprintln!(
            "wb: warning: the control loop runs in the default class of the scheduler, and a \
             busy machine can delay it: {error}"
        );
    }
    let mut kernel = MacKernel::new()?;
    let me = macos::me();
    let wb_started = kernel
        .task(me.pid)
        .map(|task| task.started)
        .ok_or_else(|| io::Error::other("wb cannot read its own start time"))?;
    let orphans = release::release_orphans(state_dir, &mut kernel).map_err(|error| {
        io::Error::other(format!(
            "cannot release the orphaned runs in {}: {error}",
            state_dir.display()
        ))
    })?;
    if !orphans.is_empty() {
        for line in orphans.to_string().lines() {
            eprintln!("wb: {line}");
        }
    }
    let mut ledger = Ledger::create(
        state_dir,
        RunRecord {
            wb: ProcessKey {
                pid: me.pid,
                started: wb_started,
            },
            name: name.to_string(),
            limit,
            run_started_micros: run_started_micros(),
        },
    )
    .map_err(|error| {
        io::Error::other(format!(
            "cannot create the run file in {}: {error}",
            state_dir.display()
        ))
    })?;
    let run_file = ledger.path().to_path_buf();
    if let Err(refused) = release::claim(state_dir, &mut kernel, &mut ledger) {
        if let Some(error) = refused.delete_error {
            eprintln!(
                "wb: cannot delete the run file {}: {error}",
                run_file.display()
            );
        }
        return Err(match refused.reason {
            Refusal::SecondRun(live_pid) => RunError::SecondRun(startup::second_run_refusal(
                &name.to_string(),
                live_pid,
                Owner::from_effective_uid(policy.effective_uid),
            )),
            Refusal::Unreadable(error) => RunError::Failed(io::Error::other(format!(
                "cannot read the run files in {}: {error}",
                state_dir.display()
            ))),
        });
    }
    // The guardian binding comes before the limiter. Locals drop in reverse
    // order, thus on each exit the limiter drops first and resumes the group,
    // and the guardian drops after it and closes the pipe.
    let guardian = match Guardian::start(&run_file) {
        Ok(guardian) => guardian,
        Err(error) => {
            if let Err(delete_error) = ledger.finish() {
                eprintln!(
                    "wb: cannot delete the run file {}: {delete_error}",
                    run_file.display()
                );
            }
            return Err(RunError::Failed(io::Error::other(
                startup::guardian_start_failure(&error),
            )));
        }
    };
    let mut guardian = Watch::new(guardian, Instant::now());
    let name_text = name.to_string();
    let owner = Owner::from_effective_uid(policy.effective_uid);
    let console = Console::new(io::stderr(), io::stderr().is_terminal());
    let mut out = console.clone();
    let mut limiter = Limiter::new(
        kernel,
        Scanner::new(name, me, wb_started, policy),
        limit,
        Announcing::new(ledger, name_text.clone(), console.clone()),
    );
    // The eraser binding comes after the limiter, thus it drops first. On each
    // path out of the run, the status line goes away before the drop of the
    // limiter writes a line, and before `run` prints an error.
    let _eraser = console.eraser();
    // The list is the same as at the registration: a signal that the parent
    // set to ignore is still ignored.
    let stop_way = if stopsignals::signals_to_read().contains(&SIGINT) {
        StopWay::CtrlC
    } else {
        StopWay::Quit { pid: me.pid, owner }
    };
    // A failed write is ignored: the terminal can be gone.
    let _ = writeln!(out, "{}", start_line(&name_text, limit, stop_way));
    let started = Instant::now();
    let mut last_tick = started;
    let mut next_tick = started;
    let mut last_status = started;
    // The processes that the pause at Ctrl-Z resumed, when the stop of wb
    // after it fails. The exit summary counts them, because the release after
    // the loop does not see them.
    let mut resumed_at_ctrl_z = Vec::new();
    // No path leaves the run from inside the loop, thus each end of the loop
    // gets the release and the exit summary below.
    let ended = loop {
        if flags.stop.load(Ordering::SeqCst) {
            break LoopEnd::Stopped;
        }
        if exit_after.is_some_and(|bound| started.elapsed() >= bound) {
            break LoopEnd::Stopped;
        }
        if flags.suspend.swap(false, Ordering::SeqCst) {
            // The shell writes its own line when wb stops.
            console.clear_status();
            // A process that refuses its SIGCONT stays held, thus the ticks
            // after fg and the release after the loop try it again.
            let paused = limiter.pause();
            report(&mut out, &paused.failures);
            if let Err(error) = macos::stop_self() {
                resumed_at_ctrl_z = paused.resumed;
                break LoopEnd::Failed(error);
            }
            limiter.restart();
            last_tick = Instant::now();
            next_tick = last_tick;
            continue;
        }
        if flags.resumed.swap(false, Ordering::SeqCst) {
            // wb continued after a stop. A SIGSTOP from outside cannot be
            // caught, and the group ran with no limit: that use is not a debt.
            limiter.restart();
        }
        match guardian.check(Instant::now(), || Guardian::start(&run_file)) {
            Ok(Some(restart)) => {
                // The terminal can be gone, and `eprintln!` panics on a failed write.
                let _ = writeln!(out, "wb: {restart}");
            }
            Ok(None) => {}
            Err(failure) => break LoopEnd::Guardian(failure),
        }
        let now = Instant::now();
        if let Err(error) = limiter.tick(now.saturating_duration_since(last_tick)) {
            break LoopEnd::Failed(error);
        }
        last_tick = now;
        if now.saturating_duration_since(last_status) >= STATUS_PERIOD {
            let window = limiter.take_window();
            console.show_status(
                &status_text(&name_text, limit, &window),
                TerminalWidth::get_or_default(),
            );
            last_status = now;
        }
        next_tick = next_tick.checked_add(SCAN_PERIOD).unwrap_or(now);
        let now = Instant::now();
        match next_tick.checked_duration_since(now) {
            Some(wait) => thread::sleep(wait),
            // The tick fell behind. The next period starts now.
            None => next_tick = now,
        }
    };
    let mut released = limiter.release();
    console.clear_status();
    // A process that refused its SIGCONT at Ctrl-Z is still held, thus this
    // release tried it again, and a second refusal gets its own line.
    report(&mut out, &released.failures);
    released.absorb_resumed(resumed_at_ctrl_z);
    let still_stopped = limiter.still_stopped(&released);
    // The release above lets each process go, thus the release of the finish
    // finds none. The finish then only ends the journal, and only when each
    // resume succeeded.
    let finished = limiter.finish();
    // Only now does the pipe close. A guardian that still runs then releases
    // a run file that stays. After a failed restart, no guardian runs.
    drop(guardian);
    for line in exit_summary(&name_text, owner, &released, &still_stopped) {
        let _ = writeln!(out, "{line}");
    }
    if let Err(error) = finished {
        let text = format!(
            "wb resumed each process, but cannot delete its run file {}: {error}",
            run_file.display()
        );
        if !matches!(ended, LoopEnd::Failed(_)) {
            return Err(RunError::Failed(io::Error::other(text)));
        }
        // The error of the loop is the reason for the end, and `run` writes
        // it last.
        let _ = writeln!(out, "wb: {text}");
    }
    end_of_run(&name_text, &ended, released.failures.len(), owner)
        .map_err(|text| RunError::Failed(io::Error::other(text)))
}

/// A [`Journal`] that tells the person at the terminal about a skip.
///
/// It prints `wb: skipped pid <PID> (<NAME>): <reason>` the first time that
/// it sees a process skipped for a protection rule, and then it forwards each
/// call to the inner journal. A process gets at most one line, also when its
/// reason changes.
struct Announcing<J: Journal, W: Write> {
    /// The journal that gets each call.
    inner: J,
    /// Where the lines go.
    writer: W,
    /// The name of the run.
    name: String,
    /// The processes that already got their line. Each tidy removes the
    /// processes that are gone.
    announced: BTreeSet<(u32, Option<StartTime>)>,
}

impl<J: Journal, W: Write> Announcing<J, W> {
    /// Wraps `inner`. The lines go to `writer`, and name the process `name`.
    fn new(inner: J, name: String, writer: W) -> Self {
        Self {
            inner,
            writer,
            name,
            announced: BTreeSet::new(),
        }
    }
}

impl<J: Journal, W: Write> Journal for Announcing<J, W> {
    fn record_stop(&mut self, key: ProcessKey) -> io::Result<()> {
        self.inner.record_stop(key)
    }

    fn record_skip(
        &mut self,
        pid: u32,
        started: Option<StartTime>,
        reason: &Skip,
    ) -> io::Result<()> {
        if reason.is_protection() && self.announced.insert((pid, started)) {
            // The terminal can be gone, and `eprintln!` panics on a failed write.
            let _ = writeln!(
                self.writer,
                "wb: skipped pid {pid} ({}): {reason}",
                self.name
            );
        }
        self.inner.record_skip(pid, started, reason)
    }

    /// Forgets each process that is gone, so that the set holds only the
    /// processes that still exist, and then tidies the inner journal.
    fn tidy(&mut self, alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool) -> io::Result<()> {
        self.announced.retain(|&(pid, started)| alive(pid, started));
        self.inner.tidy(alive)
    }

    fn finish(&mut self) -> io::Result<()> {
        self.inner.finish()
    }
}

/// Gives the end of a run of `name`. `ended` tells how the loop ended.
/// `unresumed` is the count of the processes that `wb` stopped and could not
/// resume. `owner` is the owner of the run, which decides the command that
/// the text names.
///
/// # Errors
///
/// Gives the text that `wb` prints when the guardian failed, when the loop
/// failed, or when a process stays stopped.
fn end_of_run(name: &str, ended: &LoopEnd, unresumed: usize, owner: Owner) -> Result<(), String> {
    match ended {
        LoopEnd::Guardian(failure) => Err(failure.end_text(name, unresumed, owner)),
        LoopEnd::Failed(error) if unresumed == 0 => Err(error.to_string()),
        LoopEnd::Failed(error) => Err(format!(
            "{error}. {}",
            startup::unresumed_message(name, unresumed, owner)
        )),
        LoopEnd::Stopped if unresumed == 0 => Ok(()),
        LoopEnd::Stopped => Err(startup::unresumed_message(name, unresumed, owner)),
    }
}

/// Gives the wall time of the start of the run, in microseconds since the
/// Unix epoch. A clock before the epoch, or too far after it, gives 0.
fn run_started_micros() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|elapsed| u64::try_from(elapsed.as_micros()).ok())
        .unwrap_or(0)
}

/// Writes one line to `out` for each process that `wb` could not resume. A
/// failed write is ignored: the terminal can be gone.
fn report(out: &mut impl Write, failures: &[ResumeFailure]) {
    for failure in failures {
        let _ = writeln!(out, "wb: {failure}");
    }
}

#[cfg(test)]
mod tests {
    use std::io;

    use super::{end_of_run, Announcing, LoopEnd};
    use crate::guardian::GuardianFailure;
    use crate::ledger::Owner;
    use crate::limiter::Journal;
    use crate::meter::{ProcessKey, StartTime};
    use crate::rules::Skip;
    use crate::startup;

    #[test]
    fn a_guardian_failure_that_left_processes_stopped_names_the_release_command() {
        let failure = GuardianFailure::Restart {
            gone: 10,
            error: io::Error::other("no process"),
        };
        assert_eq!(
            end_of_run("node", &LoopEnd::Guardian(failure), 2, Owner::User),
            Err(
                "the guardian pid 10 is gone, and wb cannot start a new guardian: no process. 2 \
                 processes that wb stopped can still be stopped. `wb --release node` resumes \
                 them. `wb --status` shows them. Start wb again when a new process can start."
                    .to_owned()
            )
        );
        let failure = GuardianFailure::Check {
            pid: 10,
            error: io::Error::other("no answer"),
        };
        assert_eq!(
            end_of_run("node", &LoopEnd::Guardian(failure), 1, Owner::User),
            Err(
                "wb cannot check its guardian pid 10: no answer. 1 process that wb stopped can \
                 still be stopped. `wb --release node` resumes it. `wb --status` shows it. Start \
                 wb again."
                    .to_owned()
            )
        );
    }

    #[test]
    fn a_guardian_failure_that_left_no_process_stopped_says_that_wb_resumed_each_one() {
        let failure = GuardianFailure::Restart {
            gone: 10,
            error: io::Error::other("no process"),
        };
        assert_eq!(
            end_of_run("node", &LoopEnd::Guardian(failure), 0, Owner::User),
            Err(
                "the guardian pid 10 is gone, and wb cannot start a new guardian: no process. wb \
                 resumed each process that it stopped, because without the guardian a SIGKILL of \
                 wb leaves them stopped. Start wb again when a new process can start."
                    .to_owned()
            )
        );
    }

    #[test]
    fn the_end_of_a_root_run_names_the_release_command_with_sudo() {
        assert_eq!(
            end_of_run("node", &LoopEnd::Stopped, 1, Owner::Root),
            Err(startup::unresumed_message("node", 1, Owner::Root))
        );
        assert!(end_of_run("node", &LoopEnd::Stopped, 1, Owner::Root)
            .expect_err("a process stays stopped")
            .contains("`sudo wb --release node`"));
    }

    #[test]
    fn a_run_with_no_guardian_failure_ends_on_the_count_of_unresumed_processes() {
        assert_eq!(
            end_of_run("node", &LoopEnd::Stopped, 0, Owner::User),
            Ok(())
        );
        assert_eq!(
            end_of_run("node", &LoopEnd::Stopped, 1, Owner::User),
            Err(startup::unresumed_message("node", 1, Owner::User))
        );
    }

    #[test]
    fn a_failed_loop_ends_on_its_error_and_names_each_process_that_stays_stopped() {
        let failed = LoopEnd::Failed(io::Error::other("no space"));
        assert_eq!(
            end_of_run("node", &failed, 0, Owner::User),
            Err("no space".to_owned())
        );
        assert_eq!(
            end_of_run("node", &failed, 2, Owner::User),
            Err(format!(
                "no space. {}",
                startup::unresumed_message("node", 2, Owner::User)
            ))
        );
    }

    /// A journal that records the skips that it gets.
    #[derive(Default)]
    struct Recorder {
        skips: Vec<(u32, Option<StartTime>, String)>,
    }

    impl Journal for Recorder {
        fn record_stop(&mut self, _key: ProcessKey) -> io::Result<()> {
            Ok(())
        }

        fn record_skip(
            &mut self,
            pid: u32,
            started: Option<StartTime>,
            reason: &Skip,
        ) -> io::Result<()> {
            self.skips.push((pid, started, reason.to_string()));
            Ok(())
        }

        fn tidy(
            &mut self,
            _alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool,
        ) -> io::Result<()> {
            Ok(())
        }

        fn finish(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    const PLATFORM_LINE: &str =
        "an Apple platform binary, which wb limits only with --allow-system";

    fn started() -> Option<StartTime> {
        Some(StartTime::from_unix_micros(1_764_780_000_000_000))
    }

    #[test]
    fn a_protection_skip_prints_one_line_also_when_it_is_recorded_again() {
        let mut recorder = Recorder::default();
        let mut output = Vec::new();
        {
            let mut journal = Announcing::new(&mut recorder, "sleep".to_owned(), &mut output);
            journal
                .record_skip(7, started(), &Skip::PlatformBinary)
                .expect("record");
            journal
                .record_skip(7, started(), &Skip::PlatformBinary)
                .expect("record again");
            journal
                .record_skip(7, started(), &Skip::ProtectedName)
                .expect("record another reason");
        }
        assert_eq!(
            String::from_utf8(output).expect("utf-8"),
            format!("wb: skipped pid 7 (sleep): {PLATFORM_LINE}\n")
        );
        assert_eq!(recorder.skips.len(), 3);
    }

    #[test]
    fn a_second_process_with_the_same_reason_gets_its_own_line() {
        let mut recorder = Recorder::default();
        let mut output = Vec::new();
        {
            let mut journal = Announcing::new(&mut recorder, "sleep".to_owned(), &mut output);
            journal
                .record_skip(7, started(), &Skip::PlatformBinary)
                .expect("record");
            journal
                .record_skip(8, started(), &Skip::PlatformBinary)
                .expect("record");
        }
        assert_eq!(
            String::from_utf8(output).expect("utf-8"),
            format!(
                "wb: skipped pid 7 (sleep): {PLATFORM_LINE}\nwb: skipped pid 8 (sleep): \
                 {PLATFORM_LINE}\n"
            )
        );
    }

    /// A long run over a name with many short-lived protected processes
    /// must not keep one key for each process that ever was.
    #[test]
    fn tidy_forgets_each_gone_process_and_keeps_each_live_one() {
        let mut recorder = Recorder::default();
        let mut output = Vec::new();
        let mut journal = Announcing::new(&mut recorder, "sleep".to_owned(), &mut output);
        for pid in [7, 8] {
            journal
                .record_skip(pid, started(), &Skip::PlatformBinary)
                .expect("record");
        }

        journal.tidy(&mut |pid, _| pid == 8).expect("tidy");

        assert_eq!(
            journal.announced.iter().copied().collect::<Vec<_>>(),
            vec![(8, started())]
        );
    }

    #[test]
    fn a_skip_for_another_reason_prints_nothing_and_reaches_the_inner_journal() {
        let mut recorder = Recorder::default();
        let mut output = Vec::new();
        {
            let mut journal = Announcing::new(&mut recorder, "sleep".to_owned(), &mut output);
            journal
                .record_skip(7, started(), &Skip::Stopped)
                .expect("record");
        }
        assert!(output.is_empty(), "{output:?}");
        assert_eq!(
            recorder.skips,
            vec![(7, started(), Skip::Stopped.to_string())]
        );
    }
}
