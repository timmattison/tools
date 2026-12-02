//! One scan: find the processes of the name, apply the rules, and measure the
//! CPU time.
//!
//! [`Scanner`] reads the kernel through the [`Kernel`] trait. The macOS
//! kernel is the one real reader. The tests give a fake process table.

use std::collections::BTreeMap;
use std::io;
use std::time::Duration;

use crate::limit::Cores;
use crate::meter::{Meter, ProcessKey, Sample, StartTime};
use crate::name::{long_name_from_path, CommMatch, ProcessName};
use crate::report::{Report, Skipped};
use crate::rules::{Guard, Me, Skip};
use crate::snapshot::Snapshot;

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
}

/// The state of the dry run between two reports.
#[derive(Debug)]
pub struct Scanner {
    /// The name of the processes.
    name: ProcessName,
    /// The process of `wb`.
    me: Me,
    /// The CPU time of the matching processes.
    meter: Meter,
    /// Each process that a scan of the window skipped, keyed on its pid.
    skipped: BTreeMap<u32, Skipped>,
}

impl Scanner {
    /// Makes the scanner for the processes of `name`, for the process `me` of
    /// `wb` that the kernel started at `wb_started`.
    #[must_use]
    pub fn new(name: ProcessName, me: Me, wb_started: StartTime) -> Self {
        Self {
            name,
            me,
            meter: Meter::new(wb_started),
            skipped: BTreeMap::new(),
        }
    }

    /// Does one scan.
    ///
    /// # Errors
    ///
    /// Returns the error of [`Kernel::snapshot`].
    pub fn scan(&mut self, kernel: &mut impl Kernel) -> io::Result<()> {
        let snapshot = kernel.snapshot()?;
        let guard = Guard::new(&snapshot, self.me);
        let mut samples = Vec::new();
        for row in snapshot.rows() {
            let verdict = self.name.compare_comm(&row.comm);
            if verdict == CommMatch::No {
                continue;
            }
            let skip = guard.skip(row);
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
            if let Some(task) = task {
                samples.push(Sample {
                    key: ProcessKey {
                        pid: row.pid,
                        started: task.started,
                    },
                    cpu: task.cpu,
                    limited: skip.is_none(),
                });
            }
            if let Some(reason) = skip {
                self.skipped.insert(
                    row.pid,
                    Skipped {
                        pid: row.pid,
                        name: self.name.to_string(),
                        reason,
                    },
                );
            }
        }
        self.meter.scan(samples, |pid| snapshot.get(pid).is_some());
        Ok(())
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

    use super::{Kernel, Scanner, Task};
    use crate::limit::Cores;
    use crate::meter::StartTime;
    use crate::name::ProcessName;
    use crate::report::Skipped;
    use crate::rules::{Me, Skip};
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
                    reason: Skip::ShellJob {
                        shell: "zsh".to_owned(),
                        shell_pid: 200,
                    },
                },
                Skipped {
                    pid: 401,
                    name: "node".to_owned(),
                    reason: Skip::Stopped,
                },
            ]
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

    #[test]
    fn a_kernel_that_gives_no_list_is_an_error() {
        let mut fake = Fake {
            refuse_list: true,
            ..Fake::default()
        };
        assert!(scanner("node").scan(&mut fake).is_err());
    }
}
