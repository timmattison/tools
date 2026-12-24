//! The stop that nobody can decline: SIGHUP and SIGTERM.
//!
//! SIGINT is a cancel request. It sets a flag, and `prcp` asks a person to
//! confirm the cancel when it can use a terminal. SIGHUP and SIGTERM are
//! different. After a hangup, no terminal is there to answer a question, and a
//! program that sends SIGTERM answers none. So these two signals end the run:
//! `prcp` removes the destination file that is not complete, and exits with 129
//! or 143.
//!
//! # The file, not the path
//!
//! A removal takes only the file that `prcp` opened. A symlink that leads to it
//! stays, and so does a different file that a program put at its path.
//!
//! # The signal task ends the process
//!
//! A flag that the main thread reads is not sufficient, because the main thread
//! can block: in a read from a stalled mount, in a question, or in `crossterm`,
//! whose read of a closed terminal never returns. So [`FinalStop::stop`] does
//! the whole stop on the task that reads the signals.
//!
//! The signal must also arrive. The system gives it to the main thread first, and
//! a thread that waits for a stalled mount runs no handler. So the main thread
//! blocks the stop signals and SIGCONT, see [`leave_stop_signals_to_other_threads`].
//!
//! # The lock
//!
//! [`FinalStop::stop`] takes the lock of the state and never gives it back. The
//! main thread takes the same lock before each step that must not come after
//! the stop: a new destination file, a question, a change of the terminal to raw
//! mode, and the removal of the originals of a move. So no such step can come
//! between the cleanup and the end of the process.
//!
//! The main thread can also keep the lock without end, because it holds the lock
//! in a system call: the open of a destination, or the removal of a file. So a
//! final stop waits for the lock for at most [`LOCK_LIMIT`]. After that time, it
//! ends the process and looks for no incomplete file.
//!
//! # A file system that does not answer
//!
//! The removal of the incomplete file can block too. So a final stop waits for it
//! for at most [`REMOVAL_LIMIT`], and then ends the process and says that the file
//! can still be there.
//!
//! The removal and the message thus each need a thread of their own. At the time of
//! the signal, the system can refuse to make one, so [`FinalStop::new`] starts both.
//!
//! The end of the process is not always possible. A FUSE file system, for example
//! `sshfs`, holds a process in a call that its server did not answer, also after
//! SIGKILL.
//!
//! # The removal of a move
//!
//! A move that stops in the middle of its removal leaves each source in two
//! parts. So a stop before the removal removes no original, and a stop after the
//! start of the removal waits for its end. The exit status is the same.
//! [`FinalStop::start_removal`] is the border between the two. It takes the result
//! of the final check, so no removal can start before the check.
//!
//! The same border holds for a cancel request. A move that a person canceled before
//! the removal removes no original. A request after the start has no effect.

use crate::landing::Action;
use crate::move_gate::CheckedRun;
use crate::node_identity::NodeIdentity;
use crate::terminal;
use std::ffi::c_int;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, Write};
#[cfg(unix)]
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, MutexGuard, PoisonError, TryLockError};
use std::thread;
use std::time::{Duration, Instant};

/// The hangup. `libc` has no SIGHUP on Windows, and POSIX fixes the number.
const SIGHUP: c_int = 1;

/// The polite kill. POSIX fixes the number.
const SIGTERM: c_int = 15;

/// How long the end of the process waits for its message. A full pipe and a
/// stopped terminal take no text, and they must not keep the process alive.
const MESSAGE_LIMIT: Duration = Duration::from_secs(1);

/// How long a final stop waits for the lock. The main thread can block in a
/// system call while it holds the lock.
const LOCK_LIMIT: Duration = Duration::from_secs(1);

/// How long a final stop waits for the removal of the incomplete file.
const REMOVAL_LIMIT: Duration = Duration::from_secs(1);

/// The pause between two tries of a final stop to take the lock.
const LOCK_PAUSE: Duration = Duration::from_millis(5);

/// What a final stop says when it cannot take the lock.
const NO_LOOK_FOR_AN_INCOMPLETE_FILE: &str =
    "prcp did not look for an incomplete file, because the file system does not answer.\n\
     Do a check of the destination before you use it.";

/// What a move that stopped early says about its sources.
pub(crate) const NO_SOURCE_REMOVED_AFTER_STOP: &str =
    "No source was removed, because the run stopped before the end.";

