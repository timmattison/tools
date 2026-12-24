//! One run of `beta record` on a pseudo-terminal that a test controls.
//!
//! `beta record` needs a terminal with a size, so each run gets a
//! pseudo-terminal of its own. The test holds the only copy of the master end,
//! thus [`Run::close_terminal`] is the hangup of a closed terminal window.
//! `portable-pty` starts `beta` as the leader of the session of that terminal,
//! with each stop signal at its default action. Thus a test run under `nohup`
//! gives the same result.
//!
//! No thread reads the terminal. Each wait reads it, so a test that does not
//! wait models a terminal that takes no output.

use std::ffi::c_int;
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, BorrowedFd};
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use gitscratch::testing::executable::write_executable;
use portable_pty::{native_pty_system, Child, CommandBuilder, ExitStatus, PtySize};
use serde_json::Value;
use tempfile::TempDir;

/// The columns of each terminal.
pub const COLUMNS: u16 = 100;

/// The rows of each terminal.
pub const ROWS: u16 = 30;

/// The word that a recorded program writes when a test can continue.
pub const READY: &str = "READY";

/// The longest time of a wait. It bounds a hang, and no test measures it.
const PATIENCE: Duration = Duration::from_secs(60);

/// The pause between two looks at a state.
const GLANCE: Duration = Duration::from_millis(20);

/// The pause between two reads of a slow terminal. One read takes at most
/// 4096 bytes, so the terminal takes about 100 KB each second.
const SLOW_READ_PAUSE: Duration = Duration::from_millis(40);

/// The time in which a program fills the terminal again after one read.
const FILL_PAUSE: Duration = Duration::from_millis(200);

/// The shell that starts `beta` when the test does not start it directly.
const SHELL: &str = "/bin/sh";

/// How the parent of `beta` starts it.
#[derive(Clone, Copy)]
pub enum Parent {
    /// `beta` leads the session of the terminal, so it gets the SIGHUP when the
    /// terminal closes.
    Plain,
    /// The parent set SIGHUP to ignore, as `nohup` does. `nohup` itself moves
    /// the output off the terminal, and `beta record` then refuses to start.
    IgnoresHangup,
    /// Only the parent gets the SIGHUP, because it leads the session. A job that
    /// a shell disowned is in the same state.
    KeepsHangup,
    /// The input of `beta` is a pipe that holds the line `piped`.
    PipesInput,
    /// The input of `beta` is a pipe that holds [`LARGE_PIPE`] bytes.
    PipesLargeInput,
    /// The terminal is full before `beta` starts, so the first write of `beta`
    /// blocks until the test reads.
    FillsTerminal,
}

impl Parent {
    /// The script of a parent that is a shell. It gets the command of `beta` as
    /// `$0` and its arguments.
    fn script(self) -> Option<&'static str> {
        match self {
            Self::Plain => None,
            // An ignored signal stays ignored after `exec`.
            Self::IgnoresHangup => Some("trap '' HUP; exec \"$0\" \"$@\""),
            // A caught signal has its default action in a child.
            Self::KeepsHangup => Some("trap : HUP; \"$0\" \"$@\"; exit $?"),
            Self::PipesInput => Some("echo piped | \"$0\" \"$@\"; exit $?"),
            // The count is [`LARGE_PIPE`].
            Self::PipesLargeInput => Some("yes | head -c 3000000 | \"$0\" \"$@\"; exit $?"),
            Self::FillsTerminal => Some("yes & sleep 1; exec \"$0\" \"$@\""),
        }
    }
}

/// One run of `beta record`.
pub struct Run {
    /// The master end of the terminal, until the test closes it.
    terminal: Option<File>,
    /// Each byte that the terminal showed.
    shown: Vec<u8>,
    /// The process of `beta`.
    beta: Box<dyn Child + Send + Sync>,
    /// Whether a wait reaped `beta`. Its process ID can then belong to a
    /// different process, so the drop must not send a signal to it.
    reaped: bool,
    /// Whether a wait saw the end of each process of the recorded program.
    programs_gone: bool,
    /// The directory of the run, which holds the program and the recording.
    dir: TempDir,
}

