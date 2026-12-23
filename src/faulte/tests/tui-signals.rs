//! What a signal does to `faulte tui`, on a pseudo-terminal.
//!
//! The view needs a terminal on its input and on its output, so each test here
//! gives it a pseudo-terminal of its own. `portable-pty` starts the child with
//! each stop signal at its default action, thus a test run under `nohup` gives
//! the same result.

#![cfg(target_os = "macos")]

use std::ffi::c_int;
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use portable_pty::{native_pty_system, Child, CommandBuilder, MasterPty, PtySize};

/// The path of the binary that cargo built for these tests.
const BIN: &str = env!("CARGO_BIN_EXE_faulte");

/// The shell that sets a signal to ignore and then replaces itself with
/// `faulte`. An ignored signal stays ignored after `exec`.
const SHELL: &str = "/bin/sh";

/// The script that starts `faulte` as `nohup` does. `nohup` itself moves the
/// output off the terminal, and the view then refuses to start.
const IGNORE_HANGUP: &str = "trap '' HUP; exec \"$0\" \"$@\"";

/// The program that lists the processes of this Mac.
const PS: &str = "/bin/ps";

/// The end of the command of the process that samples for the view.
const TOP: &str = "top";

/// How long a wait lasts. It bounds a hang. No test asserts a duration.
const PATIENCE: Duration = Duration::from_secs(60);

/// The pause between two looks at the screen.
const GLANCE: Duration = Duration::from_millis(20);

/// The last word of the line of keys. The view draws that line last, and only
/// after it registered its signals.
const KEYS_LINE_END: &str = "quit";

/// The sequence that leaves the alternate screen.
const LEAVE_SCREEN: &str = "\x1b[?1049l";

/// The key presses that change the span of the view many times. Each one makes
/// the view draw again. The input queue of a macOS terminal holds 1,024 bytes.
const MANY_SPAN_KEYS: [u8; 1000] = [b'w'; 1000];

/// One run of `faulte tui` on a pseudo-terminal.
struct View {
    /// The test holds this end open, because a close of it is a hangup.
    master: Option<Box<dyn MasterPty + Send>>,
    /// Takes the keys that the test types.
    keys: Option<Box<dyn Write + Send>>,
    /// Each byte that the terminal showed.
    shown: Arc<Mutex<Vec<u8>>>,
    /// Whether the reader came to the end of the terminal.
    closed: Arc<AtomicBool>,
    /// Makes the reader stop, so that its copy of the terminal closes.
    stop_reading: Arc<AtomicBool>,
    /// The thread that reads the terminal.
    reader: Option<JoinHandle<()>>,
    /// The process of `faulte`.
    child: Box<dyn Child + Send + Sync>,
    /// Whether a wait reaped the process. Its process ID can then belong to a
    /// different process, so the drop must not send a signal to it.
    reaped: bool,
}

