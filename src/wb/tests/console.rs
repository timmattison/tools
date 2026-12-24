//! Tests of what a limit run of the built `wb` binary writes on standard
//! error: the start line, the status line, and the exit summary.
//!
//! A pipe gets the start line and the exit summary, and no status line. A
//! terminal gets them too, and between them one status line that `wb` writes
//! again in place each second. A terminal case runs `wb` with its standard
//! error on a pseudo-terminal of a size that the test chose, and it states the
//! same width in `COLUMNS`. `wb` reads that variable before the controlling
//! terminal, and the controlling terminal of the test run is not the
//! pseudo-terminal.
//!
//! The guardian of `wb` inherits its standard error, thus each read of that
//! stream ends only after the guardian ends too.

#![cfg(target_os = "macos")]

mod support;

use std::fs::{self, File};
use std::io::{self, Read};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use support::{
    helper_command, link_this_binary, pid_of, test_directory, unique_name, Event, Watched,
    BUSY_HELPER, DEADLINE_VARIABLE, EVENT_TIMEOUT,
};
use wb::console::STATUS_PERIOD;
use wb::ledger::{Ledger, RunRecord};
use wb::limit::parse_percent;
use wb::meter::{ProcessKey, StartTime};

/// A limit so small that a busy member that ran for one scan stays stopped
/// for many seconds: 0.01% is 0.0001 cores, thus 1 ms of CPU time is a stop of
/// 10 s. `wb` thus holds the member at its exit.
const TINY_LIMIT: [&str; 2] = ["-p", "0.01"];

/// How `wb` shows [`TINY_LIMIT`].
const TINY_LIMIT_TEXT: &str = "0.0001 cores (0.01%)";

/// The bound that each `wb` of these tests gets, in seconds. It is longer than
/// the waits of one test together, so no `wb` ends by itself in a wait.
const EXIT_AFTER: &str = "600";

/// The deadline of a helper of these tests. It is long for the same reason as
/// [`EXIT_AFTER`].
const HELPER_DEADLINE: Duration = Duration::from_secs(600);

/// The width of the narrow terminal. The status line is longer, thus `wb`
/// must cut it.
const NARROW_COLUMNS: u16 = 40;

/// The width of the wide terminal. The whole status line fits.
const WIDE_COLUMNS: u16 = 200;

/// The rows of each pseudo-terminal. No test reads a row count. The count is
/// above zero, because a terminal of zero rows carries no window.
const TERMINAL_ROWS: u16 = 24;

/// The count of status lines that a terminal test waits for after `wb`
/// stopped the busy member, before it stops `wb`. Two lines prove that `wb`
/// writes the line again, and the last of them comes after the stop.
const STATUS_LINES: usize = 2;

/// The character that marks a cut status line.
const ELLIPSIS: char = '…';

/// A time of 16 digits in microseconds since the Unix epoch. Each time
/// until the year 2286 has 16 digits, and this one is the largest of them.
const LONGEST_MICROS: u64 = 9_999_999_999_999_999;

/// The smallest time of 16 digits in microseconds since the Unix epoch.
const SHORTEST_MICROS: u64 = 1_000_000_000_000_000;

/// Gives the start line of a run of `name` under [`TINY_LIMIT`].
fn start_line(name: &str) -> String {
    format!(
        "wb: holds {name} to {TINY_LIMIT_TEXT}. Press Ctrl-C to stop wb and resume each process \
         that it stopped."
    )
}

/// Gives the first line of the exit summary of a run of `name` that resumed
/// one process.
fn resumed_line(name: &str) -> String {
    format!("wb: resumed 1 process of {name}.")
}

/// The last line of the exit summary when no process stays stopped.
const NONE_STOPPED: &str = "wb: no process that wb stopped is still stopped.";

/// Makes the command of a limit run of `name` under [`TINY_LIMIT`], with its
/// run files below `directory`, its standard output on nothing, and its
/// standard error on `stderr`.
fn limit_command(directory: &Path, name: &str, stderr: Stdio) -> Command {
    let mut command = childenv::fixture_command(support::BIN);
    command
        .arg(name)
        .args(TINY_LIMIT)
        .arg("--state-dir")
        .arg(directory.join("state"))
        .arg("--system-state-dir")
        .arg(directory.join("system"))
        .args(["--exit-after", EXIT_AFTER])
        .stdout(Stdio::null())
        .stderr(stderr);
    command
}