/// The state of the run that decides what a final stop does.
#[derive(Debug)]
pub(crate) struct FinalStop {
    action: Action,
    /// The cancel request of the run, see [`Self::cancel_request`].
    cancel: Arc<AtomicBool>,
    state: Mutex<State>,
    /// Removes the incomplete file. A removal can block this thread without end.
    remover: StandbyThread,
    /// Writes the message. It is not `remover`, because the message must come also
    /// when the removal blocks.
    messenger: StandbyThread,
}

/// What the lock of a [`FinalStop`] protects.
#[derive(Debug, Default)]
struct State {
    /// The destination file that the run makes or checks now. It is not proven.
    unfinished: Option<Unfinished>,
    /// How far the removal of the originals is.
    removal: RemovalState,
}

/// The destination file that the run makes or checks now, as the system knows it.
#[derive(Debug)]
struct Unfinished {
    /// The path of the file itself. A symlink that leads to it is not part of the path.
    path: PathBuf,
    /// The open file, which the copy shares. It gives the identity at the time of the removal,
    /// because the FAT driver of macOS changes the inode number when a file gets its data.
    /// `None` when the file system gives no identity. The path alone then names the file.
    file: Option<Arc<File>>,
}

impl Unfinished {
    /// Describe the open `file` that `path` leads to.
    ///
    /// Return `None` for a special file, for example a FIFO or `/dev/null`,
    /// because the run did not make it.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when it cannot describe the open file.
    fn of(path: &Path, file: &Arc<File>) -> io::Result<Option<Self>> {
        let metadata = file.metadata()?;
        if !metadata.is_file() {
            return Ok(None);
        }
        let has_identity = NodeIdentity::of(&metadata).is_some();
        Ok(Some(Self {
            path: fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf()),
            file: has_identity.then(|| Arc::clone(file)),
        }))
    }

    /// Remove the file, but only when its path still holds it.
    fn remove(self) -> Cleanup {
        self.remove_by(NodeIdentity::of)
    }

    /// [`Self::remove`], with `identity_of` as the reader of each identity.
    fn remove_by(self, identity_of: impl Fn(&fs::Metadata) -> Option<NodeIdentity>) -> Cleanup {
        let outcome = match self.is_at_its_path(identity_of) {
            Ok(false) => Outcome::Replaced,
            Ok(true) => match fs::remove_file(&self.path) {
                Ok(()) => Outcome::Removed,
                Err(error) => Outcome::Failed(error),
            },
            Err(error) => Outcome::Failed(error),
        };
        Cleanup {
            path: self.path,
            outcome,
        }
    }

    /// Return true when the path still holds the file. The two identities are of the same
    /// moment.
    fn is_at_its_path(
        &self,
        identity_of: impl Fn(&fs::Metadata) -> Option<NodeIdentity>,
    ) -> io::Result<bool> {
        let Some(file) = &self.file else {
            return Ok(true);
        };
        let at_path = fs::symlink_metadata(&self.path)?;
        Ok(identity_of(&at_path) == identity_of(&file.metadata()?))
    }

    /// Remove the file with `remove` on `remover`, but wait for at most `limit`,
    /// because a file system that does not answer blocks a removal without end.
    fn remove_within(
        self,
        remover: &StandbyThread,
        limit: Duration,
        remove: impl FnOnce(Self) -> Cleanup + Send + 'static,
    ) -> Cleanup {
        let path = self.path.clone();
        remover
            .answer_within(limit, move || remove(self))
            .unwrap_or(Cleanup {
                path,
                outcome: Outcome::NoAnswer,
            })
    }
}

/// What happened to the destination file that was not complete. The text of
/// this value tells it to the person.
#[derive(Debug)]
#[must_use = "the person must learn what happened to the incomplete file"]
pub(crate) struct Cleanup {
    path: PathBuf,
    outcome: Outcome,
}

/// The result of one removal.
#[derive(Debug)]
enum Outcome {
    Removed,
    /// The path holds a different file, which stays.
    Replaced,
    /// The removal did not end in its time.
    NoAnswer,
    Failed(io::Error),
}

