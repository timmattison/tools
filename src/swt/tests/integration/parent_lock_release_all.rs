//! `release_all_held_locks`, the release path no destructor can cover.
//!
//! A process that exits from inside a locked region unwinds nothing, so the lock
//! guard's `Drop` never runs. The registry of locks *this* process created is
//! what the signal teardown drains instead, and it is also what keeps that drain
//! honest: a lock file this process did not create is never removed, and a guard
//! still on the stack afterwards must not remove a successor's lock either.
//!
//! **This runs in a process of its own on purpose.** The registry is
//! process-global, so a `release_all_held_locks` call would yank the lock out
//! from under any test holding one concurrently in the same process — cargo runs
//! a binary's tests in threads, and the tests of `parent_lock` hold such locks.
//! So the test starts this binary again on itself alone. One process, one test,
//! no bystanders.

use std::fs::File;

use crate::support::TestRepo;
use gitscratch::testing::{child_ran, run_child_half};
use swt::lock::{release_all_held_locks, with_parent_lock};

/// Basename of the lock file inside the repository's shared git directory.
const LOCK_FILE: &str = "swt.lock";

/// Marks the child half of
/// [`it_drops_the_locks_this_process_holds_and_never_touches_any_other_file`].
const CHILD_MARKER: &str = "SWT_RELEASE_ALL_CHILD";

/// The path of the one test here, which the child half runs alone. The compiler
/// does not check this string against the test it names, so `run_child_half`
/// requires the child to say that it ran.
const RELEASE_TEST: &str = "parent_lock_release_all::\
    it_drops_the_locks_this_process_holds_and_never_touches_any_other_file";

#[test]
fn it_drops_the_locks_this_process_holds_and_never_touches_any_other_file() {
    if std::env::var_os(CHILD_MARKER).is_some() {
        assert_only_the_locks_of_this_process_are_dropped();
        child_ran();
        return;
    }

    let outcome = run_child_half(RELEASE_TEST, |child| {
        child.env(CHILD_MARKER, "1");
    });
    if let Err(report) = outcome {
        panic!("{report}");
    }
}

/// The child half: the only test of its process, so it can drop every lock.
///
/// # Panics
///
/// Panics when a lock of this process stays, or when any other file goes away.
fn assert_only_the_locks_of_this_process_are_dropped() {
    let repo = TestRepo::new();
    let held = repo.path().join(".git").join(LOCK_FILE);

    // A lock file this process never created, in a repository it has no claim
    // on. Standing in for another `swt` run's live lock.
    let other_repo = TestRepo::new();
    let foreign = other_repo.path().join(".git").join(LOCK_FILE);
    File::create(&foreign).expect("foreign lock fixture");

    with_parent_lock(repo.path(), || {
        assert!(
            held.exists(),
            "fixture precondition: the region should hold a lock at {}",
            held.display()
        );

        release_all_held_locks();

        assert!(
            !held.exists(),
            "a lock this process holds must be dropped on the way out"
        );
        assert!(
            foreign.exists(),
            "a lock this process never created must never be removed"
        );

        // With the lock given up, another `swt` is free to take it. Standing one
        // in proves the guard still on this stack cannot delete a file it no
        // longer owns.
        File::create(&held).expect("successor lock fixture");
    });

    assert!(
        held.exists(),
        "the outgoing guard removed a lock it had already given up"
    );
    assert!(foreign.exists(), "a foreign lock was removed after all");
}
