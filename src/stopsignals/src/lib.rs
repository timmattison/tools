//! stopsignals — the signals that stop a tool, and the one rule for reading
//! them.

use std::ffi::c_int;

#[cfg(all(unix, feature = "testing"))]
pub mod testing;

/// The hangup: a closed terminal window, a dropped SSH session, or a killed
/// tmux pane.
const SIGHUP: c_int = 1;

/// The Ctrl-C of a terminal.
const SIGINT: c_int = 2;

/// The polite kill.
const SIGTERM: c_int = 15;

/// The signals that stop a tool, in the order that each function here keeps.
pub const STOP_SIGNALS: [c_int; 3] = [SIGHUP, SIGINT, SIGTERM];

/// The number that a shell adds to the number of a signal to report a process
/// that the signal ended.
const SIGNAL_EXIT_BASE: i32 = 128;

/// Gives the exit status of a run that `signal` stopped: 128 plus the number
/// of the signal. SIGHUP gives 129, SIGINT gives 130, and SIGTERM gives 143.
#[must_use]
pub fn exit_status(signal: c_int) -> i32 {
    SIGNAL_EXIT_BASE + signal
}

/// Lists the members of [`STOP_SIGNALS`], in order, for which `is_ignored` is
/// false.
///
/// The function is pure, so a test can pin the rule without a real signal.
fn signals_not_ignored(is_ignored: impl Fn(c_int) -> bool) -> Vec<c_int> {
    STOP_SIGNALS
        .into_iter()
        .filter(|&signal| !is_ignored(signal))
        .collect()
}

/// Lists the members of [`STOP_SIGNALS`] that a tool reads.
#[must_use]
pub fn signals_to_read() -> Vec<c_int> {
    signals_not_ignored(|_| false)
}

#[cfg(test)]
mod tests {
    use super::{exit_status, signals_not_ignored, SIGHUP, SIGINT, SIGTERM, STOP_SIGNALS};

    // A shell reports a process that a signal ended as 128 plus the number of
    // the signal. The three numbers are written out, so a wrong base shows.
    #[test]
    fn the_exit_status_is_128_plus_the_signal() {
        assert_eq!(exit_status(SIGHUP), 129, "SIGHUP is 128 + 1");
        assert_eq!(exit_status(SIGINT), 130, "SIGINT is 128 + 2");
        assert_eq!(exit_status(SIGTERM), 143, "SIGTERM is 128 + 15");
    }

    // A parent that set a signal to ignore meant it. A tool must not register
    // that signal, because a registration replaces SIG_IGN with a handler.
    #[test]
    fn a_signal_ignored_on_entry_is_not_read() {
        assert_eq!(
            signals_not_ignored(|_| false),
            STOP_SIGNALS.to_vec(),
            "with nothing ignored, every stop signal is read"
        );
        assert_eq!(
            signals_not_ignored(|signal| signal == SIGHUP),
            vec![SIGINT, SIGTERM],
            "an ignored SIGHUP must leave the list and keep the order of the rest"
        );
        assert!(
            signals_not_ignored(|_| true).is_empty(),
            "with every signal ignored, nothing is read"
        );
    }
}
