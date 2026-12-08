//! The control loop of the limit: one scan, one decision of the budget, and
//! the signals.
//!
//! [`Limiter`] keeps the one budget of the group, and the set of the
//! processes that `wb` stopped. It reads the kernel and sends the signals
//! through the [`Control`] trait, thus the loop itself makes no system call,
//! and a test drives it with a fake.
//!
//! The rules of each tick:
//!
//! - When the budget is below zero, each running member gets `SIGSTOP`. A
//!   new member that a scan finds while the group is stopped thus gets
//!   `SIGSTOP` at that scan.
//! - When the budget is at zero or above, each process that `wb` stopped
//!   gets `SIGCONT`.
//! - `wb` sends `SIGCONT` only to a process that it stopped. A member that is
//!   stopped while the group runs was stopped by something else, and the
//!   scan skips it until it runs again.
//! - A process that `wb` stopped and that leaves the group gets `SIGCONT` at
//!   once, when it still exists: a rule can skip it now, and `wb` must not
//!   hold a process that it must not touch.
//! - A tick that comes more than [`STOP_GAP`] after the last tick forgets the
//!   use of the group in that gap, and starts from a full budget. `wb` was
//!   stopped, and the group ran with no limit.
//!
//! A drop of the [`Limiter`] sends `SIGCONT` to each process that `wb`
//! stopped. A panic unwinds through the drop, thus a panic of `wb` leaves no
//! process stopped.
//!
//! The [`Journal`] records what the limit does, so that a user can find each
//! process that `wb` stopped:
//!
//! - Each tick records each process that the scan skipped. The journal keeps
//!   the first record of a process only.
//! - [`Limiter::tick`] records a process before its first `SIGSTOP`. When
//!   the journal cannot record it, the process gets no signal, and the tick
//!   returns the error. The caller ends the run, and the drop resumes each
//!   process that `wb` holds.
//! - Each tick asks the journal to drop the records of the processes that are
//!   gone. A process that `wb` holds is never gone.
//! - [`Limiter::finish`] resumes each process, then ends the journal. When a
//!   resume fails, the journal stays. [`Limiter::release`] and
//!   [`Limiter::pause`] never end the journal, because the run continues
//!   after Ctrl-Z.
//! - A drop ends the journal after it resumed each process.
//!
//! Each tick that scans adds to a [`Window`]. [`Limiter::take_window`] gives
//! it to the status line. A tick that forgets the use of the group adds only
//! the counts of the members and of the skips: the CPU time of a stop of `wb`
//! is not the use of the group in the window.

use std::collections::BTreeSet;
use std::fmt;
use std::io::{self, Write};
use std::time::Duration;

use crate::budget::{Budget, Verdict};
use crate::ledger::still_exists;
use crate::limit::Cores;
use crate::meter::{ProcessKey, StartTime};
use crate::rules::Skip;
use crate::scan::{Kernel, Scanner};

/// The longest gap between two ticks that is a debt. The loop ticks each
/// [`SCAN_PERIOD`](crate::scan::SCAN_PERIOD), thus a longer gap means that
/// `wb` did not run: something stopped it.
///
/// A debugger on macOS stops a process through a Mach exception and resumes
/// it with `task_resume`, thus `wb` gets no `SIGCONT` at the end of such a
/// stop. This gap is the one sign of the stop that `wb` sees.
pub const STOP_GAP: Duration = Duration::from_secs(1);

/// A signal that `wb` sends to a member, or to another `wb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// `SIGSTOP`: the process stops, and it cannot catch or ignore the stop.
    Stop,
    /// `SIGCONT`: the process runs again.
    Continue,
    /// `SIGTERM`: `wb --release` asks a live `wb` to end its run.
    Terminate,
}

/// Why a signal did not arrive.
#[derive(Debug, thiserror::Error)]
pub enum SignalError {
    /// The process does not exist. It exited after the scan.
    #[error("the process does not exist")]
    Gone,
    /// The kernel refused the signal for another reason.
    #[error("{0}")]
    Refused(io::Error),
}

/// The reads and the signals of the limit.
pub trait Control: Kernel {
    /// Sends `signal` to the process `pid`.
    ///
    /// # Errors
    ///
    /// Returns [`SignalError::Gone`] when the process does not exist, and
    /// [`SignalError::Refused`] when the kernel refuses the signal.
    fn signal(&mut self, pid: u32, signal: Signal) -> Result<(), SignalError>;
}

impl<C: Control + ?Sized> Control for &mut C {
    fn signal(&mut self, pid: u32, signal: Signal) -> Result<(), SignalError> {
        (**self).signal(pid, signal)
    }
}

/// A process that `wb` stopped and could not resume.
#[derive(Debug)]
pub struct ResumeFailure {
    /// The process.
    pub key: ProcessKey,
    /// The reason that the kernel gave.
    pub error: io::Error,
}

impl fmt::Display for ResumeFailure {
    /// Shows the failure as `cannot resume pid <pid>: <reason>`. Each line
    /// that `wb` prints for a failure writes it after the `wb: ` prefix.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "cannot resume pid {}: {}",
            self.key.pid, self.error
        )
    }
}

/// What a release of the group did.
#[derive(Debug, Default)]
pub struct Released {
    /// Each process that accepted its `SIGCONT`, in the order of the process
    /// ID.
    pub resumed: Vec<ProcessKey>,
    /// Each process that `wb` could not resume, in the order of the process
    /// ID.
    pub failures: Vec<ResumeFailure>,
}

impl Released {
    /// Adds each process of `resumed` to the resumed list of this release,
    /// which stays in the order of the process ID.
    ///
    /// A run that cannot stop itself at Ctrl-Z ends after the
    /// [`pause`](Limiter::pause) of that Ctrl-Z, and the exit summary of the
    /// run must count the processes that the pause resumed. The failures of
    /// the pause need no merge: each such process stays held, thus the
    /// release at the end of the run gives its failure.
    pub fn absorb_resumed(&mut self, resumed: Vec<ProcessKey>) {
        self.resumed.extend(resumed);
        self.resumed.sort_unstable();
    }
}

/// The result of one resume.
enum Resume {
    /// The process accepted `SIGCONT`.
    Resumed,
    /// The process is gone: `wb` let it go and sent no `SIGCONT`.
    Gone,
    /// The kernel refused the signal. `wb` still holds the process.
    Failed(ResumeFailure),
}

/// What the limit did in one window, for the status line that `wb` shows
/// each second on a terminal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Window {
    /// The wall time of the window: the sum of the `elapsed` of each tick
    /// that did not forget the use of the group.
    pub wall: Duration,
    /// The CPU time that the members used in the window, from the same ticks.
    pub used: Duration,
    /// The wall time of the window during which `wb` held at least one
    /// process stopped.
    pub stopped: Duration,
    /// The count of the members at the last tick of the window.
    pub members: usize,
    /// The count of the processes that the last tick of the window skipped.
    pub skipped: usize,
}

/// The record of what the limit does, so that a user can find each process
/// that `wb` stopped.
pub trait Journal {
    /// Records `key` before its first `SIGSTOP`. A key that the journal
    /// recorded is a no-op.
    ///
    /// # Errors
    ///
    /// Returns the error of the write.
    fn record_stop(&mut self, key: ProcessKey) -> io::Result<()>;

