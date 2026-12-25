//! The integration tests of `thermal-watch`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process.

mod duration_bounds;
mod dvfs_decode;
mod json_output;
mod live_machine;
mod load_bounds;
mod mhz_units;
mod render_bar;
mod sample_parse;
mod stream_lifecycle;
mod verdict;
