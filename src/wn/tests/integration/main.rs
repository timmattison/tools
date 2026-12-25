//! The integration tests of `wn`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap in these tests is an assertion, not an unhandled error: on the temporary directory and the fixture files that a test just made, or on the spawn of the freshly built binary"
)]

mod cli;
mod hostile_git_environment;