impl fmt::Display for Cleanup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let path = self.path.display();
        match &self.outcome {
            Outcome::Removed => write!(formatter, "prcp removed the incomplete file '{path}'."),
            Outcome::Replaced => write!(
                formatter,
                "The path '{path}' now holds a different file, so prcp did not remove it.\n\
                 Make sure that this file is complete before you use it."
            ),
            Outcome::NoAnswer => write!(
                formatter,
                "prcp could not remove the incomplete file '{path}' in time, so the file can still be there.\n\
                 Do a check of the destination before you use it."
            ),
            Outcome::Failed(error) if error.kind() == io::ErrorKind::NotFound => {
                write!(formatter, "The incomplete file '{path}' is already gone.")
            }
            Outcome::Failed(error) => write!(
                formatter,
                "The incomplete file '{path}' is still there: {error}.\n\
                 Remove it before you use the destination."
            ),
        }
    }
}

/// How far the removal of the originals is.
#[derive(Debug, Default)]
enum RemovalState {
    /// Each original is still there.
    #[default]
    NotStarted,
    /// The removal runs. It holds the first signal that arrived since its start.
    Running(Option<c_int>),
    /// The removal came to its end.
    Done,
}

/// What a final stop finds when it starts.
#[derive(Debug)]
enum StopStart<'a> {
    /// The stop has the lock, and the main thread cannot go on.
    Locked(MutexGuard<'a, State>),
    /// The removal of the originals runs, and [`Removal::end`] ends the process.
    RemovalRuns,
    /// The main thread keeps the lock, for example in a system call that does not return.
    LockNotAvailable,
}

/// The time in which the run makes one destination file and checks it. After the
/// drop, a final stop keeps that file.
#[must_use = "a final stop keeps the destination file after the drop of this value"]
pub(crate) struct DestinationWatch<'a>(&'a FinalStop);

impl Drop for DestinationWatch<'_> {
    fn drop(&mut self) {
        self.0.lock().unfinished = None;
    }
}

/// The permission to remove originals. A final stop waits until its end.
#[must_use = "a final stop waits until the end of the removal"]
pub(crate) struct Removal<'a>(&'a FinalStop);

impl Removal<'_> {
    /// End the removal. If a signal arrived since its start, show the lines of
    /// `report` and end the process with the exit status of that signal.
    pub(crate) fn end(self, report: &[String]) {
        let mut state = self.0.lock();
        if let Some(signal) = state.end_removal() {
            let lines: String = report.iter().flat_map(|line| ["\n", line]).collect();
            self.0
                .end_process(signal, &(stop_message(signal, None) + &lines));
        }
    }
}

impl State {
    /// Set the removal to its end, and give the first signal since its start.
    #[must_use = "the process must end with the exit status of this signal"]
    fn end_removal(&mut self) -> Option<c_int> {
        match std::mem::replace(&mut self.removal, RemovalState::Done) {
            RemovalState::Running(first) => first,
            RemovalState::NotStarted | RemovalState::Done => None,
        }
    }
}

impl FinalStop {
    /// Make the state of a run that has made no file yet, and start the threads
    /// that a final stop needs.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when it makes no thread.
    pub(crate) fn new(action: Action) -> io::Result<Self> {
        Ok(Self {
            action,
            cancel: Arc::default(),
            state: Mutex::default(),
            remover: StandbyThread::start()?,
            messenger: StandbyThread::start()?,
        })
    }

    /// Give the flag of the cancel request. SIGINT and the Ctrl-C key set it, and a
    /// person who declines the cancel clears it.
    pub(crate) fn cancel_request(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    /// Tell whether a cancel request keeps each original of a move. A copy removes
    /// nothing, so the answer for a copy is always no.
    pub(crate) fn cancels_the_move(&self) -> bool {
        self.action == Action::Move && self.cancel.load(Ordering::SeqCst)
    }

    /// Take the lock. When a final stop has it, this call never returns, because
    /// the process ends.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Take the lock, but wait for at most `limit`. Return `None` when the lock
    /// stays taken.
    fn lock_within(&self, limit: Duration) -> Option<MutexGuard<'_, State>> {
        let start = Instant::now();
        loop {
            match self.state.try_lock() {
                Ok(state) => return Some(state),
                Err(TryLockError::Poisoned(error)) => return Some(error.into_inner()),
                Err(TryLockError::WouldBlock) if start.elapsed() >= limit => return None,
                Err(TryLockError::WouldBlock) => thread::sleep(LOCK_PAUSE),
            }
        }
    }

    /// Return when no final stop is in progress. Call this before each question,
    /// so that a run that ends asks nothing.
    pub(crate) fn wait_if_stopping(&self) {
        drop(self.lock());
    }

