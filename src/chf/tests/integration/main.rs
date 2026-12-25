//! The integration tests of `chf`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process. A test that needs an
//! environment or a process of its own thus starts this binary again, with
//! `gitscratch::testing::run_child_half`.

// Stricter than the inherited `[workspace.lints]` set; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

mod app;
mod cli;
mod excerpt;
mod extract;
mod index;
mod launch;
mod picker;
mod query;
mod render;
mod search;
mod search_pool;
