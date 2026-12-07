//! The processes that `wb` never touches.
//!
//! These rules have no override. `wb` reads them again in each scan, because
//! a process can change its parent and its process group. The job rule comes
//! from `specs/2026-12-01-wb-shell-jobs.md`, the spike of issue #877.
//!
//! When more than one rule applies to a process, [`Guard::skip`] gives the
//! first one in this order:
//!
//! 1. pid 0 and pid 1
//! 2. `wb` itself
//! 3. a child of `wb`, which is its guardian
//! 4. an ancestor of `wb`
//! 5. a process of another user
//! 6. a process that is stopped (clause A of the spec)
//! 7. a process whose parent `wb` cannot read (clause B)
//! 8. a process in a job of an interactive shell (clause C)

use std::collections::HashSet;
use std::fmt;

use crate::snapshot::{ProcessRow, Snapshot};

/// The short names of the shells that the job rule knows.
///
/// The list comes from the spec. A job-control shell with a name that is not
/// in this list is a known false negative of the rule.
pub const SHELLS: [&[u8]; 14] = [
    b"zsh", b"bash", b"sh", b"dash", b"ksh", b"mksh", b"oksh", b"yash", b"fish", b"tcsh", b"csh",
    b"nu", b"pwsh", b"elvish",
];

/// The process IDs of the kernel (0) and of `launchd` (1).
const SYSTEM_PIDS: [u32; 2] = [0, 1];

/// The process of `wb` itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Me {
    /// The process ID of `wb`.
    pub pid: u32,
    /// The process ID of the parent of `wb`, from `getppid`.
    pub ppid: u32,
    /// The real user ID of `wb`.
    pub uid: u32,
}

/// Why `wb` skips a process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Skip {
    /// The process is pid 0 or pid 1.
    System,
    /// The process is `wb` itself.
    Wb,
    /// The process is a child of `wb`, thus it is the guardian of `wb`. A
    /// stop of the guardian keeps it from resuming the group after a
    /// `SIGKILL` of `wb`, and `wb wb -c 1` would find it.
    Guardian,
    /// The process is an ancestor of `wb`. A stop of the shell that runs
    /// `wb` freezes the terminal that must stop `wb`.
    AncestorOfWb,
    /// One of the user IDs of the process is not the user of `wb`.
    AnotherUser,
    /// The process is stopped, and `wb` did not stop it.
    Stopped,
    /// The scan has no row for the parent of the process. The parent exited
    /// between the list and its read, so the rule fails closed.
    ParentUnreadable,
    /// The process is in a job of an interactive shell: its parent is a
    /// shell, and its process group is not the process group of the shell.
    ShellJob {
        /// The short name of the shell.
        shell: String,
        /// The process ID of the shell.
        shell_pid: u32,
    },
}

/// Gives the reason as a person reads it in the report.
impl fmt::Display for Skip {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::System => formatter.write_str("wb never touches pid 0 or pid 1"),
            Self::Wb => formatter.write_str("this is wb itself"),
            Self::Guardian => formatter.write_str("the guardian of wb"),
            Self::AncestorOfWb => formatter
                .write_str("an ancestor of wb, and a stop of it can freeze the terminal of wb"),
            Self::AnotherUser => formatter.write_str("a process of another user"),
            Self::Stopped => {
                formatter.write_str("stopped when wb found it, and wb did not stop it")
            }
            Self::ParentUnreadable => formatter.write_str("wb cannot read its parent"),
            Self::ShellJob { shell, shell_pid } => write!(
                formatter,
                "a job of the interactive shell {shell} (pid {shell_pid})"
            ),
        }
    }
}

/// The rules of one scan.
#[derive(Debug)]
pub struct Guard<'scan> {
    /// The processes of the scan.
    snapshot: &'scan Snapshot,
    /// The process of `wb`.
    me: Me,
    /// The process IDs of each ancestor of `wb` in the scan.
    ancestors: HashSet<u32>,
}

impl<'scan> Guard<'scan> {
    /// Makes the rules of the scan `snapshot`, for the process `me` of `wb`.
    ///
    /// It finds each ancestor of `wb` once, from the parent that `getppid`
    /// gives, up through the parent of each row.
    #[must_use]
    pub fn new(snapshot: &'scan Snapshot, me: Me) -> Self {
        let mut ancestors = HashSet::new();
        let mut next = Some(me.ppid);
        // Each process ID enters the set once, thus the walk ends also when
        // the parents make a loop, as pid 0 does with itself.
        while let Some(pid) = next {
            if pid == me.pid || !ancestors.insert(pid) {
                break;
            }
            next = snapshot.get(pid).map(|row| row.ppid);
        }
        Self {
            snapshot,
            me,
            ancestors,
        }
    }

