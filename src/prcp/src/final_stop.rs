//! The stop that nobody can decline: SIGHUP and SIGTERM.
//!
//! SIGINT is a cancel request. It sets a flag, and `prcp` asks a person to
//! confirm the cancel when it can use a terminal. SIGHUP and SIGTERM are
//! different. After a hangup, no terminal is there to answer a question, and a
//! program that sends SIGTERM answers none. So these two signals end the run:
//! `prcp` removes the destination file that is not complete, and exits with 129
//! or 143.
//!
//! # The signal task ends the process
//!
//! A flag that the main thread reads is not sufficient, because the main thread
//! can block: in a read from a stalled mount, in a question, or in `crossterm`,
//! whose read of a closed terminal never returns. So [`FinalStop::stop`] does
//! the whole stop on the task that reads the signals.
//!
//! # The lock
//!
//! [`FinalStop::stop`] takes the lock of the state and never gives it back. The
//! main thread takes the same lock before each step that must not come after
//! the stop: a new destination file, a question, a change of the terminal to raw
//! mode, and the removal of the originals of a move. So no such step can come
//! between the cleanup and the end of the process.
//!
//! # The removal of a move
//!
//! A move that stops in the middle of its removal leaves each source in two
//! parts. So a stop before the removal removes no original, and a stop after the
//! start of the removal waits for its end. The exit status is the same.
//! [`FinalStop::start_removal`] is the border between the two. It takes the result
//! of the final check, so no removal can start before the check.

use crate::landing::Action;
use crate::move_gate::CheckedRun;
use crate::terminal;
use std::ffi::c_int;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

/// The hangup. `libc` has no SIGHUP on Windows, and POSIX fixes the number.
const SIGHUP: c_int = 1;

/// The polite kill. POSIX fixes the number.
const SIGTERM: c_int = 15;

/// How long the end of the process waits for its message. A full pipe and a
/// stopped terminal take no text, and they must not keep the process alive.
const MESSAGE_LIMIT: Duration = Duration::from_secs(1);

/// What a move that stopped early says about its sources.
pub(crate) const NO_SOURCE_REMOVED_AFTER_STOP: &str =
    "No source was removed, because the run stopped before the end.";

/// The state of the run that decides what a final stop does.
#[derive(Debug)]
pub(crate) struct FinalStop {
    action: Action,
    state: Mutex<State>,
}

/// What the lock of a [`FinalStop`] protects.
#[derive(Debug, Default)]
struct State {
    /// The destination file that the run makes or checks now. It is not proven.
    unfinished: Option<PathBuf>,
    /// How far the removal of the originals is.
    removal: RemovalState,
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
            end_process(signal, &(stop_message(signal, None) + &lines));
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
    /// Make the state of a run that has made no file yet.
    pub(crate) fn new(action: Action) -> Self {
        Self {
            action,
            state: Mutex::default(),
        }
    }

    /// Take the lock. When a final stop has it, this call never returns, because
    /// the process ends.
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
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
    /// removes it, until the [`DestinationWatch`] of the caller ends.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when it cannot make the file. A final
    /// stop then removes nothing.
    pub(crate) fn create_destination(&self, path: &Path) -> io::Result<File> {
        let mut state = self.lock();
        let file = File::create(path)?;
        state.unfinished = Some(path.to_path_buf());
        Ok(file)
    }

    /// Remove the destination file that is not complete, if there is one.
    pub(crate) fn remove_unfinished(&self) {
        if let Some(path) = self.lock().unfinished.take() {
            // The caller already ends the copy for a different reason.
            let _ = fs::remove_file(path);
        }
    }

    /// Start the removal of the originals. When a final stop is in progress, this
    /// call never returns, because the process ends.
    ///
    /// The caller must have the result of the final check, thus no removal can
    /// start before the check.
    pub(crate) fn start_removal(&self, _checked: &CheckedRun<'_>) -> Removal<'_> {
        self.lock().removal = RemovalState::Running(None);
        Removal(self)
    }

    /// Start a final stop, and give the lock that holds the main thread back.
    ///
    /// Return `None` when the removal of the originals runs. The state then keeps
    /// the first signal, and [`Removal::end`] ends the process.
    fn begin_stop(&self, signal: c_int) -> Option<MutexGuard<'_, State>> {
        let mut state = self.lock();
        if let RemovalState::Running(first) = &mut state.removal {
            first.get_or_insert(signal);
            return None;
        }
        Some(state)
    }

    /// Obey SIGHUP or SIGTERM: remove the destination file that is not
    /// complete, give the terminal back, and end the process.
    ///
    /// The removal of the file comes before the message, so a terminal that takes
    /// no text cannot stop it. This function returns only when the removal of the
    /// originals runs, see [`Self::start_removal`].
    pub(crate) fn stop(&self, signal: c_int) {
        let Some(mut state) = self.begin_stop(signal) else {
            return;
        };
        let unfinished = state.unfinished.take().map(|path| {
            let result = fs::remove_file(&path);
            (path, result)
        });
        let mut message = stop_message(signal, unfinished);
        if self.action == Action::Move && matches!(state.removal, RemovalState::NotStarted) {
            message.push('\n');
            message.push_str(NO_SOURCE_REMOVED_AFTER_STOP);
        }
        end_process(signal, &message)
    }
}