    /// Records a skipped process at its first skip.
    ///
    /// # Errors
    ///
    /// Returns the error of the write.
    fn record_skip(
        &mut self,
        pid: u32,
        started: Option<StartTime>,
        reason: &Skip,
    ) -> io::Result<()>;

    /// Drops the records of the processes that are gone, when the journal is
    /// large. `alive(pid, started)` tells whether a process still exists.
    ///
    /// # Errors
    ///
    /// Returns the error of the file system.
    fn tidy(&mut self, alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool) -> io::Result<()>;

    /// Ends the journal after `wb` resumed each process that it stopped.
    ///
    /// # Errors
    ///
    /// Returns the error of the file system.
    fn finish(&mut self) -> io::Result<()>;
}

impl<J: Journal + ?Sized> Journal for &mut J {
    fn record_stop(&mut self, key: ProcessKey) -> io::Result<()> {
        (**self).record_stop(key)
    }

    fn record_skip(
        &mut self,
        pid: u32,
        started: Option<StartTime>,
        reason: &Skip,
    ) -> io::Result<()> {
        (**self).record_skip(pid, started, reason)
    }

    fn tidy(&mut self, alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool) -> io::Result<()> {
        (**self).tidy(alive)
    }

    fn finish(&mut self) -> io::Result<()> {
        (**self).finish()
    }
}

/// The control loop of the limit.
#[derive(Debug)]
pub struct Limiter<K: Control, J: Journal> {
    /// The reads and the signals.
    kernel: K,
    /// The scans of the processes of the name.
    scanner: Scanner,
    /// The one budget of the group.
    budget: Budget,
    /// Each process that `wb` stopped, and did not resume yet.
    held: BTreeSet<ProcessKey>,
    /// Whether the next tick forgets the CPU time of the group since the last
    /// tick, because the caller called [`restart`](Self::restart).
    forget_use: bool,
    /// The record of what the limit does.
    journal: J,
    /// Whether a resume failed. The journal then stays, also when a later
    /// call of [`release`](Self::release) finds nothing to resume.
    keep_journal: bool,
    /// What the limit did since the last call of
    /// [`take_window`](Self::take_window).
    window: Window,
}

impl<K: Control, J: Journal> Limiter<K, J> {
    /// Makes the control loop of the limit `limit`, with a full budget and no
    /// process stopped. `journal` records what the limit does.
    #[must_use]
    pub fn new(kernel: K, scanner: Scanner, limit: Cores, journal: J) -> Self {
        Self {
            kernel,
            scanner,
            budget: Budget::new(limit),
            held: BTreeSet::new(),
            forget_use: false,
            journal,
            keep_journal: false,
            window: Window::default(),
        }
    }

    /// Does one tick: one scan, one decision of the budget, and the signals.
    /// `elapsed` is the wall time since the last tick. Gives the decision.
    ///
    /// After a [`restart`](Self::restart), or when `elapsed` is more than
    /// [`STOP_GAP`], the tick forgets the CPU time of the group since the last
    /// tick, and starts from a full budget.
    ///
    /// A tick whose scan succeeds sets the counts of the [`Window`]. It adds
    /// `elapsed` and the CPU time of the scan to the window only when it does
    /// not forget that use. The interval of `elapsed` counts as stopped when
    /// `wb` held a process at its start.
    ///
    /// A resume that the kernel refuses keeps the process in the set, and the
    /// next tick tries it again.
    ///
    /// At the end, the tick asks the journal to drop the records of the
    /// processes that are gone. A process that `wb` holds is never gone.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Kernel::snapshot`]. The tick then sends no
    /// signal. Returns the error of the journal too, and the tick ends at
    /// once: the caller ends the run, and the drop resumes each process that
    /// `wb` holds.
    pub fn tick(&mut self, elapsed: Duration) -> io::Result<Verdict> {
        let held_at_start = !self.held.is_empty();
        let held = &self.held;
        let scan = self
            .scanner
            .scan_group(&mut self.kernel, |key| held.contains(&key))?;
        let forget = self.forget_use || elapsed > STOP_GAP;
        if !forget {
            self.window.wall = self.window.wall.saturating_add(elapsed);
            self.window.used = self.window.used.saturating_add(scan.used);
            if held_at_start {
                self.window.stopped = self.window.stopped.saturating_add(elapsed);
            }
        }
        self.window.members = scan.members.len();
        self.window.skipped = scan.skipped.len();
        self.scanner.discard_window();
        for skipped in &scan.skipped {
            self.journal
                .record_skip(skipped.pid, skipped.started, &skipped.reason)?;
        }
        self.forget_use = false;
        let verdict = if forget {
            self.budget.refill();
            Verdict::Run
        } else {
            self.budget.update(elapsed, scan.used)
        };
        let members: BTreeSet<ProcessKey> = scan.members.iter().map(|member| member.key).collect();
        let left: Vec<ProcessKey> = self.held.difference(&members).copied().collect();
        for key in left {
            let _ = self.resume(key);
        }
        match verdict {
            Verdict::Stop => {
                for member in scan.members.iter().filter(|member| !member.stopped) {
                    self.stop(member.key)?;
                }
            }
            Verdict::Run => {
                let held: Vec<ProcessKey> = self.held.iter().copied().collect();
                for key in held {
                    let _ = self.resume(key);
                }
            }
        }
        let held = &self.held;
        let kernel = &mut self.kernel;
        self.journal.tidy(&mut |pid, started| {
            started.is_some_and(|started| held.contains(&ProcessKey { pid, started }))
                || still_exists(kernel, pid, started)
        })?;
        Ok(verdict)
    }

    /// Gives what the limit did since the last call, and starts a new window.
    /// The status line of `wb` calls it each second.
    pub fn take_window(&mut self) -> Window {
        std::mem::take(&mut self.window)
    }

    /// Sends `SIGCONT` to each process that `wb` stopped, and gives each
    /// process that it could not resume. After the call, `wb` holds no
    /// process: the caller owns the report of each failure. A failure makes
    /// the limiter keep its journal until the end of its life.
    pub fn release(&mut self) -> Released {
        let released = self.pause();
        self.held.clear();
        self.keep_journal |= !released.failures.is_empty();
        released
    }

    /// The release at Ctrl-Z: sends `SIGCONT` to each process that `wb`
    /// stopped, so that the group runs while `wb` is stopped, and gives each
    /// process that it could not resume.
    ///
    /// A process that the kernel refuses stays held. The scan skips a stopped
    /// process that `wb` does not hold, thus only the set keeps it. The ticks
    /// after `fg` and the [`release`](Self::release) at the end of the run try
    /// it again, and that release gives its failure while it stays refused.
    pub fn pause(&mut self) -> Released {
        let held: Vec<ProcessKey> = self.held.iter().copied().collect();
        let mut released = Released::default();
        for key in held {
            match self.resume(key) {
                Resume::Resumed => released.resumed.push(key),
                Resume::Gone => {}
                Resume::Failed(failure) => released.failures.push(failure),
            }
        }
        released
    }