    /// Change the terminal to raw mode, but not in the background, and not after a
    /// final stop gave the terminal back. Return true when the terminal is in raw
    /// mode.
    pub(crate) fn enable_raw_mode(&self) -> bool {
        let _state = self.lock();
        terminal::enter_raw_mode()
    }

    /// Start the watch of one destination file. Take it before the copy, and hold
    /// it until the Blake3 check of the file has its result.
    pub(crate) fn watch_destination(&self) -> DestinationWatch<'_> {
        DestinationWatch(self)
    }

    /// Make the destination file, or empty an old one. From now on, a final stop
    /// removes it, until the [`DestinationWatch`] of the caller ends. It removes
    /// no special file.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when it cannot make or describe the file.
    /// A final stop then removes nothing.
    pub(crate) fn create_destination(&self, path: &Path) -> io::Result<Arc<File>> {
        let mut state = self.lock();
        let file = Arc::new(File::create(path)?);
        state.unfinished = Unfinished::of(path, &file)?;
        Ok(file)
    }

    /// Remove the destination file that is not complete, if there is one.
    pub(crate) fn remove_unfinished(&self) -> Option<Cleanup> {
        self.lock().unfinished.take().map(Unfinished::remove)
    }

    /// Start the removal of the originals. Return `None` when a person canceled the
    /// move, and then remove nothing. When a final stop is in progress, this call
    /// never returns, because the process ends.
    ///
    /// The caller must have the result of the final check, thus no removal can
    /// start before the check.
    pub(crate) fn start_removal(&self, _checked: &CheckedRun<'_>) -> Option<Removal<'_>> {
        let mut state = self.lock();
        if self.cancels_the_move() {
            return None;
        }
        state.removal = RemovalState::Running(None);
        Some(Removal(self))
    }

    /// Start a final stop, and take the lock that holds the main thread back.
    /// Wait for the lock for at most `limit`.
    ///
    /// When the removal of the originals runs, the state keeps the first signal,
    /// and [`Removal::end`] ends the process.
    fn begin_stop(&self, signal: c_int, limit: Duration) -> StopStart<'_> {
        let Some(mut state) = self.lock_within(limit) else {
            return StopStart::LockNotAvailable;
        };
        if let RemovalState::Running(first) = &mut state.removal {
            first.get_or_insert(signal);
            return StopStart::RemovalRuns;
        }
        StopStart::Locked(state)
    }

    /// Obey SIGHUP or SIGTERM: remove the destination file that is not
    /// complete, give the terminal back, and end the process.
    ///
    /// The removal of the file comes before the message, so a terminal that takes
    /// no text cannot stop it. This function returns only when the removal of the
    /// originals runs, see [`Self::start_removal`].
    ///
    /// When the lock stays taken for [`LOCK_LIMIT`], this function removes no
    /// file, says so, and ends the process.
    pub(crate) fn stop(&self, signal: c_int) {
        let mut state = match self.begin_stop(signal, LOCK_LIMIT) {
            StopStart::Locked(state) => state,
            StopStart::RemovalRuns => return,
            StopStart::LockNotAvailable => self.end_process(signal, &blocked_message(signal)),
        };
        let cleanup = state
            .unfinished
            .take()
            .map(|file| file.remove_within(&self.remover, REMOVAL_LIMIT, Unfinished::remove));
        let mut message = stop_message(signal, cleanup.as_ref());
        if self.action == Action::Move && matches!(state.removal, RemovalState::NotStarted) {
            message.push('\n');
            message.push_str(NO_SOURCE_REMOVED_AFTER_STOP);
        }
        self.end_process(signal, &message)
    }

    /// Give the terminal back, show `message`, and end the process with the exit
    /// status of `signal`.
    fn end_process(&self, signal: c_int, message: &str) -> ! {
        terminal::leave_raw_mode();
        self.tell(message);
        std::process::exit(stopsignals::exit_status(signal))
    }

    /// Write `message` to standard error, and wait for at most [`MESSAGE_LIMIT`].
    ///
    /// The write can block without end. The main thread can also hold the lock of
    /// standard error in such a write.
    fn tell(&self, message: &str) {
        let text = format!("\n{message}\n");
        let _ = self.messenger.answer_within(MESSAGE_LIMIT, move || {
            io::stderr().write_all(text.as_bytes())
        });
    }
}

