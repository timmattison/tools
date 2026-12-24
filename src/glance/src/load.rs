//! The load average of a host, compared with the number of its cores.
//!
//! The load alone does not tell if a host is busy: 8 is too much work for 4
//! cores, and little work for 64. So a [`Load`] always holds the two values of
//! one host, and [`Load::level`] compares them.

use std::fmt;
use std::num::NonZeroU32;

/// 100%: a load that is equal to the number of cores.
const ALL_CORES_PERCENT: u32 = 100;
/// The part of the cores, on each side of their number, in which the load is near
/// that number, as a percentage.
const BAND_PERCENT: u32 = 5;
/// The text of a load has two decimals, so it is a whole number of hundredths.
const HUNDREDTHS: f64 = 100.0;

/// The 1-minute load average of a host, and the number of its logical CPUs that
/// are online.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Load {
    average: f64,
    cores: NonZeroU32,
}

/// The load of a host, with the two decimals that its text shows, against the number
/// of its cores.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadLevel {
    /// The load is below 95% of the cores.
    Below,
    /// The load is from 95% to 105% of the cores. The two limits are in this level.
    Near,
    /// The load is above 105% of the cores.
    Above,
}

impl Load {
    /// Pairs the 1-minute load average with the number of cores of the same host.
    ///
    /// The result is `None` if `average` is not a load average
    /// ([`Load::is_average`]).
    #[must_use]
    pub fn new(average: f64, cores: NonZeroU32) -> Option<Load> {
        Load::is_average(average).then_some(Load { average, cores })
    }

    /// Tells if `value` is a load average, that is a finite value with no minus
    /// sign.
    #[must_use]
    pub fn is_average(value: f64) -> bool {
        value.is_finite() && value.is_sign_positive()
    }

    /// The 1-minute load average.
    #[must_use]
    pub fn average(self) -> f64 {
        self.average
    }

    /// The number of cores of the host.
    #[must_use]
    pub fn cores(self) -> NonZeroU32 {
        self.cores
    }

    /// Compares the load, with the two decimals that its text shows, with the number
    /// of cores. Thus the color of the text agrees with the number in it.
    #[must_use]
    pub fn level(self) -> LoadLevel {
        // Each value is a whole number of hundredths that an f64 holds, and 1% of the
        // cores is one hundredth for each core. A tie goes to the even number, as in
        // the text.
        let load = (self.average * HUNDREDTHS).round_ties_even();
        let limit = |percent: u32| f64::from(self.cores.get()) * f64::from(percent);
        if load < limit(ALL_CORES_PERCENT - BAND_PERCENT) {
            LoadLevel::Below
        } else if load <= limit(ALL_CORES_PERCENT + BAND_PERCENT) {
            LoadLevel::Near
        } else {
            LoadLevel::Above
        }
    }
}

/// The load with two decimals, as `uptime` gives it.
impl fmt::Display for Load {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:.2}", self.average)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(average: f64, cores: u32) -> Load {
        let cores = NonZeroU32::new(cores).expect("at least one core");
        Load::new(average, cores).expect("a load average")
    }

    #[test]
    fn the_limits_for_20_cores_are_19_and_21_and_both_are_near() {
        for (average, level) in [
            (0.0, LoadLevel::Below),
            (18.99, LoadLevel::Below),
            (19.00, LoadLevel::Near),
            (20.00, LoadLevel::Near),
            (21.00, LoadLevel::Near),
            (21.01, LoadLevel::Above),
            (12345.67, LoadLevel::Above),
        ] {
            assert_eq!(load(average, 20).level(), level, "{average}");
        }
    }

    /// A load of Linux is a decimal text with two digits after the point. 5% of a
    /// core count is a whole number of hundredths, so such a text can be exactly
    /// a limit, and no rounding error can move it to the next level.
    #[test]
    fn a_load_that_is_exactly_a_limit_is_near_for_each_number_of_cores() {
        let parse = |hundredths: u32| -> f64 {
            let text = format!("{}.{:02}", hundredths / 100, hundredths % 100);
            text.parse().expect("a number")
        };
        for cores in 1..=1024 {
            let (lower, upper) = (cores * 95, cores * 105);
            for (hundredths, level) in [
                (lower - 1, LoadLevel::Below),
                (lower, LoadLevel::Near),
                (upper, LoadLevel::Near),
                (upper + 1, LoadLevel::Above),
            ] {
                let average = parse(hundredths);
                assert_eq!(
                    load(average, cores).level(),
                    level,
                    "{average}, {cores} cores"
                );
            }
        }
    }

    /// macOS gives a multiple of 1/2048, which has more decimals than the text. The
    /// second and the third load are on the outer side of a limit that their text shows.
    #[test]
    fn the_level_agrees_with_the_two_decimals_of_the_text() {
        for (parts, text, level) in [
            (38_901.0, "18.99", LoadLevel::Below),
            (38_911.0, "19.00", LoadLevel::Near),
            (43_009.0, "21.00", LoadLevel::Near),
            (43_019.0, "21.01", LoadLevel::Above),
        ] {
            let load = load(parts / 2048.0, 20);
            assert_eq!((load.to_string().as_str(), load.level()), (text, level));
        }
    }

    #[test]
    fn the_same_load_has_the_level_of_the_cores_of_its_own_host() {
        assert_eq!(load(8.0, 4).level(), LoadLevel::Above);
        assert_eq!(load(8.0, 8).level(), LoadLevel::Near);
        assert_eq!(load(8.0, 64).level(), LoadLevel::Below);
    }

    #[test]
    fn a_value_that_is_not_a_load_average_gives_no_load() {
        for value in [-0.01, -0.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(Load::new(value, NonZeroU32::MIN), None, "{value}");
        }
        let idle = load(0.0, 1);
        assert_eq!((idle.average(), idle.cores()), (0.0, NonZeroU32::MIN));
    }

    #[test]
    fn the_text_is_the_load_with_two_decimals() {
        for (average, text) in [
            (0.0, "0.00"),
            (3.42, "3.42"),
            (3.417_968_75, "3.42"),
            (20.0, "20.00"),
            (12345.67, "12345.67"),
        ] {
            assert_eq!(load(average, 8).to_string(), text);
        }
    }
}
