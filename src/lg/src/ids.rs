//! Small types for the values that lg passes around.
//!
//! Each type makes a wrong value hard to build: a PID is more than 0, a count
//! of busy threads is 1 or more, and a name has no space or control
//! character.

use std::fmt;
use std::num::{NonZeroU32, NonZeroU64};
use std::str::FromStr;
use std::time::Duration;

/// The longest name of a request, in characters.
pub const MAX_NAME_CHARS: usize = 64;

/// The timeout of a request that gives none.
pub const DEFAULT_TIMEOUT: Duration = Duration::from_secs(300);

/// The number of a user on the machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Uid(u32);

impl Uid {
    /// Makes a user number from its raw value.
    #[must_use]
    pub const fn new(raw: u32) -> Self {
        Self(raw)
    }

    /// Gives the raw value.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl fmt::Display for Uid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The text of a number that is not valid for its type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueError {
    message: String,
}

impl ValueError {
    /// Makes an error from the name of the value and the text that failed.
    fn new(what: &str, text: &str, rule: &str) -> Self {
        Self {
            message: format!("{what} must be {rule}, not {text:?}"),
        }
    }
}

impl fmt::Display for ValueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ValueError {}

/// The number of a process. It is always more than 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Pid(i32);

impl Pid {
    /// Makes a process number. It gives `None` for 0 and for a negative
    /// number.
    #[must_use]
    pub fn new(raw: i32) -> Option<Self> {
        (raw > 0).then_some(Self(raw))
    }

    /// Gives the raw value.
    #[must_use]
    pub fn get(self) -> i32 {
        self.0
    }
}

impl fmt::Display for Pid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Pid {
    type Err = ValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse::<i32>()
            .ok()
            .and_then(Self::new)
            .ok_or_else(|| ValueError::new("a PID", text, "a whole number from 1 to 2147483647"))
    }
}

/// The start time of a process. Its unit depends on the platform, thus the
/// callers compare two values for equality and do nothing else with them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct StartTime(u64);

impl StartTime {
    /// Makes a start time from the raw value that the platform gives.
    #[must_use]
    pub const fn from_raw(raw: u64) -> Self {
        Self(raw)
    }

    /// Gives the raw value.
    #[must_use]
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// The reason that a name is not valid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    /// The name has no character.
    Empty,
    /// The name has more than [`MAX_NAME_CHARS`] characters.
    TooLong {
        /// The count of characters of the name.
        chars: usize,
    },
    /// The name has a whitespace or a control character.
    BadCharacter {
        /// The first character that is not allowed.
        found: char,
    },
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => f.write_str("a name must not be empty"),
            Self::TooLong { chars } => write!(
                f,
                "a name must have at most {MAX_NAME_CHARS} characters, and this name has {chars}"
            ),
            Self::BadCharacter { found } => write!(
                f,
                "a name must have no space and no control character, and this name has {found:?}"
            ),
        }
    }
}

impl std::error::Error for NameError {}

/// The name of a request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RequestName(String);

impl RequestName {
    /// Gives the name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Makes the name that a request gets when the caller gives a PID and no
    /// name: the decimal text of the PID.
    #[must_use]
    pub fn of_pid(pid: Pid) -> Self {
        Self(pid.get().to_string())
    }
}

impl TryFrom<String> for RequestName {
    type Error = NameError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.is_empty() {
            return Err(NameError::Empty);
        }
        let chars = text.chars().count();
        if chars > MAX_NAME_CHARS {
            return Err(NameError::TooLong { chars });
        }
        if let Some(found) = text.chars().find(|c| c.is_whitespace() || c.is_control()) {
            return Err(NameError::BadCharacter { found });
        }
        Ok(Self(text))
    }
}

impl FromStr for RequestName {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}

impl fmt::Display for RequestName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The count of busy threads that a request asks for. It is 1 or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Cores(NonZeroU32);

impl Cores {
    /// Makes a count. It gives `None` for 0.
    #[must_use]
    pub fn new(raw: u32) -> Option<Self> {
        NonZeroU32::new(raw).map(Self)
    }

    /// Gives the raw value.
    #[must_use]
    pub fn get(self) -> u32 {
        self.0.get()
    }
}

impl fmt::Display for Cores {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl FromStr for Cores {
    type Err = ValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse::<u32>().ok().and_then(Self::new).ok_or_else(|| {
            ValueError::new("the count of cores", text, "a whole number of 1 or more")
        })
    }
}

/// The timeout of a request, in whole seconds. It is 1 or more.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Timeout(NonZeroU64);

impl Timeout {
    /// Makes a timeout from seconds. It gives `None` for 0.
    #[must_use]
    pub fn new(seconds: u64) -> Option<Self> {
        NonZeroU64::new(seconds).map(Self)
    }

    /// Gives the timeout as a duration.
    #[must_use]
    pub fn duration(self) -> Duration {
        Duration::from_secs(self.0.get())
    }
}

