//! The CPU use of the processes that `wb` limits.
//!
//! The kernel gives the CPU time that each process used since its start. The
//! meter keeps the last value of each process, and adds the difference of
//! each scan to the window of the report.
//!
//! - A process that started after `wb` counts all of its CPU time at its
//!   first scan, so that a short-lived process does not hide its start.
//! - A process that was there before `wb` counts from its first scan.
//! - The meter keys each process on its pid and its start time, so a reused
//!   pid is a new process.

use std::collections::{HashMap, HashSet};
use std::time::Duration;

/// The time at which the kernel started a process, in microseconds since the
/// Unix epoch.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StartTime(u64);

impl StartTime {
    /// Makes a start time from microseconds since the Unix epoch.
    #[must_use]
    pub fn from_unix_micros(micros: u64) -> Self {
        Self(micros)
    }

    /// Gives the start time in microseconds since the Unix epoch.
    #[must_use]
    pub fn unix_micros(self) -> u64 {
        self.0
    }
}

/// One process: its pid and its start time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProcessKey {
    /// The process ID.
    pub pid: u32,
    /// The time at which the kernel started the process.
    pub started: StartTime,
}

/// One read of one matching process in a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    /// The process.
    pub key: ProcessKey,
    /// The CPU time that the process used since its start, in user mode and
    /// in system mode together.
    pub cpu: Duration,
    /// Whether `wb` limits the process. The CPU time of a process that a rule
    /// skips does not go into the window.
    pub limited: bool,
}

/// The CPU use of the limited processes over one window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowUse {
    /// The CPU time that the limited processes used in the window.
    pub cpu: Duration,
    /// The count of the limited processes that a scan of the window read.
    pub processes: usize,
}

impl WindowUse {
    /// Gives the CPU use in cores, over a window of `elapsed` wall time.
    ///
    /// A window of no time gives zero cores.
    #[must_use]
    pub fn cores(&self, elapsed: Duration) -> f64 {
        let wall = elapsed.as_secs_f64();
        if wall > 0.0 {
            self.cpu.as_secs_f64() / wall
        } else {
            0.0
        }
    }
}

/// The meter of the CPU time of the matching processes.
#[derive(Debug)]
pub struct Meter {
    /// The time at which the kernel started `wb`.
    wb_started: StartTime,
    /// The last CPU time of each process that the meter knows.
    last: HashMap<ProcessKey, Duration>,
    /// The CPU time of the limited processes in the current window.
    window_cpu: Duration,
    /// Each limited process that a scan of the current window read.
    window_processes: HashSet<ProcessKey>,
}

impl Meter {
    /// Makes a meter for a run of `wb` that the kernel started at
    /// `wb_started`.
    #[must_use]
    pub fn new(wb_started: StartTime) -> Self {
        Self {
            wb_started,
            last: HashMap::new(),
            window_cpu: Duration::ZERO,
            window_processes: HashSet::new(),
        }
    }

    /// Adds the samples of one scan, and gives the CPU time that the limited
    /// processes used since the last scan.
    ///
    /// `is_alive` tells whether the process list of the scan has a pid. The
    /// meter forgets a process when its pid leaves the list, or when a sample
    /// gives its pid to a new process. A process that is alive but has no
    /// sample in this scan keeps its last value, so that it does not count its
    /// CPU time twice.
    pub fn scan(
        &mut self,
        samples: impl IntoIterator<Item = Sample>,
        is_alive: impl Fn(u32) -> bool,
    ) -> Duration {
        let mut current: HashMap<ProcessKey, Duration> = HashMap::new();
        let mut used = Duration::ZERO;
        for sample in samples {
            let previous = match self.last.get(&sample.key) {
                Some(&previous) => previous,
                None if sample.key.started > self.wb_started => Duration::ZERO,
                None => sample.cpu,
            };
            if sample.limited {
                used = used.saturating_add(sample.cpu.saturating_sub(previous));
                self.window_processes.insert(sample.key);
            }
            current.insert(sample.key, sample.cpu.max(previous));
        }
        let sampled_pids: HashSet<u32> = current.keys().map(|key| key.pid).collect();
        self.last.retain(|key, _| {
            !current.contains_key(key) && !sampled_pids.contains(&key.pid) && is_alive(key.pid)
        });
        self.last.extend(current);
        self.window_cpu = self.window_cpu.saturating_add(used);
        used
    }

    /// Gives the CPU use since the last call, and starts a new window.
    pub fn take_window(&mut self) -> WindowUse {
        let used = WindowUse {
            cpu: self.window_cpu,
            processes: self.window_processes.len(),
        };
        self.window_cpu = Duration::ZERO;
        self.window_processes.clear();
        used
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Meter, ProcessKey, Sample, StartTime, WindowUse};

    /// The start time of `wb` in these tests.
    const WB_STARTED: u64 = 1_000_000_000;

    /// A process that started before `wb`.
    const OLD: ProcessKey = ProcessKey {
        pid: 100,
        started: StartTime(WB_STARTED - 5_000_000),
    };

    /// A process that started after `wb`.
    const NEW: ProcessKey = ProcessKey {
        pid: 200,
        started: StartTime(WB_STARTED + 2_000_000),
    };

    /// Makes a sample of a limited process.
    fn limited(key: ProcessKey, cpu_millis: u64) -> Sample {
        Sample {
            key,
            cpu: Duration::from_millis(cpu_millis),
            limited: true,
        }
    }

