//! The integration tests of `ff`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus a test that
//! changes its process starts this binary again, with
//! `gitscratch::testing::run_child_half`. See "Test Targets" in CLAUDE.md.

mod boundaries;
mod cli;
mod common;
mod errors;
mod interrupt;
mod machine;
mod plan;
mod sigusr1;
mod walk;
