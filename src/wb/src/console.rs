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
//!
//! The start line names Ctrl-C. A `wb` whose parent set `SIGINT` to ignore, for
//! example a job of a script, gets no signal from Ctrl-C. Its start line names
//! a `kill` command in its place (see [`StopWay`]):
//!
//! ```text
//! wb: holds node to 1.00 cores (100%). Run `kill -QUIT 4242` to stop wb and resume each process that it stopped.
//! ```

use crate::ledger::Owner;
use crate::limit::{Cores, PERCENT_OF_ONE_CORE};
use crate::limiter::{Released, Window};
use crate::release::SUDO;
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;
use std::time::Duration;

/// The time between two status lines on a terminal.
pub const STATUS_PERIOD: Duration = Duration::from_secs(1);

/// The percent of the wall time that a process is stopped for all of the time.
const PERCENT_OF_ALL: f64 = 100.0;

/// The character that marks a cut text.
const ELLIPSIS: char = '…';

/// The line that an empty list of stopped processes gives.
const NONE_STOPPED: &str = "wb: no process that wb stopped is still stopped.";

/// Moves the cursor to the first column.
const RETURN: &str = "\r";

/// Erases the line from the cursor to its end.
const ERASE_TO_END: &str = "\x1b[K";

/// Moves the cursor to the first column and erases the line.
const ERASE_LINE: &str = "\r\x1b[K";

/// The end of the start line: what a stop of `wb` does.
const STOP_EFFECT: &str = "to stop wb and resume each process that it stopped.";

/// How the user stops a limit run. The start line names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopWay {
    /// The Ctrl-C of the terminal. `wb` reads `SIGINT`.
    CtrlC,
    /// A `SIGQUIT` from a `kill` command. The parent of `wb` set `SIGINT` to
    /// ignore, thus Ctrl-C has no effect. `wb` always reads `SIGQUIT`.
    Quit {
        /// The process ID of `wb`.
        pid: u32,
        /// Who runs `wb`. A run of root needs `sudo` in the command.
        owner: Owner,
    },
}

/// Gives the start line of a limit run of the processes named `name`, which
/// the user stops in the way of `stop`.
#[must_use]
pub fn start_line(name: &str, limit: Cores, stop: StopWay) -> String {
    let action = match stop {
        StopWay::CtrlC => "Press Ctrl-C".to_string(),
        StopWay::Quit { pid, owner } => format!("Run `{}`", kill_command("QUIT", pid, owner)),
    };
    format!("wb: holds {name} to {limit}. {action} {STOP_EFFECT}")
}

