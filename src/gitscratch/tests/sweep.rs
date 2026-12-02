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

/// The first line of a valid marker. The test spells the on-disk format out
/// here and does not take it from the crate, so a change of the format fails
/// the tests and does not pass unseen.
const MARKER_FORMAT_LINE: &str = "gitscratch-owner 1";

/// The contents of a valid marker for the process `pid`.
fn marker_for(pid: u32) -> String {
    format!("{MARKER_FORMAT_LINE}\npid {pid}\n")
}

/// What the root folder of a fabricated leftover holds besides its worktree.
enum Shape {
    /// An `owner` file with exactly these contents.
    Marker(String),
    /// A `hooks` folder and no `owner` file, which is the shape that a scratch
    /// had before the marker existed.
    HooksOnly,
    /// Nothing but the worktree.
    Bare,
}

/// The PID of a process that has finished and been reaped. The system does not
/// give the PID to a new process at once, so `kill(pid, 0)` gives `ESRCH`.
fn dead_pid() -> u32 {
    let mut child = childenv::fixture_command("true")
        .spawn()
        .expect("start `true`");
    let pid = child.id();
    child.wait().expect("reap `true`");
    pid
}

/// Fabricate the leftover of a scratch in `repo`: a fresh root folder that
/// holds what `shape` says, and a linked worktree named `worktree` in it. It
/// returns the root folder and the path of the worktree as git spells it.
/// macOS can spell `/var/...` as `/private/var/...`, so the path comes from the
/// list of git and not from the root folder. The caller keeps the root folder
/// alive, and its drop removes the files of the test.
fn fabricated_leftover(repo: &TestRepo, shape: Shape) -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::TempDir::new().expect("make a root folder");
    let write_owner = |contents: &str| {
        std::fs::write(root.path().join("owner"), contents).expect("write the owner file");
    };
    let make_hooks = || {
        std::fs::create_dir(root.path().join("hooks")).expect("make the hooks folder");
    };
    match shape {
        Shape::Marker(contents) => write_owner(&contents),
        Shape::HooksOnly => make_hooks(),
        Shape::Bare => {}
    }
    let before = linked_worktrees(repo);
    let worktree = root.path().join("worktree");
    repo.git(&[
        "worktree",
        "add",
        "-q",
        "--detach",
        worktree.to_str().expect("the path is UTF-8"),
        "main",
    ]);
    let spelled = linked_worktrees(repo)
        .into_iter()
        .find(|entry| !before.contains(entry))
        .expect("git lists the new worktree");
    (root, spelled)
}

/// The ways in which a leftover is not untouched: git no longer lists it, or
/// its worktree folder or its root folder is gone. An empty list means that the
/// leftover stays.
fn leftover_problems(repo: &TestRepo, leftover: &Path, case: &str) -> Vec<String> {
    let mut problems = Vec::new();
    if !linked_worktrees(repo).iter().any(|entry| entry == leftover) {
        problems.push(format!("{case}: the leftover is no longer registered"));
    }
    if !leftover.exists() {
        problems.push(format!("{case}: the worktree folder is gone"));
    }
    if !leftover.parent().is_some_and(Path::exists) {
        problems.push(format!("{case}: the root folder is gone"));
    }
    problems
}

/// Assert that each fabricated leftover is untouched. It reports every case
/// that failed, and not only the first.
fn assert_leftovers_stay(repo: &TestRepo, leftovers: &[(&str, tempfile::TempDir, PathBuf)]) {
    let problems: Vec<String> = leftovers
        .iter()
        .flat_map(|(case, _root, leftover)| leftover_problems(repo, leftover, case))
        .collect();
    assert!(problems.is_empty(), "{problems:#?}");
}

/// A leftover whose owner is alive stays. A new scratch must not remove the
/// worktree of a replay that still runs. Case one names this process, which
/// is alive, and `kill(pid, 0)` gives success. Case two names PID 1, which is
/// alive, and `kill` gives `EPERM` for a user who is not root. As root it gives
/// success. Both answers mean "alive", so the case holds for each user.
#[test]
fn a_leftover_whose_owner_is_alive_stays() {
    let repo = conflicting_repo();
    let cases = [
        ("this process", std::process::id()),
        ("pid 1, EPERM for a user who is not root", 1),
    ];
    let leftovers: Vec<_> = cases
        .iter()
        .map(|(case, pid)| {
            let (root, leftover) = fabricated_leftover(&repo, Shape::Marker(marker_for(*pid)));
            (*case, root, leftover)
        })
        .collect();

    let scratch = Repo::open(repo.path())
        .expect("open the fixture")
        .scratch("main")
        .expect("build a later scratch");
    assert_leftovers_stay(&repo, &leftovers);
    drop(scratch);
}

/// A linked worktree that holds no valid marker stays. The sweep removes only
/// what it can prove is a dead scratch, so a worktree of the developer, a
/// scratch of an older version, and a marker of another format all stay.
/// Case one is a plain `git worktree add`. Case two has the `hooks` folder of
/// an older scratch and no `owner` file. Case three has a marker of format 2
/// with a dead PID, so only the check of the format line keeps it.
#[test]
fn a_linked_worktree_with_no_valid_marker_stays() {
    let repo = conflicting_repo();
    let dead = dead_pid();
    let cases = [
        ("a plain worktree", Shape::Bare),
        ("the old shape, hooks and no owner", Shape::HooksOnly),
        (
            "a marker of format 2 with a dead PID",
            Shape::Marker(format!("gitscratch-owner 2\npid {dead}\n")),
        ),
    ];
    let leftovers: Vec<_> = cases
        .into_iter()
        .map(|(case, shape)| {
            let (root, leftover) = fabricated_leftover(&repo, shape);
            (case, root, leftover)
        })
        .collect();

    let scratch = Repo::open(repo.path())
        .expect("open the fixture")
        .scratch("main")
        .expect("build a later scratch");
    assert_leftovers_stay(&repo, &leftovers);
    drop(scratch);
}

/// A sweep that cannot remove a leftover still lets the replay give its
/// verdict. The leftover has a valid marker and a dead PID, and `git worktree
/// lock` makes `git worktree remove --force` refuse it. The replay must still
/// return `Ok` with a conflict cost, and the sweep must keep the root folder,
/// because the worktree is still registered. The sweep never fails a replay.
#[test]
fn a_sweep_that_cannot_remove_a_leftover_still_lets_the_replay_give_its_verdict() {
    let repo = conflicting_repo();
    let (root, leftover) = fabricated_leftover(&repo, Shape::Marker(marker_for(dead_pid())));
    repo.git(&[
        "worktree",
        "lock",
        leftover.to_str().expect("the path is UTF-8"),
    ]);

    let scratch = Repo::open(repo.path())
        .expect("open the fixture")
        .scratch("left")
        .expect("a failed removal must not fail the scratch");
    let conflicts = scratch
        .replay_rebase("right")
        .expect("a failed removal must not fail the replay");
    assert!(
        !conflicts.is_clean(),
        "the replay must give its verdict, a conflict: {conflicts:?}"
    );
    assert_leftovers_stay(&repo, &[("a locked leftover", root, leftover)]);
    drop(scratch);
}
