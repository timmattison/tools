//! The daemon of lg.
//!
//! This slice holds the limit on the life of the daemon. The limit is a
//! safety bound for the tests: a daemon that a test leaves behind ends on its
//! own. The first act of [`run`] sets it, so it holds in every state of the
//! daemon.

use std::num::NonZeroU32;
use std::path::Path;

use crate::exit_code;

/// The variable that gives a hard limit on the life of the daemon, in
/// seconds.
pub const LIFE_LIMIT_ENV: &str = "LG_LIFE_LIMIT";

/// Reads the value of [`LIFE_LIMIT_ENV`].
///
/// A value that is absent, empty, 0, or not a whole number gives `None`,
/// which means no limit.
#[must_use]
pub fn life_limit_from(value: Option<&str>) -> Option<NonZeroU32> {
    value?.trim().parse::<u32>().ok().and_then(NonZeroU32::new)
}

/// Asks the system to send `SIGALRM` to this process after `limit` seconds.
/// The default action of `SIGALRM` ends the process. With `None`, it does
/// nothing.
fn arm_life_limit(limit: Option<NonZeroU32>) {
    if let Some(seconds) = limit {
        // SAFETY: `alarm` takes a number and has no other precondition.
        unsafe {
            libc::alarm(seconds.get());
        }
    }
}

/// Runs the daemon in the directory `dir` and gives its exit code.
///
/// The first act is the life limit from [`LIFE_LIMIT_ENV`].
#[must_use]
pub fn run(_dir: &Path) -> u8 {
    arm_life_limit(life_limit_from(
        std::env::var(LIFE_LIMIT_ENV).ok().as_deref(),
    ));
    exit_code::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_life_limit_reads_a_whole_number_of_seconds() {
        assert_eq!(life_limit_from(Some("60")), NonZeroU32::new(60));
        assert_eq!(life_limit_from(Some(" 5 ")), NonZeroU32::new(5));
    }

    #[test]
    fn the_life_limit_is_none_for_a_value_that_gives_no_limit() {
        for value in [
            None,
            Some(""),
            Some("0"),
            Some("x"),
            Some("-3"),
            Some("1.5"),
        ] {
            assert_eq!(life_limit_from(value), None, "{value:?}");
        }
    }

    /// The alarm is one timer for the whole process, and the tests of one
    /// binary run on parallel threads. Thus one test holds every use of the
    /// timer, and no other test may call `alarm`.
    #[test]
    fn arming_a_limit_sets_the_alarm_and_arming_no_limit_sets_none() {
        arm_life_limit(NonZeroU32::new(1000));
        // SAFETY: `alarm` takes a number and has no other precondition. The
        // call cancels the alarm, so this test binary does not end.
        let left = unsafe { libc::alarm(0) };
        assert!(left > 0 && left <= 1000, "alarm had {left} seconds left");

        arm_life_limit(None);
        // SAFETY: `alarm` takes a number and has no other precondition.
        let left = unsafe { libc::alarm(0) };
        assert_eq!(left, 0, "no limit armed an alarm");
    }
}
