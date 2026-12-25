//! The integration tests of `nwt`, in one test binary.
//!
//! Each file in `tests/` is one more link with a copy of each dependency, thus
//! each test file is a module here. The guard `repo_guards::test_targets`
//! refuses a second test target, and a file here that has no `mod` line.
//!
//! The tests of all modules run as threads of one process. A test that needs an
//! environment of its own thus starts this binary again, with
//! `gitscratch::testing::run_child_half`.

mod branch_already_exists;
mod branch_tracks_remote;
mod builder_guard;
mod detached_git_dir;
mod failed_run_leaves_nothing;
mod git_env_isolation;
mod link_children;
mod no_raw_nwt_spawn;
mod no_zellij;
mod post_checkout_hook_failure;
mod private_home;
mod production_git_env_isolation;
mod quiet_hooks_warning;
mod run_fixes_hooks_no_warning;
mod run_install_dedup;
mod sparse_exclude;
mod support;
mod tmux_removed;
mod worktrees_dir_override;