    /// Gives the reason why `wb` must not touch `row`, or `None` when `wb`
    /// can limit it.
    #[must_use]
    pub fn skip(&self, row: &ProcessRow) -> Option<Skip> {
        self.verdict(row, StopRule::Applies)
    }

    /// Gives the reason why `wb` must not touch `row`, a process that `wb`
    /// stopped itself, or `None` when `wb` can keep it in the group.
    ///
    /// It applies each rule of [`Guard::skip`] but the rule of the stopped
    /// process: `wb` stopped this process, thus its stop is no reason to skip
    /// it. The rules after that one still apply, so that a process that
    /// becomes a job of a shell while `wb` holds it leaves the group.
    #[must_use]
    pub fn skip_held(&self, row: &ProcessRow) -> Option<Skip> {
        self.verdict(row, StopRule::Ignored)
    }

    /// Applies the rules in their order. `stop_rule` tells whether the rule
    /// of the stopped process applies.
    fn verdict(&self, row: &ProcessRow, stop_rule: StopRule) -> Option<Skip> {
        if SYSTEM_PIDS.contains(&row.pid) {
            return Some(Skip::System);
        }
        if row.pid == self.me.pid {
            return Some(Skip::Wb);
        }
        // `wb` starts one child only, its guardian.
        if row.ppid == self.me.pid {
            return Some(Skip::Guardian);
        }
        if self.ancestors.contains(&row.pid) {
            return Some(Skip::AncestorOfWb);
        }
        let uids = row.uids;
        if [uids.effective, uids.real, uids.saved]
            .iter()
            .any(|&uid| uid != self.me.uid)
        {
            return Some(Skip::AnotherUser);
        }
        if row.stopped && stop_rule == StopRule::Applies {
            return Some(Skip::Stopped);
        }
        let Some(parent) = self.snapshot.get(row.ppid) else {
            return Some(Skip::ParentUnreadable);
        };
        if SHELLS.contains(&parent.comm.as_slice()) && row.pgid != parent.pgid {
            return Some(Skip::ShellJob {
                shell: String::from_utf8_lossy(&parent.comm).into_owned(),
                shell_pid: parent.pid,
            });
        }
        None
    }
}

/// Whether the rule of the stopped process applies to a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StopRule {
    /// The rule applies: `wb` did not stop the process.
    Applies,
    /// The rule does not apply: `wb` stopped the process itself.
    Ignored,
}

#[cfg(test)]
mod tests {
    use super::{Guard, Me, Skip, SHELLS};
    use crate::snapshot::{ProcessRow, Snapshot, Uids};

    /// The user that runs `wb` in these tests.
    const USER: u32 = 501;
    /// Another user.
    const OTHER: u32 = 502;
    /// Root.
    const ROOT: u32 = 0;

    /// The process ID of `wb` in these tests.
    const WB: u32 = 300;

    /// Makes a running process of [`USER`].
    fn row(pid: u32, ppid: u32, pgid: u32, comm: &str) -> ProcessRow {
        ProcessRow {
            pid,
            ppid,
            pgid,
            stopped: false,
            comm: comm.as_bytes().to_vec(),
            uids: Uids::all(USER),
        }
    }

    /// The process table of a terminal: `launchd`, a terminal, a login
    /// shell, and `wb` with the shell as its parent.
    fn terminal() -> Vec<ProcessRow> {
        vec![
            ProcessRow {
                uids: Uids::all(ROOT),
                ..row(0, 0, 0, "kernel_task")
            },
            ProcessRow {
                uids: Uids::all(ROOT),
                ..row(1, 0, 1, "launchd")
            },
            row(100, 1, 100, "wezterm-gui"),
            row(200, 100, 200, "zsh"),
            row(WB, 200, WB, "wb"),
        ]
    }

    /// The process of `wb` in the table of [`terminal`].
    const ME: Me = Me {
        pid: WB,
        ppid: 200,
        uid: USER,
    };

    /// Gives the reason for the process `pid` of the table `rows`.
    fn skip_of(rows: Vec<ProcessRow>, pid: u32) -> Option<Skip> {
        let snapshot: Snapshot = rows.into_iter().collect();
        let guard = Guard::new(&snapshot, ME);
        let target = snapshot.get(pid).expect("the table has the process");
        guard.skip(target)
    }

    /// Gives the table of [`terminal`] with `more` rows after it.
    fn terminal_with(more: impl IntoIterator<Item = ProcessRow>) -> Vec<ProcessRow> {
        let mut rows = terminal();
        rows.extend(more);
        rows
    }