/// Gives the command that sends `signal` to the process `pid` of a run of
/// `owner`. `signal` is the name with no `SIG`, for example `CONT`.
fn kill_command(signal: &str, pid: u32, owner: Owner) -> String {
    match owner {
        Owner::User => format!("kill -{signal} {pid}"),
        Owner::Root => format!("{SUDO} kill -{signal} {pid}"),
    }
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
            let command = kill_command("CONT", *pid, owner);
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

/// The standard error of a limit run.
///
/// Each clone writes to the same writer. A line that a clone writes with
/// `writeln!` never starts after the text of the status line.
pub struct Console<W: Write> {
    screen: Rc<RefCell<Screen<W>>>,
}

/// The writer of a [`Console`] and what it shows.
struct Screen<W: Write> {
    writer: W,
    terminal: bool,
    status_shown: bool,
}

impl<W: Write> Clone for Console<W> {
    fn clone(&self) -> Self {
        Self {
            screen: Rc::clone(&self.screen),
        }
    }
}

impl<W: Write> Console<W> {
    /// Makes a console that writes to `writer`. `terminal` is true when
    /// `writer` is a terminal. Only a terminal gets a status line.
    #[must_use]
    pub fn new(writer: W, terminal: bool) -> Self {
        Self {
            screen: Rc::new(RefCell::new(Screen {
                writer,
                terminal,
                status_shown: false,
            })),
        }
    }

    /// Writes `text` as the status line, in place of the last one, cut to
    /// `columns` columns. It does nothing when the writer is not a terminal.
    /// It ignores a failed write, because the terminal can be gone.
    pub fn show_status(&self, text: &str, columns: u16) {
        let mut screen = self.screen.borrow_mut();
        if !screen.terminal {
            return;
        }
        let line = format!("{RETURN}{}{ERASE_TO_END}", fit(text, columns));
        if screen.writer.write_all(line.as_bytes()).is_ok() {
            let _ = screen.writer.flush();
            screen.status_shown = true;
        }
    }

    /// Gives a guard that erases the status line when the guard drops.
    #[must_use]
    pub fn eraser(&self) -> StatusEraser<W> {
        StatusEraser {
            console: self.clone(),
        }
    }

    /// Erases the status line when it is shown. It ignores a failed write.
    pub fn clear_status(&self) {
        let mut screen = self.screen.borrow_mut();
        if screen.status_shown {
            let _ = screen.writer.write_all(ERASE_LINE.as_bytes());
            let _ = screen.writer.flush();
            screen.status_shown = false;
        }
    }
}

/// Erases the status line of its console when it drops.
///
/// A limit run keeps it after its limiter. Locals drop in the reverse order,
/// thus on each path out of the run, also an error and a panic, the status
/// line goes away before the drop of the limiter writes a line.
pub struct StatusEraser<W: Write> {
    console: Console<W>,
}

impl<W: Write> Drop for StatusEraser<W> {
    fn drop(&mut self) {
        self.console.clear_status();
    }
}

impl<W: Write> Write for Console<W> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let mut screen = self.screen.borrow_mut();
        if screen.status_shown {
            screen.writer.write_all(ERASE_LINE.as_bytes())?;
            screen.status_shown = false;
        }
        screen.writer.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.screen.borrow_mut().writer.flush()
    }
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
    use super::{exit_summary, fit, start_line, status_text, Console, StopWay, NONE_STOPPED};
    use crate::ledger::Owner;
    use crate::limit::Cores;
    use crate::limiter::{Released, ResumeFailure, Window};
    use crate::meter::{ProcessKey, StartTime};
    use std::cell::RefCell;
    use std::io::{self, Write};
    use std::rc::Rc;
    use std::time::Duration;

    /// A writer that a test reads back.
    #[derive(Clone, Default)]
    struct Sink(Rc<RefCell<Vec<u8>>>);

    impl Sink {
        /// Gives each byte that the writer got, as text.
        fn text(&self) -> String {
            String::from_utf8(self.0.borrow().clone()).expect("the test writes UTF-8")
        }
    }

    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.0.borrow_mut().extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Makes a console on a terminal, and the sink that it writes to.
    fn terminal_console() -> (Console<Sink>, Sink) {
        let sink = Sink::default();
        (Console::new(sink.clone(), true), sink)
    }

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
            start_line("node", limit, StopWay::CtrlC),
            "wb: holds node to 1.50 cores (150%). Press Ctrl-C to stop wb and resume each \
             process that it stopped."
        );
    }

    #[test]
    fn the_start_line_of_a_wb_that_ignores_ctrl_c_names_a_kill_command() {
        let limit = Cores::new(1.0).expect("valid");
        let stop = StopWay::Quit {
            pid: 4242,
            owner: Owner::User,
        };
        assert_eq!(
            start_line("node", limit, stop),
            "wb: holds node to 1.00 cores (100%). Run `kill -QUIT 4242` to stop wb and resume \
             each process that it stopped."
        );
    }

    #[test]
    fn the_kill_command_of_the_start_line_of_a_root_run_names_sudo() {
        let limit = Cores::new(1.0).expect("valid");
        let stop = StopWay::Quit {
            pid: 4242,
            owner: Owner::Root,
        };
        assert_eq!(
            start_line("node", limit, stop),
            "wb: holds node to 1.00 cores (100%). Run `sudo kill -QUIT 4242` to stop wb and \
             resume each process that it stopped."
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

    #[test]
    fn a_pipe_gets_no_status_line_and_each_line_as_written() {
        let sink = Sink::default();
        let mut console = Console::new(sink.clone(), false);
        console.show_status("node: 1 process", 80);
        writeln!(console, "wb: x").expect("the sink accepts the line");
        console.clear_status();
        assert_eq!(sink.text(), "wb: x\n");
    }

    #[test]
    fn a_terminal_gets_the_status_line_in_place() {
        let (console, sink) = terminal_console();
        console.show_status("one", 80);
        console.show_status("two", 80);
        assert_eq!(sink.text(), "\rone\x1b[K\rtwo\x1b[K");
    }

    #[test]
    fn a_line_erases_the_status_line_first_and_only_once() {
        let (console, sink) = terminal_console();
        console.show_status("one", 80);
        let mut writer = console.clone();
        writeln!(writer, "wb: x").expect("the sink accepts the line");
        writeln!(writer, "wb: y").expect("the sink accepts the line");
        console.clear_status();
        assert_eq!(sink.text(), "\rone\x1b[K\r\x1b[Kwb: x\nwb: y\n");
    }

    #[test]
    fn clear_status_erases_the_status_line_once() {
        let (console, sink) = terminal_console();
        console.clear_status();
        assert_eq!(sink.text(), "");
        console.show_status("one", 80);
        console.clear_status();
        console.clear_status();
        assert_eq!(sink.text(), "\rone\x1b[K\r\x1b[K");
    }

    #[test]
    fn the_eraser_erases_the_status_line_when_it_drops() {
        let (console, sink) = terminal_console();
        console.show_status("one", 80);
        {
            let _eraser = console.eraser();
        }
        assert_eq!(sink.text(), "\rone\x1b[K\r\x1b[K");
        drop(console.eraser());
        assert_eq!(
            sink.text(),
            "\rone\x1b[K\r\x1b[K",
            "a second erase writes nothing"
        );
    }

    #[test]
    fn the_status_line_fits_the_columns() {
        let (console, sink) = terminal_console();
        console.show_status("abcdef", 4);
        assert_eq!(sink.text(), "\rab…\x1b[K");
    }

    #[test]
    fn a_failed_status_write_leaves_the_state_unchanged() {
        /// A writer that refuses each write.
        struct Refuse;
        impl Write for Refuse {
            fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
                Err(io::Error::other("gone"))
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let console = Console::new(Refuse, true);
        console.show_status("one", 80);
        assert!(!console.screen.borrow().status_shown);
    }
}
