//! stopsignals — the signals that stop a tool, and the one rule for reading
//! them.
//!
//! A tool that must clean up before it ends reads SIGHUP, SIGINT and SIGTERM,
//! which [`STOP_SIGNALS`] holds. SIGHUP is the one that a tool forgets. A closed
//! terminal window, a dropped SSH session, and a killed tmux pane send it, and
//! its default action ends the process at once, thus no cleanup runs. SIGKILL
//! is not in the list, because no program can handle it.
//!
//! # A signal that the parent set to ignore stays ignored
//!
//! `nohup` starts its child with SIGHUP set to `SIG_IGN`, and a shell with no
//! job control does the same with SIGINT for a job in the background. The user
//! asked for that signal to have no effect. A registration breaks this in two
//! ways:
//!
//! - `signal-hook` and `tokio::signal` replace `SIG_IGN` with a handler, thus
//!   the closed terminal stops the run that `nohup` protects.
//! - `exec` keeps `SIG_IGN` but resets a caught signal to `SIG_DFL`. Thus each
//!   child that the tool starts after the registration loses the protection
//!   too.
//!
//! So each function here registers only the signals of [`signals_to_read`],
//! which asks the system for each disposition first. Nothing changes a
//! disposition before a tool registers, thus the disposition at that time is
//! the inherited one. A second call after a registration gives the same list: a
//! registered signal has a handler, and an ignored one is still ignored.
//!
//! # Which function a tool takes
//!
//! | The tool | Function |
//! | --- | --- |
//! | reads the signals in a thread of its own | [`read_in_thread`] |
//! | does the same, and must end that thread before the process ends | [`iterator`] |
//! | reads a flag in its loop | [`register_flag`] |
//! | reads a flag, and can block for a long time | [`register_flag_then_exit`] |
//! | does the same, and makes an output file | [`register_flag_then_exit_with_partial_file`] |
//! | waits in a future for one signal (feature `tokio`) | `first_stop_signal` |
//! | waits in a future for each signal (feature `tokio`) | `StopSignals` |
//!
//! A tool that did not complete its work because of a signal exits with
//! [`exit_status`]. `prgz` is the exception: a run that the first signal stops
//! is a failed run and exits 1, and only a second signal gives this status. A
//! tool for which a stop is the normal end exits 0.
//!
//! # A platform with no Unix signals
//!
//! There [`signals_to_read`] is empty, [`iterator`] gives `None`, and the
//! three flag functions register nothing. `first_stop_signal` and `StopSignals`
//! wait for Ctrl-C. Thus a call site needs no `cfg`.
//!
//! # The ban
//!
//! The `clippy.toml` beside the workspace manifest bans the usual functions of
//! `signal-hook` and of `tokio` that register a signal. It also bans
//! [`iterator`], because a tool that calls it and then starts a thread has the
//! wrong start order. [`read_in_thread`] holds the correct one. A site that
//! needs a banned call states its reason with an `#[expect]`. The section Stop
//! Signals of `CLAUDE.md` lists what the ban does not see.

use std::ffi::c_int;
use std::io;
use std::sync::atomic::AtomicBool;
#[cfg(unix)]
use std::sync::atomic::Ordering;
use std::sync::{mpsc, Arc};
use std::thread;

#[cfg(unix)]
pub use signal_hook::iterator::Signals;

mod partial;
#[cfg(all(unix, feature = "testing"))]
pub mod testing;

pub use partial::PartialFile;

/// The iterator over the stop signals on a platform with no Unix signals. No
/// value of it exists, because [`iterator`] gives `None` there. The type lets a
/// call site compile with no `cfg`.
#[cfg(not(unix))]
#[derive(Debug)]
pub enum Signals {}

#[cfg(not(unix))]
impl Signals {
    /// Gives the signals that arrive.
    pub fn forever(&mut self) -> std::iter::Empty<c_int> {
        match *self {}
    }
}

#[cfg(not(unix))]
impl IntoIterator for &mut Signals {
    type Item = c_int;
    type IntoIter = std::iter::Empty<c_int>;

    fn into_iter(self) -> Self::IntoIter {
        self.forever()
    }
}

// The numbers are written here because `libc` has no SIGHUP on Windows, and
// POSIX fixes all three (`kill -1`, `kill -2`, `kill -15`). A test compares them
// with the numbers of the platform.

