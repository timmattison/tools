//! The integration tests of `krt`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::missing_docs_in_private_items)]
#![deny(clippy::print_stdout, clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "each unwrap in these tests is an assertion about the harness, not an unhandled error: the open of the pseudo terminal, the spawn of the freshly built binary, or the decode of the output that the binary wrote"
)]

mod cli;
mod replay;
mod terminal;
