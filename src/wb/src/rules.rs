//! The processes that `wb` never touches.
//!
//! Rules 1 to 8 below have no override. `--allow-system` lifts only rules 9
//! to 11. `wb` reads the rules again in each scan, because a process can
//! change its parent and its process group. The job rule comes
//! from `specs/2026-12-01-wb-shell-jobs.md`, the spike of issue #877.
//!
//! When more than one rule applies to a process, [`Guard::skip`] gives the
//! first one in this order:
//!
//! 1. pid 0 and pid 1
//! 2. `wb` itself
//! 3. a child of `wb`, which is its guardian
//! 4. an ancestor of `wb`
//! 5. a process of another user, unless `wb` runs as root
//! 6. a process that is stopped (clause A of the spec)
//! 7. a process whose parent `wb` cannot read (clause B)
//! 8. a process in a job of an interactive shell (clause C)
//!
//! Three more rules protect the system. They apply only when the user did not
//! give `--allow-system`:
//!
//! 9. an Apple platform binary, or a process whose code signature `wb`
//!    cannot read
//! 10. a process of a system account: one of its user IDs is below 500
//! 11. a process on the list of protected names
//!
//! The three rules of the system come last, and this is on purpose. When a
//! rule that `--allow-system` cannot lift applies to a process, the report
//! shows that rule. Then the user does not try `--allow-system` in vain.
//!
//! A root `wb` does not apply the rule of another user, because root can
//! signal each process. The root `wb` keeps each other rule.

use std::collections::HashSet;
use std::fmt;

use crate::name::COMM_BYTES;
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

/// The user ID of root.
pub const ROOT_UID: u32 = 0;

/// A user ID below this limit is a system account.
pub const SYSTEM_ACCOUNT_UID_LIMIT: u32 = 500;

/// The names of the system processes that `wb` protects.
///
/// A name of this list is a name that the user does not want to limit. A
/// limit of one of them can freeze the screen, the audio, the network, or the
/// login. The rule reads the short name of a process, which has at most
/// [`COMM_BYTES`] bytes, thus [`Guard::skip`] compares the first
/// [`COMM_BYTES`] bytes of each name of this list.
pub const PROTECTED_NAMES: [&str; 28] = [
    "kernel_task",
    "launchd",
    "WindowServer",
    "WindowManager",
    "loginwindow",
    "Dock",
    "Finder",
    "SystemUIServer",
    "ControlCenter",
    "NotificationCenter",
    "coreaudiod",
    "mds",
    "mds_stores",
    "mdworker",
    "opendirectoryd",
    "securityd",
    "trustd",
    "configd",
    "notifyd",
    "distnoted",
    "cfprefsd",
    "logd",
    "syslogd",
    "powerd",
    "hidd",
    "bluetoothd",
    "airportd",
    "sshd",
];

/// Tells whether `name` is exactly one name of [`PROTECTED_NAMES`].
///
/// The comparison is on bytes, and it is case sensitive. It does not cut
/// `name`. The command line uses it to refuse a protected name.
#[must_use]
pub fn is_protected_name(name: &[u8]) -> bool {
    PROTECTED_NAMES
        .iter()
        .any(|protected| protected.as_bytes() == name)
}

/// Tells whether the short name `comm` is a protected name.
///
/// The kernel cuts a short name to [`COMM_BYTES`] bytes. Thus the rule cuts
/// each protected name the same way: the comm `NotificationCen` is
/// `NotificationCenter`. This fails closed. The guard reads no long name, thus
/// a longer name with the same first [`COMM_BYTES`] bytes is protected too.
fn is_protected_comm(comm: &[u8]) -> bool {
    PROTECTED_NAMES.iter().any(|protected| {
        let bytes = protected.as_bytes();
        bytes.get(..COMM_BYTES).unwrap_or(bytes) == comm
    })
}

/// What the user told `wb` about the system, and who runs `wb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Policy {
    /// The effective user ID of `wb`.
    pub effective_uid: u32,
    /// Whether the user gave `--allow-system`.
    pub allow_system: bool,
}

impl Policy {
    /// Tells whether `wb` runs as root: its effective user ID is 0.
    #[must_use]
    pub fn is_root(self) -> bool {
        self.effective_uid == ROOT_UID
    }
}

