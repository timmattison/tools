//! The integration tests of `prcp`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![warn(clippy::panic)]
#![deny(clippy::unimplemented)]
#![warn(clippy::cast_possible_truncation)]
#![warn(clippy::cast_sign_loss)]
#![warn(clippy::cast_precision_loss)]
#![deny(clippy::print_stdout)]
#![deny(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "each unwrap and expect in these tests acts on the temporary directory, the pipe, or the terminal that a test just made, or on the spawn of the freshly built binary. A failure of one is a broken harness, not the behavior under test"
)]

#[cfg(unix)]
mod common;
mod final_check;
mod landing;
mod no_shell_integration;
mod open_file_limit;
mod recursive;
mod same_file;
mod stop_signals;