/// Sends `signal` to the process `pid`, and tells whether the process took it.
/// The signal 0 only asks whether the process exists.
#[expect(
    unsafe_code,
    reason = "the standard library sends no signal other than SIGKILL"
)]
fn send(pid: libc::pid_t, signal: c_int) -> io::Result<()> {
    // SAFETY: `kill` takes two integers and touches no memory.
    if unsafe { libc::kill(pid, signal) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

/// Waits one [`GLANCE`] for output of `terminal`, and tells whether a read
/// gives an answer now.
#[expect(
    unsafe_code,
    reason = "the standard library has no read with a time limit for a terminal"
)]
fn has_output(terminal: &File) -> bool {
    let mut record = libc::pollfd {
        fd: terminal.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    let millis = c_int::try_from(GLANCE.as_millis()).expect("a short time");
    // SAFETY: `record` is one valid, writable `pollfd` for the call.
    unsafe { libc::poll(&raw mut record, 1, millis) > 0 }
}

impl Run {
    /// Starts `beta record` on a new terminal. It records `program`, the text
    /// of a script. The script finds a directory of its own in `dirname "$0"`.
    #[expect(
        unsafe_code,
        reason = "portable-pty gives the descriptor of the terminal only as a number"
    )]
    pub fn start(program: &str, parent: Parent) -> Self {
        let dir = TempDir::new().expect("temp dir");
        let script = dir.path().join("program");
        write_executable(&script, program).expect("write the program");

        let pair = native_pty_system()
            .openpty(PtySize {
                rows: ROWS,
                cols: COLUMNS,
                pixel_width: 0,
                pixel_height: 0,
            })
            .expect("the pseudo-terminal opens");
        let beta = env!("CARGO_BIN_EXE_beta");
        #[expect(
            clippy::disallowed_methods,
            reason = "portable-pty has no entrance in childenv, so the loop below applies its rule by name"
        )]
        let mut command = CommandBuilder::new(parent.script().map_or(beta, |_| SHELL));
        for name in
            childenv::inherited_git_variables(childenv::InheritedGitEnvironment::ShedEverything)
        {
            command.env_remove(name);
        }
        if let Some(script) = parent.script() {
            command.args(["-c", script, beta]);
        }
        command.args(["record", "-o"]);
        command.arg(dir.path().join(RECORDING));
        command.arg("-c");
        command.arg(&script);
        command.env("TERM", "xterm-256color");
        command.cwd(dir.path());
        let beta = pair
            .slave
            .spawn_command(command)
            .expect("beta starts on the pseudo-terminal");
        drop(pair.slave);

        let master = pair
            .master
            .as_raw_fd()
            .expect("the pseudo-terminal gives its descriptor");
        // The copy does the reads and the writes. The writer of portable-pty
        // types a newline and an end of file when it drops, and the terminal of
        // a person does not do that when it closes.
        //
        // SAFETY: `pair.master` owns the descriptor, and it lives until after
        // the copy.
        let terminal = unsafe { BorrowedFd::borrow_raw(master) }
            .try_clone_to_owned()
            .expect("a copy of the master end");
        drop(pair.master);

        Self {
            terminal: Some(File::from(terminal)),
            shown: Vec::new(),
            beta,
            reaped: false,
            programs_gone: false,
            dir,
        }
    }

    /// Gives what the terminal showed so far, as text.
    pub fn shown(&self) -> String {
        String::from_utf8_lossy(&self.shown).into_owned()
    }

    /// Reads the output that arrives within one [`GLANCE`]. Gives `false` when
    /// no output arrived.
    fn read_terminal(&mut self) -> bool {
        let Some(terminal) = self.terminal.as_mut() else {
            thread::sleep(GLANCE);
            return false;
        };
        let mut chunk = [0_u8; 4096];
        if has_output(terminal) {
            // The end of the output is an error on Linux and 0 bytes on macOS.
            if let Ok(count @ 1..) = terminal.read(&mut chunk) {
                self.shown.extend(chunk.iter().take(count));
                return true;
            }
            thread::sleep(GLANCE);
        }
        false
    }

    /// Reads the terminal until `done` gives an answer. The text `what` names
    /// the state that the test waits for.
    fn wait_until<T>(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> Option<T>) -> T {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(answer) = done(self) {
                return answer;
            }
            assert!(
                Instant::now() < deadline,
                "{what} did not occur, and the terminal showed {:?}",
                self.shown()
            );
            self.read_terminal();
        }
    }

    /// Waits until the file `name` is in the directory of the run.
    pub fn wait_for_file(&mut self, name: &str) {
        let path = self.dir.path().join(name);
        self.wait_until(&format!("the file {name:?}"), |_| {
            path.exists().then_some(())
        });
    }

    /// Waits as [`Run::wait_for_file`] does, and keeps the terminal full.
    ///
    /// The number of bytes that the terminals and `beta` hold differs from run to
    /// run. Thus a program can need some reads of the terminal before it ends.
    pub fn wait_for_file_with_a_full_terminal(&mut self, name: &str) {
        let path = self.dir.path().join(name);
        self.wait_until(&format!("the file {name:?}"), |_| {
            thread::sleep(FILL_PAUSE);
            path.exists().then_some(())
        });
    }

    /// Waits until the terminal shows `text`.
    pub fn wait_for(&mut self, text: &str) {
        self.wait_until(&format!("the output {text:?}"), |run| {
            run.shown().contains(text).then_some(())
        });
    }

    /// Types `bytes` into the terminal.
    pub fn press(&mut self, bytes: &[u8]) {
        self.terminal
            .as_mut()
            .expect("the terminal is open")
            .write_all(bytes)
            .expect("the terminal takes the keys");
    }

    /// Types `bytes`, and waits until the terminal shows `text` after that.
    pub fn press_and_wait(&mut self, bytes: &[u8], text: &str) {
        let start = self.shown.len();
        self.press(bytes);
        self.wait_until(&format!("the new output {text:?}"), |run| {
            let new = run.shown.get(start..).unwrap_or_default();
            String::from_utf8_lossy(new).contains(text).then_some(())
        });
    }

    /// Types `bytes`, a large number of bytes, into the terminal.
    ///
    /// A thread does the write, because the write blocks while `beta` does not
    /// read. Its copy of the master end is gone when this function returns, so
    /// [`Run::close_terminal`] still closes the terminal.
    pub fn paste(&mut self, bytes: Vec<u8>) {
        let mut terminal = self
            .terminal
            .as_ref()
            .expect("the terminal is open")
            .try_clone()
            .expect("a copy of the master end");
        let (report, reports) = mpsc::channel();
        thread::spawn(move || {
            let written = terminal.write_all(&bytes);
            drop(terminal);
            let _ = report.send(written);
        });
        self.wait_until("the end of the paste", |_| reports.try_recv().ok())
            .expect("the terminal takes the paste");
    }

    /// Sends `signal` to `beta`. The parent gets it when the parent is a
    /// shell that did not replace itself with `beta`.
    pub fn signal(&self, signal: c_int) {
        let pid = self.beta.process_id().expect("the process ID of beta");
        send(pid.try_into().expect("a process ID"), signal).expect("beta takes the signal");
    }

    /// Closes the terminal, as a closed terminal window does.
    pub fn close_terminal(&mut self) {
        drop(self.terminal.take().expect("the terminal is open"));
    }

    /// Waits until `beta` ends, and gives its exit status.
    pub fn wait_for_exit(&mut self) -> ExitStatus {
        let status = self.wait_until("the end of beta", |run| {
            run.beta.try_wait().expect("read the state of beta")
        });
        self.reaped = true;
        while self.read_terminal() {}
        status
    }

    /// Reads the terminal slowly until `beta` ends.
    pub fn read_slowly_until_exit(&mut self) {
        self.wait_until("the end of beta", |run| {
            thread::sleep(SLOW_READ_PAUSE);
            let status = run.beta.try_wait().expect("read the state of beta");
            run.reaped = status.is_some();
            status
        });
    }

    /// Waits until `beta` ends, and asserts that its exit code is `code`.
    pub fn assert_exit_code(&mut self, code: i32) {
        let status = self.wait_for_exit();
        assert!(
            status.signal().is_none() && i64::from(status.exit_code()) == i64::from(code),
            "beta must exit with the code {code}, but: {status}. The terminal showed {:?}",
            self.shown()
        );
    }

    /// The path of the recording.
    fn recording_path(&self) -> PathBuf {
        self.dir.path().join(RECORDING)
    }

    /// Gives the recording, if the file is there and is complete.
    fn saved_recording(&self) -> Option<Value> {
        let text = std::fs::read(self.recording_path()).ok()?;
        serde_json::from_slice(&text).ok()
    }

    /// Waits until `done` is true, and does not read the terminal in that time.
    /// The text `what` names the state that the test waits for.
    fn wait_without_a_read(&mut self, what: &str, mut done: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !done(self) {
            assert!(
                Instant::now() < deadline,
                "{what} did not occur while nothing read the terminal"
            );
            thread::sleep(GLANCE);
        }
    }

    /// Waits until the recording is complete on the disk, and until `beta`
    /// ends. The test does not read the terminal in that time.
    ///
    /// On macOS, the system holds a process at its exit until a reader takes
    /// the output of its terminal, so the wait for the end is on Linux only.
    pub fn wait_for_save_and_exit_without_a_read(&mut self) {
        self.wait_without_a_read("the save", |run| run.saved_recording().is_some());
        if cfg!(target_os = "linux") {
            self.wait_without_a_read("the end of beta", |run| {
                let status = run.beta.try_wait().expect("read the state of beta");
                run.reaped = status.is_some();
                run.reaped
            });
        }
    }

    /// Asserts that the recording has the size of the terminal, and gives all
    /// of the recorded output.
    pub fn recorded_output(&self) -> String {
        self.recorded("o")
    }

    /// Gives all of the recorded input, as [`Run::recorded_output`] does.
    pub fn recorded_input(&self) -> String {
        self.recorded("i")
    }

    /// Joins the data of each event of the type `kind`.
    fn recorded(&self, kind: &str) -> String {
        let recording = self.saved_recording().unwrap_or_else(|| {
            panic!(
                "beta must save a recording that parses. The terminal showed {:?}",
                self.shown()
            )
        });
        assert_eq!(recording["width"], COLUMNS);
        assert_eq!(recording["height"], ROWS);
        recording["events"]
            .as_array()
            .expect("the events of the recording")
            .iter()
            .filter(|event| event["type"] == kind)
            .map(|event| event["data"].as_str().expect("the data of an event"))
            .collect()
    }

    /// The process IDs that the program wrote to `<program>.pids`.
    fn programs(&self) -> Vec<libc::pid_t> {
        std::fs::read_to_string(self.dir.path().join("program.pids"))
            .unwrap_or_default()
            .split_whitespace()
            .map(|pid| pid.parse().expect("a process ID"))
            .collect()
    }

    /// Waits until each process that the program wrote to `<program>.pids` is
    /// gone. A process with no parent stays until the system reaps it, so the
    /// end can come a short time after the end of `beta`.
    pub fn assert_no_program_stays(&mut self) {
        let programs = self.programs();
        assert!(!programs.is_empty(), "the program writes its process IDs");
        self.wait_until(&format!("the end of the processes {programs:?}"), |_| {
            programs
                .iter()
                .all(|&pid| {
                    send(pid, 0).is_err_and(|error| error.raw_os_error() == Some(libc::ESRCH))
                })
                .then_some(())
        });
        self.programs_gone = true;
    }
}

/// The name of the recording in the directory of a run.
const RECORDING: &str = "recording.json";

impl Drop for Run {
    /// Leaves no process behind when a test fails.
    fn drop(&mut self) {
        // macOS holds `beta` at its exit while its terminal is open and holds
        // output that nothing reads, and the wait has no limit.
        self.terminal = None;
        if !self.reaped {
            let _ = self.beta.kill();
            let _ = self.beta.wait();
        }
        if !self.programs_gone && thread::panicking() {
            for pid in self.programs() {
                let _ = send(pid, libc::SIGKILL);
            }
        }
    }
}
