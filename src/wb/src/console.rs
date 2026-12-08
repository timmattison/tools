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

use crate::ledger::Owner;
use crate::limit::{Cores, PERCENT_OF_ONE_CORE};
use crate::limiter::{Released, Window};
use crate::release::SUDO;
use std::io;

/// The percent of the wall time that a process is stopped for all of the time.
const PERCENT_OF_ALL: f64 = 100.0;

/// The character that marks a cut text.
const ELLIPSIS: char = '…';

/// The line that an empty list of stopped processes gives.
const NONE_STOPPED: &str = "wb: no process that wb stopped is still stopped.";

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

/// Cuts `text` to fit a terminal of `columns` columns.
#[must_use]
pub fn fit(text: &str, columns: u16) -> String {
    let budget = columns.saturating_sub(1);
    if budget == 0 {
        return String::new();
    }
    if termbar::str_display_width_as_u16(text) <= budget {
        return text.to_string();
    }
    let mut best = String::new();
    let mut prefix = String::new();
    for character in text.chars() {
        prefix.push(character);
        let mut candidate = prefix.clone();
        candidate.push(ELLIPSIS);
        if termbar::str_display_width_as_u16(&candidate) > budget {
            break;
        }
        best = candidate;
    }
    if best.is_empty() {
        best.push(ELLIPSIS);
    }
    best
}

/// Gives the lines of the exit summary, each one a complete line.
///
/// `released` is what the release of the group did. `still_stopped` is the
/// answer of the process list: each process that `wb` stopped and that is
/// still stopped, or the error of the read.
#[must_use]
pub fn exit_summary(
    name: &str,
    owner: Owner,
    released: &Released,
    still_stopped: &io::Result<Vec<u32>>,
) -> Vec<String> {
    let resumed = released.resumed.len();
    let noun = process_noun(resumed);
    let mut lines = vec![format!("wb: resumed {resumed} {noun} of {name}.")];
    match still_stopped {
        Ok(pids) if pids.is_empty() => lines.push(NONE_STOPPED.to_string()),
        Ok(pids) => lines.extend(pids.iter().map(|pid| {
            let command = match owner {
                Owner::User => format!("kill -CONT {pid}"),
                Owner::Root => format!("{SUDO} kill -CONT {pid}"),
            };
            format!("wb: pid {pid} ({name}) is still stopped. `{command}` resumes it.")
        })),
        Err(error) => lines.push(unreadable_list_line(released, error)),
    }
    lines
}

