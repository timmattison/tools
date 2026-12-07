//! The one CPU budget of the group.
//!
//! `wb` does not give each of N processes 1/N of the limit, because an idle
//! process then wastes its share while the busy ones wait. The group has one
//! budget of CPU time:
//!
//! - The budget fills at the rate of the limit. It holds at most [`BURST`] of
//!   the limit, so that a long idle time does not let a long burst through.
//! - Each scan subtracts the CPU time that the group used since the last scan.
//! - Below zero, the group must stop. At zero or above, the group can run.
//!
//! The group thus gets the limit on average, and its members share it. With
//! 14 busy members and a limit of 1 core, the group runs about 10 ms and
//! stops about 130 ms.
//!
//! The budget makes no system call. Its caller gives it the wall time and the
//! CPU time of each scan.

use std::time::Duration;

use crate::limit::Cores;

/// The most wall time of the limit that the budget holds.
pub const BURST: Duration = Duration::from_millis(100);

/// What the group must do after a scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// The budget is at zero or above: the group can run.
    Run,
    /// The budget is below zero: the group must stop.
    Stop,
}

/// The CPU budget of the group.
///
/// The budget counts in nanoseconds of CPU time, in an `f64`. An `f64` holds
/// each whole number of nanoseconds up to about 104 days exactly, thus a sum
/// of whole durations has no rounding error.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    /// The rate at which the budget fills: the limit, in nanoseconds of CPU
    /// time for each nanosecond of wall time.
    rate: f64,
    /// The most CPU time that the budget holds: [`BURST`] of the limit.
    cap: f64,
    /// The CPU time that the group can still use. Below zero, it is a debt.
    balance: f64,
}

impl Budget {
    /// Makes a full budget for the limit `limit`.
    #[must_use]
    pub fn new(limit: Cores) -> Self {
        let rate = limit.get();
        let cap = rate * nanos(BURST);
        Self {
            rate,
            cap,
            balance: cap,
        }
    }

    /// Adds `elapsed` of wall time at the rate of the limit, then subtracts
    /// `used`, the CPU time that the group used in that time.
    ///
    /// The fill stops at the cap before the subtraction. Thus the CPU time of
    /// one interval can use the fill of the same interval, and an idle group
    /// keeps a full budget.
    pub fn update(&mut self, elapsed: Duration, used: Duration) -> Verdict {
        let filled = self.balance + self.rate * nanos(elapsed);
        self.balance = filled.min(self.cap) - nanos(used);
        if self.balance < 0.0 {
            Verdict::Stop
        } else {
            Verdict::Run
        }
    }

    /// Makes the budget full again, and forgets each debt.
    ///
    /// `wb` calls it when it continues after a stop: its own stop at Ctrl-Z, a
    /// `SIGSTOP` from outside, or a stop by a debugger. The group ran with no
    /// limit while `wb` was stopped, and that CPU time is not a debt.
    pub fn refill(&mut self) {
        self.balance = self.cap;
    }

    /// Gives the CPU time that the group can still use, or zero when the
    /// budget is below zero.
    #[must_use]
    pub fn balance(&self) -> Duration {
        duration(self.balance)
    }

    /// Gives the debt of the group: how much CPU time the budget is below
    /// zero, or zero when the budget is not below zero.
    #[must_use]
    pub fn debt(&self) -> Duration {
        duration(-self.balance)
    }
}

/// The count of nanoseconds in one second.
const NANOS_PER_SECOND: f64 = 1e9;

/// Gives `duration` in nanoseconds.
fn nanos(duration: Duration) -> f64 {
    // A count of seconds up to 2^53 converts exactly. That count is about
    // 285 million years.
    let seconds = duration.as_secs() as f64;
    seconds * NANOS_PER_SECOND + f64::from(duration.subsec_nanos())
}

