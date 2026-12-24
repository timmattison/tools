//! The life cycle of a copy of popstop (macOS only).
//!
//! A copy takes the instance lock, starts the keepalive signal, reports that
//! it plays, and then waits for a signal. On a signal it ramps the signal
//! down, stops the output unit, and releases the lock.
//!
//! The crate `stopsignals` gives the signals that stop a copy. `SIGINT` is
//! Ctrl-C at a terminal. `SIGHUP` arrives when the terminal of a foreground
//! copy closes, and it stops that copy in the same quiet way. `SIGTERM` is what
//! `popstop --stop` sends, and what a system that shuts down sends.
//!
//! A `SIGHUP` or a `SIGINT` that the parent set to ignore stays ignored, thus a
//! copy under `nohup` plays on when its terminal closes. A copy whose parent set
//! `SIGTERM` to ignore does not start, because `popstop --stop` cannot stop it.
//!
//! [`run`] holds that life cycle for every mode. The mode and the way to
//! report a ready copy are its parameters, because a background copy tells
//! its parent through a pipe and a foreground copy writes to its terminal. A
//! step that runs once the copy holds the lock is a parameter too, because a
//! background copy owns its log only from that moment on.

use std::fmt;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use signal_hook::iterator::Handle;

use crate::background::HandshakeBound;
use crate::exit_status;
use crate::keepalive::Keepalive;
use crate::lock::{self, AcquireError, HolderRecord, LockGuard, Mode, StateDir};
use crate::message;
use crate::process;

/// The priority inside the quality of service class. Zero is the priority of
/// the class itself, which is what popstop wants.
const RELATIVE_QOS: libc::c_int = 0;

/// The name of the thread that waits for a signal.
const SIGNAL_THREAD_NAME: &str = "popstop-signals";

/// What a copy of popstop got on its command line, with the state directory
/// as a full path.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// The full path of the directory of the lock file and the log, from
    /// `--state-dir`. The state directory of the user, when it is `None`.
    ///
    /// Only [`Settings::new`] puts a path here, thus it is never a relative
    /// path.
    state_dir: Option<PathBuf>,
    /// The time after which the copy stops by itself, from `--exit-after`.
    pub exit_after: Option<Duration>,
    /// The longest time that a background start waits for the report of its
    /// copy, from `--handshake-bound`. The bound of a user
    /// ([`crate::background::HANDSHAKE_BOUND`]), when it is `None`.
    pub handshake_bound: Option<HandshakeBound>,
}

impl Settings {
    /// Makes the settings of a copy from the values of its command line.
    ///
    /// A relative `state_dir` becomes a full path here, with the working
    /// directory of this process. This is the one place that does it. Thus
    /// the copy that a background start makes finds the same directory in
    /// the root directory, where it runs. Each message that names the
    /// directory names that full path too, so a refusal of each mode has the
    /// same words, and a stop command that the user copies works in every
    /// directory.
    ///
    /// A full path stays as it is. The path keeps its symbolic links.
    ///
    /// The handshake bound has a type of its own, thus a [`Duration`] does not
    /// pass in its place, and a call that swaps the time limit and the
    /// handshake bound does not compile:
    ///
    /// ```compile_fail
    /// use std::time::Duration;
    ///
    /// use popstop::life_cycle::Settings;
    ///
    /// let exit_after = Some(Duration::from_secs(60));
    /// let handshake_bound = Some(Duration::from_secs(10));
    /// let _ = Settings::new(None, exit_after, handshake_bound);
    /// ```
    ///
    /// The same call with a [`HandshakeBound`] compiles:
    ///
    /// ```
    /// use std::time::Duration;
    ///
    /// use popstop::background::HandshakeBound;
    /// use popstop::life_cycle::Settings;
    ///
    /// let exit_after = Some(Duration::from_secs(60));
    /// let handshake_bound = Some(HandshakeBound::from_secs(10));
    /// assert!(Settings::new(None, exit_after, handshake_bound).is_ok());
    /// ```
    ///
    /// # Errors
    ///
    /// Returns a [`Failure`] with the status [`exit_status::ERROR`] when the
    /// full path cannot be found, for example because the working directory
    /// is gone.
    pub fn new(
        state_dir: Option<&Path>,
        exit_after: Option<Duration>,
        handshake_bound: Option<HandshakeBound>,
    ) -> Result<Self, Failure> {
        let state_dir = state_dir
            .map(|path| {
                std::path::absolute(path).map_err(|problem| {
                    Failure::error(&format!(
                        "the full path of the state directory {} cannot be found: {problem}",
                        path.display()
                    ))
                })
            })
            .transpose()?;
        Ok(Self {
            state_dir,
            exit_after,
            handshake_bound,
        })
    }