/// Gives the line for a process list that `wb` could not read.
fn unreadable_list_line(released: &Released, error: &io::Error) -> String {
    let mut pids: Vec<u32> = released
        .resumed
        .iter()
        .chain(released.failures.iter().map(|failure| &failure.key))
        .map(|key| key.pid)
        .collect();
    pids.sort_unstable();
    pids.dedup();
    let mut line = format!(
        "wb: cannot read the process list, thus wb cannot tell if a process that it stopped is \
         still stopped: {error}."
    );
    if !pids.is_empty() {
        let list: Vec<String> = pids.iter().map(u32::to_string).collect();
        let list = list.join(",");
        line.push_str(&format!(
            " `ps -o pid,stat -p {list}` shows the state of each one. A T in the STAT column \
             means stopped."
        ));
    }
    line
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
    use super::{exit_summary, fit, start_line, status_text, NONE_STOPPED};
    use crate::ledger::Owner;
    use crate::limit::Cores;
    use crate::limiter::{Released, ResumeFailure, Window};
    use crate::meter::{ProcessKey, StartTime};
    use std::io;
    use std::time::Duration;

    /// Builds the key of the process `pid`.
    fn key(pid: u32) -> ProcessKey {
        ProcessKey {
            pid,
            started: StartTime::from_unix_micros(1_764_780_000_000_000),
        }
    }

    /// Builds the result of a release that resumed each process of `pids`.
    fn resumed(pids: &[u32]) -> Released {
        Released {
            resumed: pids.iter().map(|pid| key(*pid)).collect(),
            failures: Vec::new(),
        }
    }

    /// The line that a release of three processes gives.
    const THREE_RESUMED: &str = "wb: resumed 3 processes of node.";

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

    #[test]
    fn fit_keeps_a_text_that_fits_and_leaves_the_last_column_empty() {
        assert_eq!(fit("abc", 4), "abc");
        assert_eq!(fit("abcd", 4), "ab…");
    }

    #[test]
    fn fit_gives_an_empty_text_for_zero_or_one_column() {
        assert_eq!(fit("abc", 0), "");
        assert_eq!(fit("abc", 1), "");
    }

    #[test]
    fn fit_measures_the_final_string_of_wide_characters() {
        assert_eq!(fit("日本語テスト", 8), "日本語…");
        assert_eq!(fit("🎉🎊🎁", 5), "🎉…");
        assert_eq!(fit("café au lait", 8), "café a…");
        let text = "café 日本語 🎉 node: 3 processes, 0.98 cores";
        for columns in 0..=40_u16 {
            let width = termbar::str_display_width_as_u16(&fit(text, columns));
            assert!(
                width <= columns.saturating_sub(1),
                "width {width} at {columns} columns"
            );
        }
    }

    #[test]
    fn an_empty_list_of_stopped_processes_gives_the_no_process_line() {
        let lines = exit_summary("node", Owner::User, &resumed(&[1, 2, 3]), &Ok(vec![]));
        assert_eq!(lines, [THREE_RESUMED, NONE_STOPPED]);
    }

    #[test]
    fn the_resumed_line_counts_the_processes_and_reads_singular_for_one() {
        let one = exit_summary("node", Owner::User, &resumed(&[1]), &Ok(vec![]));
        assert_eq!(one[0], "wb: resumed 1 process of node.");
        let none = exit_summary("node", Owner::User, &Released::default(), &Ok(vec![]));
        assert_eq!(none, ["wb: resumed 0 processes of node.", NONE_STOPPED]);
    }

    #[test]
    fn each_process_that_is_still_stopped_gets_a_line_with_its_command() {
        let lines = exit_summary(
            "node",
            Owner::User,
            &resumed(&[1, 2, 3]),
            &Ok(vec![401, 402]),
        );
        assert_eq!(
            lines,
            [
                THREE_RESUMED,
                "wb: pid 401 (node) is still stopped. `kill -CONT 401` resumes it.",
                "wb: pid 402 (node) is still stopped. `kill -CONT 402` resumes it.",
            ]
        );
    }

    #[test]
    fn a_root_run_names_sudo_in_the_command() {
        let lines = exit_summary("node", Owner::Root, &resumed(&[1, 2, 3]), &Ok(vec![401]));
        assert_eq!(
            lines[1],
            "wb: pid 401 (node) is still stopped. `sudo kill -CONT 401` resumes it."
        );
    }

    #[test]
    fn an_unreadable_process_list_names_the_pids_to_check_with_ps() {
        let released = Released {
            resumed: vec![key(400)],
            failures: vec![ResumeFailure {
                key: key(401),
                error: io::Error::other("refused"),
            }],
        };
        let lines = exit_summary(
            "node",
            Owner::User,
            &released,
            &Err(io::Error::other("no list")),
        );
        assert_eq!(
            lines,
            [
                "wb: resumed 1 process of node.",
                "wb: cannot read the process list, thus wb cannot tell if a process that it \
                 stopped is still stopped: no list. `ps -o pid,stat -p 400,401` shows the state \
                 of each one. A T in the STAT column means stopped.",
            ]
        );
    }

    #[test]
    fn an_unreadable_process_list_with_no_pid_gives_no_ps_sentence() {
        let lines = exit_summary(
            "node",
            Owner::User,
            &Released::default(),
            &Err(io::Error::other("no list")),
        );
        assert_eq!(
            lines[1],
            "wb: cannot read the process list, thus wb cannot tell if a process that it \
             stopped is still stopped: no list."
        );
    }
}
