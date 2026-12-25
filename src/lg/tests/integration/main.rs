//! The integration tests of `lg`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod cli;
mod daemon;
mod lock_refusal;
#[cfg(unix)]
mod support;
