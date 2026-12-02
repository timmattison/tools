//! The dry run: a scan each 10 ms, and a report each second.
//!
//! The dry run sends no signal. Ctrl-C stops it. It also stops at its next
//! report when its standard output has no reader, for example after
//! `wb node -c 1 --dry-run | head -3`.

use std::convert::Infallible;
use std::io::{self, Write};
use std::process::ExitCode;
use std::thread;
use std::time::{Duration, Instant};

use crate::limit::Cores;
use crate::macos::{self, MacKernel};
use crate::name::ProcessName;
use crate::scan::{Kernel, Scanner};

/// The time between two scans.
pub const SCAN_PERIOD: Duration = Duration::from_millis(10);

/// The time between two reports.
pub const REPORT_PERIOD: Duration = Duration::from_secs(1);

/// Runs the dry run of the processes of `name` with the limit `limit`, and
/// gives the exit code.
///
/// The end of the reader of the standard output is a normal end. Each other
/// error prints its reason, and gives the exit code 1.
#[must_use]
pub fn run(name: ProcessName, limit: Cores) -> ExitCode {
    match report_until_error(name, limit, &mut io::stdout().lock()) {
        Err(error) if error.kind() == io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("wb: {error}");
            ExitCode::FAILURE
        }
        Ok(never) => match never {},
    }
}

/// Scans and reports until an error stops it.
fn report_until_error(
    name: ProcessName,
    limit: Cores,
    out: &mut impl Write,
) -> io::Result<Infallible> {
    let mut kernel = MacKernel::new()?;
    let me = macos::me();
    let wb_started = kernel
        .task(me.pid)
        .map(|task| task.started)
        .ok_or_else(|| io::Error::other("wb cannot read its own start time"))?;
    let mut scanner = Scanner::new(name, me, wb_started);
    let mut window_start = Instant::now();
    let mut next_scan = window_start;
    loop {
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