/// Gives the size of a run file of `name` under [`TINY_LIMIT`] that holds
/// its first line and one stop line for each pid of `stopped`. `wb` is the
/// pid of `wb`, and `micros` is each time in the file.
fn run_file_size(directory: &Path, name: &str, wb: u32, stopped: &[u32], micros: u64) -> u64 {
    let key = |pid| ProcessKey {
        pid,
        started: StartTime::from_unix_micros(micros),
    };
    let mut ledger = Ledger::create(
        &directory.join(format!("size-{wb}-{}", stopped.len())),
        RunRecord {
            wb: key(wb),
            name: name.to_owned(),
            limit: parse_percent(TINY_LIMIT[1]).expect("the tiny limit"),
            run_started_micros: micros,
        },
    )
    .expect("a run file");
    for pid in stopped {
        ledger.record_stop(key(*pid)).expect("a stop line");
    }
    fs::metadata(ledger.path())
        .expect("the size of the run file")
        .len()
}

/// Makes the process of `command` refuse a write of a file past `bytes`
/// with `EFBIG`. The process ignores `SIGXFSZ`, thus such a write fails, and
/// the signal does not end the process. Each child of the process, the
/// guardian too, gets the same limit.
fn limit_file_size(command: &mut Command, bytes: u64) {
    let limit = libc::rlimit {
        rlim_cur: bytes,
        rlim_max: bytes,
    };
    // SAFETY: the closure runs in the child between the fork and the exec.
    // It calls `setrlimit` and `signal`, each a wrapper of one system call,
    // and reads `errno` when one fails. It allocates nothing, and it takes
    // no lock.
    unsafe {
        command.pre_exec(move || {
            if libc::setrlimit(libc::RLIMIT_FSIZE, &raw const limit) != 0
                || libc::signal(libc::SIGXFSZ, libc::SIG_IGN) == libc::SIG_ERR
            {
                return Err(io::Error::last_os_error());
            }
            Ok(())
        });
    }
}

/// Starts a busy helper from `program`, a link of this test binary.
fn start_busy(program: &Path) -> Watched {
    let mut command = helper_command(program, BUSY_HELPER);
    command
        .env(DEADLINE_VARIABLE, HELPER_DEADLINE.as_millis().to_string())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Watched::start(command)
}

/// What `wb` writes on its standard error, read in a thread of its own.
struct Captured {
    /// The pieces that the thread read, in order. The channel closes when
    /// the last writer closes the stream.
    chunks: Receiver<Vec<u8>>,
    /// Each byte that the test got from the thread.
    bytes: Vec<u8>,
}

impl Captured {
    /// Starts a thread that reads `source` until its end.
    ///
    /// A terminal answers the last close of its other end with an error,
    /// not with an end of file. Thus an error ends the read too.
    fn start(mut source: impl Read + Send + 'static) -> Self {
        let (sender, chunks) = mpsc::channel();
        thread::spawn(move || {
            let mut buffer = [0_u8; 4096];
            loop {
                match source.read(&mut buffer) {
                    Ok(0) | Err(_) => return,
                    Ok(count) => {
                        let chunk = buffer.iter().take(count).copied().collect();
                        if sender.send(chunk).is_err() {
                            return;
                        }
                    }
                }
            }
        });
        Self {
            chunks,
            bytes: Vec::new(),
        }
    }

    /// Gives the visible text that the test got, with the escape codes
    /// taken out.
    fn glyphs(&self) -> String {
        testcolor::strip_ansi(&String::from_utf8_lossy(&self.bytes))
    }

    /// Takes each piece that the thread read up to now, without a wait.
    fn drain(&mut self) {
        while let Ok(chunk) = self.chunks.try_recv() {
            self.bytes.extend(chunk);
        }
    }