    /// Gives the state directory that these settings name.
    ///
    /// # Errors
    ///
    /// Returns a [`Failure`] when the state directory of the user cannot be
    /// found.
    pub(crate) fn state_dir(&self) -> Result<StateDir, Failure> {
        match &self.state_dir {
            Some(path) => Ok(StateDir::new(path.clone())),
            None => StateDir::for_user().map_err(|error| Failure::error(&error)),
        }
    }

    /// Gives the full path of the directory that `--state-dir` named, for the
    /// command that stops the copy that runs and for the copy that a
    /// background start makes. The path is full, thus it names the same
    /// directory in every working directory.
    pub(crate) fn state_dir_argument(&self) -> Option<&Path> {
        self.state_dir.as_deref()
    }
}

/// A run of popstop that did not reach its end.
///
/// The failure carries the exit status and the text for the user. It does not
/// write that text: a foreground copy writes it to stderr, and a background
/// copy sends it to the parent that started it, to its log, or to both.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    /// The exit status of the copy.
    status: u8,
    /// The lines for the user. They carry the name of popstop already.
    message: String,
}

impl Failure {
    /// Makes a failure with the status `status` and the whole text for the
    /// user. The text carries the name of popstop already.
    pub(crate) fn new(status: u8, message: String) -> Self {
        Self { status, message }
    }

    /// Makes the failure of a problem that ends a run, with the status
    /// [`exit_status::ERROR`]. The text of the problem takes the name of
    /// popstop here.
    pub(crate) fn error(problem: &dyn fmt::Display) -> Self {
        Self::new(exit_status::ERROR, message::problem_line(problem))
    }

    /// Gives the exit status of the copy.
    #[must_use]
    pub fn status(&self) -> u8 {
        self.status
    }

    /// Gives the lines for the user.
    #[must_use]
    pub fn message(&self) -> &str {
        &self.message
    }
}

/// A copy that plays, for the report to the user.
#[derive(Debug, Clone, Copy)]
pub struct Ready<'a> {
    /// The name of the device that stays awake.
    pub device_name: &'a str,
    /// The process ID of the copy.
    pub pid: u32,
}

/// Why a copy stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// A signal arrived. This is its number.
    Signal(libc::c_int),
    /// The time of `--exit-after` passed.
    TimeLimit,
}

/// Runs a copy of popstop in the foreground, until a signal stops it.
///
/// It writes the status lines to stdout, and it stops on the signals of
/// [`stopsignals::signals_to_read`]. When `SIGINT` is not one of them, the
/// status lines name the command that stops the copy, and not Ctrl-C.
///
/// # Errors
///
/// Returns a [`Failure`] with the status [`exit_status::ANOTHER_COPY_RUNS`]
/// when another copy holds the lock, and a failure with the status
/// [`exit_status::ERROR`] for every other problem.
pub fn run_foreground(settings: &Settings) -> Result<(), Failure> {
    // The read comes before `run` registers the handlers.
    let ctrl_c_stops = stopsignals::signals_to_read().contains(&libc::SIGINT);
    let stop_command = message::stop_command(settings.state_dir_argument());
    let way_to_stop = if ctrl_c_stops {
        message::WayToStop::CtrlC
    } else {
        message::WayToStop::Command(&stop_command)
    };
    // A foreground copy writes to its terminal and has no log, thus it has
    // nothing to do once it holds the lock.
    run(
        Mode::Foreground,
        settings,
        || {},
        |ready| {
            let mut stdout = io::stdout().lock();
            writeln!(
                stdout,
                "{}",
                message::ready_lines(ready.device_name, ready.pid, way_to_stop)
            )?;
            stdout.flush()
        },
    )
    .map(|_stopped| ())
}