/// The work that a [`StandbyThread`] does.
type Work = Box<dyn FnOnce() + Send>;

/// A thread that waits for work, so that the work needs no new thread. It ends
/// when this value is gone and its last work is done.
#[derive(Debug)]
struct StandbyThread(mpsc::Sender<Work>);

impl StandbyThread {
    /// Start the thread.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when it makes no thread.
    fn start() -> io::Result<Self> {
        let (give, take) = mpsc::channel::<Work>();
        thread::Builder::new().spawn(move || take.into_iter().for_each(|work| work()))?;
        Ok(Self(give))
    }

    /// Do `work` on this thread, and give its result. Return `None` when the result
    /// does not come in `limit`.
    fn answer_within<T: Send + 'static>(
        &self,
        limit: Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<T> {
        let (answer, wait) = mpsc::channel();
        let work = move || {
            let _ = answer.send(work());
        };
        self.0.send(Box::new(work)).ok()?;
        wait.recv_timeout(limit).ok()
    }
}

/// Block each stop signal and SIGCONT on the thread that calls this function, so
/// that the system gives them to a different thread of the process.
///
/// A stop signal that arrives while the process is suspended waits on the thread
/// that will take it. On macOS, SIGCONT wakes only the thread that takes SIGCONT.
/// So one thread must take both, or the stop signal has no effect. A SIGCONT that
/// a thread blocks still continues the process.
///
/// Call this on the main thread after the start of the runtime. A new thread gets
/// the mask of the thread that starts it, so an earlier call blocks the signals on
/// the worker threads too, and then no thread takes them.
///
/// # Errors
///
/// Returns the error of the system when it does not change the mask.
#[cfg(unix)]
pub(crate) fn leave_stop_signals_to_other_threads() -> io::Result<()> {
    let mut signals = MaybeUninit::<libc::sigset_t>::uninit();
    // SAFETY: `sigemptyset` makes the set complete before any other call reads it,
    // and each pointer points at that live variable. A null pointer asks for no
    // copy of the old mask.
    let error = unsafe {
        libc::sigemptyset(signals.as_mut_ptr());
        for signal in stopsignals::STOP_SIGNALS.into_iter().chain([libc::SIGCONT]) {
            libc::sigaddset(signals.as_mut_ptr(), signal);
        }
        libc::pthread_sigmask(libc::SIG_BLOCK, signals.as_ptr(), std::ptr::null_mut())
    };
    if error == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error))
    }
}

/// A platform with no Unix signals gives none to a thread.
///
/// # Errors
///
/// Returns no error on this platform.
#[cfg(not(unix))]
pub(crate) fn leave_stop_signals_to_other_threads() -> io::Result<()> {
    Ok(())
}

/// Write the message of a final stop. `cleanup` tells what happened to the
/// destination file that was not complete.
fn stop_message(signal: c_int, cleanup: Option<&Cleanup>) -> String {
    let stopped = format!("prcp stopped because of {}.", signal_name(signal));
    let Some(cleanup) = cleanup else {
        return stopped;
    };
    let cleanup = cleanup.to_string();
    // A text of two lines starts on a line of its own.
    let gap = if cleanup.contains('\n') { '\n' } else { ' ' };
    format!("{stopped}{gap}{cleanup}")
}

/// Write the message of a final stop that cannot take the lock.
fn blocked_message(signal: c_int) -> String {
    format!(
        "{}\n{NO_LOOK_FOR_AN_INCOMPLETE_FILE}",
        stop_message(signal, None)
    )
}

/// Give the name of a signal that stops the run.
fn signal_name(signal: c_int) -> String {
    match signal {
        SIGHUP => "SIGHUP".to_string(),
        SIGTERM => "SIGTERM".to_string(),
        other => format!("signal {other}"),
    }
}

#[cfg(test)]
#[expect(
    clippy::unwrap_used,
    reason = "tests use unwrap for brevity and clear failure messages"
)]
mod tests {
    use super::*;
    use crate::move_gate::RunLedger;
    use crate::plan::CopyPlan;
    use tempfile::TempDir;

    /// How long a wait of a test lasts. It bounds a hang.
    const HANG_LIMIT: Duration = Duration::from_secs(60);

