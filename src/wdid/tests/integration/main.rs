//! The integration tests of `wdid`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process.

mod added_dates;
mod catalog;
mod cli;
mod command_words;
mod defs;
mod defs_findings;
mod defs_render;
mod history_source;
mod origin;
mod render;
mod rules;
mod shell_definitions;
mod support;
mod tally;
mod workspace;
