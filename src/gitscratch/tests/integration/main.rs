//! The integration tests of `gitscratch`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process. A test that needs an
//! environment or a process of its own thus starts this binary again, with
//! `gitscratch::testing::run_child_half`.

mod bisect;
mod conflicts;
mod console_progress;
mod decoy_repository;
mod diffs;
mod executable;
mod halts;
mod hook_environment;
mod isolation;
mod merges;
mod pty;
mod pty_descriptors;
mod replay_progress;
mod repo;
mod safety;
