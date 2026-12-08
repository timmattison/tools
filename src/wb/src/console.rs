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

use crate::limit::{Cores, PERCENT_OF_ONE_CORE};
use crate::limiter::Window;

/// The percent of the wall time that a process is stopped for all of the time.
const PERCENT_OF_ALL: f64 = 100.0;

/// The end of the start line: how to stop `wb`.
const STOP_HINT: &str = "Press Ctrl-C to stop wb and resume each process that it stopped.";

/// Gives the start line of a limit run of the processes named `name`.
#[must_use]
pub fn start_line(name: &str, limit: Cores) -> String {
    format!("wb: holds {name} to {limit}. {STOP_HINT}")
}

/// Gives the status line of the last window of the limit.
#[must_use]
pub fn status_text(name: &str, limit: Cores, window: &Window) -> String {
    let wall = window.wall.as_secs_f64();
    let (cores, stopped) = if wall > 0.0 {
        (
            window.used.as_secs_f64() / wall,
            (window.stopped.as_secs_f64() / wall * PERCENT_OF_ALL).clamp(0.0, PERCENT_OF_ALL),
        )
    } else {
        (0.0, 0.0)
    };
    let percent = cores * PERCENT_OF_ONE_CORE;
    let members = window.members;
    let noun = process_noun(members);
    let skipped = window.skipped;
    format!(
        "{name}: {members} {noun}, {cores:.2} cores ({percent:.0}%), limit {limit}, stopped \
         {stopped:.0}% of the time, {skipped} skipped"
    )
}

/// Gives `process` for a count of 1, and `processes` for each other count.
fn process_noun(count: usize) -> &'static str {
    if count == 1 {
        "process"
    } else {
        "processes"
    }
}

#[cfg(test)]
mod tests {
    use super::{start_line, status_text};
    use crate::limit::Cores;
    use crate::limiter::Window;
    use std::time::Duration;

    #[test]
    fn the_start_line_names_the_name_the_limit_and_how_to_stop_wb() {
        let limit = Cores::new(1.5).expect("1.5 is a valid limit");
        assert_eq!(
            start_line("node", limit),
            "wb: holds node to 1.50 cores (150%). Press Ctrl-C to stop wb and resume each \
             process that it stopped."
        );
    }

    #[test]
    fn the_status_text_gives_the_members_the_use_the_limit_the_stopped_part_and_the_skipped_count()
    {
        let window = Window {
            wall: Duration::from_secs(1),
            used: Duration::from_millis(980),
            stopped: Duration::from_millis(860),
            members: 3,
            skipped: 1,
        };
        assert_eq!(
            status_text("node", Cores::new(1.0).expect("valid"), &window),
            "node: 3 processes, 0.98 cores (98%), limit 1.00 cores (100%), stopped 86% of the \
             time, 1 skipped"
        );
    }

    #[test]
    fn one_member_is_singular_and_an_empty_window_reads_as_zero() {
        let limit = Cores::new(1.0).expect("valid");
        let one = Window {
            members: 1,
            ..Window::default()
        };
        assert!(status_text("node", limit, &one).starts_with("node: 1 process, "));
        assert_eq!(
            status_text("node", limit, &Window::default()),
            "node: 0 processes, 0.00 cores (0%), limit 1.00 cores (100%), stopped 0% of the \
             time, 0 skipped"
        );
    }
}
