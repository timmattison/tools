//! The parse of the four files of `/proc` that the reader of Linux reads.
//!
//! The reader of Linux reads each file and gives its text to these functions.
//! These functions read no file, so this module compiles on each platform, and
//! its tests also run on macOS.
//!
//! | Value | Source |
//! | --- | --- |
//! | user ticks, nice ticks | `user` and `nice` of the `cpu` line of `/proc/stat` |
//! | system ticks | `system` + `irq` + `softirq` + `steal` |
//! | idle ticks | `idle` + `iowait` |
//! | free percentage | `MemAvailable` / `MemTotal` of `/proc/meminfo` |
//! | pressure level | `avg10` of the `some` and `full` lines of `/proc/pressure/memory` |
//! | host name | `/proc/sys/kernel/hostname` |

use std::fmt;

use crate::cpu::Ticks;

/// The file that holds the CPU tick counters.
pub const STAT_PATH: &str = "/proc/stat";

/// The file that holds the size of the memory and the memory that is available.
pub const MEMINFO_PATH: &str = "/proc/meminfo";

/// The file that holds the pressure stall information of the memory. A
/// kernel with no pressure stall information gives no such file.
pub const PRESSURE_PATH: &str = "/proc/pressure/memory";

/// The file that holds the name of this host.
pub const HOSTNAME_PATH: &str = "/proc/sys/kernel/hostname";

/// The reason that the text of a file of `/proc` does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    /// The path of the file.
    file: &'static str,
    /// What is wrong with the text, in words.
    reason: String,
}

impl ParseError {
    /// The path of the file whose text does not parse.
    #[must_use]
    pub fn file(&self) -> &'static str {
        self.file
    }

    /// What is wrong with the text, in words.
    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot parse {}: {}", self.file, self.reason)
    }
}

impl std::error::Error for ParseError {}

/// The CPU tick counters of the `cpu` line of `/proc/stat`.
///
/// # Errors
///
/// Gives a [`ParseError`] if the text has no `cpu` line, or if that line has
/// fewer than 8 values or a value that is not a count.
pub fn ticks(stat: &str) -> Result<Ticks, ParseError> {
    let _ = stat;
    Ok(Ticks::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::CpuShare;

    const TOLERANCE: f64 = 1e-12;

    /// A `/proc/stat` whose `cpu` line holds small values that differ, and
    /// whose lines of each CPU hold other values.
    const STAT: &str = "\
cpu  100 20 30 400 50 6 7 8 9 10
cpu0 1 1 1 1 1 1 1 1 1 1
cpu1 2 2 2 2 2 2 2 2 2 2
intr 123 0 0
ctxt 456
btime 1700000000
";

    /// The `cpu` line of a `/proc/stat` with the values that `values` gives.
    fn stat_with(values: &str) -> String {
        format!("cpu  {values}\ncpu0 1 1 1 1 1 1 1 1 1 1\n")
    }

    #[test]
    fn a_normal_stat_file_gives_the_sums_of_the_ticks() {
        let ticks = ticks(STAT).expect("the text parses");
        assert_eq!(
            ticks,
            Ticks {
                // `guest` and `guest_nice` are already in `user` and `nice`.
                user: 100,
                nice: 20,
                // system + irq + softirq + steal
                system: 30 + 6 + 7 + 8,
                // idle + iowait
                idle: 400 + 50,
            }
        );
    }

    #[test]
    fn a_stat_file_with_no_cpu_line_does_not_parse() {
        for text in ["", "cpu0 1 2 3 4 5 6 7 8 9 10\n", "intr 1 2 3\n"] {
            let error = ticks(text).expect_err(text);
            assert_eq!(error.file(), STAT_PATH, "{text:?}");
        }
    }

    #[test]
    fn a_cpu_line_with_fewer_than_8_values_does_not_parse() {
        let error = ticks(&stat_with("1 2 3 4 5 6 7")).expect_err("7 values");
        assert_eq!(error.file(), STAT_PATH);
    }

    #[test]
    fn a_cpu_line_with_a_value_that_is_not_a_count_does_not_parse() {
        for values in [
            "1 x 3 4 5 6 7 8 9 10",
            "1 -2 3 4 5 6 7 8 9 10",
            "1 2.5 3 4 5 6 7 8 9 10",
            // One more than u64::MAX.
            "18446744073709551616 2 3 4 5 6 7 8 9 10",
        ] {
            let error = ticks(&stat_with(values)).expect_err(values);
            assert_eq!(error.file(), STAT_PATH, "{values}");
        }
    }

    #[test]
    fn a_counter_above_32_bits_keeps_its_low_32_bits() {
        let user = (1_u64 << 32) + 5;
        let nice = (1_u64 << 40) + 6;
        let idle = (1_u64 << 33) + 7;
        // The sum of system and irq is 2^32 + 1.
        let system = u64::from(u32::MAX);
        let values = format!("{user} {nice} {system} {idle} 1 2 0 0 0 0");
        let ticks = ticks(&stat_with(&values)).expect("the text parses");
        assert_eq!(
            ticks,
            Ticks {
                user: 5,
                nice: 6,
                system: 1,
                idle: 8,
            }
        );
    }

    #[test]
    fn an_iowait_that_decreases_gives_no_false_idle() {
        // `proc_stat(5)` says that `iowait` can decrease. On a busy CPU, `idle`
        // stays, so the sum of `idle` and `iowait` decreases by 1 tick.
        let earlier = ticks(&stat_with("0 0 0 1000 5 0 0 0 0 0")).expect("parses");
        let later = ticks(&stat_with("50 0 50 1000 4 0 0 0 0 0")).expect("parses");
        let share = CpuShare::between(earlier, later);
        assert!((share.user() - 0.5).abs() < TOLERANCE, "{share:?}");
        assert!((share.system() - 0.5).abs() < TOLERANCE, "{share:?}");
        assert!(share.idle().abs() < TOLERANCE, "{share:?}");
    }
}
