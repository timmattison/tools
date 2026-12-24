//! The parse of the five files of `/proc` that the reader of Linux reads.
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
//! | load | the first value of `/proc/loadavg` |
//! | cores | the number of the `cpu<N>` lines of `/proc/stat` |
//! | pressure level | `avg10` of the `some` and `full` lines of `/proc/pressure/memory` |
//! | host name | `/proc/sys/kernel/hostname` |

use std::fmt;
use std::num::NonZeroU32;

use crate::cpu::Ticks;
use crate::host::HostName;
use crate::load::Load;
use crate::pressure::{RAW_CRITICAL, RAW_NORMAL, RAW_WARN};
use crate::sample::Reading;

/// The file that holds the CPU tick counters, with one line for each logical CPU
/// that is online.
pub const STAT_PATH: &str = "/proc/stat";

/// The file that holds the size of the memory and the memory that is available.
pub const MEMINFO_PATH: &str = "/proc/meminfo";

/// The file that holds the load averages of the last 1, 5, and 15 minutes.
pub const LOADAVG_PATH: &str = "/proc/loadavg";

/// The file that holds the pressure stall information of the memory. A
/// kernel with no pressure stall information gives no such file. A kernel that
/// starts with it off can keep the file, and refuse its read.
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

/// The first word of the line of `/proc/stat` that holds the sum of all CPUs.
const CPU_LABEL: &str = "cpu";

/// The number of values of the `cpu` line that the parse needs: `user`,
/// `nice`, `system`, `idle`, `iowait`, `irq`, `softirq`, and `steal`. The
/// parse ignores `guest` and `guest_nice`, which are already in `user` and
/// `nice`.
const CPU_VALUES: usize = 8;

/// The first line of `text` whose first word is `label`.
fn line_with_label<'a>(text: &'a str, label: &str) -> Option<&'a str> {
    text.lines()
        .find(|line| line.split_ascii_whitespace().next() == Some(label))
}

/// The low 32 bits of a counter.
///
/// `/proc/stat` gives 64 bits, and [`Ticks`] holds 32. The low bits wrap like
/// the counters of macOS, and `CpuShare::between` takes a wrap. A saturated
/// value stops the CPU chart after about 31 days on a host with 16 CPUs.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the truncation is the purpose: Ticks holds the low 32 bits of each counter"
)]
fn low_32_bits(counter: u64) -> u32 {
    counter as u32
}

/// The CPU tick counters of the `cpu` line of `/proc/stat`.
///
/// Each counter keeps its low 32 bits. A sum of counters wraps.
///
/// # Errors
///
/// Gives a [`ParseError`] if the text has no `cpu` line, or if that line has
/// fewer than 8 values or a value that is not a count.
pub fn ticks(stat: &str) -> Result<Ticks, ParseError> {
    let error = |reason: String| ParseError {
        file: STAT_PATH,
        reason,
    };
    let line = line_with_label(stat, CPU_LABEL).ok_or_else(|| {
        error(format!(
            "the file has no line that starts with \"{CPU_LABEL} \""
        ))
    })?;
    let mut words = line.split_ascii_whitespace().skip(1);
    let mut values = [0_u64; CPU_VALUES];
    for (index, value) in values.iter_mut().enumerate() {
        let word = words.next().ok_or_else(|| {
            error(format!(
                "the {CPU_LABEL} line has {index} values, and glance needs {CPU_VALUES}"
            ))
        })?;
        *value = word.parse().map_err(|_| {
            error(format!(
                "the {CPU_LABEL} line holds \"{word}\", which is not a count of ticks"
            ))
        })?;
    }
    let [user, nice, system, idle, iowait, irq, softirq, steal] = values;
    Ok(Ticks {
        user: low_32_bits(user),
        nice: low_32_bits(nice),
        system: low_32_bits(
            system
                .wrapping_add(irq)
                .wrapping_add(softirq)
                .wrapping_add(steal),
        ),
        idle: low_32_bits(idle.wrapping_add(iowait)),
    })
}

/// The name of the line of `/proc/meminfo` that holds the size of the memory.
const TOTAL_KEY: &str = "MemTotal";

