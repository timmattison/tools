//! The integration tests of `popstop`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod cli;
mod device_turn;
mod lock_kill;
mod no_alloc;
mod output_unit;
mod render_panic;
mod shared;