/// What `csops` with `CS_OPS_STATUS` gives for a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signature {
    /// The flag `CS_PLATFORM_BINARY` is set: Apple made the program.
    Platform,
    /// The read worked, and the flag is not set.
    NotPlatform,
    /// The read failed, for example because the process exited.
    Unreadable,
}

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
    /// The process is an Apple platform binary.
    PlatformBinary,
    /// `wb` cannot read the code signature of the process, so the rule of the
    /// platform binary fails closed.
    SignatureUnreadable,
    /// One of the user IDs of the process is below
    /// [`SYSTEM_ACCOUNT_UID_LIMIT`].
    SystemAccount {
        /// The first of the effective, real, and saved user IDs that is below
        /// the limit.
        uid: u32,
    },
    /// The short name of the process is on the list of protected names.
    ProtectedName,
}

impl Skip {
    /// Tells whether this reason is one of the three rules of the system, the
    /// rules that `--allow-system` lifts.
    #[must_use]
    pub fn is_protection(&self) -> bool {
        matches!(
            self,
            Self::PlatformBinary
                | Self::SignatureUnreadable
                | Self::SystemAccount { .. }
                | Self::ProtectedName
        )
    }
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
            Self::PlatformBinary => formatter
                .write_str("an Apple platform binary, which wb limits only with --allow-system"),
            Self::SignatureUnreadable => formatter.write_str(
                "wb cannot read its code signature, thus wb limits it only with --allow-system",
            ),
            Self::SystemAccount { uid } => write!(
                formatter,
                "a process of a system account (uid {uid}), which wb limits only with \
                 --allow-system"
            ),
            Self::ProtectedName => formatter.write_str(
                "a system process on the protected list, which wb limits only with --allow-system",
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
    /// The policy of this run.
    policy: Policy,
    /// The process IDs of each ancestor of `wb` in the scan.
    ancestors: HashSet<u32>,
}

impl<'scan> Guard<'scan> {
    /// Makes the rules of the scan `snapshot`, for the process `me` of `wb`.
    ///
    /// It finds each ancestor of `wb` once, from the parent that `getppid`
    /// gives, up through the parent of each row.
    #[must_use]
    pub fn new(snapshot: &'scan Snapshot, me: Me, policy: Policy) -> Self {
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
            policy,
            ancestors,
        }
    }

    /// Gives the reason why `wb` must not touch `row`, or `None` when `wb`
    /// can limit it.
    ///
    /// `signature` reads the code signature of the process. The guard calls
    /// it only when no earlier rule applies and the user did not give
    /// `--allow-system`.
    #[must_use]
    pub fn skip(&self, row: &ProcessRow, signature: impl FnOnce() -> Signature) -> Option<Skip> {
        self.verdict(row, StopRule::Applies, signature)
    }

    /// Gives the reason why `wb` must not touch `row`, a process that `wb`
    /// stopped itself, or `None` when `wb` can keep it in the group.
    ///
    /// It applies each rule of [`Guard::skip`] but the rule of the stopped
    /// process: `wb` stopped this process, thus its stop is no reason to skip
    /// it. The rules after that one still apply, so that a process that
    /// becomes a job of a shell while `wb` holds it leaves the group.
    #[must_use]
    pub fn skip_held(
        &self,
        row: &ProcessRow,
        signature: impl FnOnce() -> Signature,
    ) -> Option<Skip> {
        self.verdict(row, StopRule::Ignored, signature)
    }