/// Write the message of a final stop. `unfinished` holds the destination file
/// that was not complete, with the result of its removal.
fn stop_message(signal: c_int, unfinished: Option<(PathBuf, io::Result<()>)>) -> String {
    let stopped = format!("prcp stopped because of {}.", signal_name(signal));
    let Some((path, result)) = unfinished else {
        return stopped;
    };
    let path = path.display();
    match result {
        Ok(()) => format!("{stopped} It removed the incomplete file '{path}'."),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            format!("{stopped} The incomplete file '{path}' is already gone.")
        }
        Err(error) => format!(
            "{stopped}\nThe incomplete file '{path}' is still there: {error}.\n\
             Remove it before you use the destination."
        ),
    }
}

/// Give the name of a signal that stops the run.
fn signal_name(signal: c_int) -> String {
    match signal {
        SIGHUP => "SIGHUP".to_string(),
        SIGTERM => "SIGTERM".to_string(),
        other => format!("signal {other}"),
    }
}

/// Give the terminal back, show `message`, and end the process with the exit
/// status of `signal`.
fn end_process(signal: c_int, message: &str) -> ! {
    terminal::leave_raw_mode();
    tell(message);
    std::process::exit(stopsignals::exit_status(signal))
}

/// Write `message` to standard error, and wait for at most [`MESSAGE_LIMIT`].
///
/// The write has a thread of its own, because it can block without end. The
/// main thread can also hold the lock of standard error in such a write.
fn tell(message: &str) {
    let text = format!("\n{message}\n");
    let (written, wait) = mpsc::channel();
    let writer = thread::Builder::new().spawn(move || {
        let _ = io::stderr().write_all(text.as_bytes());
        let _ = written.send(());
    });
    if writer.is_ok() {
        let _ = wait.recv_timeout(MESSAGE_LIMIT);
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

    /// Start the removal of a run that has no sources.
    fn start_empty_removal(final_stop: &FinalStop) -> Removal<'_> {
        let plan = CopyPlan::build(&[], Path::new("unused"), false).unwrap();
        let checked = RunLedger::new(&plan, Action::Move).check();
        final_stop.start_removal(&checked)
    }

    // `start_removal` takes the lock first, so the lock is what keeps each original.
    #[test]
    fn a_stop_before_the_removal_holds_the_lock_so_no_removal_starts() {
        let final_stop = FinalStop::new(Action::Move);

        let stop = final_stop.begin_stop(SIGTERM);

        assert!(stop.is_some(), "the stop must not wait");
        assert!(final_stop.state.try_lock().is_err());
    }

    #[test]
    fn a_stop_during_the_removal_waits_and_keeps_the_first_signal() {
        let final_stop = FinalStop::new(Action::Move);
        let _removal = start_empty_removal(&final_stop);

        assert!(final_stop.begin_stop(SIGHUP).is_none());
        assert!(final_stop.begin_stop(SIGTERM).is_none());

        assert_eq!(final_stop.lock().end_removal(), Some(SIGHUP));
    }

    #[test]
    fn a_stop_after_the_removal_does_not_wait() {
        let final_stop = FinalStop::new(Action::Move);
        start_empty_removal(&final_stop).end(&[]);

        assert!(final_stop.begin_stop(SIGTERM).is_some());
    }

    #[test]
    fn a_final_stop_knows_the_destination_only_during_its_watch() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("destination");
        let final_stop = FinalStop::new(Action::Copy);

        let watch = final_stop.watch_destination();
        final_stop.create_destination(&path).unwrap();
        assert_eq!(final_stop.lock().unfinished.as_ref(), Some(&path));

        drop(watch);
        assert_eq!(final_stop.lock().unfinished, None);
    }

    #[test]
    fn a_destination_that_the_system_does_not_make_is_not_removed() {
        let temp = TempDir::new().unwrap();
        let final_stop = FinalStop::new(Action::Copy);
        let _watch = final_stop.watch_destination();

        final_stop.create_destination(temp.path()).unwrap_err();

        assert_eq!(final_stop.lock().unfinished, None);
    }

    #[test]
    fn a_file_that_replaced_the_destination_is_not_removed() {
        let temp = TempDir::new().unwrap();
        let path = temp.path().join("destination");
        let other = temp.path().join("other");
        fs::write(&other, "complete").unwrap();
        let final_stop = FinalStop::new(Action::Copy);
        let _watch = final_stop.watch_destination();
        let _file = final_stop.create_destination(&path).unwrap();
        fs::rename(&other, &path).unwrap();

        final_stop.remove_unfinished();

        assert_eq!(fs::read_to_string(&path).ok().as_deref(), Some("complete"));
    }

    // This test must never call a removal: the path is a device of the system.
    #[cfg(unix)]
    #[test]
    fn a_special_file_is_not_a_file_to_remove() {
        let final_stop = FinalStop::new(Action::Copy);
        let _watch = final_stop.watch_destination();

        final_stop
            .create_destination(Path::new("/dev/null"))
            .unwrap();

        assert!(final_stop.lock().unfinished.is_none());
    }

    #[test]
    fn the_message_names_the_file_that_the_stop_could_not_remove() {
        let error = io::Error::from(io::ErrorKind::PermissionDenied);

        let message = stop_message(SIGTERM, Some((PathBuf::from("/dest/a"), Err(error))));

        assert_eq!(
            message,
            "prcp stopped because of SIGTERM.\n\
             The incomplete file '/dest/a' is still there: permission denied.\n\
             Remove it before you use the destination."
        );
    }
}
