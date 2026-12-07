//! One scan: find the processes of the name, apply the rules, and measure the
//! CPU time.
//!
//! [`Scanner`] reads the kernel through the [`Kernel`] trait. The macOS
//! kernel is the one real reader. The tests give a fake process table.
//!
//! The dry run calls [`Scanner::scan`], and reads a report each second. The
//! limit calls [`Scanner::scan_group`], which also gives the members of the
//! group and the CPU time that they used since the last scan.

use std::collections::BTreeMap;
use std::io;
use std::time::Duration;

use crate::limit::Cores;
use crate::meter::{Meter, ProcessKey, Sample, StartTime};
use crate::name::{long_name_from_path, CommMatch, ProcessName};
use crate::report::{Report, Skipped};
use crate::rules::{Guard, Me, Policy, Signature, Skip};
use crate::snapshot::Snapshot;

/// The time between two scans, in the dry run and in the limit.
pub const SCAN_PERIOD: Duration = Duration::from_millis(10);

/// What the kernel gives about one process of the user of `wb`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Task {
    /// The long name: at most [`NAME_MAX_BYTES`](crate::name::NAME_MAX_BYTES)
    /// bytes.
    pub long_name: Vec<u8>,
    /// The time at which the kernel started the process.
    pub started: StartTime,
    /// The CPU time that the process used since its start, in user mode and
    /// in system mode together.
    pub cpu: Duration,
}

/// What `wb` reads from the kernel.
pub trait Kernel {
    /// Reads the short information of each process.
    ///
    /// # Errors
    ///
    /// Returns the error of the kernel when it gives no process list.
    fn snapshot(&mut self) -> io::Result<Snapshot>;

    /// Reads the long name, the start time, and the CPU time of the process
    /// `pid`. Gives `None` when the kernel refuses the read, or when the
    /// process exited. The kernel refuses a process of another user.
    fn task(&mut self, pid: u32) -> Option<Task>;

    /// Reads the path of the executable file of the process `pid`. The
    /// kernel gives the path also for a process of another user. Gives `None`
    /// when the read fails.
    fn path(&mut self, pid: u32) -> Option<Vec<u8>>;

    /// Reads the code-signing status of the process `pid`. Gives
    /// [`Signature::Unreadable`] when the read fails.
    fn signature(&mut self, pid: u32) -> Signature;
}

impl<K: Kernel + ?Sized> Kernel for &mut K {
    fn snapshot(&mut self) -> io::Result<Snapshot> {
        (**self).snapshot()
    }

    fn task(&mut self, pid: u32) -> Option<Task> {
        (**self).task(pid)
    }

    fn path(&mut self, pid: u32) -> Option<Vec<u8>> {
        (**self).path(pid)
    }

    fn signature(&mut self, pid: u32) -> Signature {
        (**self).signature(pid)
    }
}

/// One process of the group in one scan: a process of the name that no rule
/// skips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Member {
    /// The process.
    pub key: ProcessKey,
    /// Whether the process was stopped at the scan.
    pub stopped: bool,
}

/// What one scan of the limit found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Scan {
    /// The CPU time that the members used since the last scan.
    pub used: Duration,
    /// Each member, in the order of the process ID.
    pub members: Vec<Member>,
    /// Each process that this scan skipped, in the order of the process ID,
    /// with its start time when the scan read one.
    pub skipped: Vec<Skipped>,
}

/// The state of the scans between two reports.
#[derive(Debug)]
pub struct Scanner {
    /// The name of the processes.
    name: ProcessName,
    /// The process of `wb`.
    me: Me,
    /// The policy of this run.
    policy: Policy,
    /// The CPU time of the matching processes.
    meter: Meter,
    /// Each process that a scan of the window skipped, keyed on its pid.
    skipped: BTreeMap<u32, Skipped>,
}

impl Scanner {
    /// Makes the scanner for the processes of `name`, for the process `me` of
    /// `wb` that the kernel started at `wb_started`, under `policy`.
    #[must_use]
    pub fn new(name: ProcessName, me: Me, wb_started: StartTime, policy: Policy) -> Self {
        Self {
            name,
            me,
            policy,
            meter: Meter::new(wb_started),
            skipped: BTreeMap::new(),
        }
    }