    #[test]
    fn pid_0_and_pid_1_are_never_touched() {
        assert_eq!(skip_of(terminal(), 0), Some(Skip::System));
        assert_eq!(skip_of(terminal(), 1), Some(Skip::System));
    }

    #[test]
    fn wb_itself_is_never_touched() {
        assert_eq!(skip_of(terminal(), WB), Some(Skip::Wb));
    }

    #[test]
    fn a_child_of_wb_is_its_guardian_and_is_never_touched() {
        let rows = terminal_with([row(310, WB, WB, "wb")]);
        assert_eq!(skip_of(rows, 310), Some(Skip::Guardian));
    }

    #[test]
    fn a_stopped_child_of_wb_is_its_guardian_also_when_wb_holds_it() {
        let guardian = ProcessRow {
            stopped: true,
            ..row(310, WB, WB, "wb")
        };
        let snapshot: Snapshot = terminal_with([guardian.clone()]).into_iter().collect();
        let guard = Guard::new(&snapshot, ME);
        assert_eq!(guard.skip_held(&guardian), Some(Skip::Guardian));
    }

    #[test]
    fn each_ancestor_of_wb_is_never_touched() {
        assert_eq!(skip_of(terminal(), 200), Some(Skip::AncestorOfWb));
        assert_eq!(skip_of(terminal(), 100), Some(Skip::AncestorOfWb));
    }

    #[test]
    fn a_sibling_with_the_name_of_an_ancestor_is_not_an_ancestor() {
        let rows = terminal_with([row(400, 100, 400, "zsh"), row(410, 400, 410, "node")]);
        assert_eq!(skip_of(rows, 400), None);
    }

    #[test]
    fn the_parent_from_getppid_is_an_ancestor_also_with_no_row() {
        // The scan has no row for the shell: its read failed after the list.
        let snapshot: Snapshot = terminal()
            .into_iter()
            .filter(|process| process.pid != 200)
            .collect();
        let guard = Guard::new(&snapshot, ME);
        assert_eq!(
            guard.skip(&row(200, 100, 200, "zsh")),
            Some(Skip::AncestorOfWb)
        );
    }

    #[test]
    fn a_process_of_another_user_is_never_touched() {
        let other = ProcessRow {
            uids: Uids::all(OTHER),
            ..row(500, 1, 500, "node")
        };
        assert_eq!(
            skip_of(terminal_with([other]), 500),
            Some(Skip::AnotherUser)
        );
    }

    #[test]
    fn one_user_id_of_another_user_is_enough() {
        for uids in [
            Uids {
                effective: ROOT,
                ..Uids::all(USER)
            },
            Uids {
                real: OTHER,
                ..Uids::all(USER)
            },
            Uids {
                saved: ROOT,
                ..Uids::all(USER)
            },
        ] {
            let process = ProcessRow {
                uids,
                ..row(500, 1, 500, "node")
            };
            assert_eq!(
                skip_of(terminal_with([process]), 500),
                Some(Skip::AnotherUser),
                "{uids:?}"
            );
        }
    }

    #[test]
    fn a_stopped_process_is_never_touched() {
        let stopped = ProcessRow {
            stopped: true,
            ..row(500, 1, 500, "node")
        };
        assert_eq!(skip_of(terminal_with([stopped]), 500), Some(Skip::Stopped));
    }

    #[test]
    fn a_process_whose_parent_has_no_row_is_never_touched() {
        let orphan = row(500, 999, 500, "node");
        assert_eq!(
            skip_of(terminal_with([orphan]), 500),
            Some(Skip::ParentUnreadable)
        );
    }

