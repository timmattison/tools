//! The integration tests of `gitnuke`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod cli;
mod detached_git_dir;
mod hostile_git_environment;
