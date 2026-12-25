//! Build script that gives the library the stamp of the build.
//!
//! Sets environment variables for use by the library:
//! - `BUILD_GIT_HASH`: the short git commit hash (7 chars), "unknown", or "dev"
//! - `BUILD_GIT_DIRTY`: "dirty", "clean", or "unknown"
//!
//! Only a release build names its commit. The output of this script is an input
//! of each crate that depends on `buildinfo`, thus a commit in that output makes
//! cargo compile most of the workspace again after each commit. A dev build and
//! a test build get the fixed stamp "dev", and they watch no file of git.
//! `docs/build-cache.md` holds the rule and the cost of the release stamp.
//! `src/repo-guards/tests/integration/build_scripts.rs` holds the tests of both stamps.
//!
//! The git directory is discovered dynamically using `git rev-parse --git-dir`,
//! which works correctly in both regular repositories and git worktrees.

use std::path::PathBuf;

// Share the rerun-path selection logic with the library's test suite so it can
// be unit tested (a build script cannot be tested directly).
#[path = "src/rerun.rs"]
mod rerun;

/// The variable that cargo sets to `release` for the release profile and for
/// each profile that inherits from it, and to `debug` for each other profile.
const PROFILE_ENV: &str = "PROFILE";

/// The value of [`PROFILE_ENV`] for a build that a person installs.
const RELEASE_PROFILE: &str = "release";

/// The hash of a build that is not a release build.
const DEV_HASH: &str = "dev";

/// A field that this script does not read, or that git does not give.
const UNKNOWN: &str = "unknown";

fn main() {
    let profile = std::env::var(PROFILE_ENV).expect("cargo sets PROFILE for each build script");
    let (git_hash, git_dirty) = if profile == RELEASE_PROFILE {
        watch_git();
        (get_git_hash(), get_git_dirty())
    } else {
        // With no `rerun-if-changed` line, cargo watches each file of the
        // package. This script reads no file, thus it watches only itself.
        println!("cargo:rerun-if-changed=build.rs");
        (Some(DEV_HASH.to_string()), None)
    };

    let git_hash = git_hash.unwrap_or_else(|| UNKNOWN.to_string());
    let git_dirty = git_dirty.unwrap_or_else(|| UNKNOWN.to_string());
    println!("cargo:rustc-env=BUILD_GIT_HASH={git_hash}");
    println!("cargo:rustc-env=BUILD_GIT_DIRTY={git_dirty}");
}

/// Tells cargo which git files to watch, so a new commit (including a moved
/// branch) forces this script to rerun and recapture the hash.
fn watch_git() {
    // Dynamically find the git directory (works in worktrees too)
    if let Some(git_dir) = get_git_dir() {
        // Branch refs live in the common dir, which differs from `git_dir` in a
        // linked worktree; fall back to `git_dir` when they coincide.
        let git_common_dir = get_git_common_dir().unwrap_or_else(|| git_dir.clone());
        let head_contents = std::fs::read_to_string(git_dir.join("HEAD")).unwrap_or_default();

        for path in rerun::rerun_if_changed_paths(&git_dir, &git_common_dir, &head_contents) {
            println!("cargo:rerun-if-changed={}", path.display());
        }
    }
}

fn get_git_hash() -> Option<String> {
    let output = childenv::command("git")
        .args(["rev-parse", "--short=7", "HEAD"])
        .output()
        .ok()?;

    if output.status.success() {
        Some(String::from_utf8_lossy(&output.stdout).trim().to_string())
    } else {
        None
    }
}

fn get_git_dirty() -> Option<String> {
    // Check for unstaged changes
    let unstaged = childenv::command("git")
        .args(["diff", "--quiet"])
        .output()
        .ok()?;

    if !unstaged.status.success() {
        return Some("dirty".to_string());
    }

    // Also check for staged changes
    let staged = childenv::command("git")
        .args(["diff", "--quiet", "--cached"])
        .output()
        .ok()?;

    if staged.status.success() {
        Some("clean".to_string())
    } else {
        Some("dirty".to_string())
    }
}

fn get_git_dir() -> Option<PathBuf> {
    git_rev_parse(&["rev-parse", "--git-dir"])
}

fn get_git_common_dir() -> Option<PathBuf> {
    git_rev_parse(&["rev-parse", "--git-common-dir"])
}

fn git_rev_parse(args: &[&str]) -> Option<PathBuf> {
    let output = childenv::command("git").args(args).output().ok()?;

    if output.status.success() {
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        Some(PathBuf::from(path))
    } else {
        None
    }
}