    #[test]
    fn a_job_of_a_shell_is_never_touched() {
        let rows = terminal_with([row(400, 100, 400, "zsh"), row(410, 400, 410, "node")]);
        assert_eq!(
            skip_of(rows, 410),
            Some(Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 400,
            })
        );
    }

    #[test]
    fn each_shell_of_the_list_has_jobs() {
        for shell in SHELLS {
            let name = String::from_utf8_lossy(shell).into_owned();
            let rows = terminal_with([row(400, 100, 400, &name), row(410, 400, 410, "node")]);
            assert_eq!(
                skip_of(rows, 410),
                Some(Skip::ShellJob {
                    shell: name.clone(),
                    shell_pid: 400,
                }),
                "{name}"
            );
        }
    }

    #[test]
    fn a_child_in_the_process_group_of_its_shell_is_not_a_job() {
        // A script, `sh -c 'a; b'`, or a command substitution.
        let rows = terminal_with([row(400, 100, 400, "bash"), row(410, 400, 400, "node")]);
        assert_eq!(skip_of(rows, 410), None);
    }

    #[test]
    fn a_grandchild_of_a_shell_is_not_a_job() {
        // The worker that a `node` job starts, in the process group of the job.
        let rows = terminal_with([
            row(400, 100, 400, "zsh"),
            row(410, 400, 410, "node"),
            row(420, 410, 410, "node"),
        ]);
        assert_eq!(skip_of(rows, 420), None);
    }

    #[test]
    fn a_child_in_a_new_group_of_a_parent_that_is_not_a_shell_can_be_limited() {
        let rows = terminal_with([row(400, 1, 400, "tmux"), row(410, 400, 410, "node")]);
        assert_eq!(skip_of(rows, 410), None);
    }

    #[test]
    fn a_shell_with_a_version_in_its_name_is_not_known() {
        // Known false negative 2 of the spec.
        let rows = terminal_with([row(400, 100, 400, "bash-5.3"), row(410, 400, 410, "node")]);
        assert_eq!(skip_of(rows, 410), None);
    }

    #[test]
    fn the_first_rule_that_applies_gives_the_reason() {
        let stopped_other = ProcessRow {
            stopped: true,
            uids: Uids::all(OTHER),
            ..row(500, 999, 500, "node")
        };
        assert_eq!(
            skip_of(terminal_with([stopped_other]), 500),
            Some(Skip::AnotherUser)
        );
        let stopped_job = ProcessRow {
            stopped: true,
            ..row(410, 400, 410, "node")
        };
        assert_eq!(
            skip_of(terminal_with([row(400, 100, 400, "zsh"), stopped_job]), 410),
            Some(Skip::Stopped)
        );
        // `launchd` is a process of root, and pid 1 is the reason.
        assert_eq!(skip_of(terminal(), 1), Some(Skip::System));
    }

    #[test]
    fn the_stop_of_a_process_that_wb_holds_is_no_reason() {
        let held = ProcessRow {
            stopped: true,
            ..row(500, 1, 500, "node")
        };
        let snapshot: Snapshot = terminal_with([held.clone()]).into_iter().collect();
        let guard = Guard::new(&snapshot, ME);
        assert_eq!(guard.skip(&held), Some(Skip::Stopped));
        assert_eq!(guard.skip_held(&held), None);
    }

    #[test]
    fn each_other_rule_applies_to_a_process_that_wb_holds() {
        let shell = row(400, 100, 400, "zsh");
        let held_job = ProcessRow {
            stopped: true,
            ..row(410, 400, 410, "node")
        };
        let held_orphan = ProcessRow {
            stopped: true,
            ..row(420, 999, 420, "node")
        };
        let held_other = ProcessRow {
            stopped: true,
            uids: Uids::all(OTHER),
            ..row(430, 1, 430, "node")
        };
        let rows = terminal_with([
            shell,
            held_job.clone(),
            held_orphan.clone(),
            held_other.clone(),
        ]);
        let snapshot: Snapshot = rows.into_iter().collect();
        let guard = Guard::new(&snapshot, ME);
        assert_eq!(
            guard.skip_held(&held_job),
            Some(Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 400,
            })
        );
        assert_eq!(guard.skip_held(&held_orphan), Some(Skip::ParentUnreadable));
        assert_eq!(guard.skip_held(&held_other), Some(Skip::AnotherUser));
        let held_ancestor = ProcessRow {
            stopped: true,
            ..row(200, 100, 200, "zsh")
        };
        assert_eq!(guard.skip_held(&held_ancestor), Some(Skip::AncestorOfWb));
    }

    #[test]
    fn each_reason_reads_as_a_sentence_part() {
        assert_eq!(Skip::System.to_string(), "wb never touches pid 0 or pid 1");
        assert_eq!(Skip::Wb.to_string(), "this is wb itself");
        assert_eq!(Skip::Guardian.to_string(), "the guardian of wb");
        assert_eq!(
            Skip::AncestorOfWb.to_string(),
            "an ancestor of wb, and a stop of it can freeze the terminal of wb"
        );
        assert_eq!(Skip::AnotherUser.to_string(), "a process of another user");
        assert_eq!(
            Skip::Stopped.to_string(),
            "stopped when wb found it, and wb did not stop it"
        );
        assert_eq!(
            Skip::ParentUnreadable.to_string(),
            "wb cannot read its parent"
        );
        assert_eq!(
            Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 400,
            }
            .to_string(),
            "a job of the interactive shell zsh (pid 400)"
        );
    }
}