    /// Reads the state of each process of `released`, each resumed process
    /// and each failure, after the release. Gives the pid of each one that
    /// still exists and is stopped, in the order of the pid. A process that
    /// accepted its `SIGCONT` can stop again at once, thus the state is the
    /// proof, not the signal. With no process in `released`, it reads nothing
    /// and gives an empty list.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Kernel::snapshot`].
    pub fn still_stopped(&mut self, released: &Released) -> io::Result<Vec<u32>> {
        if released.resumed.is_empty() && released.failures.is_empty() {
            return Ok(Vec::new());
        }
        let snapshot = self.kernel.snapshot()?;
        let keys: BTreeSet<ProcessKey> = released
            .resumed
            .iter()
            .copied()
            .chain(released.failures.iter().map(|failure| failure.key))
            .collect();
        let mut stopped = Vec::new();
        for key in keys {
            if still_exists(&mut self.kernel, key.pid, Some(key.started))
                && snapshot.get(key.pid).is_some_and(|row| row.stopped)
            {
                stopped.push(key.pid);
            }
        }
        Ok(stopped)
    }

    /// Ends the run: resumes each process that `wb` stopped, and gives each
    /// process that it could not resume. When each resume succeeded, the
    /// journal ends too. When a resume failed, the journal stays, so that
    /// `wb --status` shows the stopped process after `wb` exits.
    ///
    /// [`release`](Self::release) does not end the journal, because the run
    /// continues after the stop at Ctrl-Z.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Journal::finish`].
    pub fn finish(&mut self) -> io::Result<Released> {
        let released = self.release();
        if !self.keep_journal {
            self.journal.finish()?;
        }
        Ok(released)
    }

    /// Tells the next tick to forget the CPU time of the group since the last
    /// tick, and to start with a full budget.
    ///
    /// `wb` calls it when it gets `SIGCONT` after a stop: its own stop at
    /// Ctrl-Z, or a `SIGSTOP` from outside. The group ran with no limit while
    /// `wb` was stopped, and that CPU time is not a debt. A stop that ends
    /// with no `SIGCONT` ends with a gap of more than [`STOP_GAP`], and the
    /// tick forgets that use by itself.
    pub fn restart(&mut self) {
        self.forget_use = true;
    }

    /// Gives each process that `wb` stopped and did not resume yet, in the
    /// order of the process ID.
    pub fn held(&self) -> impl Iterator<Item = ProcessKey> + '_ {
        self.held.iter().copied()
    }

    /// Records `key` in the journal, sends `SIGSTOP` to it, and holds it. The
    /// journal gets the process before the signal, so that a user can find
    /// each process that `wb` stopped. The set gets the process before the
    /// signal too, so that no unwind can lose a stop that arrived. A process
    /// that the journal cannot record gets no signal.
    ///
    /// # Errors
    ///
    /// Returns the error of the journal.
    fn stop(&mut self, key: ProcessKey) -> io::Result<()> {
        self.journal.record_stop(key)?;
        self.held.insert(key);
        if self.kernel.signal(key.pid, Signal::Stop).is_err() {
            self.held.remove(&key);
        }
        Ok(())
    }

    /// Sends `SIGCONT` to `key`, a process that `wb` holds, and lets it go.
    ///
    /// The kernel must still give the start time of `key` for its pid. A
    /// process that exited, or a pid that a new process got, gets no signal,
    /// and `wb` lets it go. A signal that the kernel refuses keeps the process
    /// held, and gives the failure. The result tells a resumed process from
    /// a process that is gone.
    fn resume(&mut self, key: ProcessKey) -> Resume {
        let same = self
            .kernel
            .task(key.pid)
            .is_some_and(|task| task.started == key.started);
        if !same {
            self.held.remove(&key);
            return Resume::Gone;
        }
        match self.kernel.signal(key.pid, Signal::Continue) {
            Ok(()) => {
                self.held.remove(&key);
                Resume::Resumed
            }
            Err(SignalError::Gone) => {
                self.held.remove(&key);
                Resume::Gone
            }
            Err(SignalError::Refused(error)) => Resume::Failed(ResumeFailure { key, error }),
        }
    }
}