/// The hangup: a closed terminal window, a dropped SSH session, or a killed
/// tmux pane.
const SIGHUP: c_int = 1;

/// The Ctrl-C of a terminal.
const SIGINT: c_int = 2;

/// The polite kill.
const SIGTERM: c_int = 15;

/// The signals that stop a tool: SIGHUP, SIGINT and SIGTERM.
///
/// A tool that registers takes [`signals_to_read`] and not this list, because a
/// signal that the parent set to ignore must stay ignored.
pub const STOP_SIGNALS: [c_int; 3] = [SIGHUP, SIGINT, SIGTERM];

/// The number that a shell adds to the number of a signal to report a process
/// that the signal ended.
const SIGNAL_EXIT_BASE: i32 = 128;

/// Gives the exit status of a run that `signal` stopped: 128 plus the number
/// of the signal. SIGHUP gives 129, SIGINT gives 130, and SIGTERM gives 143.
#[must_use]
pub fn exit_status(signal: c_int) -> i32 {
    SIGNAL_EXIT_BASE + signal
}

/// Lists the members of [`STOP_SIGNALS`], in order, for which `is_ignored` is
/// false.
///
/// The function is pure, so a test can pin the rule without a real signal.
fn signals_not_ignored(is_ignored: impl Fn(c_int) -> bool) -> Vec<c_int> {
    STOP_SIGNALS
        .into_iter()
        .filter(|&signal| !is_ignored(signal))
        .collect()
}

/// Tells whether `signal` is set to ignore in this process.
///
/// The query only reads: it changes no disposition. If the query fails, the
/// answer is `false`, which is the behavior of a signal with no special state.
#[cfg(unix)]
fn is_ignored(signal: c_int) -> bool {
    // SAFETY: an all-zero `sigaction` is a valid value for this plain C struct.
    let mut current: libc::sigaction = unsafe { std::mem::zeroed() };
    // SAFETY: the new action is a null pointer, so the call only reads the
    // current action. `current` is a valid, writable `sigaction` for the call.
    let failed = unsafe { libc::sigaction(signal, std::ptr::null(), &raw mut current) } != 0;
    !failed && current.sa_sigaction == libc::SIG_IGN
}

/// Tells whether `signal` is set to ignore in this process. A platform with no
/// Unix signals has nothing to read, thus the answer is `true`.
#[cfg(not(unix))]
fn is_ignored(_signal: c_int) -> bool {
    true
}

/// Lists the members of [`STOP_SIGNALS`], in order, that a tool reads: each
/// one that is not set to ignore at the time of the call.
///
/// Nothing changes a disposition before a tool registers, so at that time an
/// ignored signal is one that the parent set to ignore.
///
/// The list is empty on a platform with no Unix signals.
#[must_use]
pub fn signals_to_read() -> Vec<c_int> {
    signals_not_ignored(is_ignored)
}

/// Registers the signals of [`signals_to_read`], and gives an iterator over
/// each one that arrives.
///
/// Gives `None` when the parent set every stop signal to ignore. Then no signal
/// can arrive, and a thread that waits for one has nothing to do.
///
/// A drop of the [`Signals`] does not give a signal back to its default action,
/// because `signal-hook` keeps its handler until the process ends. Such a signal
/// then has no effect. Thus a tool keeps the [`Signals`] for its whole run.
///
/// Clippy refuses a call of this function. A tool that must end its thread
/// before the process ends states that reason with an `#[expect]` at its call
/// site.
///
/// # Errors
///
/// Returns the error of the system when a signal cannot be registered.
pub fn iterator() -> io::Result<Option<Signals>> {
    #[cfg(unix)]
    {
        let signals = signals_to_read();
        if signals.is_empty() {
            return Ok(None);
        }
        #[expect(
            clippy::disallowed_methods,
            reason = "stopsignals is the one entrance to this call"
        )]
        let registered = Signals::new(signals)?;
        Ok(Some(registered))
    }
    #[cfg(not(unix))]
    {
        Ok(None)
    }
}