impl FromStr for Timeout {
    type Err = ValueError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        text.parse::<u64>().ok().and_then(Self::new).ok_or_else(|| {
            ValueError::new("the timeout", text, "a whole number of seconds, 1 or more")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_uid_keeps_its_value() {
        assert_eq!(Uid::new(501).get(), 501);
        assert_eq!(Uid::new(501).to_string(), "501");
    }

    #[test]
    fn a_pid_refuses_zero_and_a_negative_number() {
        assert_eq!(Pid::new(0), None);
        assert_eq!(Pid::new(-1), None);
        assert_eq!(Pid::new(1).map(Pid::get), Some(1));
    }

    #[test]
    fn a_pid_parses_from_text() {
        assert_eq!("1234".parse::<Pid>().map(Pid::get), Ok(1234));
        assert_eq!("2147483647".parse::<Pid>().map(Pid::get), Ok(i32::MAX));
        for bad in ["0", "-1", "2147483648", "", "x", "1 "] {
            assert!(bad.parse::<Pid>().is_err(), "{bad:?} must fail");
        }
    }

    #[test]
    fn a_pid_error_names_the_text() {
        let error = "x".parse::<Pid>().unwrap_err();
        assert!(error.to_string().contains("\"x\""), "{error}");
    }

    #[test]
    fn a_start_time_keeps_its_raw_value() {
        assert_eq!(StartTime::from_raw(7).raw(), 7);
        assert_eq!(StartTime::from_raw(7), StartTime::from_raw(7));
        assert_ne!(StartTime::from_raw(7), StartTime::from_raw(8));
    }

    #[test]
    fn a_name_accepts_plain_text() {
        let name: RequestName = "bench-1".parse().unwrap();
        assert_eq!(name.as_str(), "bench-1");
        assert_eq!(name.to_string(), "bench-1");
    }

    #[test]
    fn a_name_refuses_an_empty_text() {
        assert_eq!("".parse::<RequestName>(), Err(NameError::Empty));
    }

    #[test]
    fn a_name_refuses_a_space_a_tab_and_a_control_character() {
        assert_eq!(
            "a b".parse::<RequestName>(),
            Err(NameError::BadCharacter { found: ' ' })
        );
        assert_eq!(
            "a\tb".parse::<RequestName>(),
            Err(NameError::BadCharacter { found: '\t' })
        );
        assert_eq!(
            "a\u{7}b".parse::<RequestName>(),
            Err(NameError::BadCharacter { found: '\u{7}' })
        );
        assert_eq!(
            "a\nb".parse::<RequestName>(),
            Err(NameError::BadCharacter { found: '\n' })
        );
    }

    #[test]
    fn a_name_counts_characters_not_bytes() {
        let short: RequestName = "日本語".parse().unwrap();
        assert_eq!(short.as_str().chars().count(), 3);
        let at_the_limit = "é".repeat(MAX_NAME_CHARS);
        assert!(at_the_limit.len() > MAX_NAME_CHARS);
        assert!(at_the_limit.parse::<RequestName>().is_ok());
        let over = "é".repeat(MAX_NAME_CHARS + 1);
        assert_eq!(
            over.parse::<RequestName>(),
            Err(NameError::TooLong {
                chars: MAX_NAME_CHARS + 1
            })
        );
    }

    #[test]
    fn a_name_accepts_an_emoji() {
        assert!("🎉-run".parse::<RequestName>().is_ok());
    }

    #[test]
    fn a_name_error_says_what_is_wrong() {
        assert_eq!(NameError::Empty.to_string(), "a name must not be empty");
        assert!(NameError::TooLong { chars: 65 }.to_string().contains("65"));
        assert!(NameError::BadCharacter { found: ' ' }
            .to_string()
            .contains("' '"));
    }

    #[test]
    fn a_name_can_come_from_a_pid() {
        let pid = Pid::new(4321).unwrap();
        assert_eq!(RequestName::of_pid(pid).as_str(), "4321");
    }

    #[test]
    fn a_name_comes_from_an_owned_string_with_the_same_rules() {
        assert!(RequestName::try_from(String::from("ok")).is_ok());
        assert_eq!(RequestName::try_from(String::new()), Err(NameError::Empty));
    }

    #[test]
    fn cores_refuse_zero_and_keep_their_value() {
        assert_eq!(Cores::new(0), None);
        assert_eq!(Cores::new(14).map(Cores::get), Some(14));
        assert_eq!(Cores::new(14).unwrap().to_string(), "14");
    }

    #[test]
    fn cores_parse_from_text() {
        assert_eq!("3".parse::<Cores>().map(Cores::get), Ok(3));
        for bad in ["0", "-1", "", "x", "1.5"] {
            assert!(bad.parse::<Cores>().is_err(), "{bad:?} must fail");
        }
    }

    #[test]
    fn a_timeout_refuses_zero_and_gives_a_duration() {
        assert_eq!(Timeout::new(0), None);
        assert_eq!(
            Timeout::new(30).map(Timeout::duration),
            Some(Duration::from_secs(30))
        );
    }

    #[test]
    fn a_timeout_parses_from_text() {
        assert_eq!(
            "9".parse::<Timeout>().map(Timeout::duration),
            Ok(Duration::from_secs(9))
        );
        for bad in ["0", "-1", "", "x"] {
            assert!(bad.parse::<Timeout>().is_err(), "{bad:?} must fail");
        }
    }

    #[test]
    fn the_default_timeout_is_300_seconds() {
        assert_eq!(DEFAULT_TIMEOUT, Duration::from_secs(300));
    }
}
