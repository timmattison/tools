//! The integration tests of `symfix`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap and expect in these tests is an assertion, not an unhandled error: on the temporary directory that a test just made, or on the links and files that it put there"
)]

mod cli;
mod repair;
mod scan;