    /// Waits until `done` accepts the visible text.
    ///
    /// # Panics
    ///
    /// Panics when `done` does not accept the text within
    /// [`EVENT_TIMEOUT`], or when the stream ends first.
    fn wait_for(&mut self, what: &str, done: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + EVENT_TIMEOUT;
        while !done(&self.glyphs()) {
            match self
                .chunks
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.bytes.extend(chunk),
                Err(error) => panic!("no {what}: {error}: {:?}", self.glyphs()),
            }
        }
    }

    /// Reads until the last writer closes the stream, and gives each byte.
    ///
    /// # Panics
    ///
    /// Panics when the stream stays open for [`EVENT_TIMEOUT`].
    fn finish(mut self) -> Vec<u8> {
        let deadline = Instant::now() + EVENT_TIMEOUT;
        loop {
            match self
                .chunks
                .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            {
                Ok(chunk) => self.bytes.extend(chunk),
                Err(RecvTimeoutError::Disconnected) => return self.bytes,
                Err(RecvTimeoutError::Timeout) => {
                    panic!("the standard error of wb stays open: {:?}", self.glyphs())
                }
            }
        }
    }
}

/// A pseudo-terminal of a size that the test chose.
struct Terminal {
    /// The end that the test reads.
    master: OwnedFd,
    /// The end that `wb` gets as its standard error.
    slave: OwnedFd,
}

impl Terminal {
    /// Opens a pseudo-terminal `columns` columns wide.
    ///
    /// The size arrives with the `openpty` call, thus no window of the wrong
    /// size ever exists.
    fn open(columns: u16) -> Self {
        let mut master: libc::c_int = -1;
        let mut slave: libc::c_int = -1;
        let mut size = libc::winsize {
            ws_row: TERMINAL_ROWS,
            ws_col: columns,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: `openpty` writes one file descriptor to each of the first
        // two pointers, and both point at a live local variable. The two null
        // pointers ask for the default terminal modes and for no name of the
        // slave device. The last pointer is the size of the window, and it
        // points at a live local variable that outlives the call.
        let opened = unsafe {
            libc::openpty(
                &raw mut master,
                &raw mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::from_mut(&mut size),
            )
        };
        assert_eq!(
            opened,
            0,
            "openpty gives a pseudo-terminal: {}",
            io::Error::last_os_error()
        );
        // `openpty` does not set close-on-exec. Without it, a child that a
        // parallel test starts gets a copy of each end, and the read of the
        // master end then waits for that child too.
        for descriptor in [master, slave] {
            // SAFETY: `fcntl` with `F_SETFD` changes a flag of an open
            // descriptor that this process owns, and touches no memory.
            let set = unsafe { libc::fcntl(descriptor, libc::F_SETFD, libc::FD_CLOEXEC) };
            assert_eq!(set, 0, "set close-on-exec: {}", io::Error::last_os_error());
        }
        // SAFETY: both descriptors came from the one `openpty` call above,
        // they are open, and nothing else in this process owns them.
        unsafe {
            Self {
                master: OwnedFd::from_raw_fd(master),
                slave: OwnedFd::from_raw_fd(slave),
            }
        }
    }
}

/// Gives each status line of `glyphs`, the visible text of a run of `name`:
/// each piece between two carriage returns or line breaks that starts with
/// the name.
fn status_lines<'a>(glyphs: &'a str, name: &str) -> Vec<&'a str> {
    let prefix = format!("{name}: ");
    glyphs
        .split(['\r', '\n'])
        .filter(|piece| piece.starts_with(&prefix))
        .collect()
}

/// Asserts that each line of `lines` is a piece of `glyphs`, in the order of
/// `lines`. A piece is the text between two carriage returns or line breaks,
/// because on a terminal the status lines and the next line share one line of
/// the stream.
///
/// # Panics
///
/// Panics when a line is missing, or when the lines are out of order.
fn assert_lines_in_order(glyphs: &str, lines: &[&str]) {
    let all: Vec<&str> = glyphs.split(['\r', '\n']).collect();
    let mut last = None;
    for line in lines {
        let index = all
            .iter()
            .position(|candidate| candidate == line)
            .unwrap_or_else(|| panic!("no line {line:?} in {glyphs:?}"));
        assert!(
            last.is_none_or(|last| index > last),
            "{line:?} comes too early in {glyphs:?}"
        );
        last = Some(index);
    }
}

/// What one run on a terminal wrote.
struct TerminalRun {
    /// The name of the processes.
    name: String,
    /// The visible text, with the escape codes taken out.
    glyphs: String,
}