/// The name of the line of `/proc/meminfo` that holds the memory that new
/// work can get without a swap. Linux 3.14 and later give it.
const AVAILABLE_KEY: &str = "MemAvailable";

/// The largest percentage.
const PERCENT_MAX: u8 = 100;

/// The value of the line `key:` of `/proc/meminfo`, in kB.
fn meminfo_value(meminfo: &str, key: &str) -> Result<u64, ParseError> {
    let error = |reason: String| ParseError {
        file: MEMINFO_PATH,
        reason,
    };
    let rest = meminfo
        .lines()
        .find_map(|line| {
            line.split_once(':')
                .and_then(|(name, rest)| (name == key).then_some(rest))
        })
        .ok_or_else(|| error(format!("the file has no line {key}")))?;
    let word = rest.split_ascii_whitespace().next().unwrap_or_default();
    word.parse().map_err(|_| {
        error(format!(
            "the line {key} holds \"{word}\", which is not a size"
        ))
    })
}

/// The percentage of the memory that is available, from `/proc/meminfo`.
///
/// The percentage is `MemAvailable` / `MemTotal`, rounded to the nearest
/// whole percentage. More available memory than total memory gives 100.
///
/// # Errors
///
/// Gives a [`ParseError`] if the text has no `MemTotal` or no `MemAvailable`
/// line, if a value is not a count, or if `MemTotal` is 0.
pub fn free_percent(meminfo: &str) -> Result<i32, ParseError> {
    let total = meminfo_value(meminfo, TOTAL_KEY)?;
    let available = meminfo_value(meminfo, AVAILABLE_KEY)?;
    if total == 0 {
        return Err(ParseError {
            file: MEMINFO_PATH,
            reason: format!("the line {TOTAL_KEY} holds 0"),
        });
    }
    // In 128 bits, the product of a 64-bit size and 100 cannot overflow.
    let total = u128::from(total);
    let available = u128::from(available).min(total);
    let percent = (available * u128::from(PERCENT_MAX) + total / 2) / total;
    // `available` is at most `total`, thus the percentage is at most 100.
    Ok(i32::from(u8::try_from(percent).unwrap_or(PERCENT_MAX)))
}

/// The raw level when the kernel gives no pressure value: it has no
/// [`PRESSURE_PATH`], or it refuses the read of that file.
///
/// `Level::from_raw` reads it as unknown, which shows gray and never reads as
/// normal. The levels that the kernel gives stay 1, 2, and 4, as on macOS.
pub const RAW_UNKNOWN: i32 = 0;

/// The `avg10` of the `some` line from which the level is warn: the
/// percentage of the last 10 seconds in which at least one task waited for
/// memory.
///
/// This value is a first choice, not a measurement.
const WARN_SOME_AVG10: f64 = 10.0;

/// The `avg10` of the `full` line from which the level is critical: the
/// percentage of the last 10 seconds in which all tasks that were not idle
/// waited for memory.
///
/// This value is a first choice, not a measurement.
const CRITICAL_FULL_AVG10: f64 = 10.0;

/// The first word of the line of the stalls of at least one task.
const SOME_LABEL: &str = "some";

/// The first word of the line of the stalls of all tasks that are not idle.
const FULL_LABEL: &str = "full";

/// The start of the word that holds the average of the last 10 seconds.
const AVG10_PREFIX: &str = "avg10=";

/// The largest `avg10`, a percentage.
const AVG10_MAX: f64 = 100.0;

/// The `avg10` value of the line `label` of a pressure file.
fn avg10(pressure: &str, label: &str) -> Result<f64, ParseError> {
    let error = |reason: String| ParseError {
        file: PRESSURE_PATH,
        reason,
    };
    let line = line_with_label(pressure, label).ok_or_else(|| {
        error(format!(
            "the file has no line that starts with \"{label} \""
        ))
    })?;
    let word = line
        .split_ascii_whitespace()
        .find_map(|word| word.strip_prefix(AVG10_PREFIX))
        .ok_or_else(|| error(format!("the {label} line has no {AVG10_PREFIX}")))?;
    word.parse::<f64>()
        .ok()
        .filter(|value| (0.0..=AVG10_MAX).contains(value))
        .ok_or_else(|| {
            error(format!(
                "the {label} line holds {AVG10_PREFIX}{word}, which is not a percentage"
            ))
        })
}

