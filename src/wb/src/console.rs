//! The lines that a limit run of `wb` writes on standard error.
//!
//! This module holds the start line, the status line, the exit summary, and
//! the [`Console`] that writes them. The status line shows the last window of
//! the limit. A terminal gets the status line again in place each second. A
//! pipe gets no status line. Each function gives plain text, thus a test can
//! read it with no terminal.
//!
//! ```text
//! wb: holds node to 1.00 cores (100%). Press Ctrl-C to stop wb and resume each process that it stopped.
//! node: 3 processes, 0.98 cores (98%), limit 1.00 cores (100%), stopped 86% of the time, 1 skipped
//! wb: resumed 3 processes of node.
//! wb: no process that wb stopped is still stopped.
//! ```

use crate::limit::Cores;

/// The end of the start line: how to stop `wb`.
const STOP_HINT: &str = "Press Ctrl-C to stop wb and resume each process that it stopped.";

/// Gives the start line of a limit run of the processes named `name`.
#[must_use]
pub fn start_line(name: &str, limit: Cores) -> String {
    format!("wb: holds {name} to {limit}. {STOP_HINT}")
}

#[cfg(test)]
mod tests {
    use super::start_line;
    use crate::limit::Cores;

    #[test]
    fn the_start_line_names_the_name_the_limit_and_how_to_stop_wb() {
        let limit = Cores::new(1.5).expect("1.5 is a valid limit");
        assert_eq!(
            start_line("node", limit),
            "wb: holds node to 1.50 cores (150%). Press Ctrl-C to stop wb and resume each \
             process that it stopped."
        );
    }
}
