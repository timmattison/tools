//! The integration tests of `wb`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod cli;
mod console;
mod dry_run;
mod guardian;
mod limit;
#[cfg(target_os = "macos")]
mod support;