/// The raw pressure level of `/proc/pressure/memory`.
///
/// The level is critical if `avg10` of the `full` line is 10 or more. Else it
/// is warn if `avg10` of the `some` line is 10 or more. Else it is normal. The
/// raw levels are the levels of macOS: 1, 2, and 4.
///
/// `None` is a kernel that gives no pressure value, and gives [`RAW_UNKNOWN`].
///
/// # Errors
///
/// Gives a [`ParseError`] if the text has no `some` or no `full` line, or if
/// the `avg10` value of one of them is absent or is not a percentage.
pub fn pressure_level(pressure: Option<&str>) -> Result<i32, ParseError> {
    let Some(pressure) = pressure else {
        return Ok(RAW_UNKNOWN);
    };
    let some = avg10(pressure, SOME_LABEL)?;
    let full = avg10(pressure, FULL_LABEL)?;
    Ok(if full >= CRITICAL_FULL_AVG10 {
        RAW_CRITICAL
    } else if some >= WARN_SOME_AVG10 {
        RAW_WARN
    } else {
        RAW_NORMAL
    })
}

/// The number of cores: the number of the `cpu<N>` lines of `/proc/stat`. The
/// kernel gives one such line for each logical CPU that is online.
///
/// # Errors
///
/// Gives a [`ParseError`] if the text has no such line.
fn cores(stat: &str) -> Result<NonZeroU32, ParseError> {
    let is_logical_cpu = |line: &&str| {
        line.split_ascii_whitespace()
            .next()
            .and_then(|label| label.strip_prefix(CPU_LABEL))
            .is_some_and(|number| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            })
    };
    let count = stat.lines().filter(is_logical_cpu).count();
    u32::try_from(count)
        .ok()
        .and_then(NonZeroU32::new)
        .ok_or_else(|| ParseError {
            file: STAT_PATH,
            reason: format!("the file has no line of a logical CPU, for example \"{CPU_LABEL}0 \""),
        })
}

/// The 1-minute load average of `/proc/loadavg`, with the number of cores of
/// `/proc/stat`.
///
/// # Errors
///
/// Gives a [`ParseError`] if the first value of `loadavg` is absent or is not a
/// load average, or if `stat` has no line of a logical CPU.
pub fn load(loadavg: &str, stat: &str) -> Result<Load, ParseError> {
    let cores = cores(stat)?;
    let word = loadavg.split_ascii_whitespace().next().unwrap_or_default();
    word.parse()
        .ok()
        .and_then(|average| Load::new(average, cores))
        .ok_or_else(|| ParseError {
            file: LOADAVG_PATH,
            reason: format!("the file starts with \"{word}\", which is not a load average"),
        })
}

/// The short name of this host, from the bytes of `/proc/sys/kernel/hostname`.
///
/// The kernel ends the name with a newline, and the short name does not hold
/// it. An empty file gives `unknown`, as `HostName::from_raw` does.
#[must_use]
pub fn host_name(hostname: &[u8]) -> HostName {
    HostName::from_raw(hostname.trim_ascii_end())
}

