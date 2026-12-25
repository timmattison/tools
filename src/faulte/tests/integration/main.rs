//! The integration tests of `faulte`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus a test that
//! measures the whole process starts this binary again, with
//! `gitscratch::testing::run_child_half`. See "Test Targets" in CLAUDE.md.

mod cli;
mod history_budget;
mod observe;
mod tui_signals;