    /// Applies the rules in their order. `stop_rule` tells whether the rule
    /// of the stopped process applies.
    fn verdict(
        &self,
        row: &ProcessRow,
        stop_rule: StopRule,
        signature: impl FnOnce() -> Signature,
    ) -> Option<Skip> {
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
        let uids = [row.uids.effective, row.uids.real, row.uids.saved];
        // Root can signal each process, thus the rule does not apply to it.
        if !self.policy.is_root() && uids.iter().any(|&uid| uid != self.me.uid) {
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
        if self.policy.allow_system {
            return None;
        }
        match signature() {
            Signature::Platform => return Some(Skip::PlatformBinary),
            Signature::Unreadable => return Some(Skip::SignatureUnreadable),
            Signature::NotPlatform => {}
        }
        if let Some(uid) = uids.into_iter().find(|&uid| uid < SYSTEM_ACCOUNT_UID_LIMIT) {
            return Some(Skip::SystemAccount { uid });
        }
        if is_protected_comm(&row.comm) {
            return Some(Skip::ProtectedName);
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
    use super::{
        is_protected_name, Guard, Me, Policy, Signature, Skip, PROTECTED_NAMES, SHELLS,
        SYSTEM_ACCOUNT_UID_LIMIT,
    };
    use crate::snapshot::{ProcessRow, Snapshot, Uids};

    /// The user that runs `wb` in these tests.
    const USER: u32 = 501;
    /// Another user.
    const OTHER: u32 = 502;
    /// Root.
    const ROOT: u32 = 0;

    /// The policy of a user who runs `wb` without `--allow-system`.
    const USER_POLICY: Policy = Policy {
        effective_uid: USER,
        allow_system: false,
    };
    /// The policy of root, without `--allow-system`.
    const ROOT_POLICY: Policy = Policy {
        effective_uid: ROOT,
        allow_system: false,
    };
    /// The policy of root, with `--allow-system`.
    const ROOT_ALLOW: Policy = Policy {
        effective_uid: ROOT,
        allow_system: true,
    };

    /// A signature closure for a test that must not read the signature.
    fn no_read() -> Signature {
        panic!("the guard read the signature");
    }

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
        skip_under(rows, pid, USER_POLICY, Signature::NotPlatform)
    }

    /// Gives the reason for the process `pid` of the table `rows`, under
    /// `policy`, when the signature of each process is `signature`.
    fn skip_under(
        rows: Vec<ProcessRow>,
        pid: u32,
        policy: Policy,
        signature: Signature,
    ) -> Option<Skip> {
        let snapshot: Snapshot = rows.into_iter().collect();
        let guard = Guard::new(&snapshot, ME, policy);
        let target = snapshot.get(pid).expect("the table has the process");
        guard.skip(target, || signature)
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
        let guard = Guard::new(&snapshot, ME, USER_POLICY);
        assert_eq!(
            guard.skip_held(&guardian, || Signature::NotPlatform),
            Some(Skip::Guardian)
        );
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
        let guard = Guard::new(&snapshot, ME, USER_POLICY);
        assert_eq!(
            guard.skip(&row(200, 100, 200, "zsh"), || Signature::NotPlatform),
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
        let guard = Guard::new(&snapshot, ME, USER_POLICY);
        assert_eq!(
            guard.skip(&held, || Signature::NotPlatform),
            Some(Skip::Stopped)
        );
        assert_eq!(guard.skip_held(&held, || Signature::NotPlatform), None);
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
        let guard = Guard::new(&snapshot, ME, USER_POLICY);
        assert_eq!(
            guard.skip_held(&held_job, || Signature::NotPlatform),
            Some(Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 400,
            })
        );
        assert_eq!(
            guard.skip_held(&held_orphan, || Signature::NotPlatform),
            Some(Skip::ParentUnreadable)
        );
        assert_eq!(
            guard.skip_held(&held_other, || Signature::NotPlatform),
            Some(Skip::AnotherUser)
        );
        let held_ancestor = ProcessRow {
            stopped: true,
            ..row(200, 100, 200, "zsh")
        };
        assert_eq!(
            guard.skip_held(&held_ancestor, || Signature::NotPlatform),
            Some(Skip::AncestorOfWb)
        );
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

    /// A system process of root with a given name and signature.
    fn system_row(pid: u32, comm: &str, uid: u32) -> ProcessRow {
        ProcessRow {
            uids: Uids::all(uid),
            ..row(pid, 1, pid, comm)
        }
    }

    #[test]
    fn a_platform_binary_is_never_touched() {
        let rows = terminal_with([row(500, 1, 500, "node")]);
        assert_eq!(
            skip_under(rows, 500, USER_POLICY, Signature::Platform),
            Some(Skip::PlatformBinary)
        );
    }

    #[test]
    fn a_process_with_no_readable_signature_is_never_touched() {
        let rows = terminal_with([row(500, 1, 500, "node")]);
        assert_eq!(
            skip_under(rows, 500, USER_POLICY, Signature::Unreadable),
            Some(Skip::SignatureUnreadable)
        );
    }

    #[test]
    fn a_process_that_is_not_a_platform_binary_can_be_limited() {
        let rows = terminal_with([row(500, 1, 500, "node")]);
        assert_eq!(
            skip_under(rows, 500, USER_POLICY, Signature::NotPlatform),
            None
        );
    }

    #[test]
    fn a_system_account_is_never_touched_under_root() {
        let rows = terminal_with([system_row(500, "node", 88)]);
        assert_eq!(
            skip_under(rows, 500, ROOT_POLICY, Signature::NotPlatform),
            Some(Skip::SystemAccount { uid: 88 })
        );
    }

    #[test]
    fn one_user_id_below_the_limit_is_enough() {
        for (uids, wanted) in [
            (
                Uids {
                    effective: 88,
                    ..Uids::all(OTHER)
                },
                88,
            ),
            (
                Uids {
                    real: 89,
                    ..Uids::all(OTHER)
                },
                89,
            ),
            (
                Uids {
                    saved: 90,
                    ..Uids::all(OTHER)
                },
                90,
            ),
            (
                Uids {
                    effective: SYSTEM_ACCOUNT_UID_LIMIT - 1,
                    ..Uids::all(OTHER)
                },
                SYSTEM_ACCOUNT_UID_LIMIT - 1,
            ),
        ] {
            let process = ProcessRow {
                uids,
                ..row(500, 1, 500, "node")
            };
            assert_eq!(
                skip_under(
                    terminal_with([process]),
                    500,
                    ROOT_POLICY,
                    Signature::NotPlatform
                ),
                Some(Skip::SystemAccount { uid: wanted }),
                "{uids:?}"
            );
        }
    }

    #[test]
    fn root_limits_a_process_of_another_user_above_the_limit() {
        let rows = terminal_with([system_row(500, "node", OTHER)]);
        assert_eq!(
            skip_under(rows, 500, ROOT_POLICY, Signature::NotPlatform),
            None
        );
        let at_limit = terminal_with([system_row(500, "node", SYSTEM_ACCOUNT_UID_LIMIT)]);
        assert_eq!(
            skip_under(at_limit, 500, ROOT_POLICY, Signature::NotPlatform),
            None
        );
    }

    #[test]
    fn a_protected_name_is_never_touched() {
        let rows = terminal_with([row(500, 1, 500, "WindowServer")]);
        assert_eq!(
            skip_under(rows, 500, USER_POLICY, Signature::NotPlatform),
            Some(Skip::ProtectedName)
        );
    }

    #[test]
    fn a_protected_name_of_more_than_15_bytes_matches_its_cut_comm() {
        let rows = terminal_with([row(500, 1, 500, "NotificationCen")]);
        assert_eq!(
            skip_under(rows, 500, USER_POLICY, Signature::NotPlatform),
            Some(Skip::ProtectedName)
        );
    }

    #[test]
    fn a_name_that_is_not_on_the_list_can_be_limited() {
        for comm in ["Docker", "windowserver", "WindowServe"] {
            let rows = terminal_with([row(500, 1, 500, comm)]);
            assert_eq!(
                skip_under(rows, 500, USER_POLICY, Signature::NotPlatform),
                None,
                "{comm}"
            );
        }
    }

    #[test]
    fn a_non_root_wb_never_touches_another_user_also_for_a_system_process() {
        for (signature, uid) in [
            (Signature::Platform, OTHER),
            (Signature::NotPlatform, 88),
            (Signature::Platform, 88),
        ] {
            let rows = terminal_with([system_row(500, "WindowServer", uid)]);
            assert_eq!(
                skip_under(rows, 500, USER_POLICY, signature),
                Some(Skip::AnotherUser),
                "{signature:?} {uid}"
            );
        }
    }

    #[test]
    fn allow_system_lifts_the_three_rules_and_reads_no_signature() {
        for process in [
            system_row(500, "node", 88),
            system_row(500, "WindowServer", OTHER),
            system_row(500, "node", OTHER),
        ] {
            let snapshot: Snapshot = terminal_with([process.clone()]).into_iter().collect();
            let guard = Guard::new(&snapshot, ME, ROOT_ALLOW);
            let target = snapshot.get(500).expect("the process");
            assert_eq!(guard.skip(target, no_read), None, "{process:?}");
            assert_eq!(guard.skip_held(target, no_read), None, "{process:?}");
        }
    }

    #[test]
    fn allow_system_keeps_each_rule_that_it_cannot_lift() {
        let skip = |rows: Vec<ProcessRow>, pid: u32| {
            let snapshot: Snapshot = rows.into_iter().collect();
            let guard = Guard::new(&snapshot, ME, ROOT_ALLOW);
            guard.skip(snapshot.get(pid).expect("the process"), no_read)
        };
        assert_eq!(skip(terminal(), 0), Some(Skip::System));
        assert_eq!(skip(terminal(), 1), Some(Skip::System));
        assert_eq!(skip(terminal(), WB), Some(Skip::Wb));
        assert_eq!(
            skip(terminal_with([row(310, WB, WB, "wb")]), 310),
            Some(Skip::Guardian)
        );
        assert_eq!(skip(terminal(), 200), Some(Skip::AncestorOfWb));
        let stopped = ProcessRow {
            stopped: true,
            ..row(500, 1, 500, "node")
        };
        assert_eq!(skip(terminal_with([stopped]), 500), Some(Skip::Stopped));
        assert_eq!(
            skip(terminal_with([row(500, 999, 500, "node")]), 500),
            Some(Skip::ParentUnreadable)
        );
        assert_eq!(
            skip(
                terminal_with([row(400, 100, 400, "zsh"), row(410, 400, 410, "node")]),
                410
            ),
            Some(Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 400,
            })
        );
    }

    #[test]
    fn a_rule_that_allow_system_cannot_lift_wins_over_a_rule_of_the_system() {
        let rows = terminal_with([
            row(400, 100, 400, "zsh"),
            row(410, 400, 410, "WindowServer"),
        ]);
        assert_eq!(
            skip_under(rows, 410, USER_POLICY, Signature::Platform),
            Some(Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 400,
            })
        );
        let stopped = ProcessRow {
            stopped: true,
            ..system_row(500, "launchd2", 88)
        };
        assert_eq!(
            skip_under(
                terminal_with([stopped]),
                500,
                ROOT_POLICY,
                Signature::Platform
            ),
            Some(Skip::Stopped)
        );
    }

    #[test]
    fn the_platform_rule_comes_before_the_account_rule_and_the_name_rule() {
        let rows = terminal_with([system_row(500, "WindowServer", 88)]);
        assert_eq!(
            skip_under(rows.clone(), 500, ROOT_POLICY, Signature::Platform),
            Some(Skip::PlatformBinary)
        );
        assert_eq!(
            skip_under(rows, 500, ROOT_POLICY, Signature::NotPlatform),
            Some(Skip::SystemAccount { uid: 88 })
        );
    }

    #[test]
    fn each_protected_name_is_protected() {
        for name in PROTECTED_NAMES {
            assert!(is_protected_name(name.as_bytes()), "{name}");
        }
        assert!(!is_protected_name(b"windowserver"));
        assert!(!is_protected_name(b"WindowServe"));
        assert!(!is_protected_name(b"NotificationCen"));
        assert!(!is_protected_name(b""));
    }

    #[test]
    fn each_protected_name_gives_a_protected_comm_in_the_guard() {
        for name in PROTECTED_NAMES {
            let comm: String = name.chars().take(15).collect();
            let rows = terminal_with([row(500, 1, 500, &comm)]);
            assert_eq!(
                skip_under(rows, 500, USER_POLICY, Signature::NotPlatform),
                Some(Skip::ProtectedName),
                "{name}"
            );
        }
    }

    #[test]
    fn the_reasons_of_the_system_read_as_sentence_parts() {
        assert_eq!(
            Skip::PlatformBinary.to_string(),
            "an Apple platform binary, which wb limits only with --allow-system"
        );
        assert_eq!(
            Skip::SignatureUnreadable.to_string(),
            "wb cannot read its code signature, thus wb limits it only with --allow-system"
        );
        assert_eq!(
            Skip::SystemAccount { uid: 88 }.to_string(),
            "a process of a system account (uid 88), which wb limits only with --allow-system"
        );
        assert_eq!(
            Skip::ProtectedName.to_string(),
            "a system process on the protected list, which wb limits only with --allow-system"
        );
    }

    #[test]
    fn only_the_three_rules_of_the_system_are_protections() {
        for reason in [
            Skip::PlatformBinary,
            Skip::SignatureUnreadable,
            Skip::SystemAccount { uid: 88 },
            Skip::ProtectedName,
        ] {
            assert!(reason.is_protection(), "{reason}");
        }
        for reason in [
            Skip::System,
            Skip::Wb,
            Skip::Guardian,
            Skip::AncestorOfWb,
            Skip::AnotherUser,
            Skip::Stopped,
            Skip::ParentUnreadable,
            Skip::ShellJob {
                shell: "zsh".to_owned(),
                shell_pid: 1,
            },
        ] {
            assert!(!reason.is_protection(), "{reason}");
        }
    }

    /// The README of `wb`, which a person reads to learn the protected list.
    const README: &str = include_str!("../README.md");

    /// The heading of the section of the README that gives the rules of the
    /// system and the protected list.
    const SYSTEM_SECTION: &str = "## System processes";

    #[test]
    fn the_readme_gives_each_protected_name_and_the_flag_that_lifts_the_rules() {
        let (_, after) = README
            .split_once(SYSTEM_SECTION)
            .expect("the README has the section of the system processes");
        let section = after.split("\n## ").next().unwrap_or(after);
        for name in PROTECTED_NAMES {
            assert!(section.contains(&format!("`{name}`")), "{name}");
        }
        assert!(section.contains("--allow-system"), "{section}");
    }
}