/// Runs a copy of popstop in `mode`, until a signal stops it. Gives the
/// reason of the stop.
///
/// `lock_held` runs once, directly after the copy takes the lock and before
/// it opens the device. `report_ready` tells the user, or the parent process,
/// that the copy plays.
///
/// The run writes nothing to stderr before the copy holds the lock. Thus a
/// copy that another copy refused writes nothing into output that belongs to
/// that other copy. What the caller does with the [`Failure`] is for the
/// caller to decide.
///
/// # Errors
///
/// Returns a [`Failure`] with the status [`exit_status::ANOTHER_COPY_RUNS`]
/// when another copy holds the lock, and a failure with the status
/// [`exit_status::ERROR`] for every other problem.
pub fn run(
    mode: Mode,
    settings: &Settings,
    lock_held: impl FnOnce(),
    report_ready: impl FnOnce(&Ready<'_>) -> io::Result<()>,
) -> Result<StopReason, Failure> {
    let qos = set_background_qos();

    // The signals come first. From here on, a signal stops this copy in the
    // way that this module says, and never in the way of the system, which
    // ends the process where it stands.
    let signals = SignalWatch::start()?;

    let dir = settings.state_dir()?;
    let record = own_record(mode)?;
    let guard = acquire(&dir, &record, settings)?;
    lock_held();

    if let Err(problem) = qos {
        // A class that the scheduler refused costs a little power, and
        // nothing else. The run continues. The warning comes only after
        // `lock_held`, because it is about a copy that plays.
        let _ = writeln!(io::stderr(), "{}", message::warning_line(&problem));
    }

    let keepalive = Keepalive::start().map_err(|problem| Failure::error(&problem))?;
    let ready = Ready {
        device_name: keepalive.device_name(),
        pid: record.pid,
    };
    let ran = report_ready(&ready)
        .map_err(|problem| {
            Failure::error(&format!("the status lines cannot be written: {problem}"))
        })
        .and_then(|()| signals.wait_for_stop(settings.exit_after));

    // The keepalive stops on every path, and the lock goes only after it.
    let stopped = keepalive.stop().map_err(|problem| Failure::error(&problem));
    drop(guard);
    // A run that failed already reports its own problem. A stop that failed
    // after a good run is the problem that the user reads.
    ran.and_then(|reason| stopped.map(|()| reason))
}

/// Gives the record of this process, for the lock file.
fn own_record(mode: Mode) -> Result<HolderRecord, Failure> {
    let pid = std::process::id();
    let started_at = process::start_time(pid).map_err(|problem| {
        Failure::error(&format!(
            "the start time of this process cannot be read: {problem}"
        ))
    })?;
    Ok(HolderRecord {
        pid,
        mode,
        started_at,
    })
}

/// Takes the instance lock for `record`.
///
/// A copy that holds the lock already makes the refusal that the user reads,
/// with the command that stops that copy.
fn acquire(
    dir: &StateDir,
    record: &HolderRecord,
    settings: &Settings,
) -> Result<LockGuard, Failure> {
    lock::acquire(dir, record).map_err(|error| match error {
        AcquireError::Held(holder) => Failure {
            status: exit_status::ANOTHER_COPY_RUNS,
            message: message::refusal(
                &holder,
                &message::stop_command(settings.state_dir_argument()),
            ),
        },
        // The whole error and not the problem inside it: the text must say
        // that the lock file is what popstop could not use.
        problem @ AcquireError::Io(_) => Failure::error(&problem),
    })
}

/// Refuses to continue when the parent of this process set `SIGTERM` to ignore.
///
/// `popstop --stop` sends that signal, thus it cannot stop such a copy. A
/// background start calls this too, before it makes its copy, because the copy
/// inherits the dispositions of the start.
///
/// # Errors
///
/// Returns a [`Failure`] with the status [`exit_status::ERROR`] when
/// `SIGTERM` is ignored.
pub(crate) fn refuse_when_sigterm_is_ignored() -> Result<(), Failure> {
    if stopsignals::signals_to_read().contains(&libc::SIGTERM) {
        Ok(())
    } else {
        Err(sigterm_refusal())
    }
}

/// Gives the refusal of a copy whose parent set `SIGTERM` to ignore.
fn sigterm_refusal() -> Failure {
    Failure::new(exit_status::ERROR, message::sigterm_ignored())
}

/// The registration of the signals that stop popstop.
///
/// A thread of signal-hook sends each signal into a channel, and the main
/// thread waits on that channel. Thus the main thread does not poll, and the
/// work after a signal happens on the main thread and not in a handler.
struct SignalWatch {
    /// The signals that arrived.
    signals: Receiver<libc::c_int>,
    /// The handle that ends the iterator of the thread.
    handle: Handle,
    /// The thread that reads the signals.
    thread: Option<JoinHandle<()>>,
}

impl SignalWatch {
    /// Registers the signals that stop popstop, and starts the thread that
    /// reads them.
    ///
    /// # Errors
    ///
    /// Returns a [`Failure`] when the parent of this process set `SIGTERM` to
    /// ignore. `popstop --stop` sends that signal, thus it cannot stop such a
    /// copy. Returns a failure too when the system refuses a handler or the
    /// thread.
    fn start() -> Result<Self, Failure> {
        refuse_when_sigterm_is_ignored()?;
        // No iterator means that the parent set each stop signal to ignore,
        // SIGTERM included. That is the same refusal.
        #[expect(
            clippy::disallowed_methods,
            reason = "the drop of SignalWatch ends the signal thread before the process ends, thus it needs the iterator and its handle"
        )]
        let signals = stopsignals::iterator();
        let mut signals = signals
            .map_err(|problem| {
                Failure::error(&format!(
                    "the handlers of the signals cannot be registered: {problem}"
                ))
            })?
            .ok_or_else(sigterm_refusal)?;
        let handle = signals.handle();
        let (sender, receiver) = mpsc::channel();
        let thread = thread::Builder::new()
            .name(SIGNAL_THREAD_NAME.to_owned())
            .spawn(move || {
                for signal in &mut signals {
                    if sender.send(signal).is_err() {
                        break;
                    }
                }
            })
            .map_err(|problem| {
                Failure::error(&format!(
                    "the thread that waits for a signal cannot start: {problem}"
                ))
            })?;
        Ok(Self {
            signals: receiver,
            handle,
            thread: Some(thread),
        })
    }

    /// Waits until a signal arrives, or until `exit_after` passes.
    ///
    /// The wait blocks on the channel. The main thread never polls.
    ///
    /// # Errors
    ///
    /// Returns a [`Failure`] when the thread that reads the signals ended. A
    /// copy that waits for a signal which can no longer arrive waits for
    /// ever, thus the wait ends here instead.
    fn wait_for_stop(&self, exit_after: Option<Duration>) -> Result<StopReason, Failure> {
        let arrived = match exit_after {
            Some(limit) => self.signals.recv_timeout(limit),
            None => self.signals.recv().map_err(RecvTimeoutError::from),
        };
        match arrived {
            Ok(signal) => Ok(StopReason::Signal(signal)),
            Err(RecvTimeoutError::Timeout) => Ok(StopReason::TimeLimit),
            Err(RecvTimeoutError::Disconnected) => Err(Failure::error(
                &"the thread that waits for a signal ended, and no signal arrived",
            )),
        }
    }
}