    /// Does one scan of the dry run.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Kernel::snapshot`].
    pub fn scan(&mut self, kernel: &mut impl Kernel) -> io::Result<()> {
        self.scan_group(kernel, |_| false).map(drop)
    }

    /// Does one scan of the limit, and gives the members of the group and the
    /// CPU time that they used since the last scan.
    ///
    /// `held` tells whether `wb` holds a process stopped. A stopped process
    /// that `wb` holds stays a member, because its stop is the stop of `wb`.
    /// A stopped process that `wb` does not hold is skipped: something else
    /// stopped it.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Kernel::snapshot`].
    pub fn scan_group(
        &mut self,
        kernel: &mut impl Kernel,
        held: impl Fn(ProcessKey) -> bool,
    ) -> io::Result<Scan> {
        let snapshot = kernel.snapshot()?;
        let guard = Guard::new(&snapshot, self.me, self.policy);
        let mut samples = Vec::new();
        let mut members = Vec::new();
        let mut skipped = Vec::new();
        for row in snapshot.rows() {
            let verdict = self.name.compare_comm(&row.comm);
            if verdict == CommMatch::No {
                continue;
            }
            let mut skip = guard.skip(row, || kernel.signature(row.pid));
            // The kernel refuses the task of a process of another user.
            let task = match skip {
                Some(Skip::AnotherUser | Skip::System) => None,
                _ => kernel.task(row.pid),
            };
            if verdict == CommMatch::NeedsLongName {
                let long_name = match &task {
                    Some(task) => Some(task.long_name.clone()),
                    None => kernel
                        .path(row.pid)
                        .map(|path| long_name_from_path(&path).to_vec()),
                };
                if !long_name.is_some_and(|long_name| self.name.is_long_name(&long_name)) {
                    continue;
                }
            }
            let started = task.as_ref().map(|task| task.started);
            if let Some(task) = task {
                let key = ProcessKey {
                    pid: row.pid,
                    started: task.started,
                };
                if skip == Some(Skip::Stopped) && held(key) {
                    skip = guard.skip_held(row, || kernel.signature(row.pid));
                }
                if skip.is_none() {
                    members.push(Member {
                        key,
                        stopped: row.stopped,
                    });
                }
                samples.push(Sample {
                    key,
                    cpu: task.cpu,
                    limited: skip.is_none(),
                });
            }
            if let Some(reason) = skip {
                let entry = Skipped {
                    pid: row.pid,
                    name: self.name.to_string(),
                    started,
                    reason,
                };
                self.skipped.insert(row.pid, entry.clone());
                skipped.push(entry);
            }
        }
        let used = self.meter.scan(samples, |pid| snapshot.get(pid).is_some());
        members.sort_by_key(|member| member.key.pid);
        skipped.sort_by_key(|entry| entry.pid);
        Ok(Scan {
            used,
            members,
            skipped,
        })
    }

    /// Forgets the window since the last report: the CPU time, the processes,
    /// and the skipped processes. The meter keeps the last CPU time of each
    /// process, thus the next scan counts only the CPU time after this one.
    ///
    /// The limit reads no report. It calls this method at each tick, so that
    /// the window does not grow for the whole run.
    pub fn discard_window(&mut self) {
        let _ = self.meter.take_window();
        self.skipped.clear();
    }