impl<K: Control, J: Journal> Drop for Limiter<K, J> {
    /// Sends `SIGCONT` to each process that `wb` stopped. A panic unwinds
    /// through this drop. Each process that `wb` cannot resume gets a line on
    /// the standard error. When each resume succeeded, the journal ends, and
    /// a failure of that end is ignored. Thus each exit that unwinds deletes
    /// the run file after `wb` resumed each process.
    ///
    /// The lines go out after the last `SIGCONT`, and a failed write is
    /// ignored: a panic in a drop during an unwind aborts the process.
    fn drop(&mut self) {
        let failures = self.release().failures;
        let mut stderr = io::stderr().lock();
        for failure in failures {
            let _ = writeln!(stderr, "wb: {failure}");
        }
        if !self.keep_journal {
            let _ = self.journal.finish();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::{BTreeMap, BTreeSet};
    use std::io;
    use std::panic::{self, AssertUnwindSafe};
    use std::rc::Rc;
    use std::time::Duration;

    use super::Released;
    use super::{Control, Journal, Limiter, ResumeFailure, Signal, SignalError, Window};
    use crate::budget::Verdict;
    use crate::limit::Cores;
    use crate::meter::{ProcessKey, StartTime};
    use crate::name::ProcessName;
    use crate::rules::{Me, Skip};
    use crate::scan::{Kernel, Scanner, Task};
    use crate::snapshot::{ProcessRow, Snapshot, Uids};

    /// The user that runs `wb` in these tests.
    const USER: u32 = 501;
    /// The start time of `wb` in these tests.
    const WB_STARTED: u64 = 1_000_000_000;
    /// The process of `wb`: its parent is the shell 200.
    const ME: Me = Me {
        pid: 300,
        ppid: 200,
        uid: USER,
    };
    /// The name of the processes in these tests.
    const NAME: &str = "node";
    /// The time between two ticks in these tests.
    const TICK: Duration = Duration::from_millis(10);

    /// One process of the fake kernel.
    #[derive(Debug, Clone)]
    struct Process {
        /// The row that a scan gives.
        row: ProcessRow,
        /// The start time.
        started: StartTime,
        /// The CPU time since the start.
        cpu: Duration,
        /// Whether the process uses one core while it runs.
        busy: bool,
    }

    /// One thing that happened in the fake kernel or in the fake journal. Both
    /// write to one list, so that a test sees their order.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        /// A signal arrived.
        Signal(u32, Signal),
        /// The journal got the stop record of `key`.
        Stop(ProcessKey),
        /// The journal got a skip record.
        Skip {
            pid: u32,
            started: Option<StartTime>,
            reason: Skip,
        },
        /// The journal asked `alive` about each probe, and got these answers.
        Tidy(Vec<bool>),
        /// The journal got the end.
        Finish,
    }

    /// The state of the fake kernel.
    #[derive(Debug, Default)]
    struct State {
        /// Everything that happened, in order.
        events: Vec<Event>,
        /// The pids whose stop record the fake journal refuses.
        refuse_record: BTreeSet<u32>,
        /// The processes that the fake journal asks `alive` about in `tidy`.
        probes: Vec<(u32, Option<StartTime>)>,
        /// Each process, keyed on its pid.
        processes: BTreeMap<u32, Process>,
        /// Each signal that arrived, in order.
        log: Vec<(u32, Signal)>,
        /// The pids whose signals the kernel refuses.
        refused: BTreeSet<u32>,
        /// Whether the process list fails.
        refuse_list: bool,
        /// The pids that accept `SIGCONT` and stay stopped: something else
        /// stops them again at once.
        sticky: BTreeSet<u32>,
    }

    /// A fake kernel. Each clone shares one state, thus a test reads the
    /// state while the limiter owns its own clone.
    #[derive(Debug, Clone, Default)]
    struct Fake(Rc<RefCell<State>>);

    impl Kernel for Fake {
        fn snapshot(&mut self) -> io::Result<Snapshot> {
            if self.0.borrow().refuse_list {
                return Err(io::Error::other("no list"));
            }
            Ok(self
                .0
                .borrow()
                .processes
                .values()
                .map(|process| process.row.clone())
                .collect())
        }

        fn task(&mut self, pid: u32) -> Option<Task> {
            let state = self.0.borrow();
            let process = state.processes.get(&pid)?;
            (process.row.uids == Uids::all(USER)).then(|| Task {
                long_name: process.row.comm.clone(),
                started: process.started,
                cpu: process.cpu,
            })
        }

        fn path(&mut self, _pid: u32) -> Option<Vec<u8>> {
            None
        }

        fn signature(&mut self, _pid: u32) -> crate::rules::Signature {
            crate::rules::Signature::NotPlatform
        }
    }

    impl Control for Fake {
        fn signal(&mut self, pid: u32, signal: Signal) -> Result<(), SignalError> {
            let mut state = self.0.borrow_mut();
            if state.refused.contains(&pid) {
                return Err(SignalError::Refused(io::Error::other("refused")));
            }
            let sticky = state.sticky.contains(&pid);
            let sticky = signal == Signal::Continue && sticky;
            let process = state.processes.get_mut(&pid).ok_or(SignalError::Gone)?;
            process.row.stopped = signal == Signal::Stop || sticky;
            state.log.push((pid, signal));
            state.events.push(Event::Signal(pid, signal));
            Ok(())
        }
    }

    /// A journal that writes each call to the list of events of the fake.
    #[derive(Debug, Clone)]
    struct FakeJournal(Fake);

    impl Journal for FakeJournal {
        fn record_stop(&mut self, key: ProcessKey) -> io::Result<()> {
            let mut state = (self.0).0.borrow_mut();
            if state.refuse_record.contains(&key.pid) {
                return Err(io::Error::other("no space"));
            }
            state.events.push(Event::Stop(key));
            Ok(())
        }

        fn record_skip(
            &mut self,
            pid: u32,
            started: Option<StartTime>,
            reason: &Skip,
        ) -> io::Result<()> {
            (self.0).0.borrow_mut().events.push(Event::Skip {
                pid,
                started,
                reason: reason.clone(),
            });
            Ok(())
        }

        fn tidy(
            &mut self,
            alive: &mut dyn FnMut(u32, Option<StartTime>) -> bool,
        ) -> io::Result<()> {
            let probes = (self.0).0.borrow().probes.clone();
            if !probes.is_empty() {
                let answers = probes
                    .into_iter()
                    .map(|(pid, started)| alive(pid, started))
                    .collect();
                (self.0).0.borrow_mut().events.push(Event::Tidy(answers));
            }
            Ok(())
        }

        fn finish(&mut self) -> io::Result<()> {
            (self.0).0.borrow_mut().events.push(Event::Finish);
            Ok(())
        }
    }

    impl Fake {
        /// Gives everything that happened, in order, and keeps it.
        fn events(&self) -> Vec<Event> {
            self.0.borrow().events.clone()
        }

        /// The table of a terminal: the kernel, `launchd`, a shell, and `wb`.
        fn terminal() -> Self {
            let fake = Self::default();
            fake.add_process(0, 0, "kernel_task", Uids::all(0), false);
            fake.add_process(1, 0, "launchd", Uids::all(0), false);
            fake.add_process(200, 1, "zsh", Uids::all(USER), false);
            fake.add_process(300, 200, "wb", Uids::all(USER), false);
            fake
        }

        /// Adds a process with `launchd` as its parent, in a process group of
        /// its own.
        fn add_process(&self, pid: u32, ppid: u32, comm: &str, uids: Uids, busy: bool) {
            self.0.borrow_mut().processes.insert(
                pid,
                Process {
                    row: ProcessRow {
                        pid,
                        ppid,
                        pgid: pid,
                        stopped: false,
                        comm: comm.as_bytes().to_vec(),
                        uids,
                    },
                    started: StartTime::from_unix_micros(WB_STARTED + u64::from(pid)),
                    cpu: Duration::ZERO,
                    busy,
                },
            );
        }

        /// Adds a busy member of the name.
        fn add_busy(&self, pid: u32) {
            self.add_process(pid, 1, NAME, Uids::all(USER), true);
        }

        /// Adds an idle member of the name.
        fn add_idle(&self, pid: u32) {
            self.add_process(pid, 1, NAME, Uids::all(USER), false);
        }

        /// Lets `elapsed` of wall time pass: each busy process that runs uses
        /// that much CPU time.
        fn pass(&self, elapsed: Duration) {
            for process in self.0.borrow_mut().processes.values_mut() {
                if process.busy && !process.row.stopped {
                    process.cpu += elapsed;
                }
            }
        }

        /// Stops or continues the process `pid`, as something other than `wb`
        /// does.
        fn set_stopped(&self, pid: u32, stopped: bool) {
            if let Some(process) = self.0.borrow_mut().processes.get_mut(&pid) {
                process.row.stopped = stopped;
            }
        }

        /// Removes the process `pid`: it exited.
        fn remove(&self, pid: u32) {
            self.0.borrow_mut().processes.remove(&pid);
        }

        /// Changes the row of the process `pid`.
        fn change_row(&self, pid: u32, change: impl FnOnce(&mut ProcessRow)) {
            if let Some(process) = self.0.borrow_mut().processes.get_mut(&pid) {
                change(&mut process.row);
            }
        }

        /// Makes the kernel refuse each signal to the process `pid`, or accept
        /// them again.
        fn refuse(&self, pid: u32, refused: bool) {
            let mut state = self.0.borrow_mut();
            if refused {
                state.refused.insert(pid);
            } else {
                state.refused.remove(&pid);
            }
        }

        /// Makes the process `pid` accept `SIGCONT` and stay stopped.
        fn set_sticky(&self, pid: u32) {
            self.0.borrow_mut().sticky.insert(pid);
        }

        /// Makes the process list fail, or work again.
        fn set_refuse_list(&self, refuse: bool) {
            self.0.borrow_mut().refuse_list = refuse;
        }

        /// Gives each signal that arrived, and forgets them.
        fn take_log(&self) -> Vec<(u32, Signal)> {
            std::mem::take(&mut self.0.borrow_mut().log)
        }

        /// Gives each signal that arrived, and keeps them.
        fn log(&self) -> Vec<(u32, Signal)> {
            self.0.borrow().log.clone()
        }

        /// Tells whether the process `pid` is stopped.
        fn is_stopped(&self, pid: u32) -> bool {
            self.0
                .borrow()
                .processes
                .get(&pid)
                .is_some_and(|process| process.row.stopped)
        }
    }

    /// Makes a limiter of `cores` cores for the processes of [`NAME`].
    fn limiter(fake: &Fake, cores: f64) -> Limiter<Fake, FakeJournal> {
        Limiter::new(
            fake.clone(),
            Scanner::new(
                ProcessName::new(NAME.as_bytes()).expect("a valid name"),
                ME,
                StartTime::from_unix_micros(WB_STARTED),
                crate::rules::Policy {
                    effective_uid: 501,
                    allow_system: false,
                },
            ),
            Cores::new(cores).expect("a limit"),
            FakeJournal(fake.clone()),
        )
    }

    /// Lets one tick of wall time pass, then does one tick.
    fn tick(fake: &Fake, limiter: &mut Limiter<Fake, FakeJournal>) -> Verdict {
        fake.pass(TICK);
        limiter.tick(TICK).expect("a tick")
    }

    /// Does ticks until the decision is `verdict`, at most `most` ticks.
    fn tick_until(
        fake: &Fake,
        limiter: &mut Limiter<Fake, FakeJournal>,
        verdict: Verdict,
        most: usize,
    ) {
        for _ in 0..most {
            if tick(fake, limiter) == verdict {
                return;
            }
        }
        panic!("no {verdict:?} in {most} ticks");
    }

    /// Gives the key of the process `pid` in these tests.
    fn key_of(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            started: StartTime::from_unix_micros(WB_STARTED + u64::from(pid)),
        }
    }

