//! The tests of the guards of this repository, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process, thus no test changes
//! the environment or the directory of that process.

mod alternate_screen;
mod arboard_ban;
mod audit_ignore_list;
mod build_scripts;
mod bundled_c;
mod clippy_superset;
mod dependency_wall;
mod dev_profile;
mod doc_links;
mod doc_placement;
mod git_env_sweep;
mod op_wall;
mod pre_commit_hook;
mod stop_signal_ban;
mod support;
mod swt_check_ignored;
mod target_lint_parity;
mod test_targets;
mod tool_index_coverage;
mod trippy_wall;
mod wait_bounds;
mod workspace_lint_inheritance;