/// One reading of the kernel, from the text of the four files of the values.
///
/// `pressure` is `None` when the kernel gives no pressure value.
///
/// # Errors
///
/// Gives the [`ParseError`] of the first file whose text does not parse.
pub fn reading(
    stat: &str,
    meminfo: &str,
    loadavg: &str,
    pressure: Option<&str>,
) -> Result<Reading, ParseError> {
    Ok(Reading {
        ticks: ticks(stat)?,
        pressure_level: pressure_level(pressure)?,
        free_percent: free_percent(meminfo)?,
        load: load(loadavg, stat)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::CpuShare;
    use crate::pressure::Level;
    use crate::sample::Sample;
    use crate::text::{parse_line, sample_json, StreamLine};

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

    /// A `/proc/meminfo` with the size of the memory and the memory that is
    /// available, in kB.
    fn meminfo_with(total: &str, available: &str) -> String {
        format!(
            "MemTotal:       {total} kB\nMemFree:          612364 kB\nMemAvailable:   {available} kB\nBuffers:          1024 kB\n"
        )
    }

    #[test]
    fn a_normal_meminfo_file_gives_the_available_share_as_the_free_percentage() {
        // The test host: 8138256 of 62258444 kB is 13.07% available.
        assert_eq!(free_percent(&meminfo_with("62258444", "8138256")), Ok(13));
        assert_eq!(free_percent(&meminfo_with("1000", "1000")), Ok(100));
        assert_eq!(free_percent(&meminfo_with("1000", "0")), Ok(0));
    }

    #[test]
    fn the_free_percentage_rounds_to_the_nearest_whole_percentage() {
        assert_eq!(free_percent(&meminfo_with("1000", "134")), Ok(13));
        assert_eq!(free_percent(&meminfo_with("1000", "135")), Ok(14));
        assert_eq!(free_percent(&meminfo_with("1000", "996")), Ok(100));
    }

    #[test]
    fn more_available_memory_than_total_memory_is_100_percent_free() {
        assert_eq!(free_percent(&meminfo_with("1000", "2000")), Ok(100));
        let largest = u64::MAX.to_string();
        assert_eq!(free_percent(&meminfo_with(&largest, &largest)), Ok(100));
    }

    #[test]
    fn a_meminfo_file_that_does_not_parse_names_the_file() {
        let texts = [
            String::new(),
            // No MemAvailable line, as before Linux 3.14.
            "MemTotal:       1000 kB\nMemFree:         500 kB\n".to_owned(),
            "MemAvailable:   500 kB\n".to_owned(),
            meminfo_with("0", "0"),
            meminfo_with("x", "500"),
            meminfo_with("1000", "-1"),
            meminfo_with("1000", ""),
        ];
        for text in texts {
            let error = free_percent(&text).expect_err(&text);
            assert_eq!(error.file(), MEMINFO_PATH, "{text:?}");
        }
    }

    /// A `/proc/pressure/memory` with the `avg10` values of its two lines.
    fn pressure_with(some: &str, full: &str) -> String {
        format!(
            "some avg10={some} avg60=1.00 avg300=0.50 total=1734069489\nfull avg10={full} avg60=0.50 avg300=0.25 total=1357306183\n"
        )
    }

    /// The raw level of a pressure file with these `avg10` values.
    fn level_of(some: &str, full: &str) -> Result<i32, ParseError> {
        pressure_level(Some(&pressure_with(some, full)))
    }

    #[test]
    fn a_pressure_file_below_both_thresholds_is_normal() {
        assert_eq!(level_of("0.00", "0.00"), Ok(RAW_NORMAL));
        assert_eq!(level_of("9.99", "9.99"), Ok(RAW_NORMAL));
    }

    #[test]
    fn a_some_value_of_10_or_more_is_warn() {
        assert_eq!(level_of("10.00", "0.00"), Ok(RAW_WARN));
        assert_eq!(level_of("55.10", "9.99"), Ok(RAW_WARN));
    }

    #[test]
    fn a_full_value_of_10_or_more_is_critical() {
        assert_eq!(level_of("10.00", "10.00"), Ok(RAW_CRITICAL));
        assert_eq!(level_of("83.03", "78.62"), Ok(RAW_CRITICAL));
        assert_eq!(level_of("100.00", "100.00"), Ok(RAW_CRITICAL));
    }

    #[test]
    fn the_lines_can_come_in_each_order() {
        let text = "full avg10=12.00 avg60=0 avg300=0 total=0\nsome avg10=20.00 avg60=0 avg300=0 total=0\n";
        assert_eq!(pressure_level(Some(text)), Ok(RAW_CRITICAL));
    }

    #[test]
    fn a_missing_pressure_file_is_an_unknown_level_and_not_a_failure() {
        let raw = pressure_level(None).expect("no file is not a failure");
        assert_eq!(raw, RAW_UNKNOWN);
        assert_eq!(Level::from_raw(raw), Level::Unknown(RAW_UNKNOWN));
        assert_ne!(Level::from_raw(raw), Level::Normal);
    }

    #[test]
    fn a_pressure_file_that_does_not_parse_names_the_file() {
        let texts = [
            String::new(),
            "some avg10=1.00 avg60=0 avg300=0 total=0\n".to_owned(),
            "full avg10=1.00 avg60=0 avg300=0 total=0\n".to_owned(),
            "some avg60=0 avg300=0 total=0\nfull avg10=1.00 avg60=0 avg300=0 total=0\n".to_owned(),
            pressure_with("x", "0.00"),
            pressure_with("0.00", ""),
            pressure_with("-0.01", "0.00"),
            pressure_with("0.00", "100.01"),
            pressure_with("NaN", "0.00"),
            pressure_with("0.00", "inf"),
        ];
        for text in texts {
            let error = pressure_level(Some(&text)).expect_err(&text);
            assert_eq!(error.file(), PRESSURE_PATH, "{text:?}");
        }
    }

    #[test]
    fn the_host_name_file_gives_the_short_name_with_no_newline() {
        assert_eq!(host_name(b"build-box\n").as_str(), "build-box");
        assert_eq!(host_name(b"build-box.example.com\n").as_str(), "build-box");
        assert_eq!(host_name(b"build-box").as_str(), "build-box");
    }

    #[test]
    fn a_multi_byte_host_name_keeps_its_characters() {
        assert_eq!(host_name("café-box\n".as_bytes()).as_str(), "café-box");
        assert_eq!(host_name("日本語.local\n".as_bytes()).as_str(), "日本語");
        assert_eq!(host_name("🎉\n".as_bytes()).as_str(), "🎉");
    }

    #[test]
    fn an_empty_host_name_file_is_unknown() {
        assert_eq!(host_name(b"").as_str(), crate::host::UNKNOWN_HOST);
        assert_eq!(host_name(b"\n").as_str(), crate::host::UNKNOWN_HOST);
    }

    /// The text of `/proc/loadavg` on a host with some load.
    const LOADAVG: &str = "3.42 2.10 1.05 2/1234 56789\n";

    fn expected_load(average: f64, cores: u32) -> Load {
        let cores = NonZeroU32::new(cores).expect("at least one core");
        Load::new(average, cores).expect("a load average")
    }

    #[test]
    fn the_load_is_the_first_value_of_the_loadavg_file_with_the_cores_of_the_stat_file() {
        assert_eq!(load(LOADAVG, STAT), Ok(expected_load(3.42, 2)));
        let idle = load("0.00 0.01 0.05 1/2 3\n", STAT);
        assert_eq!(idle, Ok(expected_load(0.0, 2)));
        let busy = load("12345.67 0.01 0.05 1/2 3\n", STAT);
        assert_eq!(busy, Ok(expected_load(12345.67, 2)));
    }

    /// A CPU that is offline has no line, so the numbers can have a gap. The `cpu`
    /// line and a line with a longer name are not a logical CPU.
    #[test]
    fn the_cores_are_the_lines_of_the_logical_cpus_that_are_online() {
        let stat = "cpu  1 2\ncpu0 1\ncpu2 1\ncpu10 1\ncpu 1\ncpux 1\ncpu3x 1\nintr 1\n";
        assert_eq!(cores(stat).map(NonZeroU32::get), Ok(3));
        let many: String = (0..256).map(|cpu| format!("cpu{cpu} 1 2 3\n")).collect();
        assert_eq!(cores(&many).map(NonZeroU32::get), Ok(256));
    }

    #[test]
    fn a_loadavg_file_with_no_load_does_not_parse() {
        for text in [
            "",
            "\n",
            "x 2.10 1.05",
            "-0.01 2.10 1.05",
            "NaN 2.10 1.05",
            "inf 2.10 1.05",
            "3,42 2.10 1.05",
        ] {
            let error = load(text, STAT).expect_err(text);
            assert_eq!(error.file(), LOADAVG_PATH, "{text:?}");
        }
    }

    #[test]
    fn a_stat_file_with_no_line_of_a_logical_cpu_gives_no_load() {
        for stat in ["", "cpu  100 20 30 400 50 6 7 8 9 10\nintr 123 0 0\n"] {
            let error = load(LOADAVG, stat).expect_err(stat);
            assert_eq!(error.file(), STAT_PATH, "{stat:?}");
        }
    }

    /// The `/proc/stat` of an idle host with one core at the start of an interval.
    const IDLE_EARLIER: &str = "cpu  1000 0 1000 10000 0 0 0 0 0 0\ncpu0 1 1 1 1 1 1 1 1 1 1\n";

    /// The same host 1000 ticks later: 55 user ticks, 7 system ticks (5
    /// system, 1 irq, 1 softirq), and 938 idle ticks (930 idle, 8 iowait).
    const IDLE_LATER: &str = "cpu  1055 0 1005 10930 8 1 1 0 0 0\ncpu0 1 1 1 1 1 1 1 1 1 1\n";

    /// A `/proc/meminfo` with 11% of the memory in use.
    const MEMINFO_11_IN_USE: &str = "MemTotal: 1000 kB\nMemAvailable: 890 kB\n";

    #[test]
    fn the_files_of_an_idle_host_give_its_sample() {
        let pressure = pressure_with("0.50", "0.00");
        let read = |stat, loadavg| {
            reading(stat, MEMINFO_11_IN_USE, loadavg, Some(&pressure)).expect("parses")
        };
        let earlier = read(IDLE_EARLIER, "9.99 1.00 1.00 1/2 3\n");
        let later = read(IDLE_LATER, LOADAVG);
        let sample = Sample::between(&earlier, &later);
        assert!((sample.cpu.user() - 0.055).abs() < TOLERANCE, "{sample:?}");
        assert!(
            (sample.cpu.system() - 0.007).abs() < TOLERANCE,
            "{sample:?}"
        );
        assert!((sample.cpu.idle() - 0.938).abs() < TOLERANCE, "{sample:?}");
        assert_eq!(sample.pressure.percent_in_use(), 11);
        assert_eq!(sample.pressure.level(), Level::Normal);
        assert_eq!(sample.load, Some(expected_load(3.42, 1)));
    }

    #[test]
    fn each_level_of_a_linux_host_reaches_the_mac_as_the_same_level() {
        // The Mac parses each line with `parse_line`, which refuses a level
        // name that does not fit its raw level.
        let host = host_name(b"build-box\n");
        let files = [
            (Some(pressure_with("0.00", "0.00")), Level::Normal),
            (Some(pressure_with("20.00", "0.00")), Level::Warn),
            (Some(pressure_with("20.00", "15.00")), Level::Critical),
            (None, Level::Unknown(RAW_UNKNOWN)),
        ];
        for (pressure, level) in files {
            let read = |stat| {
                reading(stat, MEMINFO_11_IN_USE, LOADAVG, pressure.as_deref()).expect("parses")
            };
            let (earlier, later) = (read(IDLE_EARLIER), read(IDLE_LATER));
            let sample = Sample::between(&earlier, &later);
            assert_eq!(sample.pressure.level(), level, "{pressure:?}");
            let line = sample_json(&host, &sample);
            assert_eq!(
                parse_line(&line),
                Ok(StreamLine::Sample {
                    host: host.clone(),
                    sample
                }),
                "{line}"
            );
        }
    }

    #[test]
    fn a_reading_with_a_file_that_does_not_parse_names_that_file() {
        let pressure = pressure_with("0.00", "0.00");
        let bad_stat = reading("intr 1\n", MEMINFO_11_IN_USE, LOADAVG, Some(&pressure));
        assert_eq!(bad_stat.map_err(|error| error.file()), Err(STAT_PATH));
        let bad_meminfo = reading(
            IDLE_EARLIER,
            "MemTotal: 1000 kB\n",
            LOADAVG,
            Some(&pressure),
        );
        assert_eq!(bad_meminfo.map_err(|error| error.file()), Err(MEMINFO_PATH));
        let bad_loadavg = reading(IDLE_EARLIER, MEMINFO_11_IN_USE, "", Some(&pressure));
        assert_eq!(bad_loadavg.map_err(|error| error.file()), Err(LOADAVG_PATH));
        let bad_pressure = reading(IDLE_EARLIER, MEMINFO_11_IN_USE, LOADAVG, Some(""));
        assert_eq!(
            bad_pressure.map_err(|error| error.file()),
            Err(PRESSURE_PATH)
        );
    }
}
