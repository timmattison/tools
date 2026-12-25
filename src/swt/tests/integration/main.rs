//! The integration tests of `swt`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process. A test that needs an
//! environment or a process of its own thus starts this binary again, with
//! `gitscratch::testing::run_child_half`.

mod cli;
mod create;
mod create_name_validation;
mod git_runner;
mod hostile_git_environment;
mod interrupt;
mod list;
mod merge;
mod parent_lock;
mod parent_lock_release_all;
mod spawn_isolation;
mod support;
mod teardown_hold;