/// Reads the signals of [`signals_to_read`] in a thread named `name`, and
/// calls `on_signal` with each one that arrives, in order, until the process
/// ends.
///
/// The function returns after the registration, thus a signal that arrives after
/// the return is always read.
///
/// No thread starts when [`signals_to_read`] is empty: the parent set every stop
/// signal to ignore, or the platform has no Unix signals.
///
/// The thread starts before the registration, and it does the registration
/// itself. Thus a failed start leaves each signal with its default action. This
/// order is necessary, because a drop of the registration does not give a signal
/// back to that action. A registration before a failed start thus swallows each
/// signal.
///
/// # Errors
///
/// Returns the error of the system when the thread cannot start, or when a
/// signal cannot be registered. Returns an error too when the thread ends before
/// the registration.
///
/// # Panics
///
/// Panics when `name` holds a NUL byte.
pub fn read_in_thread(name: &str, on_signal: impl FnMut(c_int) + Send + 'static) -> io::Result<()> {
    if signals_to_read().is_empty() {
        return Ok(());
    }
    let (registered, registration) = mpsc::channel();
    thread::Builder::new()
        .name(name.to_string())
        .spawn(move || {
            #[expect(
                clippy::disallowed_methods,
                reason = "read_in_thread registers on the thread that reads, which is the order that the ban protects"
            )]
            let (result, signals) = match iterator() {
                Ok(signals) => (Ok(()), signals),
                Err(error) => (Err(error), None),
            };
            // A failed send has no receiver to tell, thus nothing to do.
            let _ = registered.send(result);
            if let Some(mut signals) = signals {
                signals.forever().for_each(on_signal);
            }
        })?;
    registration
        .recv()
        .map_err(|_| io::Error::other("the signal thread ended before it registered the signals"))?
}

/// Makes each signal of [`signals_to_read`] set `flag`.
///
/// A second signal sets the flag again and does nothing more, thus the tool
/// must read the flag often. A tool that can block for a long time takes
/// [`register_flag_then_exit`].
///
/// # Errors
///
/// Returns the error of the system when a signal cannot be registered.
pub fn register_flag(flag: &Arc<AtomicBool>) -> io::Result<()> {
    for signal in signals_to_read() {
        set_flag_on(signal, flag)?;
    }
    Ok(())
}

/// Makes the first signal of [`signals_to_read`] set `flag`, and a second one
/// end the process at once with its [`exit_status`].
///
/// The two signals can differ. A run that blocks, for example in a read from a
/// stalled network mount, never comes back to read the flag. The second signal
/// ends such a run. No cleanup runs on that path.
///
/// # Errors
///
/// Returns the error of the system when a signal cannot be registered.
pub fn register_flag_then_exit(flag: &Arc<AtomicBool>) -> io::Result<()> {
    set_flag_then_exit(flag, None)
}

/// Does the same as [`register_flag_then_exit`], but a second SIGHUP removes
/// `partial` before it ends the process.
///
/// A closed terminal can send SIGHUP two times to a run in the foreground, less
/// than 2 ms apart. The person did not ask for the immediate end, and cannot see
/// the file that stays. Thus the second SIGHUP calls [`PartialFile::remove`],
/// and then it ends the process with its [`exit_status`]. The first signal can
/// be any stop signal.
///
/// A second SIGINT or SIGTERM ends the process with no cleanup, as
/// [`register_flag_then_exit`] says.
///
/// # Errors
///
/// Returns the error of the system when a signal cannot be registered.
pub fn register_flag_then_exit_with_partial_file(
    flag: &Arc<AtomicBool>,
    partial: &PartialFile,
) -> io::Result<()> {
    set_flag_then_exit(flag, Some(partial))
}

/// Registers the two actions of each signal of [`signals_to_read`]: the first
/// signal sets `flag`, and a second one ends the process. A second SIGHUP
/// removes `partial` first, when there is one.
fn set_flag_then_exit(flag: &Arc<AtomicBool>, partial: Option<&PartialFile>) -> io::Result<()> {
    for signal in signals_to_read() {
        // The actions of one signal run in the order of their registration, so
        // the exit must register before the action that sets the flag. On the
        // first signal, the flag is false, thus the exit does nothing and the
        // second action sets the flag. On a second signal, the flag is true,
        // thus the exit ends the process.
        match partial {
            Some(partial) if signal == SIGHUP => {
                remove_and_exit_when_set_on(signal, flag, partial)?;
            }
            _ => exit_when_set_on(signal, flag)?,
        }
        set_flag_on(signal, flag)?;
    }
    Ok(())
}

