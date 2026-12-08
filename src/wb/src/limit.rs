//! The limit of CPU use, as a count of cores.
//!
//! `-c 1` is one core. `-p 150` is 1.5 cores, because `top` counts 100% for
//! each core. Both flags give the same type, [`Cores`].

use std::fmt;

/// The percent that `top` shows for one core that is busy all of the time.
pub const PERCENT_OF_ONE_CORE: f64 = 100.0;

/// A limit of CPU use, in cores.
///
/// The value is finite and above zero. [`Cores::new`] and
/// [`Cores::from_percent`] refuse each other value.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Cores(f64);

/// Why a value is not a limit.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LimitError {
    /// The text is not a number.
    #[error("`{0}` is not a number")]
    NotANumber(String),
    /// The value is NaN or infinite.
    #[error("the value must be a finite number")]
    NotFinite,
    /// The value is zero or negative.
    #[error("the value must be above zero")]
    NotAboveZero,
}

impl Cores {
    /// Makes a limit of `cores` cores.
    ///
    /// # Errors
    ///
    /// Returns [`LimitError::NotFinite`] for NaN and for an infinite value, and
    /// [`LimitError::NotAboveZero`] for zero and for a negative value.
    pub fn new(cores: f64) -> Result<Self, LimitError> {
        if !cores.is_finite() {
            return Err(LimitError::NotFinite);
        }
        if cores <= 0.0 {
            return Err(LimitError::NotAboveZero);
        }
        Ok(Self(cores))
    }

    /// Makes a limit of `percent` percent, as `top` counts it.
    ///
    /// # Errors
    ///
    /// Returns the errors of [`Cores::new`]. A percent so small that the count
    /// of cores is zero is [`LimitError::NotAboveZero`].
    pub fn from_percent(percent: f64) -> Result<Self, LimitError> {
        if !percent.is_finite() {
            return Err(LimitError::NotFinite);
        }
        Self::new(percent / PERCENT_OF_ONE_CORE)
    }

    /// Gives the limit as a count of cores.
    #[must_use]
    pub fn get(self) -> f64 {
        self.0
    }

    /// Gives the limit in percent, as `top` counts it.
    #[must_use]
    pub fn percent(self) -> f64 {
        self.0 * PERCENT_OF_ONE_CORE
    }
}

/// Shows the limit in cores and in percent, for example `1.50 cores (150%)`.
///
/// A limit too small for those decimals gets more decimals, so that it never
/// reads as zero: `-p 0.4` shows `0.004 cores (0.4%)`.
impl fmt::Display for Cores {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{} cores ({}%)",
            above_zero(self.0, CORE_DECIMALS),
            above_zero(self.percent(), PERCENT_DECIMALS)
        )
    }
}

/// The decimals of the count of cores in the display of a limit.
const CORE_DECIMALS: usize = 2;

/// The decimals of the percent in the display of a limit.
const PERCENT_DECIMALS: usize = 0;

/// The decimals that show the first digit of the smallest double above zero,
/// which is about 4.9e-324.
const MOST_DECIMALS: usize = 324;

/// Formats `value`, a number above zero, with `decimals` decimals, or with
/// more decimals when `decimals` decimals show only zeros.
fn above_zero(value: f64, decimals: usize) -> String {
    let mut decimals = decimals;
    loop {
        let text = format!("{value:.decimals$}");
        if decimals >= MOST_DECIMALS || text.bytes().any(|byte| matches!(byte, b'1'..=b'9')) {
            return text;
        }
        decimals += 1;
    }
}

/// Reads the value of `-c`: a count of cores.
///
/// # Errors
///
/// Returns [`LimitError::NotANumber`] when `text` is not a number, and the
/// errors of [`Cores::new`] for a number that is not a limit.
pub fn parse_cores(text: &str) -> Result<Cores, LimitError> {
    Cores::new(parse_number(text)?)
}

/// Reads the value of `-p`: a percent, as `top` counts it.
///
/// # Errors
///
/// Returns [`LimitError::NotANumber`] when `text` is not a number, and the
/// errors of [`Cores::from_percent`] for a number that is not a limit.
pub fn parse_percent(text: &str) -> Result<Cores, LimitError> {
    Cores::from_percent(parse_number(text)?)
}

/// Reads `text` as a number. NaN and infinity are numbers here, and the
/// constructors of [`Cores`] refuse them.
fn parse_number(text: &str) -> Result<f64, LimitError> {
    text.parse()
        .map_err(|_| LimitError::NotANumber(text.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::{parse_cores, parse_percent, Cores, LimitError};

    #[test]
    fn one_core_is_one_core() {
        assert_eq!(parse_cores("1").map(Cores::get), Ok(1.0));
        assert_eq!(parse_cores("0.5").map(Cores::get), Ok(0.5));
    }

    #[test]
    fn one_hundred_fifty_percent_is_one_and_a_half_cores() {
        assert_eq!(parse_percent("150").map(Cores::get), Ok(1.5));
        assert_eq!(parse_percent("50").map(Cores::get), Ok(0.5));
    }

    #[test]
    fn zero_is_refused() {
        assert_eq!(parse_cores("0"), Err(LimitError::NotAboveZero));
        assert_eq!(parse_cores("-0"), Err(LimitError::NotAboveZero));
        assert_eq!(parse_percent("0"), Err(LimitError::NotAboveZero));
    }

    #[test]
    fn a_negative_value_is_refused() {
        assert_eq!(parse_cores("-1"), Err(LimitError::NotAboveZero));
        assert_eq!(parse_percent("-150"), Err(LimitError::NotAboveZero));
    }

    #[test]
    fn nan_and_infinity_are_refused() {
        for text in ["nan", "NaN", "inf", "-inf", "infinity"] {
            assert_eq!(parse_cores(text), Err(LimitError::NotFinite), "{text}");
            assert_eq!(parse_percent(text), Err(LimitError::NotFinite), "{text}");
        }
    }

    #[test]
    fn text_that_is_not_a_number_is_refused() {
        assert_eq!(
            parse_cores("one"),
            Err(LimitError::NotANumber("one".to_owned()))
        );
        assert_eq!(
            parse_percent("150%"),
            Err(LimitError::NotANumber("150%".to_owned()))
        );
        assert_eq!(parse_cores(""), Err(LimitError::NotANumber(String::new())));
    }

    #[test]
    fn a_percent_too_small_for_one_cores_value_is_refused() {
        // The smallest subnormal double, divided by 100, rounds to zero.
        assert_eq!(
            Cores::from_percent(f64::from_bits(1)),
            Err(LimitError::NotAboveZero)
        );
    }

    #[test]
    fn the_display_gives_cores_and_percent() {
        let limit = parse_percent("150").expect("150% is a limit");
        assert_eq!(limit.to_string(), "1.50 cores (150%)");
    }

    #[test]
    fn a_small_limit_does_not_read_as_zero() {
        let limit = parse_percent("0.4").expect("0.4% is a limit");
        assert_eq!(limit.to_string(), "0.004 cores (0.4%)");
        let limit = parse_cores("0.0001").expect("a ten-thousandth of a core is a limit");
        assert_eq!(limit.to_string(), "0.0001 cores (0.01%)");

        let smallest = Cores::new(f64::from_bits(1))
            .expect("the smallest double above zero is a limit")
            .to_string();
        for number in smallest.split(" cores (") {
            assert!(
                number.bytes().any(|byte| matches!(byte, b'1'..=b'9')),
                "{number:?} of {smallest:?} reads as zero"
            );
        }
    }
}