    /// Makes a meter, and gives it the scans in order. Each pid of a scan,
    /// and no other pid, is alive in that scan.
    fn after(scans: &[&[Sample]]) -> Meter {
        let mut meter = Meter::new(StartTime(WB_STARTED));
        for scan in scans {
            let alive: Vec<u32> = scan.iter().map(|sample| sample.key.pid).collect();
            meter.scan(scan.iter().copied(), |pid| alive.contains(&pid));
        }
        meter
    }

    #[test]
    fn a_process_from_before_wb_counts_from_its_first_scan() {
        let mut meter = after(&[&[limited(OLD, 10_000)]]);
        assert_eq!(meter.take_window().cpu, Duration::ZERO);

        meter.scan([limited(OLD, 10_500)], |pid| pid == OLD.pid);
        assert_eq!(meter.take_window().cpu, Duration::from_millis(500));
    }

    #[test]
    fn a_process_that_started_after_wb_counts_all_of_its_cpu_at_its_first_scan() {
        let mut meter = after(&[&[limited(NEW, 300)]]);
        assert_eq!(meter.take_window().cpu, Duration::from_millis(300));
    }

    #[test]
    fn the_window_adds_each_scan_and_each_process() {
        let mut meter = after(&[
            &[limited(OLD, 1_000)],
            &[limited(OLD, 1_010), limited(NEW, 5)],
            &[limited(OLD, 1_020), limited(NEW, 15)],
        ]);
        assert_eq!(
            meter.take_window(),
            WindowUse {
                cpu: Duration::from_millis(20 + 15),
                processes: 2,
            }
        );
    }

    #[test]
    fn take_window_starts_a_new_window() {
        let mut meter = after(&[&[limited(NEW, 300)]]);
        let _ = meter.take_window();
        assert_eq!(
            meter.take_window(),
            WindowUse {
                cpu: Duration::ZERO,
                processes: 0,
            }
        );
        meter.scan([limited(NEW, 350)], |pid| pid == NEW.pid);
        assert_eq!(
            meter.take_window(),
            WindowUse {
                cpu: Duration::from_millis(50),
                processes: 1,
            }
        );
    }

    #[test]
    fn a_reused_pid_is_a_new_process() {
        let reused = ProcessKey {
            pid: OLD.pid,
            started: StartTime(WB_STARTED + 9_000_000),
        };
        let mut meter = after(&[&[limited(OLD, 50_000)], &[limited(reused, 40)]]);
        assert_eq!(meter.take_window().cpu, Duration::from_millis(40));
    }

    #[test]
    fn a_skipped_process_adds_no_cpu_and_no_count() {
        let skipped = Sample {
            limited: false,
            ..limited(NEW, 300)
        };
        let mut meter = after(&[
            &[skipped],
            &[Sample {
                cpu: Duration::from_millis(900),
                ..skipped
            }],
        ]);
        assert_eq!(
            meter.take_window(),
            WindowUse {
                cpu: Duration::ZERO,
                processes: 0,
            }
        );
    }

    #[test]
    fn a_process_that_a_rule_stops_skipping_counts_from_its_last_value() {
        let skipped = Sample {
            limited: false,
            ..limited(NEW, 300)
        };
        let mut meter = after(&[&[skipped], &[limited(NEW, 320)]]);
        assert_eq!(meter.take_window().cpu, Duration::from_millis(20));
    }

    #[test]
    fn a_live_process_with_no_sample_in_one_scan_does_not_count_twice() {
        let mut meter = Meter::new(StartTime(WB_STARTED));
        meter.scan([limited(NEW, 300)], |_| true);
        // The read of the process failed in this scan, but it is alive.
        meter.scan([], |pid| pid == NEW.pid);
        meter.scan([limited(NEW, 310)], |_| true);
        assert_eq!(meter.take_window().cpu, Duration::from_millis(310));
    }

    #[test]
    fn a_process_that_left_the_list_is_forgotten() {
        let mut meter = Meter::new(StartTime(WB_STARTED));
        meter.scan([limited(OLD, 10_000)], |_| true);
        meter.scan([], |_| false);
        // The same key again: the meter treats it as a first scan.
        meter.scan([limited(OLD, 10_200)], |_| true);
        assert_eq!(meter.take_window().cpu, Duration::ZERO);
    }

    #[test]
    fn each_scan_gives_the_cpu_that_the_limited_processes_used_in_it() {
        let skipped = Sample {
            limited: false,
            ..limited(
                ProcessKey {
                    pid: 300,
                    started: StartTime(WB_STARTED + 3_000_000),
                },
                900,
            )
        };
        let mut meter = Meter::new(StartTime(WB_STARTED));
        let alive = |_| true;
        assert_eq!(
            meter.scan([limited(OLD, 10_000), limited(NEW, 30), skipped], alive),
            Duration::from_millis(30),
            "the old process counts from here, and the new one counts all"
        );
        assert_eq!(
            meter.scan([limited(OLD, 10_015), limited(NEW, 35)], alive),
            Duration::from_millis(15 + 5)
        );
        assert_eq!(
            meter.scan([limited(OLD, 10_015), limited(NEW, 35)], alive),
            Duration::ZERO
        );
        // The window holds the use of all three scans.
        assert_eq!(meter.take_window().cpu, Duration::from_millis(50));
    }

    #[test]
    fn the_cores_are_the_cpu_time_over_the_wall_time() {
        let window = WindowUse {
            cpu: Duration::from_millis(1_980),
            processes: 2,
        };
        assert!((window.cores(Duration::from_secs(1)) - 1.98).abs() < 1e-9);
        assert!((window.cores(Duration::from_millis(500)) - 3.96).abs() < 1e-9);
        assert!(window.cores(Duration::ZERO).abs() < f64::EPSILON);
    }
}