impl Drop for SignalWatch {
    /// Ends the thread. A signal that arrives after it has no effect, because
    /// signal-hook keeps its handlers until the process ends.
    fn drop(&mut self) {
        self.handle.close();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Puts the calling thread into the background quality of service class.
///
/// popstop plays a signal that nobody hears, thus it never needs the
/// processor before another program does. The class tells the scheduler so.
///
/// # Errors
///
/// Returns the error of the system when the class cannot be set.
fn set_background_qos() -> io::Result<()> {
    // SAFETY: the call takes its class and its relative priority by value,
    // and it changes only the thread that calls it.
    let status = unsafe {
        libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_BACKGROUND, RELATIVE_QOS)
    };
    if status == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status))
    }
}

#[cfg(test)]
mod tests {
    use super::{set_background_qos, Settings};
    use std::path::Path;
    use std::ptr;
    use std::thread;

    #[test]
    fn a_relative_state_directory_becomes_a_full_path_and_a_full_path_stays() {
        // The test reads the working directory and never changes it: the
        // tests of this binary run on many threads, and they share it.
        let working_dir = std::env::current_dir().expect("the working directory of this test");

        let relative = Settings::new(Some(Path::new("state")), None, None)
            .expect("settings with a relative state directory");
        assert_eq!(
            relative.state_dir_argument(),
            Some(working_dir.join("state").as_path()),
            "a relative state directory names a directory in the working directory"
        );

        let full = Path::new("/tmp/state dir");
        let settings =
            Settings::new(Some(full), None, None).expect("settings with a full state directory");
        assert_eq!(
            settings.state_dir_argument(),
            Some(full),
            "a full path stays as it is"
        );

        let none = Settings::new(None, None, None).expect("settings with no state directory");
        assert_eq!(
            none.state_dir_argument(),
            None,
            "no --state-dir names the state directory of the user"
        );
    }

    /// The number of the background class, as `sys/qos.h` gives it.
    const QOS_CLASS_BACKGROUND: u32 = 0x09;

    /// Gives the quality of service class of the calling thread, as a number.
    ///
    /// It reads the class into a `u32`, not into `libc::qos_class_t`. The
    /// system writes any number there, and a number that names no variant of
    /// that enum is not a valid value of it.
    fn qos_class_of_this_thread() -> u32 {
        let mut class = u32::MAX;
        let mut relative_priority = 0;
        // SAFETY: `pthread_get_qos_class_np` writes one `qos_class_t`, which
        // is a `u32`, into `class`, and one `c_int` into
        // `relative_priority`. Both live for the whole call.
        let status = unsafe {
            libc::pthread_get_qos_class_np(
                libc::pthread_self(),
                ptr::from_mut(&mut class).cast::<libc::qos_class_t>(),
                ptr::from_mut(&mut relative_priority),
            )
        };
        assert_eq!(status, 0, "the class of this thread cannot be read");
        class
    }

    #[test]
    fn the_background_class_holds_the_thread_that_asked_for_it() {
        // A thread of its own: the class of a thread of the test harness is
        // not this test to change.
        let class = thread::spawn(|| {
            let before = qos_class_of_this_thread();
            set_background_qos().expect("the background class");
            (before, qos_class_of_this_thread())
        })
        .join()
        .expect("the thread ends");

        assert_eq!(
            class.1, QOS_CLASS_BACKGROUND,
            "the thread runs in class {:#04x} after the call, and it ran in class {:#04x} before \
             it",
            class.1, class.0
        );
    }
}