    /// Start the removal of a run that has no sources.
    fn start_empty_removal(final_stop: &FinalStop) -> Option<Removal<'_>> {
        let plan = CopyPlan::build(&[], Path::new("unused"), false).unwrap();
        let checked = RunLedger::new(&plan, final_stop.action).check();
        final_stop.start_removal(&checked)
    }

    // `start_removal` takes the lock first, so the lock is what keeps each original.
    #[test]
    fn a_stop_before_the_removal_holds_the_lock_so_no_removal_starts() {
        let final_stop = FinalStop::new(Action::Move).unwrap();

        let stop = final_stop.begin_stop(SIGTERM, Duration::ZERO);

        assert!(
            matches!(stop, StopStart::Locked(_)),
            "the stop must not wait"
        );
        assert!(final_stop.state.try_lock().is_err());
    }

    #[test]
    fn a_stop_during_the_removal_waits_and_keeps_the_first_signal() {
        let final_stop = FinalStop::new(Action::Move).unwrap();
        let _removal = start_empty_removal(&final_stop).unwrap();

        for signal in [SIGHUP, SIGTERM] {
            assert!(matches!(
                final_stop.begin_stop(signal, Duration::ZERO),
                StopStart::RemovalRuns
            ));
        }

        assert_eq!(final_stop.lock().end_removal(), Some(SIGHUP));
    }

    #[test]
    fn a_stop_after_the_removal_does_not_wait() {
        let final_stop = FinalStop::new(Action::Move).unwrap();
        start_empty_removal(&final_stop).unwrap().end(&[]);

        assert!(matches!(
            final_stop.begin_stop(SIGTERM, Duration::ZERO),
            StopStart::Locked(_)
        ));
    }

    // This is a SIGINT during the final check. No event shows when a real signal
    // reaches the flag, so the test sets the flag itself.
    #[test]
    fn a_cancel_after_the_check_of_a_move_starts_no_removal() {
        let final_stop = FinalStop::new(Action::Move).unwrap();
        final_stop.cancel_request().store(true, Ordering::SeqCst);

        assert!(start_empty_removal(&final_stop).is_none());

        assert!(
            matches!(
                final_stop.begin_stop(SIGTERM, Duration::ZERO),
                StopStart::Locked(_)
            ),
            "a stop must not wait for a removal that did not start"
        );
    }

    #[test]
    fn a_cancel_after_the_check_of_a_copy_has_no_effect() {
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        final_stop.cancel_request().store(true, Ordering::SeqCst);

        assert!(start_empty_removal(&final_stop).is_some());
    }

    #[test]
    fn a_stop_does_not_wait_without_end_for_a_lock_that_stays_taken() {
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        let _taken = final_stop.lock();

        assert!(matches!(
            final_stop.begin_stop(SIGTERM, Duration::ZERO),
            StopStart::LockNotAvailable
        ));
    }

    #[test]
    fn a_stop_takes_the_lock_that_a_panic_poisoned() {
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        thread::scope(|scope| {
            let panicked = scope.spawn(|| {
                let _state = final_stop.lock();
                std::panic::resume_unwind(Box::new("a panic with the lock"));
            });
            assert!(panicked.join().is_err());
        });
        assert!(final_stop.state.is_poisoned());

        assert!(matches!(
            final_stop.begin_stop(SIGTERM, Duration::ZERO),
            StopStart::Locked(_)
        ));
    }

    #[test]
    fn a_final_stop_knows_the_destination_only_during_its_watch() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("destination");
        let final_stop = FinalStop::new(Action::Copy).unwrap();

        let watch = final_stop.watch_destination();
        final_stop.create_destination(&path).unwrap();
        assert_eq!(
            final_stop.lock().unfinished.as_ref().map(|file| &file.path),
            Some(&path.canonicalize().unwrap())
        );

        drop(watch);
        assert!(final_stop.lock().unfinished.is_none());
    }

    #[test]
    fn a_destination_that_the_system_does_not_make_is_not_removed() {
        let temp = TempDir::new().unwrap();
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        let _watch = final_stop.watch_destination();

        final_stop.create_destination(temp.path()).unwrap_err();

        assert!(final_stop.lock().unfinished.is_none());
    }

    #[test]
    fn a_file_that_replaced_the_destination_is_not_removed() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("destination");
        let other = temp.path().join("other");
        fs::write(&other, "complete").unwrap();
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        let _watch = final_stop.watch_destination();
        let _file = final_stop.create_destination(&path).unwrap();
        fs::rename(&other, &path).unwrap();

        let cleanup = final_stop.remove_unfinished().unwrap().to_string();

        assert_eq!(fs::read_to_string(&path).ok().as_deref(), Some("complete"));
        let path = path.canonicalize().unwrap();
        assert_eq!(
            cleanup,
            format!(
                "The path '{}' now holds a different file, so prcp did not remove it.\n\
                 Make sure that this file is complete before you use it.",
                path.display()
            )
        );
    }

    // The FAT driver of macOS makes the inode number of a file from the place of its
    // data. So the number changes when an empty file gets its first byte.
    #[cfg(unix)]
    #[test]
    fn a_file_whose_inode_number_changes_with_its_first_byte_is_removed() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("destination");
        let mut file = Arc::new(File::create(&path).unwrap());
        let unfinished = Unfinished::of(&path, &file).unwrap().unwrap();
        file.write_all(b"data").unwrap();
        let with_data = NodeIdentity::of_node(temp.path()).unwrap();

        let cleanup = unfinished.remove_by(|node| {
            if node.len() == 0 {
                NodeIdentity::of(node)
            } else {
                with_data
            }
        });

        assert!(matches!(cleanup.outcome, Outcome::Removed), "{cleanup}");
        assert!(!path.exists());
    }

    #[test]
    fn a_stop_does_not_wait_without_end_for_a_removal_that_blocks() {
        let unfinished = Unfinished {
            path: PathBuf::from("/dest/a"),
            file: None,
        };
        // The sender lives until the end of the test, so nothing ends the removal.
        let (_sender, never) = mpsc::channel::<()>();

        let remover = StandbyThread::start().unwrap();
        let cleanup = unfinished.remove_within(&remover, Duration::ZERO, move |file| {
            let _ = never.recv_timeout(HANG_LIMIT);
            Cleanup {
                path: file.path,
                outcome: Outcome::Removed,
            }
        });

        assert_eq!(
            stop_message(SIGTERM, Some(&cleanup)),
            "prcp stopped because of SIGTERM.\n\
             prcp could not remove the incomplete file '/dest/a' in time, so the file can still be there.\n\
             Do a check of the destination before you use it."
        );
    }

    #[test]
    fn a_removal_that_blocks_does_not_hold_the_message() {
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        // The sender lives until the end of the test, so nothing ends the removal.
        let (_sender, never) = mpsc::channel::<()>();
        let blocked = final_stop
            .remover
            .answer_within(Duration::ZERO, move || never.recv().is_ok());
        assert_eq!(blocked, None);

        let told = final_stop.messenger.answer_within(HANG_LIMIT, || "told");

        assert_eq!(told, Some("told"));
    }

    #[test]
    fn a_removal_that_does_not_block_gives_its_result() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("destination");
        let file = Arc::new(File::create(&path).unwrap());
        let unfinished = Unfinished::of(&path, &file).unwrap().unwrap();

        let remover = StandbyThread::start().unwrap();
        let cleanup = unfinished.remove_within(&remover, HANG_LIMIT, Unfinished::remove);

        assert!(matches!(cleanup.outcome, Outcome::Removed), "{cleanup}");
        assert!(!path.exists());
    }

    // This test must never call a removal: the path is a device of the system.
    #[cfg(unix)]
    #[test]
    fn a_special_file_is_not_a_file_to_remove() {
        let final_stop = FinalStop::new(Action::Copy).unwrap();
        let _watch = final_stop.watch_destination();

        final_stop
            .create_destination(Path::new("/dev/null"))
            .unwrap();

        assert!(final_stop.lock().unfinished.is_none());
    }

    #[test]
    fn the_message_of_a_blocked_stop_asks_for_a_check_of_the_destination() {
        assert_eq!(
            blocked_message(SIGTERM),
            "prcp stopped because of SIGTERM.\n\
             prcp did not look for an incomplete file, because the file system does not answer.\n\
             Do a check of the destination before you use it."
        );
    }

    #[test]
    fn the_message_names_the_file_that_the_stop_could_not_remove() {
        let error = io::Error::from(io::ErrorKind::PermissionDenied);

        let cleanup = Cleanup {
            path: PathBuf::from("/dest/a"),
            outcome: Outcome::Failed(error),
        };

        let message = stop_message(SIGTERM, Some(&cleanup));

        assert_eq!(
            message,
            "prcp stopped because of SIGTERM.\n\
             The incomplete file '/dest/a' is still there: permission denied.\n\
             Remove it before you use the destination."
        );
    }
}