/// Gives `nanos` nanoseconds as a duration. A value below zero, or NaN, gives
/// zero. A value too large for a duration gives the longest duration.
fn duration(nanos: f64) -> Duration {
    if nanos.is_nan() || nanos <= 0.0 {
        return Duration::ZERO;
    }
    Duration::try_from_secs_f64(nanos / NANOS_PER_SECOND).unwrap_or(Duration::MAX)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::{Budget, Verdict, BURST};
    use crate::limit::Cores;

    /// The time between two scans in these tests.
    const SCAN: Duration = Duration::from_millis(10);

    /// The most difference between two durations that these tests accept.
    /// The budget counts in floating point.
    const NEAR: Duration = Duration::from_nanos(10);

    /// Makes a budget for a limit of `cores` cores.
    fn budget(cores: f64) -> Budget {
        Budget::new(Cores::new(cores).expect("a limit"))
    }

    /// Asserts that `actual` and `expected` differ by at most [`NEAR`].
    fn assert_near(actual: Duration, expected: Duration) {
        let difference = actual.abs_diff(expected);
        assert!(difference <= NEAR, "{actual:?} is not {expected:?}");
    }

    #[test]
    fn a_new_budget_holds_100_ms_of_the_limit() {
        assert_near(budget(1.0).balance(), BURST);
        assert_near(budget(1.5).balance(), Duration::from_millis(150));
        assert_near(budget(0.5).balance(), Duration::from_millis(50));
    }

    #[test]
    fn each_update_subtracts_the_cpu_that_the_group_used() {
        let mut budget = budget(1.0);
        assert_eq!(budget.update(SCAN, Duration::from_millis(30)), Verdict::Run);
        // The fill of 10 ms stops at the cap of 100 ms, then 30 ms goes.
        assert_near(budget.balance(), Duration::from_millis(70));
    }

    #[test]
    fn the_budget_fills_at_the_rate_of_the_limit() {
        let mut budget = budget(0.5);
        budget.update(Duration::ZERO, Duration::from_millis(250));
        assert_near(budget.debt(), Duration::from_millis(200));
        // 200 ms at half of one core fills 100 ms.
        budget.update(Duration::from_millis(200), Duration::ZERO);
        assert_near(budget.debt(), Duration::from_millis(100));
        budget.update(Duration::from_millis(200), Duration::ZERO);
        assert_near(budget.debt(), Duration::ZERO);
        assert_near(budget.balance(), Duration::ZERO);
    }

    #[test]
    fn a_long_idle_time_does_not_let_a_long_burst_through() {
        let mut budget = budget(1.0);
        budget.update(Duration::from_secs(3_600), Duration::ZERO);
        assert_near(budget.balance(), BURST);
        assert_eq!(
            budget.update(Duration::ZERO, Duration::from_millis(101)),
            Verdict::Stop
        );
    }

    #[test]
    fn below_zero_is_stop_and_zero_is_run() {
        let mut budget = budget(1.0);
        assert_eq!(budget.update(Duration::ZERO, BURST), Verdict::Run);
        assert_near(budget.balance(), Duration::ZERO);
        assert_eq!(
            budget.update(Duration::ZERO, Duration::from_micros(1)),
            Verdict::Stop
        );
        assert_near(budget.debt(), Duration::from_micros(1));
        assert_eq!(
            budget.update(Duration::from_micros(1), Duration::ZERO),
            Verdict::Run
        );
    }

    /// The example of the issue: with 14 busy members and a limit of 1 core,
    /// the group runs about 10 ms and stops about 130 ms.
    #[test]
    fn fourteen_busy_members_run_one_scan_in_fourteen() {
        const MEMBERS: u32 = 14;
        let mut budget = budget(1.0);
        let mut verdict = Verdict::Run;
        let mut verdicts = Vec::new();
        for _ in 0..(14 * 20) {
            let used = match verdict {
                Verdict::Run => SCAN * MEMBERS,
                Verdict::Stop => Duration::ZERO,
            };
            verdict = budget.update(SCAN, used);
            verdicts.push(verdict);
        }
        // The first cycles spend the full budget. Count over the last ones.
        let steady = verdicts
            .get(verdicts.len() - 14 * 10..)
            .expect("enough scans");
        let runs = steady
            .iter()
            .filter(|&&verdict| verdict == Verdict::Run)
            .count();
        assert_eq!(runs, 10, "one scan in 14 runs: {steady:?}");
    }

    #[test]
    fn a_refill_forgets_the_debt() {
        let mut budget = budget(1.0);
        budget.update(SCAN, Duration::from_secs(30));
        assert!(budget.debt() > Duration::from_secs(29));
        budget.refill();
        assert_near(budget.balance(), BURST);
        assert_near(budget.debt(), Duration::ZERO);
    }

    #[test]
    fn a_debt_is_never_a_balance() {
        let mut budget = budget(1.0);
        budget.update(Duration::ZERO, Duration::from_millis(400));
        assert_eq!(budget.balance(), Duration::ZERO);
        assert_near(budget.debt(), Duration::from_millis(300));
    }
}
