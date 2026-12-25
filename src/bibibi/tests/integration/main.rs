//! The integration tests of `bibibi`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process.

mod arguments;
mod build;
mod exit_codes;
mod hermetic;
mod linear;
mod no_terminal;
mod patch;
mod preflight;
mod refusals;
mod restore;
mod signals;
mod support;
mod utf8;
