//! The one rule for the use of the terminal: only a run in the foreground
//! changes its mode or reads its keys.
//!
//! The system suspends a job in the background that does one of the two, with
//! SIGTTOU or SIGTTIN. A suspended copy makes no progress, and a shell that
//! exits sends SIGTERM to it. `nohup` protects a job from SIGHUP only.

#[cfg(unix)]
use std::fs::File;
#[cfg(unix)]
use std::io::{self, IsTerminal};
#[cfg(unix)]
use std::os::fd::AsRawFd;
use std::time::Duration;

use crossterm::event::Event;

/// The terminal that `crossterm` uses when standard input is not one.
#[cfg(unix)]
const CONTROLLING_TERMINAL: &str = "/dev/tty";

/// Change the terminal to raw mode, but only when [`is_usable`] says so. Return
/// true when the terminal is in raw mode.
#[expect(
    clippy::disallowed_methods,
    reason = "this is the one entrance, and it asks is_usable first"
)]
pub(crate) fn enter_raw_mode() -> bool {
    is_usable() && crossterm::terminal::enable_raw_mode().is_ok()
}

/// Leave raw mode, but only when [`is_usable`] says so. A shell that moves a job
/// to the background sets the mode of its terminal itself.
#[expect(
    clippy::disallowed_methods,
    reason = "this is the one entrance, and it asks is_usable first"
)]
pub(crate) fn leave_raw_mode() {
    if is_usable() {
        // A terminal that refuses the change takes no other one either.
        let _ = crossterm::terminal::disable_raw_mode();
    }
}

/// Tell whether this process put the terminal into raw mode. On Unix, the answer
/// does not touch the terminal. A terminal that does not answer counts as not raw.
pub(crate) fn is_raw() -> bool {
    crossterm::terminal::is_raw_mode_enabled().unwrap_or(false)
}

/// Why [`next_event`] cannot give the events of the terminal.
pub(crate) enum NoEvents {
    /// [`is_usable`] says no. That can change, for example after `fg`.
    NotUsable,
    /// The terminal gave an error, and a new read gives it again.
    Failed,
}

/// Wait at most `limit` for an event of the terminal, but only when
/// [`is_usable`] says so. `Ok(None)` means that no event came in `limit`.
#[expect(
    clippy::disallowed_methods,
    reason = "this is the one entrance, and it asks is_usable first"
)]
pub(crate) fn next_event(limit: Duration) -> Result<Option<Event>, NoEvents> {
    if !is_usable() {
        return Err(NoEvents::NotUsable);
    }
    if !crossterm::event::poll(limit).map_err(|_| NoEvents::Failed)? {
        return Ok(None);
    }
    crossterm::event::read()
        .map(Some)
        .map_err(|_| NoEvents::Failed)
}

/// Tell whether this process can use its terminal now.
///
/// The answer is `false` in the background, with no terminal, and after the
/// terminal closed. It can change, because `fg` and `bg` of a shell move a job.
/// So ask again before each use.
#[cfg(unix)]
pub(crate) fn is_usable() -> bool {
    let stdin = io::stdin();
    if stdin.is_terminal() {
        return is_in_foreground_of(&stdin);
    }
    File::open(CONTROLLING_TERMINAL).is_ok_and(|terminal| is_in_foreground_of(&terminal))
}

/// Tell whether this process is in the foreground of `terminal`.
///
/// A terminal that is not the controlling terminal of the process has no
/// foreground, and it suspends no process, so the answer is `true` there.
#[cfg(unix)]
fn is_in_foreground_of(terminal: &impl AsRawFd) -> bool {
    // SAFETY: `tcgetpgrp` takes the descriptor by value, and the caller holds
    // its owner. `getpgrp` takes nothing and cannot fail.
    let (foreground, own) = unsafe { (libc::tcgetpgrp(terminal.as_raw_fd()), libc::getpgrp()) };
    if foreground == -1 {
        return io::Error::last_os_error().raw_os_error() == Some(libc::ENOTTY);
    }
    foreground == own
}

/// Tell whether this process can use its terminal now. A platform with no job
/// control suspends no process.
#[cfg(not(unix))]
pub(crate) fn is_usable() -> bool {
    true
}
