//! The binary of `lg`. It runs on macOS and Linux only.

use std::process::ExitCode;

/// Runs `lg` on a unix platform.
#[cfg(unix)]
fn main() -> ExitCode {
    lg::app::main()
}

/// Says that `lg` runs on macOS and Linux only.
#[cfg(not(unix))]
fn main() -> ExitCode {
    use std::io::Write;

    // A write that fails has no other place to report.
    let _ = writeln!(std::io::stderr(), "lg runs on macOS and Linux only");
    ExitCode::from(1)
}