/// Makes `signal` set `flag`.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "stopsignals is the one entrance to this call"
)]
fn set_flag_on(signal: c_int, flag: &Arc<AtomicBool>) -> io::Result<()> {
    signal_hook::flag::register(signal, Arc::clone(flag)).map(drop)
}

/// Registers nothing. [`signals_to_read`] is empty on this platform, thus no
/// caller gives a signal.
#[cfg(not(unix))]
fn set_flag_on(_signal: c_int, _flag: &Arc<AtomicBool>) -> io::Result<()> {
    Ok(())
}

/// Makes `signal` end the process with its [`exit_status`] when `flag` is
/// already set.
#[cfg(unix)]
#[expect(
    clippy::disallowed_methods,
    reason = "stopsignals is the one entrance to this call"
)]
fn exit_when_set_on(signal: c_int, flag: &Arc<AtomicBool>) -> io::Result<()> {
    signal_hook::flag::register_conditional_shutdown(signal, exit_status(signal), Arc::clone(flag))
        .map(drop)
}

/// Registers nothing. [`signals_to_read`] is empty on this platform, thus no
/// caller gives a signal.
#[cfg(not(unix))]
fn exit_when_set_on(_signal: c_int, _flag: &Arc<AtomicBool>) -> io::Result<()> {
    Ok(())
}

/// Makes `signal` remove `partial` and then end the process with its
/// [`exit_status`], when `flag` is already set.
///
/// One action does both, so no other signal comes between a removal that saw a
/// clear flag and an exit that sees a set one.
#[cfg(unix)]
fn remove_and_exit_when_set_on(
    signal: c_int,
    flag: &Arc<AtomicBool>,
    partial: &PartialFile,
) -> io::Result<()> {
    let status = exit_status(signal);
    let flag = Arc::clone(flag);
    let partial = partial.clone();
    let action = move || {
        if flag.load(Ordering::SeqCst) {
            partial.remove();
            signal_hook::low_level::exit(status);
        }
    };
    // SAFETY: the action is async-signal-safe and cannot panic. It reads and
    // writes atomics, and it calls `unlink` and `_exit`, which POSIX lists as
    // async-signal-safe. `signal-hook` never drops the action, thus no memory is
    // released in the handler.
    unsafe { signal_hook::low_level::register(signal, action) }.map(drop)
}

/// Registers nothing. [`signals_to_read`] is empty on this platform, thus no
/// caller gives a signal.
#[cfg(not(unix))]
fn remove_and_exit_when_set_on(
    _signal: c_int,
    _flag: &Arc<AtomicBool>,
    _partial: &PartialFile,
) -> io::Result<()> {
    Ok(())
}

/// The registered signals of [`signals_to_read`], for a tool that obeys each
/// one that arrives.
///
/// The tool keeps one value for its whole run, and calls [`Self::recv`] again
/// for each signal. A signal that arrives between two calls, or at the same time
/// as a different one, stays for a later call. Two arrivals of one signal before
/// a call can give it only one time.
///
/// A drop of the value does not give a signal back to its default action,
/// because `tokio` keeps each handler until the process ends.
#[cfg(all(unix, feature = "tokio"))]
#[derive(Debug)]
pub struct StopSignals {
    /// One stream for each signal, in the order of [`STOP_SIGNALS`].
    streams: Vec<(c_int, tokio::signal::unix::Signal)>,
}

#[cfg(all(unix, feature = "tokio"))]
impl StopSignals {
    /// Registers each signal of [`signals_to_read`] at the call.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when a signal cannot be registered.
    ///
    /// # Panics
    ///
    /// Panics outside a `tokio` runtime that drives signals.
    #[expect(
        clippy::disallowed_methods,
        reason = "stopsignals is the one entrance to this call"
    )]
    pub fn register() -> io::Result<Self> {
        use tokio::signal::unix::{signal, SignalKind};

        let streams = signals_to_read()
            .into_iter()
            .map(|number| Ok((number, signal(SignalKind::from_raw(number))?)))
            .collect::<io::Result<_>>()?;
        Ok(Self { streams })
    }

    /// Waits for the next signal, and gives its number. When more than one
    /// signal is ready, the order of [`STOP_SIGNALS`] applies.
    ///
    /// When the parent set every stop signal to ignore, the wait never ends. A
    /// drop of the future loses no signal.
    pub async fn recv(&mut self) -> c_int {
        // With no stream, each poll is pending, thus the wait never ends. The
        // poll stops at the first ready stream, so each later one keeps its signal.
        std::future::poll_fn(|context| {
            for (number, stream) in &mut self.streams {
                if stream.poll_recv(context).is_ready() {
                    return std::task::Poll::Ready(*number);
                }
            }
            std::task::Poll::Pending
        })
        .await
    }
}