/// Waits for output of the terminal `descriptor` for the time of one
/// [`GLANCE`], and tells whether a read gives an answer now.
fn has_output(descriptor: c_int) -> bool {
    let mut record = libc::pollfd {
        fd: descriptor,
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = c_int::try_from(GLANCE.as_millis()).expect("a short time");
    // SAFETY: `record` is one valid, writable `pollfd` for the call.
    unsafe { libc::poll(&raw mut record, 1, millis) != 0 }
}

impl View {
    /// Starts `faulte tui`, and waits until it drew its first frame.
    fn open(program: &str, arguments: &[&str]) -> Self {
        let pair = native_pty_system()
            .openpty(PtySize {
                rows: 30,
                cols: 120,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("the pseudo-terminal opens");
        #[expect(
            clippy::disallowed_methods,
            reason = "portable-pty has no entrance in childenv, so the loop below applies its rule by name"
        )]
        let mut command = CommandBuilder::new(program);
        for name in
            childenv::inherited_git_variables(childenv::InheritedGitEnvironment::ShedEverything)
        {
            command.env_remove(name);
        }
        command.args(arguments);
        command.env_remove("COLUMNS");
        command.env("TERM", "xterm-256color");
        let child = pair
            .slave
            .spawn_command(command)
            .expect("faulte starts on the pseudo-terminal");
        drop(pair.slave);
        let mut reader = pair
            .master
            .try_clone_reader()
            .expect("the pseudo-terminal gives a reader");
        let keys = pair
            .master
            .take_writer()
            .expect("the pseudo-terminal gives a writer");
        let shown = Arc::new(Mutex::new(Vec::new()));
        let closed = Arc::new(AtomicBool::new(false));
        let stop_reading = Arc::new(AtomicBool::new(false));
        let filled = Arc::clone(&shown);
        let ended = Arc::clone(&closed);
        let stopped = Arc::clone(&stop_reading);
        let descriptor = pair
            .master
            .as_raw_fd()
            .expect("the pseudo-terminal gives its descriptor");
        let reader = thread::spawn(move || {
            let mut chunk = [0_u8; 4096];
            while !stopped.load(Ordering::SeqCst) {
                if !has_output(descriptor) {
                    continue;
                }
                let Ok(read @ 1..) = reader.read(&mut chunk) else {
                    break;
                };
                filled
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(chunk.iter().take(read));
            }
            ended.store(true, Ordering::SeqCst);
        });
        let view = Self {
            master: Some(pair.master),
            keys: Some(keys),
            shown,
            closed,
            stop_reading,
            reader: Some(reader),
            child,
            reaped: false,
        };
        view.wait_for(KEYS_LINE_END);
        view
    }

    /// Starts `faulte tui` with each stop signal at its default action.
    fn open_plain() -> Self {
        Self::open(BIN, &["tui", "--interval", "1s"])
    }

    /// Starts `faulte tui` with `SIGHUP` set to ignore.
    fn open_ignoring_a_hangup() -> Self {
        Self::open(
            SHELL,
            &["-c", IGNORE_HANGUP, BIN, "tui", "--interval", "1s"],
        )
    }

    /// Gives what the terminal showed so far, as text.
    fn shown(&self) -> String {
        String::from_utf8_lossy(&self.shown.lock().unwrap_or_else(PoisonError::into_inner))
            .into_owned()
    }

    /// Waits until the terminal shows `text`.
    fn wait_for(&self, text: &str) {
        let deadline = Instant::now() + PATIENCE;
        while !self.shown().contains(text) {
            assert!(
                Instant::now() < deadline,
                "the screen must show {text:?}, and it showed {:?}",
                self.shown()
            );
            thread::sleep(GLANCE);
        }
    }

    /// Makes the terminal one line larger, and waits until the view drew each
    /// cell again. The loop looks at the signal before each draw.
    fn wait_for_redraw(&self) {
        let master = self.master.as_ref().expect("the terminal is open");
        let mut size = master.get_size().expect("the size of the terminal");
        size.rows += 1;
        let mut shown = self.shown.lock().unwrap_or_else(PoisonError::into_inner);
        shown.clear();
        drop(shown);
        master.resize(size).expect("the terminal takes the size");
        self.wait_for(KEYS_LINE_END);
    }

    /// Sends `signal` to `faulte`. The shell of a start that ignores a hangup
    /// replaced itself with `faulte`, thus the process ID is that of `faulte`.
    fn signal(&self, signal: c_int) {
        let pid = self.child.process_id().expect("the process ID of faulte");
        let pid = libc::pid_t::try_from(pid).expect("a process ID fits in pid_t");
        // SAFETY: `kill` touches no memory, and the child is not reaped, so the
        // process ID is its own.
        let sent = unsafe { libc::kill(pid, signal) };
        assert_eq!(
            sent,
            0,
            "send {signal}: {}",
            std::io::Error::last_os_error()
        );
    }

    /// Types `bytes` into the terminal.
    fn press(&mut self, bytes: &[u8]) {
        let keys = self.keys.as_mut().expect("the terminal is open");
        keys.write_all(bytes).expect("the terminal takes the keys");
        keys.flush().expect("the keys arrive");
    }

    /// Waits until `faulte` has its `top` child, and holds that child. The view
    /// can draw its first frame before `top` starts.
    fn hold_top(&self) -> HeldTop {
        let parent = self.child.process_id().expect("the process ID of faulte");
        let parent = parent.to_string();
        let deadline = Instant::now() + PATIENCE;
        loop {
            let listed = childenv::fixture_command(PS)
                .args(["-A", "-o", "pid=,ppid=,comm="])
                .output()
                .expect("ps runs");
            assert!(listed.status.success(), "ps failed: {listed:?}");
            // `faulte` also starts `ps` for short times, so the parent alone
            // does not identify `top`.
            let top = String::from_utf8_lossy(&listed.stdout)
                .lines()
                .find_map(|line| {
                    let mut words = line.split_whitespace();
                    let pid = words.next()?;
                    let of_faulte = words.next()? == parent;
                    let is_top = words.last()?.ends_with(TOP);
                    (of_faulte && is_top).then(|| pid.parse().expect("a process ID"))
                });
            if let Some(pid) = top {
                return HeldTop::new(pid);
            }
            assert!(Instant::now() < deadline, "faulte must start top");
            thread::sleep(GLANCE);
        }
    }

    /// Closes the terminal, as a closed terminal window does. Each copy of its
    /// descriptor must close: the one of the reader, the one of the keys, and
    /// the one of the test.
    fn close_terminal(&mut self) {
        self.stop_reading.store(true, Ordering::SeqCst);
        if let Some(reader) = self.reader.take() {
            reader.join().expect("the reader stops");
        }
        drop(self.keys.take());
        drop(self.master.take());
    }

    /// Waits until `faulte` ends and the terminal closes, and gives the exit
    /// code.
    fn wait_for_exit(&mut self) -> u32 {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.child.try_wait().expect("read the state of faulte") {
                self.reaped = true;
                while !self.closed.load(Ordering::SeqCst) && Instant::now() < deadline {
                    thread::sleep(GLANCE);
                }
                return status.exit_code();
            }
            assert!(
                Instant::now() < deadline,
                "faulte must end, and the screen showed {:?}",
                self.shown()
            );
            thread::sleep(GLANCE);
        }
    }
}