    /// Gives each pid of `log` that got `signal`, in order.
    fn pids_of(log: &[(u32, Signal)], signal: Signal) -> Vec<u32> {
        log.iter()
            .filter(|(_, sent)| *sent == signal)
            .map(|(pid, _)| *pid)
            .collect()
    }

    #[test]
    fn each_process_gets_its_stop_record_before_its_first_sigstop() {
        let fake = Fake::terminal();
        for pid in [400, 401, 402] {
            fake.add_busy(pid);
        }
        let mut limiter = limiter(&fake, 1.0);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);

        let key = |pid: u32| ProcessKey {
            pid,
            started: StartTime::from_unix_micros(WB_STARTED + u64::from(pid)),
        };
        let mut expected = Vec::new();
        for pid in [400, 401, 402] {
            expected.push(Event::Stop(key(pid)));
            expected.push(Event::Signal(pid, Signal::Stop));
        }
        assert_eq!(fake.events(), expected);
    }

    #[test]
    fn a_process_that_the_journal_cannot_record_gets_no_sigstop_and_the_tick_fails() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        fake.0.borrow_mut().refuse_record.insert(401);
        let mut limiter = limiter(&fake, 0.01);

        let mut failed = None;
        for _ in 0..50 {
            fake.pass(TICK);
            if let Err(error) = limiter.tick(TICK) {
                failed = Some(error);
                break;
            }
        }

        let error = failed.expect("a tick that fails");
        assert_eq!(error.to_string(), "no space");
        assert_eq!(fake.take_log(), vec![(400, Signal::Stop)]);
        assert!(!fake.is_stopped(401));
        assert_eq!(
            limiter.held().map(|key| key.pid).collect::<Vec<_>>(),
            vec![400]
        );
    }

    #[test]
    fn each_skipped_process_reaches_the_journal_with_its_start_time_and_reason() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_idle(401);
        fake.set_stopped(401, true);
        let mut limiter = limiter(&fake, 1.0);

        tick(&fake, &mut limiter);

        assert_eq!(
            fake.events(),
            vec![Event::Skip {
                pid: 401,
                started: Some(StartTime::from_unix_micros(WB_STARTED + 401)),
                reason: Skip::Stopped,
            }]
        );
    }

    /// Does ticks until the group is stopped, and forgets what happened.
    fn stopped_group(fake: &Fake, pids: &[u32]) -> Limiter<Fake, FakeJournal> {
        for pid in pids {
            fake.add_busy(*pid);
        }
        let mut limiter = limiter(fake, 0.01);
        tick_until(fake, &mut limiter, Verdict::Stop, 50);
        fake.0.borrow_mut().events.clear();
        limiter
    }

    #[test]
    fn the_window_counts_the_wall_time_the_cpu_time_and_the_members_of_each_tick() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_idle(401);
        let mut limiter = limiter(&fake, 4.0);
        for _ in 0..5 {
            tick(&fake, &mut limiter);
        }

        let window = limiter.take_window();

        assert_eq!(window.wall, TICK * 5);
        assert_eq!(window.used, TICK * 5);
        assert_eq!(window.stopped, Duration::ZERO);
        assert_eq!(window.members, 2);
        assert_eq!(window.skipped, 0);
        assert_eq!(limiter.take_window(), Window::default());
    }

    #[test]
    fn the_window_counts_the_time_after_a_stop_as_stopped() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400]);
        let _ = limiter.take_window();
        for _ in 0..3 {
            tick(&fake, &mut limiter);
        }
        assert!(fake.is_stopped(400));

        let window = limiter.take_window();

        assert_eq!(window.wall, TICK * 3);
        assert_eq!(window.stopped, TICK * 3);
        assert_eq!(window.used, Duration::ZERO);
        assert_eq!(window.members, 1);
    }

    #[test]
    fn the_window_counts_each_skipped_process_of_the_last_tick() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_idle(401);
        fake.set_stopped(401, true);
        let mut limiter = limiter(&fake, 1.0);

        tick(&fake, &mut limiter);

        let window = limiter.take_window();
        assert_eq!(window.members, 1);
        assert_eq!(window.skipped, 1);
    }

    #[test]
    fn a_tick_whose_process_list_fails_adds_nothing_to_the_window() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        let mut limiter = limiter(&fake, 4.0);
        tick(&fake, &mut limiter);
        fake.set_refuse_list(true);

        assert!(limiter.tick(TICK).is_err());

        let window = limiter.take_window();
        assert_eq!(window.wall, TICK);
        assert_eq!(window.used, TICK);
        assert_eq!(window.stopped, Duration::ZERO);
        assert_eq!(window.members, 1);
    }

    /// After Ctrl-Z, the loop ticks again with the wall time since `fg`, but
    /// the scan gives the CPU time of the whole stop. The window must not
    /// show that use against 10 ms of wall time.
    #[test]
    fn a_tick_after_a_restart_adds_no_time_to_the_window() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400]);
        assert!(limiter.release().failures.is_empty());
        let _ = limiter.take_window();

        // wb was stopped for 10 s, and the group ran with no limit.
        fake.pass(Duration::from_secs(10));
        limiter.restart();
        tick(&fake, &mut limiter);
        let window = limiter.take_window();
        assert_eq!(window.wall, Duration::ZERO);
        assert_eq!(window.used, Duration::ZERO);
        assert_eq!(window.stopped, Duration::ZERO);
        assert_eq!(window.members, 1);

        tick(&fake, &mut limiter);
        let window = limiter.take_window();
        assert_eq!(window.wall, TICK);
        assert_eq!(window.used, TICK);
    }

    /// A debugger on macOS resumes wb with no `SIGCONT`. The tick after the
    /// gap forgets the use of the gap, thus the window does not count it.
    #[test]
    fn a_tick_after_a_gap_of_seconds_adds_no_time_to_the_window() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400]);
        let _ = limiter.take_window();

        fake.pass(Duration::from_secs(2));
        limiter.tick(Duration::from_secs(2)).expect("a tick");
        let window = limiter.take_window();
        assert_eq!(window.wall, Duration::ZERO);
        assert_eq!(window.used, Duration::ZERO);
        assert_eq!(window.stopped, Duration::ZERO);
        assert_eq!(window.members, 1);
    }

    #[test]
    fn release_gives_each_resumed_process_and_each_failure() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401, 402]);
        fake.refuse(401, true);
        fake.remove(402);

        let released = limiter.release();

        assert_eq!(released.resumed, vec![key_of(400)]);
        assert_eq!(
            released
                .failures
                .iter()
                .map(|failure| failure.key.pid)
                .collect::<Vec<_>>(),
            vec![401]
        );
    }

    /// At Ctrl-Z, wb resumes the group and stops itself, and `fg` continues
    /// the limit. A process that refused its `SIGCONT` stays stopped, and the
    /// scan skips a stopped process that wb does not hold. Thus wb must still
    /// hold that process, so that the release at the end of the run names it.
    #[test]
    fn a_process_that_refuses_its_sigcont_at_ctrl_z_is_a_failure_of_the_final_release() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401]);
        fake.refuse(401, true);

        let paused = limiter.pause();
        // fg: wb continues, and the limit continues with a full budget.
        limiter.restart();
        tick(&fake, &mut limiter);
        let released = limiter.release();

        assert_eq!(paused.resumed, vec![key_of(400)]);
        assert_eq!(
            released
                .failures
                .iter()
                .map(|failure| failure.key.pid)
                .collect::<Vec<_>>(),
            vec![401]
        );
        assert_eq!(limiter.still_stopped(&released).expect("a list"), vec![401]);
        assert_eq!(limiter.held().count(), 0);
    }

    #[test]
    fn a_release_that_absorbs_the_pause_at_ctrl_z_counts_each_process_once() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401]);
        fake.refuse(401, true);
        // The pause at Ctrl-Z, before a stop of wb that fails.
        let paused = limiter.pause();

        let mut released = limiter.release();
        released.absorb_resumed(paused.resumed);

        assert_eq!(released.resumed, vec![key_of(400)]);
        assert_eq!(
            released
                .failures
                .iter()
                .map(|failure| failure.key.pid)
                .collect::<Vec<_>>(),
            vec![401]
        );
        assert_eq!(limiter.still_stopped(&released).expect("a list"), vec![401]);
    }

    #[test]
    fn absorb_resumed_keeps_the_list_in_the_order_of_the_pid() {
        let mut released = Released {
            resumed: vec![key_of(402)],
            failures: vec![ResumeFailure {
                key: key_of(403),
                error: io::Error::other("refused"),
            }],
        };

        released.absorb_resumed(vec![key_of(400), key_of(404)]);

        assert_eq!(
            released.resumed,
            vec![key_of(400), key_of(402), key_of(404)]
        );
        assert_eq!(released.failures.len(), 1);
    }

    #[test]
    fn still_stopped_reads_the_state_after_the_release() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401, 402]);
        fake.refuse(401, true);
        fake.set_sticky(402);

        let released = limiter.release();

        assert!(released.resumed.contains(&key_of(402)));
        assert_eq!(
            limiter.still_stopped(&released).expect("a list"),
            vec![401, 402]
        );
    }

    #[test]
    fn still_stopped_gives_an_empty_list_when_each_process_runs() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401]);

        let released = limiter.release();

        assert_eq!(
            limiter.still_stopped(&released).expect("a list"),
            Vec::<u32>::new()
        );
    }

    #[test]
    fn still_stopped_reads_nothing_when_the_release_resumed_nothing() {
        let fake = Fake::terminal();
        let mut limiter = limiter(&fake, 1.0);
        fake.set_refuse_list(true);

        let still = limiter.still_stopped(&Released::default());

        assert_eq!(still.expect("no read"), Vec::<u32>::new());
    }

    #[test]
    fn still_stopped_gives_the_error_of_the_process_list() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400]);
        let released = limiter.release();
        fake.set_refuse_list(true);

        let error = limiter.still_stopped(&released).expect_err("an error");

        assert_eq!(error.to_string(), "no list");
    }

    #[test]
    fn finish_resumes_each_process_and_ends_the_journal() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401]);

        let released = limiter.finish().expect("an end");

        assert!(released.failures.is_empty());
        assert_eq!(
            released
                .resumed
                .iter()
                .map(|key| key.pid)
                .collect::<Vec<_>>(),
            vec![400, 401]
        );
        assert_eq!(
            fake.events(),
            vec![
                Event::Signal(400, Signal::Continue),
                Event::Signal(401, Signal::Continue),
                Event::Finish,
            ]
        );
    }

    #[test]
    fn finish_keeps_the_journal_when_a_resume_fails() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401]);
        fake.refuse(401, true);

        let failures = limiter.finish().expect("an end").failures;

        assert_eq!(
            failures
                .iter()
                .map(|failure| failure.key.pid)
                .collect::<Vec<_>>(),
            vec![401]
        );
        assert_eq!(fake.events(), vec![Event::Signal(400, Signal::Continue)]);
    }

    #[test]
    fn a_drop_after_a_failed_finish_keeps_the_journal() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400, 401]);
        fake.refuse(401, true);
        assert_eq!(limiter.finish().expect("an end").failures.len(), 1);

        drop(limiter);

        assert!(!fake.events().contains(&Event::Finish));
    }

    #[test]
    fn release_alone_never_ends_the_journal() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400]);

        assert!(limiter.release().failures.is_empty());

        assert!(!fake.events().contains(&Event::Finish));
    }

    #[test]
    fn a_drop_ends_the_journal_when_each_resume_succeeds() {
        let fake = Fake::terminal();
        let limiter = stopped_group(&fake, &[400, 401]);

        drop(limiter);

        assert_eq!(
            fake.events(),
            vec![
                Event::Signal(400, Signal::Continue),
                Event::Signal(401, Signal::Continue),
                Event::Finish,
            ]
        );
    }

    #[test]
    fn a_drop_keeps_the_journal_when_a_resume_fails() {
        let fake = Fake::terminal();
        let limiter = stopped_group(&fake, &[400, 401]);
        fake.refuse(401, true);

        drop(limiter);

        assert_eq!(fake.events(), vec![Event::Signal(400, Signal::Continue)]);
    }

    #[test]
    fn each_tick_asks_the_journal_to_tidy_with_the_state_of_each_process() {
        let fake = Fake::terminal();
        let mut limiter = stopped_group(&fake, &[400]);
        fake.add_process(500, 1, "other", Uids::all(USER), false);
        let started = |pid: u32| StartTime::from_unix_micros(WB_STARTED + u64::from(pid));
        fake.0.borrow_mut().probes = vec![
            (400, Some(started(400))),
            (500, Some(started(500))),
            (500, Some(StartTime::from_unix_micros(1))),
            (600, Some(started(600))),
        ];

        assert_eq!(tick(&fake, &mut limiter), Verdict::Stop);

        assert_eq!(
            fake.events(),
            vec![Event::Tidy(vec![true, true, false, false])]
        );
    }

    #[test]
    fn a_group_inside_its_limit_gets_no_signal() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_idle(401);
        let mut limiter = limiter(&fake, 1.0);
        for _ in 0..100 {
            assert_eq!(tick(&fake, &mut limiter), Verdict::Run);
        }
        assert!(fake.log().is_empty(), "{:?}", fake.log());
    }

    #[test]
    fn each_member_gets_sigstop_when_the_budget_is_below_zero() {
        let fake = Fake::terminal();
        for pid in [400, 401, 402] {
            fake.add_busy(pid);
        }
        fake.add_idle(403);
        let mut limiter = limiter(&fake, 1.0);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);

        assert_eq!(
            pids_of(&fake.take_log(), Signal::Stop),
            vec![400, 401, 402, 403]
        );
        assert_eq!(
            limiter.held().map(|key| key.pid).collect::<Vec<_>>(),
            vec![400, 401, 402, 403]
        );
    }

    #[test]
    fn each_process_that_wb_stopped_gets_sigcont_when_the_budget_recovers() {
        let fake = Fake::terminal();
        for pid in [400, 401, 402] {
            fake.add_busy(pid);
        }
        let mut limiter = limiter(&fake, 1.0);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();
        // A stopped group uses nothing, thus the budget recovers.
        tick_until(&fake, &mut limiter, Verdict::Run, 50);

        assert_eq!(
            pids_of(&fake.take_log(), Signal::Continue),
            vec![400, 401, 402]
        );
        assert_eq!(limiter.held().count(), 0);
        assert!(!fake.is_stopped(400));
    }

    #[test]
    fn three_busy_members_share_one_core() {
        let fake = Fake::terminal();
        for pid in [400, 401, 402] {
            fake.add_busy(pid);
        }
        let mut limiter = limiter(&fake, 1.0);
        let ticks = 3_000;
        for _ in 0..ticks {
            tick(&fake, &mut limiter);
        }
        let used: Duration = [400, 401, 402]
            .iter()
            .map(|&pid| fake.0.borrow().processes[&pid].cpu)
            .sum();
        let wall = TICK * ticks;
        let cores = used.as_secs_f64() / wall.as_secs_f64();
        assert!(
            (cores - 1.0).abs() < 0.02,
            "the group used {cores:.3} cores"
        );
    }

    #[test]
    fn a_new_member_while_the_group_is_stopped_gets_sigstop_at_the_next_scan() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        let mut limiter = limiter(&fake, 0.01);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        fake.add_idle(410);
        assert_eq!(tick(&fake, &mut limiter), Verdict::Stop);
        assert_eq!(fake.take_log(), vec![(410, Signal::Stop)]);
        assert!(fake.is_stopped(410));
    }

    #[test]
    fn a_new_member_while_the_group_runs_joins_the_budget() {
        let fake = Fake::terminal();
        let mut limiter = limiter(&fake, 1.0);
        for _ in 0..10 {
            assert_eq!(tick(&fake, &mut limiter), Verdict::Run);
        }
        // Two busy members start during the run: 2 cores against 1.
        fake.add_busy(400);
        fake.add_busy(401);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        assert_eq!(pids_of(&fake.take_log(), Signal::Stop), vec![400, 401]);
    }

    #[test]
    fn wb_never_sends_sigcont_to_a_process_that_something_else_stopped() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 1.0);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        tick_until(&fake, &mut limiter, Verdict::Run, 50);
        fake.take_log();

        // While the group runs, something else stops 401.
        fake.set_stopped(401, true);
        for _ in 0..500 {
            tick(&fake, &mut limiter);
        }
        let log = fake.take_log();
        assert!(
            !log.contains(&(401, Signal::Continue)),
            "wb resumed a stop of another program: {log:?}"
        );
        assert!(!log.contains(&(401, Signal::Stop)), "{log:?}");
        assert!(fake.is_stopped(401));
        drop(limiter);
        assert!(!fake.log().contains(&(401, Signal::Continue)));
        assert!(fake.is_stopped(401));
    }

    #[test]
    fn a_process_that_runs_again_is_a_member_again() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        fake.set_stopped(401, true);
        let mut limiter = limiter(&fake, 1.0);
        for _ in 0..20 {
            tick(&fake, &mut limiter);
        }
        assert!(!fake.log().iter().any(|(pid, _)| *pid == 401));

        fake.set_stopped(401, false);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        assert!(
            fake.log().contains(&(401, Signal::Stop)),
            "{:?}",
            fake.log()
        );
    }

    #[test]
    fn a_member_that_ends_leaves_the_group_and_gets_no_signal() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 0.5);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        fake.remove(401);
        tick_until(&fake, &mut limiter, Verdict::Run, 500);
        assert_eq!(fake.take_log(), vec![(400, Signal::Continue)]);
        assert_eq!(limiter.held().count(), 0);
    }

    #[test]
    fn a_reused_pid_is_not_the_process_that_wb_stopped() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 0.5);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        // 401 exits, and a new process, stopped by another program, gets its
        // pid with another start time.
        fake.remove(401);
        fake.add_idle(401);
        if let Some(process) = fake.0.borrow_mut().processes.get_mut(&401) {
            process.started = StartTime::from_unix_micros(WB_STARTED + 9_999);
        }
        fake.set_stopped(401, true);
        tick(&fake, &mut limiter);
        drop(limiter);
        let log = fake.take_log();
        assert!(!log.contains(&(401, Signal::Continue)), "{log:?}");
        assert!(fake.is_stopped(401));
    }

    #[test]
    fn a_process_that_wb_holds_gets_sigcont_at_once_when_a_rule_skips_it() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        fake.add_process(500, 1, "zsh", Uids::all(USER), false);
        let mut limiter = limiter(&fake, 0.01);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        // 401 is now a job of an interactive shell: its parent is a shell,
        // and its process group is not the group of the shell.
        fake.change_row(401, |row| row.ppid = 500);
        assert_eq!(tick(&fake, &mut limiter), Verdict::Stop);
        assert_eq!(fake.take_log(), vec![(401, Signal::Continue)]);
        assert!(!fake.is_stopped(401));
        assert_eq!(
            limiter.held().map(|key| key.pid).collect::<Vec<_>>(),
            vec![400]
        );
        // A skipped process gets no more signals.
        for _ in 0..20 {
            tick(&fake, &mut limiter);
        }
        assert!(!fake.take_log().iter().any(|(pid, _)| *pid == 401));
    }

    #[test]
    fn a_member_that_something_else_continues_while_the_group_is_stopped_gets_sigstop_again() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        let mut limiter = limiter(&fake, 0.01);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        fake.set_stopped(400, false);
        assert_eq!(tick(&fake, &mut limiter), Verdict::Stop);
        assert_eq!(fake.take_log(), vec![(400, Signal::Stop)]);
        assert_eq!(limiter.held().count(), 1);
    }

    #[test]
    fn release_resumes_each_process_that_wb_stopped() {
        let fake = Fake::terminal();
        for pid in [400, 401, 402] {
            fake.add_busy(pid);
        }
        let mut limiter = limiter(&fake, 0.01);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        assert!(limiter.release().failures.is_empty());
        assert_eq!(
            pids_of(&fake.take_log(), Signal::Continue),
            vec![400, 401, 402]
        );
        assert_eq!(limiter.held().count(), 0);
        for pid in [400, 401, 402] {
            assert!(!fake.is_stopped(pid), "{pid}");
        }
        drop(limiter);
        assert!(
            fake.log().is_empty(),
            "a drop after a release sends nothing"
        );
    }

    #[test]
    fn a_drop_resumes_each_process_that_wb_stopped() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 0.01);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        drop(limiter);
        assert_eq!(pids_of(&fake.take_log(), Signal::Continue), vec![400, 401]);
        assert!(!fake.is_stopped(400));
        assert!(!fake.is_stopped(401));
    }

    #[test]
    fn a_panic_resumes_each_process_that_wb_stopped() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let panicked = panic::catch_unwind(AssertUnwindSafe(|| {
            let mut limiter = limiter(&fake, 0.01);
            tick_until(&fake, &mut limiter, Verdict::Stop, 50);
            assert!(fake.is_stopped(400) && fake.is_stopped(401));
            panic!("a defect of wb");
        }));

        assert!(panicked.is_err());
        let log = fake.log();
        assert_eq!(
            pids_of(&log, Signal::Continue),
            vec![400, 401],
            "the unwind resumed the group: {log:?}"
        );
        assert!(!fake.is_stopped(400));
        assert!(!fake.is_stopped(401));
    }

    #[test]
    fn a_resume_that_fails_is_reported_and_wb_holds_the_process_no_more() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 0.01);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.take_log();

        fake.refuse(401, true);
        let failures = limiter.release().failures;
        assert_eq!(
            failures
                .iter()
                .map(|failure| failure.key.pid)
                .collect::<Vec<_>>(),
            vec![401]
        );
        assert_eq!(limiter.held().count(), 0);
        assert_eq!(fake.take_log(), vec![(400, Signal::Continue)]);
    }

    #[test]
    fn a_resume_failure_shows_the_pid_and_the_reason() {
        let failure = ResumeFailure {
            key: key_of(401),
            error: io::Error::other("refused"),
        };
        assert_eq!(failure.to_string(), "cannot resume pid 401: refused");
    }

    #[test]
    fn a_tick_tries_a_failed_resume_again() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        let mut limiter = limiter(&fake, 0.5);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        fake.refuse(400, true);
        tick_until(&fake, &mut limiter, Verdict::Run, 500);
        assert!(fake.is_stopped(400));
        assert_eq!(limiter.held().count(), 1, "wb keeps the process");

        fake.refuse(400, false);
        tick(&fake, &mut limiter);
        assert!(!fake.is_stopped(400));
        assert_eq!(limiter.held().count(), 0);
    }

    #[test]
    fn a_stop_that_fails_does_not_hold_the_process() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        fake.refuse(401, true);
        let mut limiter = limiter(&fake, 0.5);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        assert_eq!(
            limiter.held().map(|key| key.pid).collect::<Vec<_>>(),
            vec![400]
        );
        fake.refuse(401, false);
        drop(limiter);
        assert!(!fake.log().contains(&(401, Signal::Continue)));
    }

    #[test]
    fn a_restart_forgets_the_use_of_the_group_while_wb_was_stopped() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 1.0);
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        assert!(limiter.release().failures.is_empty());
        fake.take_log();

        // wb was stopped for 10 s, and the group ran with no limit.
        fake.pass(Duration::from_secs(10));
        limiter.restart();
        assert_eq!(
            limiter.tick(Duration::from_secs(10)).expect("a tick"),
            Verdict::Run
        );
        assert!(fake.take_log().is_empty());
        // The limit continues from a full budget.
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        assert_eq!(pids_of(&fake.take_log(), Signal::Stop), vec![400, 401]);
    }

    #[test]
    fn a_gap_of_seconds_between_two_ticks_forgets_the_use_of_the_group() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 1.0);
        assert_eq!(tick(&fake, &mut limiter), Verdict::Run);

        // A debugger on macOS stopped wb for 2 s while the group ran, and
        // resumed it with no SIGCONT, thus nothing called the restart.
        fake.pass(Duration::from_secs(2));
        assert_eq!(
            limiter.tick(Duration::from_secs(2)).expect("a tick"),
            Verdict::Run
        );
        assert!(fake.take_log().is_empty());
        // The limit continues from a full budget.
        tick_until(&fake, &mut limiter, Verdict::Stop, 50);
        assert_eq!(pids_of(&fake.take_log(), Signal::Stop), vec![400, 401]);
    }

    #[test]
    fn a_gap_below_a_second_between_two_ticks_is_a_debt() {
        let fake = Fake::terminal();
        fake.add_busy(400);
        fake.add_busy(401);
        let mut limiter = limiter(&fake, 1.0);
        assert_eq!(tick(&fake, &mut limiter), Verdict::Run);

        // A busy machine delayed wb for 500 ms while the group ran. That use
        // is a debt, thus the limit holds its average.
        fake.pass(Duration::from_millis(500));
        assert_eq!(
            limiter.tick(Duration::from_millis(500)).expect("a tick"),
            Verdict::Stop
        );
        assert_eq!(pids_of(&fake.take_log(), Signal::Stop), vec![400, 401]);
    }

    #[test]
    fn a_scan_that_fails_sends_no_signal_and_is_an_error() {
        /// A kernel that gives no list, and logs each signal.
        struct NoList(Vec<(u32, Signal)>);
        impl Kernel for NoList {
            fn snapshot(&mut self) -> io::Result<Snapshot> {
                Err(io::Error::other("no list"))
            }
            fn task(&mut self, _pid: u32) -> Option<Task> {
                None
            }
            fn path(&mut self, _pid: u32) -> Option<Vec<u8>> {
                None
            }

            fn signature(&mut self, _pid: u32) -> crate::rules::Signature {
                crate::rules::Signature::NotPlatform
            }
        }
        impl Control for NoList {
            fn signal(&mut self, pid: u32, signal: Signal) -> Result<(), SignalError> {
                self.0.push((pid, signal));
                Ok(())
            }
        }
        let mut kernel = NoList(Vec::new());
        let mut limiter = Limiter::new(
            &mut kernel,
            Scanner::new(
                ProcessName::new(NAME.as_bytes()).expect("a valid name"),
                ME,
                StartTime::from_unix_micros(WB_STARTED),
                crate::rules::Policy {
                    effective_uid: 501,
                    allow_system: false,
                },
            ),
            Cores::new(1.0).expect("a limit"),
            FakeJournal(Fake::default()),
        );
        assert!(limiter.tick(TICK).is_err());
        drop(limiter);
        assert!(kernel.0.is_empty());
    }
}
