//! The sweep of scratch worktrees that a signal left behind.
//!
//! A signal stops a process with no `Drop`, so [`Scratch`](crate::scratch::Scratch)
//! cannot remove its worktree. The worktree stays registered in the repository
//! of the developer, and its folder stays in the temporary directory. Each new
//! scratch worktree removes such a leftover before it starts.
//!
//! Each scratch directory holds a marker file that names the process that made
//! it. The sweep removes a leftover only when the marker is valid and the
//! process is proven dead. Each other case keeps the entry.
//!
//! The sweep never runs `git worktree prune`. Pruning is repo-wide, and it
//! deletes the state of a worktree whose folder is only missing for now, for
//! example on an unmounted drive.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::git::{path_from_git, Git};

/// The name of the marker file in the root of a scratch directory.
const MARKER_FILE: &str = "owner";

/// The first line of a marker. It names the format and its version.
const MARKER_FORMAT_LINE: &str = "gitscratch-owner 1";

/// The prefix of the second line of a marker. The PID follows it.
const MARKER_PID_PREFIX: &str = "pid ";

/// The largest marker that the sweep reads, in bytes. A bigger file is not a
/// marker.
const MARKER_READ_CAP: u64 = 64;

/// The prefix of the field that starts a record of `git worktree list`.
const WORKTREE_FIELD_PREFIX: &[u8] = b"worktree ";

/// Write the marker of this process into `root`.
///
/// # Errors
///
/// Returns the error of the write.
pub(crate) fn write_marker(root: &Path) -> std::io::Result<()> {
    std::fs::write(
        root.join(MARKER_FILE),
        format!(
            "{MARKER_FORMAT_LINE}\n{MARKER_PID_PREFIX}{}\n",
            std::process::id()
        ),
    )
}

/// Read the linked worktrees from the output of `git worktree list --porcelain -z`.
///
/// Under `-z`, each field is one line and a NUL ends it. A record starts with
/// the field `worktree <path>`. The first record is the main worktree, and this
/// function leaves it out.
fn linked_worktrees(listing: &[u8]) -> Vec<PathBuf> {
    listing
        .split(|&byte| byte == 0)
        .filter_map(|field| field.strip_prefix(WORKTREE_FIELD_PREFIX))
        .skip(1)
        .map(|path| path_from_git(path.to_vec()))
        .collect()
}

/// Read the PID from the contents of a marker. A marker is valid only when it
/// is exactly `gitscratch-owner 1\npid <digits>\n` and the digits are a PID in
/// `1..=i32::MAX`.
fn parse_marker(contents: &[u8]) -> Option<i32> {
    let text = std::str::from_utf8(contents).ok()?;
    let rest = text.strip_prefix(MARKER_FORMAT_LINE)?.strip_prefix('\n')?;
    let digits = rest.strip_prefix(MARKER_PID_PREFIX)?.strip_suffix('\n')?;
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    digits.parse::<i32>().ok().filter(|&pid| pid >= 1)
}

/// Read the marker of the scratch directory `root`. It gives `None` when the
/// file is missing, unreadable, too big, or not valid.
fn read_marker(root: &Path) -> Option<i32> {
    let file = std::fs::File::open(root.join(MARKER_FILE)).ok()?;
    let mut contents = Vec::new();
    file.take(MARKER_READ_CAP + 1)
        .read_to_end(&mut contents)
        .ok()?;
    if contents.len() as u64 > MARKER_READ_CAP {
        return None;
    }
    parse_marker(&contents)
}

/// Tell if the process `pid` is proven dead.
///
/// Only the error `ESRCH` of `kill(pid, 0)` proves it. Success means the
/// process is alive. `EPERM` means a process of another user is alive. Each
/// other error leaves the answer open, and the answer is then "not proven".
#[cfg(unix)]
fn is_proven_dead(pid: i32) -> bool {
    // SAFETY: `kill` with signal 0 sends no signal. It only checks that the
    // process exists. It reads no memory of this program.
    #[expect(unsafe_code, reason = "kill(pid, 0) has no safe wrapper in std")]
    let result = unsafe { libc::kill(pid, 0) };
    result == -1 && std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
}

/// Tell if the process `pid` is proven dead. This platform has no check, thus
/// the answer is always "not proven" and the sweep keeps each entry.
#[cfg(not(unix))]
fn is_proven_dead(_pid: i32) -> bool {
    false
}

/// Remove each scratch worktree of the repository that a dead process left.
///
/// `repo_git` is a runner rooted in the repository. An entry goes only when
/// its marker is valid and its process is proven dead. The folder goes only
/// when git removed the worktree. This function ignores each failure, and it
/// never fails a replay.
pub(crate) fn sweep(repo_git: &Git) {
    let Ok(listing) = repo_git.verbatim("worktree", &["list", "--porcelain", "-z"]) else {
        return;
    };
    for entry in linked_worktrees(&listing) {
        let Some(root) = entry.parent() else {
            continue;
        };
        let Some(pid) = read_marker(root) else {
            continue;
        };
        if !is_proven_dead(pid) {
            continue;
        }
        let Some(entry_arg) = entry.to_str() else {
            continue;
        };
        let removed = repo_git
            .try_run("worktree", &["remove", "--force", entry_arg])
            .is_ok_and(|output| output.success);
        if removed {
            let _ = std::fs::remove_dir_all(root);
        }
    }
}