/// Runs `wb` with its standard error on a terminal `columns` columns wide,
/// waits for [`STATUS_LINES`] more status lines after `wb` stopped a busy
/// member, stops `wb` with `SIGTERM`, and gives what `wb` wrote.
///
/// A status line from before the start of the member counts no member, thus
/// the wait counts only the lines after the stop. The last status line then
/// comes from a window whose last tick saw the member.
fn run_on_terminal(columns: u16) -> TerminalRun {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let Terminal { master, slave } = Terminal::open(columns);
    let mut command = limit_command(directory.path(), &name, Stdio::from(slave));
    command.env(termbar::WIDTH_VARIABLE, columns.to_string());
    // The command holds the last copy of the slave end in this process, and
    // the start drops the command. Thus the read of the master end ends when
    // `wb` and its guardian exit.
    let wb = Watched::start(command);
    let mut stderr = Captured::start(File::from(master));
    stderr.wait_for("start line", |glyphs| glyphs.contains(&start_line(&name)));
    let busy = start_busy(&program);
    busy.wait_for(Event::Stopped);
    stderr.drain();
    let before = status_lines(&stderr.glyphs(), &name).len();
    stderr.wait_for("status lines", |glyphs| {
        status_lines(glyphs, &name).len() >= before + STATUS_LINES
    });

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0), "wb exits 0 after SIGTERM");
    assert!(!busy.is_stopped(), "wb resumed the busy member");
    let glyphs = testcolor::strip_ansi(&String::from_utf8_lossy(&stderr.finish()));
    TerminalRun { name, glyphs }
}

/// Asserts what each terminal run writes: the start line, the status lines
/// in place, and the exit summary after them.
fn assert_terminal_run(run: &TerminalRun) {
    let TerminalRun { name, glyphs } = run;
    assert_lines_in_order(
        glyphs,
        &[&start_line(name), &resumed_line(name), NONE_STOPPED],
    );
    let marker = format!("\r{name}: ");
    let first = glyphs.find(&marker).expect("a status line");
    let last = glyphs.rfind(&marker).expect("a status line");
    assert!(first < last, "two status lines: {glyphs:?}");
    let between = glyphs.get(first..last).expect("the text between them");
    assert!(
        !between.contains('\n'),
        "each status line starts in place of the last one: {glyphs:?}"
    );
}

#[test]
fn through_a_pipe_wb_writes_the_start_line_and_the_exit_summary_and_no_status_line() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let (reader, writer) = io::pipe().expect("a pipe");
    let wb = Watched::start(limit_command(directory.path(), &name, Stdio::from(writer)));
    let mut stderr = Captured::start(reader);
    stderr.wait_for("start line", |glyphs| glyphs.contains(&start_line(&name)));
    let busy = start_busy(&program);
    busy.wait_for(Event::Stopped);
    // On a terminal, two status lines come in this time.
    thread::sleep(STATUS_PERIOD * 3);

    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0), "wb exits 0 after SIGTERM");
    assert!(!busy.is_stopped(), "wb resumed the busy member");
    let bytes = stderr.finish();
    let text = String::from_utf8(bytes).expect("wb writes UTF-8");
    assert_lines_in_order(
        &text,
        &[&start_line(&name), &resumed_line(&name), NONE_STOPPED],
    );
    assert!(!text.contains('\r'), "no line in place: {text:?}");
    assert!(!text.contains('\x1b'), "no escape code: {text:?}");
    assert_eq!(
        status_lines(&text, &name),
        Vec::<&str>::new(),
        "no status line through a pipe"
    );
}

/// A shell with no job control starts a job in the background with `SIGINT`
/// set to ignore. Ctrl-C has no effect on such a `wb`, thus the start line
/// names a command that stops it.
#[test]
fn a_wb_that_ignores_ctrl_c_names_a_command_that_stops_it() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let (reader, writer) = io::pipe().expect("a pipe");
    let wb = Watched::start_ignoring(
        limit_command(directory.path(), &name, Stdio::from(writer)),
        &[libc::SIGINT],
    );
    let mut stderr = Captured::start(reader);
    let line = format!(
        "wb: holds {name} to {TINY_LIMIT_TEXT}. Run `kill -QUIT {}` to stop wb and resume each \
         process that it stopped.",
        pid_of(&wb)
    );
    stderr.wait_for("start line", |glyphs| glyphs.contains(&line));
    let busy = start_busy(&program);
    busy.wait_for(Event::Stopped);

    wb.signal(libc::SIGQUIT);
    assert_eq!(wb.wait_for_end(), Some(0), "wb exits 0 after SIGQUIT");
    assert!(!busy.is_stopped(), "wb resumed the busy member");
    let text = String::from_utf8(stderr.finish()).expect("wb writes UTF-8");
    assert_lines_in_order(&text, &[&line, &resumed_line(&name), NONE_STOPPED]);
}

