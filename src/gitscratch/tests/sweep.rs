//! A scratch worktree that a signal left behind.
//!
//! A signal stops a process with no `Drop`, so the worktree of a replay stays
//! registered in the repository of the developer. The next scratch must remove
//! it.

#![cfg(unix)]

use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::time::{Duration, Instant};

use gitscratch::testing::git_shim::GitShim;
use gitscratch::testing::{conflicting_repo, TestRepo};
use gitscratch::Repo;

/// The variable that tells the child half which repository to replay in. A
/// normal run of the suite does not set it, thus the child half returns at once.
const FIXTURE_VARIABLE: &str = "GITSCRATCH_SWEEP_FIXTURE";

/// The name of the child half. The parent passes it to the test binary with
/// `--exact`.
const CHILD_HALF: &str = "sigkill_child_half";

/// How long the shim holds the `git rebase` of the child. It bounds the life of
/// the child when the test dies before it kills the child.
const HOLD: Duration = Duration::from_secs(60);

/// How long the parent waits for the child to reach `git rebase`.
const DEADLINE: Duration = Duration::from_secs(120);

/// The time between two polls of the log of the shim.
const POLL: Duration = Duration::from_millis(20);

/// The child half of the test below. It builds a scratch worktree and starts a
/// replay. The shim holds the replay before `git rebase`, so the parent can
/// kill the child while the scratch worktree exists. It returns at once when
/// the parent set no fixture.
#[test]
fn sigkill_child_half() {
    let Some(fixture) = std::env::var_os(FIXTURE_VARIABLE) else {
        return;
    };
    let repo = Repo::open(Path::new(&fixture)).expect("open the fixture");
    let scratch = repo.scratch("left").expect("build a scratch worktree");
    let _ = scratch.replay_rebase("right");
}

/// A child process in its own process group. Its drop kills the whole group,
/// so a panic in the test leaves no orphan.
struct ChildGroup {
    child: Child,
}

impl ChildGroup {
    /// Send SIGKILL to the whole process group of the child. It returns the
    /// result of `killpg`: 0 for success, -1 for failure.
    ///
    /// The group holds the child, and the `sh` and the `sleep` of the shim.
    /// Killing only the child lets the orphaned shim run `git rebase` into the
    /// leftover one second later, and that races the sweep. A terminal sends
    /// Ctrl-C and SIGHUP to the whole foreground group in the same way.
    fn kill_group(&self) -> i32 {
        let pgid = i32::try_from(self.child.id()).expect("a PID fits in an i32");
        // SAFETY: `killpg` sends a signal to a process group that this test
        // made with `process_group(0)`. It reads no memory of this program.
        #[expect(unsafe_code, reason = "killpg has no safe wrapper in std")]
        unsafe {
            libc::killpg(pgid, libc::SIGKILL)
        }
    }
}

impl Drop for ChildGroup {
    fn drop(&mut self) {
        // Send the signal only while the child is not reaped. Until the reap,
        // the child or its zombie holds the PID, which is also the ID of the
        // group, so the signal cannot reach another group. After the reap, the
        // system can give that ID to a new group of an unrelated process.
        // `try_wait` keeps the status of a child that was reaped, so it gives
        // `Ok(None)` only for a child that is not reaped.
        if let Ok(None) = self.child.try_wait() {
            // The group can be gone already, so the result does not matter.
            let _ = self.kill_group();
            let _ = self.child.wait();
        }
    }
}

/// The linked worktrees that git lists for `repo`. The first entry of the list
/// is the main worktree, and this function leaves it out.
fn linked_worktrees(repo: &TestRepo) -> Vec<PathBuf> {
    let listing = repo.git(&["worktree", "list", "--porcelain", "-z"]);
    listing
        .split('\0')
        .filter_map(|field| field.strip_prefix("worktree "))
        .skip(1)
        .map(PathBuf::from)
        .collect()
}

/// A scratch worktree that SIGKILL left behind is removed by the next scratch
/// of the same repository. The child holds a replay at `git rebase`, the parent
/// kills its process group, and the parent builds a new scratch. The leftover
/// must leave the worktree list, and its folder must go.
#[test]
fn a_later_scratch_removes_the_worktree_of_a_replay_that_sigkill_stopped() {
    let repo = conflicting_repo();
    let shim = GitShim::with_pause(&["rebase"], HOLD);

    let mut command = childenv::fixture_command(std::env::current_exe().expect("test binary"));
    command
        .args([CHILD_HALF, "--exact", "--nocapture"])
        .env("PATH", shim.path_variable())
        .env(FIXTURE_VARIABLE, repo.path())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .process_group(0);
    let mut child = ChildGroup {
        child: command.spawn().expect("start the child half"),
    };

    let start = Instant::now();
    while !shim
        .calls()
        .iter()
        .any(|call| call.subcommand() == Some("rebase"))
    {
        if let Some(status) = child.child.try_wait().expect("poll the child") {
            let mut output = String::new();
            for stream in [
                child
                    .child
                    .stdout
                    .take()
                    .map(|s| Box::new(s) as Box<dyn std::io::Read>),
                child
                    .child
                    .stderr
                    .take()
                    .map(|s| Box::new(s) as Box<dyn std::io::Read>),
            ]
            .into_iter()
            .flatten()
            {
                let mut stream = stream;
                let _ = std::io::Read::read_to_string(&mut stream, &mut output);
            }
            panic!("the child exited with {status} before `git rebase`:\n{output}");
        }
        assert!(
            start.elapsed() < DEADLINE,
            "the child did not reach `git rebase` in time"
        );
        std::thread::sleep(POLL);
    }

    assert_eq!(child.kill_group(), 0, "kill the process group of the child");
    // A zombie still answers `kill(pid, 0)` with success, so reap the child.
    child.child.wait().expect("reap the child");

    let leftovers = linked_worktrees(&repo);
    assert_eq!(
        leftovers.len(),
        1,
        "the kill must leave a leftover, else the test proves nothing: {leftovers:?}"
    );
    let leftover = leftovers[0].clone();
    let root = leftover
        .parent()
        .expect("the leftover has a parent")
        .to_path_buf();
    assert!(
        root.exists(),
        "the kill must leave the folder of the leftover, else the test proves nothing"
    );

    let scratch = Repo::open(repo.path())
        .expect("open the fixture")
        .scratch("main")
        .expect("build a later scratch");
    assert!(
        !linked_worktrees(&repo).contains(&leftover),
        "the leftover is still registered: {leftover:?}"
    );
    assert!(
        !root.exists(),
        "the folder of the leftover is still there: {root:?}"
    );
    drop(scratch);
}
