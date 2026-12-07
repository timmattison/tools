//! The report that the dry run prints each second.
//!
//! ```text
//! node: 2 processes, 1.98 cores (198%) over 1.01 s, limit 1.00 cores (100%)
//!   skipped pid 812 (node): a job of the interactive shell zsh (pid 800)
//! ```

use std::fmt;
use std::time::Duration;

use crate::limit::Cores;
use crate::meter::StartTime;
use crate::rules::Skip;

/// The percent that `top` shows for one core that is busy all of the time.
const PERCENT_OF_ONE_CORE: f64 = 100.0;

/// A process that `wb` skipped in the window of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    /// The process ID.
    pub pid: u32,
    /// The name of the process.
    pub name: String,
    /// The start time from the task of the process, when the scan read one.
    /// The kernel refuses the task of a process of another user.
    pub started: Option<StartTime>,
    /// Why `wb` skipped it.
    pub reason: Skip,
}

/// What the dry run found in one window.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    /// The name of the processes.
    pub name: String,
    /// The count of the processes that `wb` limits.
    pub processes: usize,
    /// The CPU use of those processes, in cores.
    pub cores: f64,
    /// The length of the window. A window ends at the first scan after one
    /// second, and a stall of `wb` makes it longer.
    pub window: Duration,
    /// The limit.
    pub limit: Cores,
    /// Each process that `wb` skipped in the window, in the order of the
    /// process ID.
    pub skipped: Vec<Skipped>,
}

/// Gives the report as lines, with no line break after the last line.
impl fmt::Display for Report {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let noun = if self.processes == 1 {
            "process"
        } else {
            "processes"
        };
        write!(
            formatter,
            "{}: {} {noun}, {:.2} cores ({:.0}%) over {:.2} s, limit {}",
            self.name,
            self.processes,
            self.cores,
            self.cores * PERCENT_OF_ONE_CORE,
            self.window.as_secs_f64(),
            self.limit
        )?;
        for skipped in &self.skipped {
            write!(
                formatter,
                "\n  skipped pid {} ({}): {}",
                skipped.pid, skipped.name, skipped.reason
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Report, Skipped};
    use crate::limit::Cores;
    use crate::meter::StartTime;
    use crate::rules::Skip;

    /// Makes a report of `processes` processes that use `cores` cores, over a
    /// window of one second.
    fn report(processes: usize, cores: f64, skipped: Vec<Skipped>) -> Report {
        Report {
            name: "node".to_owned(),
            processes,
            cores,
            window: Duration::from_secs(1),
            limit: Cores::new(1.0).expect("a limit"),
            skipped,
        }
    }

    #[test]
    fn the_first_line_gives_the_count_the_use_and_the_limit() {
        assert_eq!(
            report(2, 1.984, Vec::new()).to_string(),
            "node: 2 processes, 1.98 cores (198%) over 1.00 s, limit 1.00 cores (100%)"
        );
    }

    #[test]
    fn the_first_line_gives_the_length_of_the_window() {
        let stalled = Report {
            window: Duration::from_millis(2_014),
            ..report(2, 0.99, Vec::new())
        };
        assert_eq!(
            stalled.to_string(),
            "node: 2 processes, 0.99 cores (99%) over 2.01 s, limit 1.00 cores (100%)"
        );
    }

    #[test]
    fn one_process_is_singular() {
        assert_eq!(
            report(1, 0.5, Vec::new()).to_string(),
            "node: 1 process, 0.50 cores (50%) over 1.00 s, limit 1.00 cores (100%)"
        );
        assert_eq!(
            report(0, 0.0, Vec::new()).to_string(),
            "node: 0 processes, 0.00 cores (0%) over 1.00 s, limit 1.00 cores (100%)"
        );
    }

    #[test]
    fn each_skipped_process_gets_a_line_with_its_pid_name_and_reason() {
        let skipped = vec![
            Skipped {
                pid: 1,
                name: "node".to_owned(),
                started: None,
                reason: Skip::System,
            },
            Skipped {
                pid: 812,
                name: "node".to_owned(),
                started: Some(StartTime::from_unix_micros(1_000_000_812)),
                reason: Skip::ShellJob {
                    shell: "zsh".to_owned(),
                    shell_pid: 800,
                },
            },
        ];
        assert_eq!(
            report(0, 0.0, skipped).to_string(),
            "node: 0 processes, 0.00 cores (0%) over 1.00 s, limit 1.00 cores (100%)\n  skipped \
             pid 1 (node): wb never touches pid 0 or pid 1\n  skipped pid 812 (node): a job of \
             the interactive shell zsh (pid 800)"
        );
    }
}
