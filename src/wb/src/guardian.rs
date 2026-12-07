//! The guardian: a copy of `wb` that releases a run file when `wb` ends.
//!
//! A `SIGKILL` of `wb` runs none of its exit code, and the processes that
//! `wb` stopped stay stopped. `wb` thus starts a copy of itself with
//! `--guardian <RUN_FILE>`, in its own process group, with a pipe on its
//! standard input. `wb` keeps the write end of the pipe and never writes to
//! it.
//!
//! When `wb` ends in any way, the kernel closes each descriptor of `wb`, and
//! the write end of the pipe with them. The guardian then reads end of file.
//! No other process holds the write end, thus end of file means that `wb`
//! ended. The guardian then releases its run file with the code of
//! `wb --release` ([`release_run_file`]), and it exits.
//!
//! The guardian ignores the signals that end or stop `wb` ([`IGNORED_SIGNALS`]),
//! because it must outlive `wb`. Only `SIGKILL` ends it, and a `SIGKILL` of
//! the guardian leaves the processes of `wb` stopped, as before.

use std::ffi::c_int;
use std::io::{self, Write};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, ChildStdin, ExitCode, Stdio};

use crate::macos::{self, MacKernel};
use crate::release::{self, release_run_file};

/// The flag that starts the guardian. `wb` gives it to the copy that it
/// starts.
pub const GUARDIAN_FLAG: &str = "--guardian";

/// The guardian that a limit run holds.
///
/// The handle keeps the write end of the pipe on the standard input of the
/// guardian. `wb` never writes to it. A drop of the handle closes the pipe,
/// and the guardian then reads end of file. The kernel closes the pipe in the
/// same way when `wb` ends in any manner, a `SIGKILL` included.
///
/// The drop does not kill the guardian and does not wait for it. The
/// guardian must outlive `wb`, because its work starts when `wb` ends. The
/// guardian is not reaped, and `init` adopts it when `wb` exits.
#[derive(Debug)]
pub struct Guardian {
    /// The guardian process. The handle never waits for it, because the
    /// guardian must run after `wb` ends.
    child: Child,
    /// The write end of the pipe on the standard input of the guardian. The
    /// handle holds it only to keep the pipe open until the drop.
    _input: ChildStdin,
}

impl Guardian {
    /// Starts the guardian for `run_file`: a copy of this program with
    /// [`GUARDIAN_FLAG`] and the path of the run file.
    ///
    /// The guardian gets these settings:
    ///
    /// - It starts through `childenv::command`, thus it inherits no git
    ///   variable of a hook.
    /// - It has a process group of its own, thus the Ctrl-C and the Ctrl-Z of
    ///   the terminal reach `wb` and not the guardian.
    /// - Its standard input is a pipe, which is the signal of the end of `wb`.
    /// - Its standard output is null, because it prints nothing there.
    /// - Its standard error is the standard error of `wb`, thus its report
    ///   reaches the terminal of `wb`.
    ///
    /// # Errors
    ///
    /// Returns the error of the system when the path of this program is
    /// unknown or the process cannot start.
    pub fn start(run_file: &Path) -> io::Result<Self> {
        let program = std::env::current_exe()?;
        let mut child = childenv::command(program)
            .arg(GUARDIAN_FLAG)
            .arg(run_file)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .process_group(0)
            .spawn()?;
        let Some(input) = child.stdin.take() else {
            return Err(io::Error::other(
                "the guardian has no pipe on its standard input",
            ));
        };
        Ok(Self {
            child,
            _input: input,
        })
    }

    /// Gives the process ID of the guardian.
    #[must_use]
    pub fn pid(&self) -> u32 {
        self.child.id()
    }
}

/// The signals that the guardian ignores.
///
/// `SIGINT`, `SIGTERM`, `SIGHUP`, and `SIGTSTP` end or suspend `wb`, and the
/// guardian must outlive each of them. `SIGTTOU` is extra: the guardian is in
/// a background process group, and a write to a terminal with `tostop` set
/// stops such a process. A stopped guardian never exits.
pub const IGNORED_SIGNALS: [c_int; 5] = [
    libc::SIGINT,
    libc::SIGTERM,
    libc::SIGHUP,
    libc::SIGTSTP,
    libc::SIGTTOU,
];

/// Waits for the end of the input, and releases `run_file`.
///
/// The steps run in this order:
///
/// 1. Ignore [`IGNORED_SIGNALS`].
/// 2. Read standard input until end of file or a read error. Both go on to
///    the release, because a guardian that stops early leaves nobody to
///    resume the processes.
/// 3. Release the run file, as `wb --release` does.
/// 4. Write each line of the report to standard error, with the prefix
///    `wb: guardian: `. A write that fails is ignored, because the terminal
///    of `wb` can be gone.
///
/// Gives the exit code of the release, or 1 when a step fails.
#[must_use]
pub fn run(run_file: &Path) -> ExitCode {
    if let Err(error) = macos::ignore_signals(&IGNORED_SIGNALS) {
        say(&error.to_string());
        return ExitCode::FAILURE;
    }
    let _ = io::copy(&mut io::stdin().lock(), &mut io::sink());
    let mut kernel = match MacKernel::new() {
        Ok(kernel) => kernel,
        Err(error) => {
            say(&error.to_string());
            return ExitCode::FAILURE;
        }
    };
    match release_run_file(run_file, &mut kernel, release::RELEASE_WAIT) {
        Ok(report) => {
            if !report.is_empty() {
                for line in report.to_string().lines() {
                    say(line);
                }
            }
            ExitCode::from(report.exit_code())
        }
        Err(error) => {
            say(&error.to_string());
            ExitCode::FAILURE
        }
    }
}

/// Writes one line to standard error with the prefix of the guardian, and
/// ignores a failed write.
fn say(line: &str) {
    let _ = writeln!(io::stderr().lock(), "wb: guardian: {line}");
}
