//! The processes of one scan, as `PROC_PIDT_SHORTBSDINFO` gives them.
//!
//! A normal user can read this information for each process, also for a
//! process of root. The rules in [`crate::rules`] read only these rows, thus a
//! test can give them a fake process table.

use std::collections::HashMap;

/// The three user IDs of a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Uids {
    /// The effective user ID (`pbsi_uid`).
    pub effective: u32,
    /// The real user ID (`pbsi_ruid`).
    pub real: u32,
    /// The saved user ID (`pbsi_svuid`).
    pub saved: u32,
}

impl Uids {
    /// Gives the three user IDs of a process that runs as `uid` only.
    #[must_use]
    pub fn all(uid: u32) -> Self {
        Self {
            effective: uid,
            real: uid,
            saved: uid,
        }
    }
}

/// One process of a scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessRow {
    /// The process ID.
    pub pid: u32,
    /// The process ID of the parent.
    pub ppid: u32,
    /// The ID of the process group.
    pub pgid: u32,
    /// Whether the status is `SSTOP`.
    pub stopped: bool,
    /// The short name, up to the first NUL: at most
    /// [`COMM_BYTES`](crate::name::COMM_BYTES) bytes.
    pub comm: Vec<u8>,
    /// The user IDs.
    pub uids: Uids,
}

/// All processes of one scan, keyed on the process ID.
#[derive(Debug, Default)]
pub struct Snapshot {
    /// Each row, keyed on its process ID.
    rows: HashMap<u32, ProcessRow>,
}

impl Snapshot {
    /// Gives the row of the process `pid`, or `None` when the scan has no row
    /// for it. A process that exited between the list and its read has no
    /// row.
    #[must_use]
    pub fn get(&self, pid: u32) -> Option<&ProcessRow> {
        self.rows.get(&pid)
    }

    /// Gives each row, in no particular order.
    pub fn rows(&self) -> impl Iterator<Item = &ProcessRow> {
        self.rows.values()
    }
}

impl FromIterator<ProcessRow> for Snapshot {
    fn from_iter<Rows: IntoIterator<Item = ProcessRow>>(rows: Rows) -> Self {
        Self {
            rows: rows.into_iter().map(|row| (row.pid, row)).collect(),
        }
    }
}