/// Ctrl-C, on a platform with no Unix signals, for a tool that obeys each one
/// that arrives.
#[cfg(all(not(unix), feature = "tokio"))]
#[derive(Debug)]
pub struct StopSignals {
    /// The stream of Ctrl-C.
    ctrl_c: tokio::signal::windows::CtrlC,
}

#[cfg(all(not(unix), feature = "tokio"))]
impl StopSignals {
    /// Registers the handler of Ctrl-C at the call.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when the handler cannot be registered.
    ///
    /// # Panics
    ///
    /// Panics outside a `tokio` runtime that drives signals.
    pub fn register() -> io::Result<Self> {
        Ok(Self {
            ctrl_c: tokio::signal::windows::ctrl_c()?,
        })
    }

    /// Waits for the next Ctrl-C, and gives the number of SIGINT.
    pub async fn recv(&mut self) -> c_int {
        self.ctrl_c.recv().await;
        SIGINT
    }
}

/// Waits for the first signal of [`signals_to_read`], and gives its number.
///
/// The future registers the signals at its first poll, not at the call. A
/// signal that arrives before that poll has its default action. When the parent
/// set every stop signal to ignore, the future never completes.
///
/// A drop of the future does not give a signal back to its default action,
/// because `tokio` keeps each handler until the process ends. Thus a tool keeps
/// one future for its whole run, or polls a new one soon after it drops the old
/// one.
///
/// # Errors
///
/// Returns the error of the system when a signal cannot be registered.
///
/// # Panics
///
/// Panics when it is polled outside a `tokio` runtime that drives signals.
#[cfg(all(unix, feature = "tokio"))]
pub async fn first_stop_signal() -> io::Result<c_int> {
    Ok(StopSignals::register()?.recv().await)
}

/// Waits for Ctrl-C, and gives the number of SIGINT.
///
/// # Errors
///
/// Returns the error of the system when the handler cannot be registered.
#[cfg(all(not(unix), feature = "tokio"))]
pub async fn first_stop_signal() -> io::Result<c_int> {
    Ok(StopSignals::register()?.recv().await)
}

#[cfg(test)]
mod tests {
    use super::{exit_status, signals_not_ignored, SIGHUP, SIGINT, SIGTERM, STOP_SIGNALS};

    #[cfg(unix)]
    #[test]
    fn the_numbers_are_the_numbers_of_this_platform() {
        assert_eq!(STOP_SIGNALS, [libc::SIGHUP, libc::SIGINT, libc::SIGTERM]);
    }

    // A shell reports a process that a signal ended as 128 plus the number of
    // the signal. The three numbers are written out, so a wrong base shows.
    #[test]
    fn the_exit_status_is_128_plus_the_signal() {
        assert_eq!(exit_status(SIGHUP), 129, "SIGHUP is 128 + 1");
        assert_eq!(exit_status(SIGINT), 130, "SIGINT is 128 + 2");
        assert_eq!(exit_status(SIGTERM), 143, "SIGTERM is 128 + 15");
    }

    // A parent that set a signal to ignore meant it. A tool must not register
    // that signal, because a registration replaces SIG_IGN with a handler.
    #[test]
    fn a_signal_ignored_on_entry_is_not_read() {
        assert_eq!(
            signals_not_ignored(|_| false),
            STOP_SIGNALS.to_vec(),
            "with nothing ignored, every stop signal is read"
        );
        assert_eq!(
            signals_not_ignored(|signal| signal == SIGHUP),
            vec![SIGINT, SIGTERM],
            "an ignored SIGHUP must leave the list and keep the order of the rest"
        );
        assert!(
            signals_not_ignored(|_| true).is_empty(),
            "with every signal ignored, nothing is read"
        );
    }
}
