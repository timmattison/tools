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
use std::path::Path;
use std::process::ExitCode;

use crate::macos::{self, MacKernel};
use crate::release::{self, release_run_file};

/// The flag that starts the guardian. `wb` gives it to the copy that it
/// starts.
pub const GUARDIAN_FLAG: &str = "--guardian";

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
