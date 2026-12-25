//! The integration tests of `cwt`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

mod common;
mod detached_git_dir;
mod family_conflicts;
mod family_duplicate_names;
mod family_empty_repository;
mod family_listing;
mod family_main_worktree;
mod family_navigation;
mod family_opt_out;
mod file_states;
mod hostile_git_environment;
mod main_worktree;
mod main_worktree_climb;
mod pull_requests;
mod support;
mod worktree_listing;
