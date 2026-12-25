//! The integration tests of `workit`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod audit;
mod discovery;
mod duplicates;
mod exclude;
mod manifest;
mod output;
mod resilience;
mod version;
mod worktree;
