//! The stop that nobody can decline: SIGHUP and SIGTERM.
//!
//! SIGINT is a cancel request. It sets a flag, and `prcp` asks a person to
//! confirm the cancel. SIGHUP and SIGTERM are different. After a hangup, no
//! terminal is there to answer a question, and a program that sends SIGTERM
//! answers none. So these two signals end the run: `prcp` removes the
//! destination file that is not complete, and exits with 129 or 143.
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
//! the stop: a new destination file, a question, and a change of the terminal
//! to raw mode. So no such step can come between the cleanup and the end of
//! the process.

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

/// The state of the run that decides what a final stop does.
#[derive(Debug, Default)]
pub(crate) struct FinalStop {
    state: Mutex<State>,
}

/// What the lock of a [`FinalStop`] protects.
#[derive(Debug, Default)]
struct State {
    /// The destination file that the run makes or checks now. It is not proven.
    unfinished: Option<PathBuf>,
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

impl FinalStop {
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

    /// Change the terminal to raw mode, but not after a final stop gave the
    /// terminal back. Return true when the terminal is in raw mode.
    pub(crate) fn enable_raw_mode(&self) -> bool {
        let _state = self.lock();
        crossterm::terminal::enable_raw_mode().is_ok()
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

    /// Obey SIGHUP or SIGTERM: remove the destination file that is not
    /// complete, give the terminal back, and end the process.
    ///
    /// The removal comes before the message, so a terminal that takes no text
    /// cannot stop it.
    pub(crate) fn stop(&self, signal: c_int) -> ! {
        let mut state = self.lock();
        let removal = state.unfinished.take().map(|path| {
            let result = fs::remove_file(&path);
            (path, result)
        });
        end(signal, &stop_message(signal, removal))
    }
}

/// Write the message of a final stop. `removal` holds the destination file that
/// was not complete, with the result of its removal.
fn stop_message(signal: c_int, removal: Option<(PathBuf, io::Result<()>)>) -> String {
    let mut message = format!("prcp stopped because of {}.", signal_name(signal));
    match removal {
        None => {}
        Some((path, Ok(()))) => {
            message.push_str(&format!(
                " It removed the incomplete file '{}'.",
                path.display()
            ));
        }
        Some((path, Err(error))) if error.kind() == io::ErrorKind::NotFound => {
            message.push_str(&format!(
                " The incomplete file '{}' is already gone.",
                path.display()
            ));
        }
        Some((path, Err(error))) => {
            message.push_str(&format!(
                "\nThe incomplete file '{}' is still there: {error}.\nRemove it before you use the destination.",
                path.display()
            ));
        }
    }
    message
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
fn end(signal: c_int, message: &str) -> ! {
    let _ = crossterm::terminal::disable_raw_mode();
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
