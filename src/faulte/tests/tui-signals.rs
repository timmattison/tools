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
use std::thread;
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

/// How long a wait lasts. It bounds a hang. No test asserts a duration.
const PATIENCE: Duration = Duration::from_secs(60);

/// The pause between two looks at the screen.
const GLANCE: Duration = Duration::from_millis(20);

/// The time in which a view that a signal ends leaves its loop. The loop looks
/// at the signal many times in it.
const QUIET: Duration = Duration::from_secs(2);

/// The last word of the line of keys. The view draws that line last, and only
/// after it registered its signals.
const KEYS_LINE_END: &str = "quit";

/// The sequence that leaves the alternate screen.
const LEAVE_SCREEN: &str = "\x1b[?1049l";

/// One run of `faulte tui` on a pseudo-terminal.
struct View {
    /// The test holds this end open, because a close of it is a hangup.
    _master: Box<dyn MasterPty + Send>,
    /// Takes the keys that the test types.
    keys: Box<dyn Write + Send>,
    /// Each byte that the terminal showed.
    shown: Arc<Mutex<Vec<u8>>>,
    /// Whether the reader came to the end of the terminal.
    closed: Arc<AtomicBool>,
    /// The process of `faulte`.
    child: Box<dyn Child + Send + Sync>,
    /// Whether a wait reaped the process. Its process ID can then belong to a
    /// different process, so the drop must not send a signal to it.
    reaped: bool,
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
        let filled = Arc::clone(&shown);
        let ended = Arc::clone(&closed);
        thread::spawn(move || {
            let mut chunk = [0_u8; 4096];
            while let Ok(read @ 1..) = reader.read(&mut chunk) {
                filled
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(chunk.iter().take(read));
            }
            ended.store(true, Ordering::SeqCst);
        });
        let view = Self {
            _master: pair.master,
            keys,
            shown,
            closed,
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
        self.keys
            .write_all(bytes)
            .expect("the terminal takes the keys");
        self.keys.flush().expect("the keys arrive");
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
    thread::sleep(QUIET);
    assert!(
        !view.shown().contains(LEAVE_SCREEN),
        "the view left the screen after a hangup that its parent ignores"
    );

    view.press(b"q");
    assert_eq!(view.wait_for_exit(), 0, "the q key ends the view");
    assert!(view.shown().contains(LEAVE_SCREEN));
}
