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

/// The terminal that `crossterm` uses when standard input is not one.
#[cfg(unix)]
const CONTROLLING_TERMINAL: &str = "/dev/tty";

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
