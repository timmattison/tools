//! The integration tests of `gitrdun`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod current_branch;
mod library;
mod vendored_libgit2;
