//! The reads of the macOS kernel.

use std::time::Duration;

/// The ratio that converts Mach ticks to nanoseconds, from
/// `mach_timebase_info`.
///
/// The CPU times of `PROC_PIDTASKINFO` are Mach ticks. On Apple silicon one
/// tick is 125/3 ns. On an Intel Mac one tick is 1 ns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timebase {
    /// The numerator of the ratio.
    numer: u32,
    /// The denominator of the ratio. It is never zero.
    denom: u32,
}

impl Timebase {
    /// Converts `ticks` Mach ticks to a duration. A duration too long for
    /// `u64` nanoseconds gives the longest such duration.
    #[must_use]
    pub fn duration(self, ticks: u64) -> Duration {
        let _ = (ticks, self.numer, self.denom);
        todo!()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::Timebase;

    #[test]
    fn the_ticks_of_apple_silicon_are_125_thirds_of_a_nanosecond() {
        let timebase = Timebase {
            numer: 125,
            denom: 3,
        };
        assert_eq!(timebase.duration(3), Duration::from_nanos(125));
        assert_eq!(timebase.duration(24_000_000), Duration::from_secs(1));
    }

    #[test]
    fn the_conversion_does_not_overflow() {
        let timebase = Timebase {
            numer: 125,
            denom: 3,
        };
        assert_eq!(timebase.duration(u64::MAX), Duration::from_nanos(u64::MAX));
    }
}