/// The `top` of a view, which the test stopped with `SIGSTOP`.
///
/// A `top` that outlives its view ends by itself when it writes a sample to the
/// closed pipe, and a test cannot tell that end from a stop by `faulte`. A
/// stopped `top` writes nothing, but the `SIGKILL` of `faulte` still ends it.
struct HeldTop {
    /// The process ID of `top`.
    pid: libc::pid_t,
    /// Whether the process ended. Its process ID can then belong to a different
    /// process, so the drop must not send a signal to it.
    gone: bool,
}

impl HeldTop {
    /// Stops the `top` with the process ID `pid`.
    fn new(pid: libc::pid_t) -> Self {
        let held = Self { pid, gone: false };
        assert_eq!(held.send(libc::SIGSTOP), 0, "stop top (process {pid})");
        held
    }

    /// Sends `signal` to `top`, and gives the answer of the call. The signal 0
    /// only asks whether the process exists.
    fn send(&self, signal: c_int) -> c_int {
        // SAFETY: `kill` touches no memory.
        unsafe { libc::kill(self.pid, signal) }
    }

    /// Waits until no process has the process ID of `top`. A `top` that
    /// `faulte` did not reap stays a zombie until launchd reaps it.
    fn wait_until_gone(mut self) {
        let deadline = Instant::now() + PATIENCE;
        while self.send(0) == 0
            || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH)
        {
            assert!(
                Instant::now() < deadline,
                "top (process {}) outlived the view whose terminal closed",
                self.pid
            );
            thread::sleep(GLANCE);
        }
        self.gone = true;
    }
}

impl Drop for HeldTop {
    /// Leaves no stopped `top` behind when a test fails.
    fn drop(&mut self) {
        if !self.gone {
            self.send(libc::SIGKILL);
        }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        if self.reaped {
            return;
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn each_stop_signal_restores_the_terminal_and_exits_zero() {
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
        let mut view = View::open_plain();
        view.signal(signal);
        assert_eq!(view.wait_for_exit(), 0, "signal {signal}");
        assert!(
            view.shown().contains(LEAVE_SCREEN),
            "signal {signal} must restore the terminal, and it showed {:?}",
            view.shown()
        );
    }
}

/// A person who set `SIGHUP` to ignore asked for the hangup to have no effect.
#[test]
fn a_hangup_that_the_parent_ignores_does_not_end_the_view() {
    let mut view = View::open_ignoring_a_hangup();
    view.signal(libc::SIGHUP);
    view.wait_for_redraw();
    assert!(
        !view.shown().contains(LEAVE_SCREEN),
        "the view left the screen after a hangup that its parent ignores"
    );

    view.press(b"q");
    assert_eq!(view.wait_for_exit(), 0, "the q key ends the view");
    assert!(view.shown().contains(LEAVE_SCREEN));
}

/// Types `last_keys` into the terminal of `view` and closes it at once. Asserts
/// that the process exits 0, and that its `top` does not outlive it.
///
/// A closed terminal is a normal end, as a hangup signal is. Two parts of
/// `faulte` can see it first, and each one must give the same code.
fn assert_ends_with_its_terminal(mut view: View, last_keys: &[u8]) {
    // The look for `top` takes time, so it comes before the keys. The view must
    // not finish its draws before the terminal closes.
    let top = view.hold_top();
    view.press(last_keys);
    view.close_terminal();
    assert_eq!(view.wait_for_exit(), 0, "the terminal closed");
    top.wait_until_gone();
}

/// The hangup of a closed terminal sets the flag of the loop. But the read of
/// `crossterm` wakes at the same time, and it never returns from a terminal that
/// is gone, so the loop never reads the flag. Such a view uses one core until
/// somebody kills it.
#[test]
fn a_view_ends_when_its_terminal_is_gone() {
    assert_ends_with_its_terminal(View::open_plain(), &[]);
}

/// A view that ignores the hangup gets no signal at all when its terminal
/// closes.
#[test]
fn a_view_that_ignores_the_hangup_ends_when_its_terminal_is_gone() {
    assert_ends_with_its_terminal(View::open_ignoring_a_hangup(), &[]);
}

/// The view draws while nothing reads its output, so a draw blocks in its write.
/// The close of the terminal then makes that write fail, and the loop gets the
/// error before the thread looks at the terminal.
#[test]
fn a_view_whose_terminal_closes_during_a_draw_exits_zero() {
    assert_ends_with_its_terminal(View::open_plain(), &MANY_SPAN_KEYS);
}
