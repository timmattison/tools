//! The integration tests of `sidecar`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

mod add;
mod isolation;
mod path;
mod setup_hook;
mod setup_rules;
mod status;
mod support;
mod version;
mod worktree;
