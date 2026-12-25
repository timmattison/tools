//! The integration tests of `prgz`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

#![warn(clippy::print_stdout)]
#![warn(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap and expect in these tests is an assertion, not an unhandled error: on the temporary directories and fixture files that a test just made, on the spawn of the freshly built binary, or on the prgz API under test"
)]

mod cli;
mod compress;