/// A tick that fails ends the run with an error. The run must still resume
/// each process that it stopped, and write the exit summary before the error.
///
/// `wb` runs under a limit on the size of each file that it writes. Its run
/// file then holds its first line and the stop line of the first member. The
/// stop line of the second member does not fit, and the write fails.
#[test]
fn a_tick_that_fails_writes_the_exit_summary_before_the_error() {
    let directory = test_directory();
    let name = unique_name(false);
    let program = link_this_binary(directory.path(), &name);
    let one_stop = run_file_size(
        directory.path(),
        &name,
        u32::MAX,
        &[u32::MAX],
        LONGEST_MICROS,
    );
    let two_stops = run_file_size(directory.path(), &name, 1, &[1, 2], SHORTEST_MICROS);
    assert!(
        one_stop < two_stops,
        "one stop line of the longest pid fits, and a second stop line does not: {one_stop} \
         bytes, {two_stops} bytes"
    );
    let (reader, writer) = io::pipe().expect("a pipe");
    let mut command = limit_command(directory.path(), &name, Stdio::from(writer));
    limit_file_size(&mut command, one_stop);
    let wb = Watched::start(command);
    let mut stderr = Captured::start(reader);
    stderr.wait_for("start line", |glyphs| glyphs.contains(&start_line(&name)));
    let first = start_busy(&program);
    first.wait_for(Event::Stopped);
    let second = start_busy(&program);

    assert_eq!(
        wb.wait_for_end(),
        Some(1),
        "wb exits 1 after a failed write"
    );
    assert!(!first.is_stopped(), "wb resumed the first member");
    assert!(!second.is_stopped(), "wb never stopped the second member");
    let text = String::from_utf8(stderr.finish()).expect("wb writes UTF-8");
    let error = format!("wb: {}", io::Error::from_raw_os_error(libc::EFBIG));
    assert_lines_in_order(
        &text,
        &[
            &start_line(&name),
            &resumed_line(&name),
            NONE_STOPPED,
            &error,
        ],
    );
}

#[test]
fn on_a_narrow_terminal_each_status_line_is_cut_to_the_width() {
    let run = run_on_terminal(NARROW_COLUMNS);
    assert_terminal_run(&run);
    let lines = status_lines(&run.glyphs, &run.name);
    assert!(lines.len() >= STATUS_LINES, "{:?}", run.glyphs);
    for line in lines {
        // Each name and each number is ASCII, thus one char is one column.
        assert!(
            line.chars().count() < usize::from(NARROW_COLUMNS),
            "the status line {line:?} leaves the last column of {NARROW_COLUMNS} empty"
        );
        assert!(
            line.ends_with(ELLIPSIS),
            "the status line {line:?} is cut to {NARROW_COLUMNS} columns"
        );
    }
}

#[test]
fn on_a_wide_terminal_the_status_line_gives_the_members_the_use_the_limit_and_the_stops() {
    let run = run_on_terminal(WIDE_COLUMNS);
    assert_terminal_run(&run);
    let lines = status_lines(&run.glyphs, &run.name);
    assert!(lines.len() >= STATUS_LINES, "{:?}", run.glyphs);
    let name = &run.name;
    let last = lines.last().expect("a status line");
    assert!(
        last.starts_with(&format!("{name}: 1 process, ")),
        "the count of members after the stop: {last:?}"
    );
    for line in lines {
        assert!(
            line.chars().count() < usize::from(WIDE_COLUMNS),
            "the status line {line:?} fits {WIDE_COLUMNS} columns"
        );
        assert!(!line.contains(ELLIPSIS), "the whole line fits: {line:?}");
        assert!(
            line.starts_with(&format!("{name}: ")) && line.contains(" process"),
            "the count of members: {line:?}"
        );
        assert!(
            line.contains(" cores (")
                && line.contains(&format!(", limit {TINY_LIMIT_TEXT}, stopped ")),
            "the use and the limit: {line:?}"
        );
        assert!(
            line.ends_with("% of the time, 0 skipped"),
            "the stopped part and the skipped count: {line:?}"
        );
    }
}
