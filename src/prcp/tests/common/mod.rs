//! The code that the test targets of `prcp` share.

use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

/// Give the child of `command` a session of its own with no controlling
/// terminal. Then `/dev/tty` does not open, and `prcp` cannot change the mode of
/// the terminal of the person who started the test run.
pub fn take_the_terminal_away(command: &mut Command) {
    // SAFETY: `setsid` is async-signal-safe, and an error of the system holds
    // only a number, thus the closure does not allocate.
    unsafe {
        command.pre_exec(|| {
            if libc::setsid() == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}
