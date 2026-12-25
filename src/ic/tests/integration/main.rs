//! The integration tests of `ic`, in one test binary.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process. See "Test Targets" in
//! CLAUDE.md.

mod cell_size;
mod common;
mod controlling_terminal;
mod cursor_contract;
mod diff;
mod emit_rgba;
mod kitty_refusal;
mod mosh_budget;
mod protocol_override;
mod will_display;
