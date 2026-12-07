//! The dry run: a scan each 10 ms, and a report each second.
//!
//! The dry run sends no signal. Ctrl-C stops it. It also stops at its next
//! report when its standard output has no reader, for example after
//! `wb node -c 1 --dry-run | head -3`, and after the time of the hidden
//! `--exit-after`.

use std::io::{self, Write};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use crate::limit::Cores;
use crate::macos::{self, MacKernel};
use crate::name::ProcessName;
use crate::rules::Policy;
use crate::scan::{Kernel, Scanner, SCAN_PERIOD};

/// The time between two reports.
pub const REPORT_PERIOD: Duration = Duration::from_secs(1);

/// Runs the dry run of the processes of `name` with the limit `limit`, and
/// gives the exit code. `exit_after` is the time after which the dry run
/// stops by itself.
///
/// The end of the reader of the standard output is a normal end, and so is
/// the end of `exit_after`. Each other error prints its reason, and gives the
/// exit code 1.
#[must_use]
pub fn run(
    name: ProcessName,
    limit: Cores,
    policy: Policy,
    exit_after: Option<Duration>,
) -> ExitCode {
    match report_until_end(name, limit, policy, exit_after, &mut io::stdout().lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("wb: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Scans and reports until an error stops it, or until `exit_after` ends.
fn report_until_end(
    name: ProcessName,
    limit: Cores,
    policy: Policy,
    exit_after: Option<Duration>,
    out: &mut impl Write,
) -> io::Result<()> {
    let mut kernel = MacKernel::new()?;
    let me = macos::me();
    let wb_started = kernel
        .task(me.pid)
        .map(|task| task.started)
        .ok_or_else(|| io::Error::other("wb cannot read its own start time"))?;
    let mut scanner = Scanner::new(name, me, wb_started, policy);
    let started = Instant::now();
    let mut window_start = started;
    let mut next_scan = window_start;
    loop {
        if exit_after.is_some_and(|bound| started.elapsed() >= bound) {
            return Ok(());
        }
        scanner.scan(&mut kernel)?;
        let now = Instant::now();
        let elapsed = now.saturating_duration_since(window_start);
        if elapsed >= REPORT_PERIOD {
            writeln!(out, "{}", scanner.report(limit, elapsed))?;
            out.flush()?;
            window_start = now;
        }
        next_scan = next_scan.checked_add(SCAN_PERIOD).unwrap_or(now);
        let now = Instant::now();
        match next_scan.checked_duration_since(now) {
            Some(wait) => thread::sleep(wait),
            // The scan fell behind. The next period starts now.
            None => next_scan = now,
        }
    }
}