    /// Gives the report of the window since the last report, and starts a new
    /// window. `elapsed` is the wall time of the window.
    pub fn report(&mut self, limit: Cores, elapsed: Duration) -> Report {
        let window = self.meter.take_window();
        Report {
            name: self.name.to_string(),
            processes: window.processes,
            cores: window.cores(elapsed),
            window: elapsed,
            limit,
            skipped: std::mem::take(&mut self.skipped).into_values().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io;
    use std::time::Duration;

    use super::{Kernel, Member, Scanner, Task};
    use crate::limit::Cores;
    use crate::meter::{ProcessKey, StartTime};
    use crate::name::ProcessName;
    use crate::report::Skipped;
    use crate::rules::{Me, Policy, Skip};
    use crate::snapshot::{ProcessRow, Snapshot, Uids};

    /// The user that runs `wb` in these tests.
    const USER: u32 = 501;
    /// The start time of `wb` in these tests.
    const WB_STARTED: u64 = 1_000_000_000;
    /// The process of `wb`: its parent is the shell 200.
    const ME: Me = Me {
        pid: 300,
        ppid: 200,
        uid: USER,
    };
    /// The policy of a user who runs `wb` without `--allow-system`.
    const POLICY: Policy = Policy {
        effective_uid: USER,
        allow_system: false,
    };
    /// A long name that the tests look for.
    const LONG: &str = "abcdefghijklmnopqrst";
    /// A long name with the same first 15 bytes as [`LONG`].
    const OTHER_LONG: &str = "abcdefghijklmnoXXXXX";

    /// A fake kernel: a process table, the task information of some
    /// processes, and the path names of some processes.
    #[derive(Default)]
    struct Fake {
        rows: Vec<ProcessRow>,
        tasks: HashMap<u32, Task>,
        paths: HashMap<u32, Vec<u8>>,
        refuse_list: bool,
        /// The process IDs that the kernel reports as platform binaries.
        platform: std::collections::HashSet<u32>,
    }

    impl Kernel for Fake {
        fn snapshot(&mut self) -> io::Result<Snapshot> {
            if self.refuse_list {
                return Err(io::Error::other("no list"));
            }
            Ok(self.rows.iter().cloned().collect())
        }

        fn task(&mut self, pid: u32) -> Option<Task> {
            self.tasks.get(&pid).cloned()
        }

        fn path(&mut self, pid: u32) -> Option<Vec<u8>> {
            self.paths.get(&pid).cloned()
        }

        fn signature(&mut self, pid: u32) -> crate::rules::Signature {
            if self.platform.contains(&pid) {
                crate::rules::Signature::Platform
            } else {
                crate::rules::Signature::NotPlatform
            }
        }
    }

    impl Fake {
        /// The table of a terminal: the kernel, `launchd`, a shell, and `wb`.
        fn terminal() -> Self {
            let mut fake = Self::default();
            fake.add_root(0, 0, "kernel_task");
            fake.add_root(1, 0, "launchd");
            fake.rows.push(row(200, 1, 200, "zsh"));
            fake.rows.push(row(300, 200, 300, "wb"));
            fake
        }

        /// Adds a process of root.
        fn add_root(&mut self, pid: u32, ppid: u32, comm: &str) {
            self.rows.push(ProcessRow {
                uids: Uids::all(0),
                ..row(pid, ppid, pid, comm)
            });
        }

        /// Adds a process of the user, with its long name and its CPU time.
        fn add(&mut self, row: ProcessRow, long_name: &str, cpu_millis: u64) {
            self.tasks.insert(
                row.pid,
                Task {
                    long_name: long_name.as_bytes().to_vec(),
                    started: StartTime::from_unix_micros(WB_STARTED + u64::from(row.pid)),
                    cpu: Duration::from_millis(cpu_millis),
                },
            );
            self.rows.push(row);
        }

        /// Sets the CPU time of the process `pid`.
        fn set_cpu(&mut self, pid: u32, cpu_millis: u64) {
            if let Some(task) = self.tasks.get_mut(&pid) {
                task.cpu = Duration::from_millis(cpu_millis);
            }
        }
    }

    /// Makes a running process of [`USER`] with `launchd` as its parent.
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

    /// Gives the first 15 bytes of `text`, as the kernel cuts a short name.
    fn cut(text: &str) -> String {
        text.chars().take(15).collect()
    }

    /// Makes a scanner for the processes of `name`.
    fn scanner(name: &str) -> Scanner {
        Scanner::new(
            ProcessName::new(name.as_bytes()).expect("a valid name"),
            ME,
            StartTime::from_unix_micros(WB_STARTED),
            POLICY,
        )
    }

    /// The limit of the reports of these tests.
    fn limit() -> Cores {
        Cores::new(1.0).expect("a limit")
    }

    #[test]
    fn the_report_counts_the_processes_of_the_name_and_their_cpu() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 1, 400, "node"), "node", 100);
        fake.add(row(401, 1, 401, "node"), "node", 200);
        fake.add(row(402, 1, 402, "nodejs"), "nodejs", 900);
        let mut scanner = scanner("node");

