//! The decisions that `wb` makes before its first scan.
//!
//! Each decision is a function of plain values, thus a test can drive it with
//! no root account and no particular count of cores. `main` reads the real
//! values and calls these functions.

use crate::limit::Cores;

/// The text that `wb` gives on a platform other than macOS.
pub const UNSUPPORTED_PLATFORM: &str = "wb supports only macOS.";

/// The exit code on a platform other than macOS.
pub const EXIT_UNSUPPORTED: u8 = 1;

/// The text that `wb` gives when root runs it.
pub const ROOT_REFUSAL: &str = "wb: wb does not run as root. This version limits only the \
                                processes of the user that runs it.";

/// The exit code when root runs `wb`. It is the code of a usage error.
pub const EXIT_ROOT: u8 = 2;

/// The text that `wb` gives when it needs its state directory and the user has
/// no home directory.
pub const NO_HOME_DIRECTORY: &str = "wb: wb cannot find the home directory of the user, thus it \
                                     cannot find its state directory.";

/// The user ID of root.
const ROOT_UID: u32 = 0;

/// Tells whether `wb` must refuse to run, because root runs it.
///
/// `real_uid` and `effective_uid` are the user IDs of the process of `wb`.
/// `wb` refuses when either one is root, because `sudo` and a set-user-ID
/// file each make one of them root.
#[must_use]
pub fn refuses_root(real_uid: u32, effective_uid: u32) -> bool {
    real_uid == ROOT_UID || effective_uid == ROOT_UID
}

/// Gives the warning for a limit that has no effect, or `None`.
///
/// A limit at or above `cores_of_this_mac` cores has no effect, because the
/// processes cannot use more than all of the cores.
#[must_use]
pub fn limit_warning(limit: Cores, cores_of_this_mac: usize) -> Option<String> {
    let cores = f64::from(u32::try_from(cores_of_this_mac).unwrap_or(u32::MAX));
    (limit.get() >= cores).then(|| {
        format!(
            "wb: warning: the limit of {limit} is at or above the {cores_of_this_mac} cores of \
             this Mac, thus it has no effect."
        )
    })
}

#[cfg(test)]
mod tests {
    use super::{limit_warning, refuses_root};
    use crate::limit::Cores;

    /// The user ID of a normal user on macOS.
    const USER: u32 = 501;

    #[test]
    fn root_is_refused_by_its_real_or_its_effective_user_id() {
        assert!(refuses_root(0, 0));
        assert!(refuses_root(USER, 0), "a set-user-ID root file");
        assert!(
            refuses_root(0, USER),
            "root that changed its effective user"
        );
    }

    #[test]
    fn a_normal_user_is_not_refused() {
        assert!(!refuses_root(USER, USER));
    }

    #[test]
    fn a_limit_at_or_above_the_count_of_cores_gets_a_warning() {
        let at = Cores::new(14.0).expect("a limit");
        let warning = limit_warning(at, 14).expect("14 cores of 14 has no effect");
        assert_eq!(
            warning,
            "wb: warning: the limit of 14.00 cores (1400%) is at or above the 14 cores of this \
             Mac, thus it has no effect."
        );
        let above = Cores::from_percent(2000.0).expect("a limit");
        assert!(limit_warning(above, 14).is_some());
    }

    #[test]
    fn a_limit_below_the_count_of_cores_gets_no_warning() {
        let below = Cores::new(13.5).expect("a limit");
        assert_eq!(limit_warning(below, 14), None);
    }
}
