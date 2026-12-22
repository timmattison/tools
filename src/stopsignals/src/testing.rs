//! Starts a child with each stop signal at a disposition that a test states.
//!
//! A test of a tool that reads the stop signals depends on the dispositions
//! that the tool inherits. `cargo test` under `nohup` or in a background job
//! of a shell hands an ignored signal to each child, and such a test then
//! measures the test run and not the tool. This module states the
//! dispositions, so the result is the same in each run.

use std::ffi::c_int;
use std::io;
use std::os::unix::process::CommandExt;
use std::process::Command;

use crate::STOP_SIGNALS;

/// Makes `command` start its child with each member of [`STOP_SIGNALS`] at its
/// default action, and then with each signal of `ignored` set to ignore.
///
/// An `ignored` of `&[libc::SIGHUP]` models `nohup`. An empty `ignored` models
/// a start from a terminal. A caught signal goes back to its default action at
/// `exec`, but an ignored signal stays ignored, so the reset is necessary when
/// the test run itself inherited an ignored signal.
pub fn start_with_dispositions(command: &mut Command, ignored: &[c_int]) {
    // Copied before the fork, so the closure does not allocate after it.
    let ignored: Vec<c_int> = ignored.to_vec();
    // SAFETY: the closure runs in the child between `fork` and `exec`, where
    // only async-signal-safe calls are legal. `signal` is one. The closure
    // reads `ignored`, which was built before the fork, and an error of the
    // system holds only a number, thus the closure does not allocate.
    unsafe {
        command.pre_exec(move || {
            for signal in STOP_SIGNALS {
                set(signal, libc::SIG_DFL)?;
            }
            for &signal in &ignored {
                set(signal, libc::SIG_IGN)?;
            }
            Ok(())
        });
    }
}

/// Sets the disposition of `signal` to `disposition`, which is `SIG_DFL` or
/// `SIG_IGN`. The function is async-signal-safe.
fn set(signal: c_int, disposition: libc::sighandler_t) -> io::Result<()> {
    // SAFETY: `signal` takes both arguments by value, and neither disposition
    // is a function that the kernel calls.
    if unsafe { libc::signal(signal, disposition) } == libc::SIG_ERR {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