        scanner.scan(&mut fake).expect("a scan");
        fake.set_cpu(400, 600);
        fake.set_cpu(401, 700);
        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(1));

        assert_eq!(report.name, "node");
        assert_eq!(report.processes, 2);
        // Both started after wb, thus each counts from zero.
        assert!((report.cores - 1.3).abs() < 1e-9, "{}", report.cores);
        assert!(report.skipped.is_empty());
    }

    #[test]
    fn the_report_gives_the_length_of_its_window() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 1, 400, "node"), "node", 100);
        let mut scanner = scanner("node");

        scanner.scan(&mut fake).expect("a scan");
        fake.set_cpu(400, 2_000);
        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(2));

        assert_eq!(report.window, Duration::from_secs(2));
        // A stall made the window 2 s long, thus 2 s of CPU time is one core.
        assert!((report.cores - 1.0).abs() < 1e-9, "{}", report.cores);
    }

    #[test]
    fn each_skipped_process_is_in_the_report_with_its_reason_and_no_cpu() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 200, 400, "node"), "node", 500);
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(401, 1, 401, "node")
            },
            "node",
            500,
        );
        let mut scanner = scanner("node");

        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(1));

        assert_eq!(report.processes, 0);
        assert!(report.cores.abs() < f64::EPSILON);
        assert_eq!(
            report.skipped,
            vec![
                Skipped {
                    pid: 400,
                    name: "node".to_owned(),
                    started: Some(StartTime::from_unix_micros(WB_STARTED + 400)),
                    reason: Skip::ShellJob {
                        shell: "zsh".to_owned(),
                        shell_pid: 200,
                    },
                },
                Skipped {
                    pid: 401,
                    name: "node".to_owned(),
                    started: Some(StartTime::from_unix_micros(WB_STARTED + 401)),
                    reason: Skip::Stopped,
                },
            ]
        );
    }

    #[test]
    fn a_scan_gives_its_skipped_processes_with_their_start_times() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 200, 400, "node"), "node", 500);
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(401, 1, 401, "node")
            },
            "node",
            500,
        );
        fake.add(row(402, 1, 402, "node"), "node", 500);
        fake.rows.push(ProcessRow {
            uids: Uids::all(0),
            ..row(403, 1, 403, "node")
        });
        let mut scanner = scanner("node");

        let scan = scanner.scan_group(&mut fake, |_| false).expect("a scan");

        let skipped: Vec<(u32, Option<StartTime>, Skip)> = scan
            .skipped
            .into_iter()
            .map(|skipped| (skipped.pid, skipped.started, skipped.reason))
            .collect();
        assert_eq!(
            skipped,
            vec![
                (
                    400,
                    Some(StartTime::from_unix_micros(WB_STARTED + 400)),
                    Skip::ShellJob {
                        shell: "zsh".to_owned(),
                        shell_pid: 200,
                    }
                ),
                (
                    401,
                    Some(StartTime::from_unix_micros(WB_STARTED + 401)),
                    Skip::Stopped
                ),
                (403, None, Skip::AnotherUser),
            ]
        );
        assert_eq!(
            scan.members
                .iter()
                .map(|member| member.key.pid)
                .collect::<Vec<_>>(),
            vec![402]
        );
    }

    #[test]
    fn wb_itself_and_its_ancestors_are_skipped() {
        let mut fake = Fake::terminal();
        fake.tasks.insert(
            300,
            Task {
                long_name: b"wb".to_vec(),
                started: StartTime::from_unix_micros(WB_STARTED),
                cpu: Duration::ZERO,
            },
        );
        let mut wb = scanner("wb");
        wb.scan(&mut fake).expect("a scan");
        let report = wb.report(limit(), Duration::from_secs(1));
        assert_eq!(report.skipped.len(), 1);
        assert_eq!(report.skipped.first().map(|s| &s.reason), Some(&Skip::Wb));

        let mut zsh = scanner("zsh");
        zsh.scan(&mut fake).expect("a scan");
        let report = zsh.report(limit(), Duration::from_secs(1));
        assert_eq!(
            report.skipped.first().map(|s| (s.pid, &s.reason)),
            Some((200, &Skip::AncestorOfWb))
        );
    }

    #[test]
    fn pid_0_pid_1_and_another_user_are_skipped() {
        let mut fake = Fake::terminal();
        fake.add_root(500, 1, "logd");
        let mut scanner = scanner("logd");
        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(1));
        assert_eq!(
            report.skipped.first().map(|s| (s.pid, &s.reason)),
            Some((500, &Skip::AnotherUser))
        );

        let mut scanner = super::Scanner::new(
            ProcessName::new(b"launchd").expect("a name"),
            ME,
            StartTime::from_unix_micros(WB_STARTED),
            POLICY,
        );
        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(1));
        assert_eq!(
            report.skipped.first().map(|s| (s.pid, &s.reason)),
            Some((1, &Skip::System))
        );
    }

    #[test]
    fn a_long_name_matches_only_when_the_long_name_is_the_same() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 1, 400, &cut(LONG)), LONG, 100);
        fake.add(row(401, 1, 401, &cut(OTHER_LONG)), OTHER_LONG, 100);
        fake.add(row(402, 1, 402, &cut(LONG)), &cut(LONG), 100);

        for (name, pid) in [(LONG, 400), (OTHER_LONG, 401), (cut(LONG).as_str(), 402)] {
            let mut scanner = scanner(name);
            scanner.scan(&mut fake).expect("a scan");
            let report = scanner.report(limit(), Duration::from_secs(1));
            assert_eq!(report.processes, 1, "{name}");
            assert!((report.cores - 0.1).abs() < 1e-9, "{name}: pid {pid}");
        }
    }

    #[test]
    fn the_long_name_of_another_user_comes_from_the_path() {
        let mut fake = Fake::terminal();
        fake.add_root(500, 1, &cut(LONG));
        fake.paths
            .insert(500, format!("/usr/libexec/{LONG}").into_bytes());
        fake.add_root(501, 1, &cut(LONG));
        fake.paths
            .insert(501, format!("/usr/libexec/{OTHER_LONG}").into_bytes());
        // The kernel gives no path for this one, thus its name is not known.
        fake.add_root(502, 1, &cut(LONG));

        let mut scanner = scanner(LONG);
        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(1));

        assert_eq!(
            report
                .skipped
                .iter()
                .map(|s| (s.pid, &s.reason))
                .collect::<Vec<_>>(),
            vec![(500, &Skip::AnotherUser)]
        );
    }

    #[test]
    fn a_process_whose_task_read_fails_is_not_counted() {
        let mut fake = Fake::terminal();
        // The process exited between the list and the read of its task.
        fake.rows.push(row(400, 1, 400, "node"));
        let mut scanner = scanner("node");
        scanner.scan(&mut fake).expect("a scan");
        let report = scanner.report(limit(), Duration::from_secs(1));
        assert_eq!(report.processes, 0);
        assert!(report.skipped.is_empty());
    }

    #[test]
    fn the_report_starts_a_new_window() {
        let mut fake = Fake::terminal();
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(400, 1, 400, "node")
            },
            "node",
            100,
        );
        let mut scanner = scanner("node");
        scanner.scan(&mut fake).expect("a scan");
        let _ = scanner.report(limit(), Duration::from_secs(1));
        let second = scanner.report(limit(), Duration::from_secs(1));
        assert!(second.skipped.is_empty());
        assert_eq!(second.limit, limit());
    }

    /// Gives the key of the process `pid` of [`Fake::add`].
    fn key(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            started: StartTime::from_unix_micros(WB_STARTED + u64::from(pid)),
        }
    }

    #[test]
    fn a_scan_of_the_group_gives_each_member_and_the_cpu_of_the_scan() {
        let mut fake = Fake::terminal();
        fake.add(row(401, 1, 401, "node"), "node", 100);
        fake.add(row(400, 1, 400, "node"), "node", 200);
        fake.add(row(410, 200, 410, "node"), "node", 900);
        let mut scanner = scanner("node");

        let first = scanner.scan_group(&mut fake, |_| false).expect("a scan");
        assert_eq!(
            first.members,
            vec![
                Member {
                    key: key(400),
                    stopped: false,
                },
                Member {
                    key: key(401),
                    stopped: false,
                },
            ],
            "the job of the shell is not a member"
        );
        // Both started after wb, thus each counts all of its CPU time.
        assert_eq!(first.used, Duration::from_millis(300));

        fake.set_cpu(400, 230);
        fake.set_cpu(401, 105);
        fake.set_cpu(410, 5_000);
        let second = scanner.scan_group(&mut fake, |_| false).expect("a scan");
        assert_eq!(second.used, Duration::from_millis(35));
    }

    #[test]
    fn a_stopped_process_that_wb_holds_is_a_member_and_not_skipped() {
        let mut fake = Fake::terminal();
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(400, 1, 400, "node")
            },
            "node",
            100,
        );
        let mut scanner = scanner("node");

        let scan = scanner
            .scan_group(&mut fake, |held| held == key(400))
            .expect("a scan");
        assert_eq!(
            scan.members,
            vec![Member {
                key: key(400),
                stopped: true,
            }]
        );
        assert!(scanner
            .report(limit(), Duration::from_secs(1))
            .skipped
            .is_empty());
    }

    #[test]
    fn a_stopped_process_that_wb_does_not_hold_is_skipped() {
        let mut fake = Fake::terminal();
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(400, 1, 400, "node")
            },
            "node",
            100,
        );
        fake.add(row(401, 1, 401, "node"), "node", 100);
        let mut scanner = scanner("node");

        // wb holds pid 400 of another start time: the pid is a new process.
        let reused = ProcessKey {
            pid: 400,
            started: StartTime::from_unix_micros(WB_STARTED - 1),
        };
        let scan = scanner
            .scan_group(&mut fake, |held| held == reused)
            .expect("a scan");
        assert_eq!(
            scan.members,
            vec![Member {
                key: key(401),
                stopped: false,
            }]
        );
        let report = scanner.report(limit(), Duration::from_secs(1));
        assert_eq!(
            report
                .skipped
                .iter()
                .map(|s| (s.pid, &s.reason))
                .collect::<Vec<_>>(),
            vec![(400, &Skip::Stopped)]
        );
    }

    #[test]
    fn a_process_that_wb_holds_leaves_the_group_when_another_rule_skips_it() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 1, 400, "zsh"), "zsh", 0);
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(410, 400, 410, "node")
            },
            "node",
            100,
        );
        let mut scanner = scanner("node");

        let scan = scanner
            .scan_group(&mut fake, |held| held == key(410))
            .expect("a scan");
        assert!(scan.members.is_empty(), "{scan:?}");
        assert_eq!(
            scan.used,
            Duration::ZERO,
            "a skipped process uses no budget"
        );
    }

    #[test]
    fn discard_window_forgets_the_window_and_keeps_the_last_cpu_time() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 1, 400, "node"), "node", 100);
        fake.add(
            ProcessRow {
                stopped: true,
                ..row(401, 1, 401, "node")
            },
            "node",
            100,
        );
        let mut scanner = scanner("node");
        scanner.scan_group(&mut fake, |_| false).expect("a scan");

        scanner.discard_window();
        let report = scanner.report(limit(), Duration::from_secs(1));
        assert_eq!(report.processes, 0, "{report:?}");
        assert!(report.cores.abs() < f64::EPSILON, "{report:?}");
        assert!(report.skipped.is_empty(), "{report:?}");

        fake.set_cpu(400, 130);
        let scan = scanner.scan_group(&mut fake, |_| false).expect("a scan");
        assert_eq!(scan.used, Duration::from_millis(30));
    }

    #[test]
    fn a_kernel_that_gives_no_list_is_an_error() {
        let mut fake = Fake {
            refuse_list: true,
            ..Fake::default()
        };
        assert!(scanner("node").scan(&mut fake).is_err());
        assert!(scanner("node").scan_group(&mut fake, |_| false).is_err());
    }

    #[test]
    fn a_platform_binary_is_skipped_and_is_not_a_member() {
        let mut fake = Fake::terminal();
        fake.add(row(400, 1, 400, "node"), "node", 100);
        fake.add(row(401, 1, 401, "node"), "node", 100);
        fake.platform.insert(400);
        let mut scanner = scanner("node");

        let scan = scanner.scan_group(&mut fake, |_| false).expect("a scan");

        assert_eq!(
            scan.members.iter().map(|m| m.key.pid).collect::<Vec<_>>(),
            [401]
        );
        assert_eq!(
            scan.skipped
                .iter()
                .map(|s| (s.pid, s.reason.clone()))
                .collect::<Vec<_>>(),
            [(400, Skip::PlatformBinary)]
        );
    }
}
