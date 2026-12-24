//! End-to-end tests of the command line of popstop.
//!
//! Each test starts the real binary with a state directory of its own, so the
//! tests never touch the lock of the user and never see each other. Each copy
//! also gets `--exit-after`, and a drop guard stops a copy that still runs and
//! kills what stays, so a test that fails leaves no copy that plays for ever.
//!
//! These tests open the real default output device and play the inaudible
//! keepalive signal. Each test that opens the device first takes the turn at
//! the device (see `shared/device-turn.rs`), thus one test at a time opens it.
//! `Copy`, `BackgroundStart`, `ask_in`, and `ask_from` each borrow that turn.
//! Thus the compiler refuses a test that starts popstop through one of them
//! with no turn, and the turn of a test ends after each copy of that test
//! stopped. A test that builds its own `Command` gets no such check, thus it
//! must open no device or take the turn itself.

// popstop plays audio on macOS only.
#![cfg(target_os = "macos")]

#[path = "shared/device-turn.rs"]
mod device_turn;

use std::ffi::{c_void, OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::mem::{self, MaybeUninit};
use std::os::unix::ffi::OsStringExt;
use std::os::unix::fs::{symlink, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::{Duration, Instant};

use device_turn::DeviceTurn;
use gitscratch::testing::executable::write_executable;
use popstop::background::{CHILD_FLAG, HANDSHAKE_BOUND};
use popstop::handshake::Handshake;
use popstop::lock::{acquire, current_holder, HolderRecord, Mode, StartTime, StateDir};
use popstop::message::{did_not_report_within, stale_record, start_time_text};
use popstop::process::start_time;
use stopsignals::testing::start_with_dispositions;

/// The time after which a copy stops by itself, as `--exit-after` takes it.
/// A test ends long before, and this value is the backstop. It is longer than
/// the waits of one test together, thus no copy ends by itself in a wait.
const EXIT_AFTER_SECONDS: &str = "600";

/// The time limit of a copy that must outlive a signal. The usual start of a
/// copy takes about a tenth of this time.
const SHORT_TIME_LIMIT: Duration = Duration::from_secs(3);

/// The flag that gives a background start the longest time that it waits for
/// the report of its copy.
const HANDSHAKE_BOUND_FLAG: &str = "--handshake-bound";

/// The longest time that a background start of this file waits for the
/// report of its copy.
///
/// The bound of a user ([`HANDSHAKE_BOUND`]) is ten seconds, and a machine
/// that runs many tests together passes it. Thus each background start of this
/// file gets the bound of [`LINE_TIMEOUT`], for the reason that bound gives.
/// The two values are one value, so a change of [`LINE_TIMEOUT`] changes this
/// bound too.
const HANDSHAKE_BOUND_OF_THE_TESTS: Duration = LINE_TIMEOUT;

/// A bound for the report of a copy that a late copy always passes.
const SHORT_HANDSHAKE_BOUND: Duration = Duration::from_secs(1);

/// The time by which a late copy passes the bound of a user.
const LATE_BY: Duration = Duration::from_secs(1);

/// The name of the program that a late copy runs from.
const PROGRAM_NAME: &str = "popstop";

/// The longest time that a test waits for a line of a copy.
///
/// A copy that plays writes its first line in about one second. The bound is
/// much larger, because a build machine that runs many tests together starts
/// a process slowly, and a bound that measures the machine makes a test that
/// fails for a reason that is not the code.
const LINE_TIMEOUT: Duration = testwait::EVENT_BOUND;

/// The longest time that a test waits for a copy to end.
const EXIT_TIMEOUT: Duration = testwait::EVENT_BOUND;

/// The time between two looks at a copy that ends.
const POLL_INTERVAL: Duration = Duration::from_millis(10);

/// The quiet time in which a process that got no signal must not end.
///
/// A test that must show that no signal went out looks again for this time
/// before it decides, because the end of a process comes a moment after the
/// signal.
const QUIET_WITHOUT_A_SIGNAL: Duration = Duration::from_secs(1);

/// The longest time that a test waits for the system to give a copy to the
/// process that adopts a process whose parent ended.
const ADOPTION_BOUND: Duration = testwait::EVENT_BOUND;

/// The process ID of the process that adopts a process whose parent ended.
const ADOPTS_THE_ORPHANS: u32 = 1;

/// What `ps` writes for a process that has no controlling terminal.
const NO_TERMINAL: &str = "??";

/// The number of `SIGINT`. POSIX sets it to 2.
const SIGINT: libc::c_int = 2;

/// The number of `SIGHUP`. POSIX sets it to 1. A terminal that closes sends
/// it to the copy that it holds.
const SIGHUP: libc::c_int = 1;

/// The number of `SIGTERM`. POSIX sets it to 15. `popstop --stop` sends it
/// to the copy that runs.
const SIGTERM: libc::c_int = 15;

/// The line that tells the user about the sleep of the Mac.
const NO_IDLE_SLEEP_LINE: &str = "popstop: this Mac does not idle sleep while popstop runs";

/// The line that tells the user how to stop a foreground copy.
const PRESS_CTRL_C_LINE: &str = "popstop: press Ctrl-C to stop";

/// What popstop writes when the parent of a copy set `SIGTERM` to ignore.
const SIGTERM_IGNORED_LINES: &str = "\
popstop: the process that started this copy set SIGTERM to ignore, so this copy did not start
popstop: popstop --stop sends SIGTERM, thus it cannot stop a copy that ignores SIGTERM
popstop: start popstop from a process that does not ignore SIGTERM. In a shell script, remove this \
command: trap '' TERM
";

/// The working directory of a background copy. No volume can unmount while
/// a process holds a directory on it, and the root directory is on no volume
/// that a user unmounts.
const ROOT_DIRECTORY: &str = "/";

/// Gives the command that starts the built popstop, as a terminal starts it.
fn popstop() -> Command {
    popstop_that_ignores(&[])
}

/// Gives the command that starts the built popstop with each signal of
/// `ignored` set to ignore. An `ignored` of `&[SIGHUP]` models `nohup`.
fn popstop_that_ignores(ignored: &[libc::c_int]) -> Command {
    start_of(env!("CARGO_BIN_EXE_popstop"), ignored)
}

/// Gives the command that starts `program`, which is popstop or a shell that
/// becomes popstop, with each signal of `ignored` set to ignore and each other
/// stop signal at its default action.
///
/// A signal that the parent set to ignore changes what a copy does. `cargo
/// test` under `nohup`, or in the background of a shell script, gives such a
/// signal to each child. Thus each start of this file states the dispositions
/// here, and no test measures the test run in place of popstop.
fn start_of(program: impl AsRef<OsStr>, ignored: &[libc::c_int]) -> Command {
    let mut command = childenv::fixture_command(program);
    start_with_dispositions(&mut command, ignored);
    command
}

/// A copy of popstop that a test started.
///
/// A drop stops the copy and reaps it, so a test that fails early leaves no
/// copy that plays. The copy borrows the turn of its test at the device, thus
/// the turn ends after the drop.
struct Copy<'turn> {
    /// The turn of the test at the audio device.
    _turn: &'turn DeviceTurn,
    /// The state directory of the copy, for the stop of the drop.
    dir: PathBuf,
    /// The child process.
    child: Child,
    /// The lines that the copy wrote to stdout.
    stdout: Receiver<String>,
    /// The thread that reads the stderr of the copy, until [`Copy::finish`]
    /// takes its text.
    stderr: Option<thread::JoinHandle<String>>,
}

impl Drop for Copy<'_> {
    /// Stops the copy the way that a user stops it, and then kills what
    /// stays.
    ///
    /// A stop ramps the signal down and frees the device, thus a test that
    /// fails leaves a machine that is quiet. A copy that does not answer the
    /// stop gets `SIGKILL` after it, because a test must leave no copy that
    /// plays.
    fn drop(&mut self) {
        let _ = popstop()
            .arg("--stop")
            .arg("--state-dir")
            .arg(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl<'turn> Copy<'turn> {
    /// Starts a copy of popstop with the state directory `dir`, and with the
    /// arguments `arguments` after it, in the turn `turn`.
    fn start(turn: &'turn DeviceTurn, dir: &Path, arguments: &[&str]) -> Self {
        Self::start_that_ignores(turn, &[], dir, arguments)
    }

    /// Starts a copy of popstop as [`Copy::start`] does, with each signal of
    /// `ignored` set to ignore.
    fn start_that_ignores(
        turn: &'turn DeviceTurn,
        ignored: &[libc::c_int],
        dir: &Path,
        arguments: &[&str],
    ) -> Self {
        let mut child = popstop_that_ignores(ignored)
            .arg("--state-dir")
            .arg(dir)
            .args(arguments)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start popstop");

        let stdout = child.stdout.take().expect("the stdout of the copy");
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || {
            for line in BufReader::new(stdout).lines() {
                let Ok(line) = line else { break };
                if sender.send(line).is_err() {
                    break;
                }
            }
        });

        let mut pipe = child.stderr.take().expect("the stderr of the copy");
        let stderr = thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        });

        Self {
            _turn: turn,
            dir: dir.to_path_buf(),
            child,
            stdout: receiver,
            stderr: Some(stderr),
        }
    }

    /// Starts a copy that runs until a signal ends it, or until
    /// [`EXIT_AFTER_SECONDS`] pass, in the turn `turn`.
    fn start_in_the_foreground(turn: &'turn DeviceTurn, dir: &Path) -> Self {
        Self::start(turn, dir, &["--exit-after", EXIT_AFTER_SECONDS])
    }

    /// Gives the process ID of the copy.
    fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Gives the next line that the copy wrote to stdout.
    ///
    /// It waits for [`LINE_TIMEOUT`] at most, so a copy that writes nothing
    /// fails the test instead of holding it. A copy that says nothing in that
    /// time ends here, and its stderr goes into the failure, because a copy
    /// that cannot start says why on stderr.
    fn next_line(&mut self) -> String {
        match self.stdout.recv_timeout(LINE_TIMEOUT) {
            Ok(line) => line,
            Err(RecvTimeoutError::Timeout) => {
                let _ = self.child.kill();
                let (status, stderr) = self.finish();
                panic!(
                    "the copy wrote no line within {LINE_TIMEOUT:?} ({status}). Its stderr:\n\
                     {stderr}"
                )
            }
            Err(RecvTimeoutError::Disconnected) => {
                let (status, stderr) = self.finish();
                panic!("the copy ended before it wrote the line ({status}). Its stderr:\n{stderr}")
            }
        }
    }

    /// Sends the signal `signal` to the copy.
    fn send(&self, signal: libc::c_int) {
        let pid = libc::pid_t::try_from(self.pid()).expect("the PID fits in a pid_t");
        // SAFETY: `kill` takes two numbers by value. The PID is the PID of a
        // child that this test started and that nothing reaped yet, so it
        // names that child and no other process.
        let sent = unsafe { libc::kill(pid, signal) };
        assert_eq!(
            sent,
            0,
            "the signal {signal} did not reach the copy: {}",
            std::io::Error::last_os_error()
        );
    }

    /// Tells whether the copy still runs.
    fn still_runs(&mut self) -> bool {
        self.child.try_wait().expect("look at the copy").is_none()
    }

    /// Waits for the copy to end, for [`EXIT_TIMEOUT`] at most. Gives its
    /// exit status and its stderr.
    fn finish(&mut self) -> (ExitStatus, String) {
        let deadline = Instant::now() + EXIT_TIMEOUT;
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("look at the copy") {
                break status;
            }
            assert!(
                Instant::now() < deadline,
                "the copy did not end within {EXIT_TIMEOUT:?}"
            );
            thread::sleep(POLL_INTERVAL);
        };
        let stderr = self
            .stderr
            .take()
            .expect("the copy is finished only once")
            .join()
            .expect("read the stderr of the copy");
        (status, stderr)
    }
}

/// A copy of popstop that `popstop --background` started.
///
/// The command that started the copy ended already, and the copy runs on. A
/// drop stops it the way that a user stops it. The copy is no child of this
/// test, thus the stop is the only way to end it, and `--exit-after` is what
/// bounds a copy that the stop did not reach. The start borrows the turn of
/// its test at the device, thus the turn ends after the stop.
struct BackgroundStart<'turn> {
    /// The turn of the test at the audio device.
    _turn: &'turn DeviceTurn,
    /// The state directory of the copy, for the stop of the drop. The stop
    /// runs in the working directory of this test, thus this path does not
    /// depend on the working directory of the start.
    dir: PathBuf,
    /// The process ID of the command that started the copy. The copy itself
    /// runs in another process.
    command_pid: u32,
    /// The exit status of that command.
    status: ExitStatus,
    /// What that command wrote to stdout.
    report: String,
    /// What that command wrote to stderr.
    errors: String,
}

impl Drop for BackgroundStart<'_> {
    fn drop(&mut self) {
        let _ = popstop()
            .arg("--stop")
            .arg("--state-dir")
            .arg(&self.dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}

impl<'turn> BackgroundStart<'turn> {
    /// Runs `popstop --background` with the state directory `dir`, in the
    /// turn `turn`, and waits for that command to end.
    ///
    /// The copy that the command started holds no pipe of this test: its
    /// stdout goes to the command that started it, and its stderr goes to the
    /// log. Thus the wait for the output of the command ends when the command
    /// ends, and not when the copy ends.
    fn make(turn: &'turn DeviceTurn, dir: &Path) -> Self {
        Self::make_from(turn, None, dir)
    }

    /// Runs `popstop --background` in the working directory `working_dir`,
    /// with `state_dir` as the value of `--state-dir`, in the turn `turn`, and
    /// waits for that command to end. A relative `state_dir` names a
    /// directory in `working_dir`.
    fn make_in(turn: &'turn DeviceTurn, working_dir: &Path, state_dir: &Path) -> Self {
        Self::make_from(turn, Some(working_dir), state_dir)
    }

    /// Runs `popstop --background` with `state_dir` as the value of
    /// `--state-dir`, in the turn `turn`, and waits for that command to end.
    /// The command runs in `working_dir` when it is given, and in the working
    /// directory of this test when it is not.
    fn make_from(turn: &'turn DeviceTurn, working_dir: Option<&Path>, state_dir: &Path) -> Self {
        let mut command = popstop();
        if let Some(working_dir) = working_dir {
            command.current_dir(working_dir);
        }
        let start = Self::spawn(&mut command, state_dir, None);
        Self::finish(
            turn,
            start,
            working_dir.map_or_else(
                || state_dir.to_path_buf(),
                |working_dir| working_dir.join(state_dir),
            ),
        )
    }

    /// Runs `popstop --background` from the program of `late`, with the state
    /// directory of `late`, in the turn `turn`, and waits for that command to
    /// end. The copy that the command makes reports after the bound of a user
    /// passed.
    ///
    /// The command waits for the report for `handshake_bound` when it is
    /// given. When it is not given, the command gets what each other
    /// background start of this file gets.
    fn make_with_a_late_copy(
        turn: &'turn DeviceTurn,
        late: &mut LateCopy,
        handshake_bound: Option<Duration>,
    ) -> Self {
        let start = Self::spawn(
            &mut start_of(&late.program, &[]),
            &late.dir,
            handshake_bound,
        );
        late.make_the_copy_late();
        Self::finish(turn, start, late.dir.clone())
    }

    /// Starts `popstop --background` from `command`, with `state_dir` as the
    /// value of `--state-dir`, and returns at once.
    ///
    /// The start waits for the report of its copy for `handshake_bound` when
    /// it is given, and for [`HANDSHAKE_BOUND_OF_THE_TESTS`] when it is not.
    fn spawn(command: &mut Command, state_dir: &Path, handshake_bound: Option<Duration>) -> Child {
        command
            .arg("--state-dir")
            .arg(state_dir)
            .args(background_start(
                handshake_bound.unwrap_or(HANDSHAKE_BOUND_OF_THE_TESTS),
            ))
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("start popstop")
    }

    /// Waits for the background start `start` to end, and keeps what it
    /// wrote. `dir` is the state directory of its copy, for the stop of the
    /// drop, and `turn` is the turn of the test at the device.
    fn finish(turn: &'turn DeviceTurn, start: Child, dir: PathBuf) -> Self {
        let command_pid = start.id();
        let output = start.wait_with_output().expect("wait for the start");
        Self {
            _turn: turn,
            dir,
            command_pid,
            status: output.status,
            report: String::from_utf8(output.stdout).expect("the output of popstop is UTF-8"),
            errors: String::from_utf8(output.stderr).expect("the errors of popstop are UTF-8"),
        }
    }
}

/// Gives the arguments of a background start of this file, after its state
/// directory.
///
/// The copy stops by itself after [`EXIT_AFTER_SECONDS`], and the start waits
/// for the report of the copy for `handshake_bound`. Each background start of
/// this file takes its arguments here, thus no start waits for the bound of a
/// user by mistake. This function is the one place that writes a bound as the
/// text of `--handshake-bound`, which takes whole seconds.
fn background_start(handshake_bound: Duration) -> [String; 5] {
    [
        "--background".to_owned(),
        "--exit-after".to_owned(),
        EXIT_AFTER_SECONDS.to_owned(),
        HANDSHAKE_BOUND_FLAG.to_owned(),
        handshake_bound.as_secs().to_string(),
    ]
}

/// The program of a background start whose copy reports late.
///
/// A start makes its copy from the path that it ran from
/// (`std::env::current_exe`), and macOS gives that path as the start got it,
/// with no symbolic link resolved. So the start runs through a link to the
/// built binary, and then the test puts a script at the path of the link. The
/// copy runs the script, which waits until the bound of a user
/// ([`HANDSHAKE_BOUND`]) passed, and then becomes the built binary.
///
/// The log in the state directory is a FIFO. A start opens its log before it
/// makes its copy, and the open of a FIFO waits until a reader opens the other
/// end. The test opens that end only after the script is in place. Thus the
/// start cannot make its copy before the script is there, on a machine of any
/// speed.
struct LateCopy {
    /// The path that the start runs from. It is a link to the built binary
    /// until [`LateCopy::make_the_copy_late`] puts the script there.
    program: PathBuf,
    /// The state directory of the start.
    dir: PathBuf,
    /// The end of the FIFO that the test reads. It stays open until the drop,
    /// thus a copy that writes to its log after its start ended writes into
    /// an open pipe.
    _reader: Option<File>,
}

impl LateCopy {
    /// Makes the link and the state directory with its FIFO in `root`.
    fn prepare(root: &Path) -> Self {
        let bin = root.join("bin");
        fs::create_dir(&bin).expect("make the directory of the program");
        let program = bin.join(PROGRAM_NAME);
        symlink(env!("CARGO_BIN_EXE_popstop"), &program).expect("link to the built binary");
        let dir = root.join("state");
        fs::create_dir(&dir).expect("make the state directory");
        let log = StateDir::new(dir.clone()).log_path();
        let made = childenv::fixture_command("mkfifo")
            .arg(&log)
            .status()
            .expect("start mkfifo");
        assert!(
            made.success(),
            "mkfifo did not make the FIFO {log:?}: {made}"
        );
        Self {
            program,
            dir,
            _reader: None,
        }
    }

    /// Puts the script at the path of the program, and then lets the start
    /// open its log.
    ///
    /// The start began before this call, thus it runs the built binary. Only
    /// the copy that it makes runs the script.
    fn make_the_copy_late(&mut self) {
        let delay = HANDSHAKE_BOUND + LATE_BY;
        let script = format!(
            "#!/bin/sh\nsleep {}\nexec {} \"$@\"\n",
            delay.as_secs(),
            shellquote::shell_quote(env!("CARGO_BIN_EXE_popstop"))
        );
        let staged = self.program.with_extension("late");
        // `write_executable`, because the copy runs the script. The rename
        // below does not close the race: a descriptor that a fork copied
        // still names the file after the rename. On Linux, a script that this
        // process held open for writing gives `ETXTBSY` at its run.
        write_executable(&staged, script).expect("write the script");
        // A rename puts the script in place of the link in one step.
        fs::rename(&staged, &self.program).expect("put the script at the path of the program");
        // A read end that opens with O_NONBLOCK opens at once, also when no
        // writer is there. The start then stops its wait in the open of its
        // log.
        let log = StateDir::new(self.dir.clone()).log_path();
        self._reader = Some(
            OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(&log)
                .expect("open the log to read"),
        );
    }
}

/// Gives the line that names the command that stops the copy in the state
/// directory `dir`.
fn stop_hint_line(dir: &Path) -> String {
    format!(
        "popstop: to stop the copy that runs, use this command: popstop --stop --state-dir '{}'",
        dir.display()
    )
}

/// Reads the three lines of a background start, and gives the name of the
/// device that the first line names.
///
/// The lines name the copy that plays, the effect on the sleep of the Mac, and
/// the command that stops the copy in the state directory `dir`.
fn device_of_the_background_lines(report: &str, pid: u32, dir: &Path) -> String {
    let mut lines = report.lines();
    let first = lines
        .next()
        .unwrap_or_else(|| panic!("the start wrote no line:\n{report}"));
    let opening = "popstop: \"";
    let closing = format!("\" stays awake while popstop runs (pid {pid}, background)");
    let device = first
        .strip_prefix(opening)
        .and_then(|rest| rest.strip_suffix(&closing))
        .unwrap_or_else(|| {
            panic!("the first line is {first:?}, and not {opening}<device>{closing}")
        })
        .to_owned();
    assert!(!device.trim().is_empty(), "the first line names no device");
    assert_eq!(lines.next(), Some(NO_IDLE_SLEEP_LINE));
    assert_eq!(
        lines.next(),
        Some(stop_hint_line(dir).as_str()),
        "story 16: the start says how to stop the copy that it made"
    );
    assert_eq!(
        lines.next(),
        None,
        "the start writes three lines:\n{report}"
    );
    device
}

/// What the system says about a process that this test did not start.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Facts {
    /// The process ID of the parent of the process.
    ppid: u32,
    /// The process group that the process belongs to.
    pgid: u32,
    /// The controlling terminal of the process. `??` means no terminal.
    tty: String,
}

/// Reads the facts of the process `pid`, or gives `None` when no process has
/// that PID.
///
/// It asks `ps`, because a background copy is no child of this test and the
/// standard library says nothing about a process that it did not start. Each
/// field takes an `-o` of its own: one `-o` with commas makes the text after
/// the first `=` the heading of one column.
fn facts_of(pid: u32) -> Option<Facts> {
    let output = childenv::fixture_command("ps")
        .args(["-o", "ppid=", "-o", "pgid=", "-o", "tty=", "-p"])
        .arg(pid.to_string())
        .stdin(Stdio::null())
        .output()
        .expect("ask ps about the copy");
    let answer = String::from_utf8(output.stdout).expect("the output of ps is UTF-8");
    let mut fields = answer.split_whitespace();
    Some(Facts {
        ppid: fields.next()?.parse().ok()?,
        pgid: fields.next()?.parse().ok()?,
        tty: fields.next()?.to_owned(),
    })
}

/// Gives the working directory of the process `pid`.
///
/// It asks the kernel with `proc_pidinfo`, because a background copy is no
/// child of this test and the standard library says nothing about a process
/// that it did not start.
fn working_directory_of(pid: u32) -> PathBuf {
    let pid = libc::pid_t::try_from(pid).expect("the PID fits in a pid_t");
    let mut info = MaybeUninit::<libc::proc_vnodepathinfo>::uninit();
    let wanted = mem::size_of::<libc::proc_vnodepathinfo>();
    let wanted_c = libc::c_int::try_from(wanted)
        .expect("the information fits the size that proc_pidinfo takes");

    // SAFETY: `proc_pidinfo` writes at most `wanted_c` bytes into the buffer,
    // and that is the size of the buffer. The call only reads information of
    // the process. The code below reads the buffer only after the call
    // reports that it filled all of it.
    let filled = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDVNODEPATHINFO,
            0,
            info.as_mut_ptr().cast::<c_void>(),
            wanted_c,
        )
    };
    assert_eq!(
        usize::try_from(filled).ok(),
        Some(wanted),
        "proc_pidinfo gave {filled} of the {wanted} bytes of the directories of process {pid}: {}",
        io::Error::last_os_error()
    );

    // SAFETY: the call above reported that it filled the whole structure.
    let info = unsafe { info.assume_init() };
    // The kernel ends the path with a zero byte.
    let path: Vec<u8> = info
        .pvi_cdir
        .vip_path
        .as_flattened()
        .iter()
        .take_while(|&&letter| letter != 0)
        .map(|letter| u8::from_ne_bytes(letter.to_ne_bytes()))
        .collect();
    PathBuf::from(OsString::from_vec(path))
}

/// Waits until `ready` gives true, for [`ADOPTION_BOUND`] at most. Gives what
/// `ready` gave at the end.
fn wait_until(mut ready: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + ADOPTION_BOUND;
    loop {
        if ready() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(POLL_INTERVAL);
    }
}

/// Runs popstop with `arguments` and gives its exit status and its stdout.
///
/// The arguments of these runs end before popstop takes a lock or opens a
/// device, thus the run needs no state directory.
fn ask(arguments: &[&str]) -> (ExitStatus, String) {
    let output = popstop()
        .args(arguments)
        .stdin(Stdio::null())
        .output()
        .expect("start popstop");
    (
        output.status,
        String::from_utf8(output.stdout).expect("the output of popstop is UTF-8"),
    )
}

/// Runs popstop with the state directory `dir` and the arguments
/// `arguments`, and waits for it to end. Gives its exit status, its stdout,
/// and its stderr.
///
/// The commands that take this way (`--stop` and `--status`) act on the copy
/// that runs and end by themselves, thus they need no time limit. `--status`
/// reads the name of the device, and a start opens it, thus the run takes the
/// turn `_turn` of its test.
fn ask_in(
    _turn: &DeviceTurn,
    dir: &Path,
    arguments: &[impl AsRef<OsStr>],
) -> (ExitStatus, String, String) {
    let mut command = popstop();
    command.arg("--state-dir").arg(dir).args(arguments);
    outcome_of(&mut command)
}

/// Runs popstop in the working directory `working_dir` with the arguments
/// `arguments`, and waits for it to end. Gives its exit status, its stdout,
/// and its stderr.
///
/// The arguments name the state directory, thus a relative state directory
/// names a directory in `working_dir`. The run takes the turn `_turn` of its
/// test, as [`ask_in`] does.
fn ask_from(
    _turn: &DeviceTurn,
    working_dir: &Path,
    arguments: &[impl AsRef<OsStr>],
) -> (ExitStatus, String, String) {
    let mut command = popstop();
    command.current_dir(working_dir).args(arguments);
    outcome_of(&mut command)
}

/// Runs `command` with no stdin, and waits for it to end. Gives its exit
/// status, its stdout, and its stderr.
fn outcome_of(command: &mut Command) -> (ExitStatus, String, String) {
    let output = command
        .stdin(Stdio::null())
        .output()
        .expect("start popstop");
    (
        output.status,
        String::from_utf8(output.stdout).expect("the output of popstop is UTF-8"),
        String::from_utf8(output.stderr).expect("the errors of popstop are UTF-8"),
    )
}

/// Gives the record of the copy that holds the lock in `dir`.
fn holder(dir: &Path) -> Option<HolderRecord> {
    current_holder(&StateDir::new(dir.to_path_buf())).expect("read the lock file")
}

/// A process that is not a copy of popstop.
///
/// A drop kills it and reaps it, thus a test that fails early leaves no
/// process.
struct Bystander(Child);

impl Drop for Bystander {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Bystander {
    /// Starts a process that sleeps until a drop kills it, for
    /// [`EXIT_AFTER_SECONDS`] at most.
    fn start() -> Self {
        Self(
            childenv::fixture_command("sleep")
                .arg(EXIT_AFTER_SECONDS)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("start a process that sleeps"),
        )
    }

    /// Gives the process ID of the process.
    fn pid(&self) -> u32 {
        self.0.id()
    }

    /// Tells whether the process still runs.
    fn still_runs(&mut self) -> bool {
        self.0.try_wait().expect("look at the process").is_none()
    }

    /// Looks at the process for [`QUIET_WITHOUT_A_SIGNAL`], and tells
    /// whether it still runs at the end. The look ends early when the process
    /// ends.
    ///
    /// A signal that went to the process ends it in that time, thus a test
    /// that must show that no signal went out asks this.
    fn still_runs_after_a_signal_can_arrive(&mut self) -> bool {
        let deadline = Instant::now() + QUIET_WITHOUT_A_SIGNAL;
        while self.still_runs() && Instant::now() < deadline {
            thread::sleep(POLL_INTERVAL);
        }
        self.still_runs()
    }
}

/// Gives a process ID that no process has.
///
/// macOS gives PIDs in sequence, thus it gives this PID to a new process only
/// after many other processes start.
fn a_pid_that_no_process_has() -> u32 {
    let bystander = Bystander::start();
    let pid = bystander.pid();
    // The drop kills the process and reaps it, thus the kernel keeps no
    // process with this PID.
    drop(bystander);
    pid
}

/// Writes `record` into the lock file of `dir`, in the form that a holder
/// writes. No process holds the lock after this call: a copy that crashed
/// leaves exactly this.
fn write_the_record(dir: &Path, record: &HolderRecord) {
    let mut line = serde_json::to_string(record).expect("the record as JSON");
    line.push('\n');
    fs::create_dir_all(dir).expect("make the state directory");
    fs::write(StateDir::new(dir.to_path_buf()).lock_path(), line).expect("write the lock file");
}

/// Reads the three lines of a foreground start that Ctrl-C stops, and gives the
/// name of the device that the first line names.
fn device_of_the_ready_lines(copy: &mut Copy<'_>) -> String {
    device_of_the_ready_lines_with(copy, PRESS_CTRL_C_LINE)
}

/// Reads the three lines of a foreground start, and gives the name of the
/// device that the first line names. The third line must be `way_to_stop`.
fn device_of_the_ready_lines_with(copy: &mut Copy<'_>, way_to_stop: &str) -> String {
    let first = copy.next_line();
    let opening = "popstop: \"";
    let pid = copy.pid();
    let closing = format!("\" stays awake while popstop runs (pid {pid})");
    let device = first
        .strip_prefix(opening)
        .and_then(|rest| rest.strip_suffix(&closing))
        .unwrap_or_else(|| {
            panic!("the first line is {first:?}, and not {opening}<device>{closing}")
        })
        .to_owned();
    assert!(!device.trim().is_empty(), "the first line names no device");
    assert_eq!(copy.next_line(), NO_IDLE_SLEEP_LINE);
    assert_eq!(copy.next_line(), way_to_stop);
    device
}

/// Starts a foreground copy, waits until it plays, and sends `signal` to it.
/// The copy must stop with success and release the lock.
///
/// The default action of each of these signals ends a process where it
/// stands, thus a copy that ends with a signal status registered no handler.
fn a_signal_stops_a_foreground_copy(signal: libc::c_int) {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut copy = Copy::start_in_the_foreground(&turn, &dir);
    device_of_the_ready_lines(&mut copy);

    copy.send(signal);
    let (status, stderr) = copy.finish();

    assert_eq!(
        status.code(),
        Some(0),
        "the signal {signal} ends a copy with success: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(stderr, "", "a copy that stops says nothing on stderr");
    assert_eq!(holder(&dir), None, "the copy released the lock");
}

#[test]
fn a_background_start_returns_only_after_the_copy_holds_the_lock() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");

    let start = BackgroundStart::make(&turn, &dir);

    assert_eq!(
        start.status.code(),
        Some(0),
        "a background start that worked is a success: {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    assert_eq!(
        start.errors, "",
        "a background start that worked says nothing on stderr"
    );

    // Story 9: the moment the command returns, the copy plays and holds the
    // lock. The lock is the proof, because a copy takes it before it reports.
    let record = holder(&dir).expect("the copy holds the lock the moment the start returns");
    assert_eq!(
        record.mode,
        Mode::Background,
        "the copy that holds the lock runs in the background"
    );
    assert_ne!(
        record.pid, start.command_pid,
        "the copy runs in another process than the command that started it"
    );
    assert_eq!(
        record.started_at,
        start_time(record.pid).expect("the start time of the copy"),
        "the record names a process that runs now"
    );

    let device = device_of_the_background_lines(&start.report, record.pid, &dir);
    assert!(
        !device.trim().is_empty(),
        "story 4: the start names the device that stays awake"
    );
}

#[test]
fn a_background_start_of_the_tests_waits_for_a_copy_that_passes_the_bound_of_a_user() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let mut late = LateCopy::prepare(temp.path());

    // A machine that runs many tests together can start a copy this slowly.
    let start = BackgroundStart::make_with_a_late_copy(&turn, &mut late, None);

    assert_eq!(
        start.status.code(),
        Some(0),
        "a background start of the tests waits for a copy that reports after {HANDSHAKE_BOUND:?}: \
         {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    let record = holder(&late.dir).expect("the late copy holds the lock");
    device_of_the_background_lines(&start.report, record.pid, &late.dir);
}

#[test]
fn a_background_start_gives_up_after_the_handshake_bound_that_it_got() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let mut late = LateCopy::prepare(temp.path());

    let start =
        BackgroundStart::make_with_a_late_copy(&turn, &mut late, Some(SHORT_HANDSHAKE_BOUND));

    assert_eq!(
        start.status.code(),
        Some(1),
        "a start whose copy did not report within the bound fails: {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    let log = StateDir::new(late.dir.clone()).log_path();
    assert_eq!(
        start.errors,
        format!("{}\n", did_not_report_within(SHORT_HANDSHAKE_BOUND, &log)),
        "the start names the bound that it got, and not the bound of a user"
    );
    assert_eq!(
        start.report, "",
        "a problem goes to stderr, thus a script that reads stdout sees nothing"
    );
}

#[test]
fn a_status_names_the_background_copy_and_a_stop_ends_it() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let start = BackgroundStart::make(&turn, &dir);
    assert_eq!(
        start.status.code(),
        Some(0),
        "the background start worked: {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    let record = holder(&dir).expect("the copy holds the lock");

    // Story 13: a user who forgot a background copy finds it with a status.
    let (status, report, errors) = ask_in(&turn, &dir, &["--status"]);
    assert_eq!(
        status.code(),
        Some(0),
        "a status with a copy that runs is a success: {status}. Its stderr:\n{errors}"
    );
    for named in [
        format!("pid {}", record.pid),
        "background".to_owned(),
        start_time_text(record.started_at),
    ] {
        assert!(
            report.contains(&named),
            "the status does not name {named:?}:\n{report}"
        );
    }

    // Story 11: a stop ends the copy, and the user looks for no PID.
    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);
    assert_eq!(
        status.code(),
        Some(0),
        "a stop that ended the copy is a success: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(
        report,
        format!("popstop: the copy stopped (pid {})\n", record.pid),
        "story 12: the report comes after the copy is gone, and it names the copy"
    );
    assert_eq!(errors, "", "a stop that worked says nothing on stderr");
    assert_eq!(holder(&dir), None, "the copy released the lock");

    let (status, report, errors) = ask_in(&turn, &dir, &["--status"]);
    assert_eq!(
        status.code(),
        Some(4),
        "no copy runs after the stop: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(report, "popstop: no copy runs\n");
}

#[test]
fn a_background_copy_has_no_terminal_and_outlives_the_command_that_started_it() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let start = BackgroundStart::make(&turn, &dir);
    assert_eq!(
        start.status.code(),
        Some(0),
        "the background start worked: {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    let record = holder(&dir).expect("the copy holds the lock");

    // The command that started the copy ended already, and the system gives a
    // process whose parent ended to the process that adopts the orphans. That
    // adoption comes a moment after the end, thus the test waits for it.
    let adopted =
        wait_until(|| facts_of(record.pid).is_some_and(|facts| facts.ppid == ADOPTS_THE_ORPHANS));
    let facts = facts_of(record.pid).expect("the copy still runs");
    assert!(
        adopted,
        "story 8: the copy outlives the command that started it, and it ran on as {facts:?}"
    );

    assert_eq!(
        facts.tty, NO_TERMINAL,
        "story 7: the copy has no controlling terminal, thus a terminal that closes cannot signal \
         it. ps says {facts:?}"
    );
    assert_eq!(
        facts.pgid, record.pid,
        "the copy leads a session of its own, thus it is in no process group of a terminal. ps \
         says {facts:?}"
    );

    assert_eq!(
        holder(&dir),
        Some(record),
        "the copy still holds the lock, thus it still plays"
    );
}

#[test]
fn a_background_start_refuses_with_the_words_of_a_foreground_start() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut first = Copy::start_in_the_foreground(&turn, &dir);
    device_of_the_ready_lines(&mut first);
    let record = holder(&dir).expect("the first copy holds the lock");

    // Neither start takes the lock, thus neither one plays and neither one
    // stays. The time limit of each is the backstop of a start that works.
    let (foreground, foreground_report, foreground_refusal) =
        ask_in(&turn, &dir, &["--exit-after", EXIT_AFTER_SECONDS]);
    let (background, background_report, background_refusal) =
        ask_in(&turn, &dir, &background_start(HANDSHAKE_BOUND_OF_THE_TESTS));

    assert_eq!(
        background.code(),
        Some(3),
        "story 10 and story 15: a background start that found a copy ends with the status of a \
         copy that runs: {background}. Its stderr:\n{background_refusal}"
    );
    assert_eq!(
        foreground.code(),
        Some(3),
        "the foreground start of the same moment refuses too: {foreground}. Its \
         stderr:\n{foreground_refusal}"
    );
    assert_eq!(
        background_refusal, foreground_refusal,
        "story 10: the refusal of the copy reaches the user with the words of a foreground \
         refusal"
    );
    assert_eq!(
        (background_report.as_str(), foreground_report.as_str()),
        ("", ""),
        "a refusal goes to stderr, thus a script that reads stdout sees nothing"
    );
    assert!(
        background_refusal.contains(&format!("pid {}", first.pid())),
        "story 15: the refusal names the copy that runs:\n{background_refusal}"
    );

    assert!(
        first.still_runs(),
        "the refusal of the background start ended the first copy"
    );
    assert_eq!(
        holder(&dir),
        Some(record),
        "the first copy still holds the lock"
    );

    first.send(SIGINT);
    let (status, stderr) = first.finish();
    assert_eq!(
        status.code(),
        Some(0),
        "the first copy stops with success: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(holder(&dir), None, "the first copy released the lock");
}

#[test]
fn a_background_copy_runs_in_the_root_directory_and_holds_no_directory_of_the_user() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    // The directory that the user starts the copy from. It can be on a volume
    // that the user unmounts later.
    let working_dir = temp.path().join("start");
    fs::create_dir(&working_dir).expect("make the directory of the start");
    let dir = temp.path().join("state");

    let start = BackgroundStart::make_in(&turn, &working_dir, &dir);

    assert_eq!(
        start.status.code(),
        Some(0),
        "the background start worked: {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    let record = holder(&dir).expect("the copy holds the lock");
    let held = working_directory_of(record.pid);
    assert_eq!(
        held,
        Path::new(ROOT_DIRECTORY),
        "the copy holds the directory {held:?} for its whole life, thus a volume that holds that \
         directory cannot unmount while the copy runs"
    );
}

#[test]
fn a_relative_state_directory_names_one_directory_in_the_start_the_copy_and_each_message() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    // popstop makes a relative path full with the working directory that the
    // system gives, and that path has no symbolic link. On macOS `/var` is a
    // link to `/private/var`, thus the test compares full paths with no link.
    let working_dir =
        fs::canonicalize(temp.path()).expect("the full path of the temporary directory");
    let relative = "state";
    let dir = working_dir.join(relative);

    let start = BackgroundStart::make_in(&turn, &working_dir, Path::new(relative));

    assert_eq!(
        start.status.code(),
        Some(0),
        "a background start with a relative state directory worked: {}. Its stderr:\n{}",
        start.status,
        start.errors
    );
    let record = holder(&dir).expect(
        "the copy holds the lock in the directory that the relative path names for the start",
    );
    assert_eq!(
        record.mode,
        Mode::Background,
        "the copy that holds the lock runs in the background"
    );
    // The command that stops the copy names the full path, thus it works in
    // every directory and not only in the directory of the start.
    device_of_the_background_lines(&start.report, record.pid, &dir);

    // A start of each mode that finds the copy refuses with the same words,
    // and those words name the full path too. Neither start takes the lock,
    // thus neither one plays. The time limit of each is the backstop of a
    // start that works.
    let (foreground, _, foreground_refusal) = ask_from(
        &turn,
        &working_dir,
        &["--state-dir", relative, "--exit-after", EXIT_AFTER_SECONDS],
    );
    let mut background_arguments = vec!["--state-dir".to_owned(), relative.to_owned()];
    background_arguments.extend(background_start(HANDSHAKE_BOUND_OF_THE_TESTS));
    let (background, _, background_refusal) = ask_from(&turn, &working_dir, &background_arguments);
    assert_eq!(
        (foreground.code(), background.code()),
        (Some(3), Some(3)),
        "both starts found the copy that runs. The foreground refusal:\n{foreground_refusal}\nThe \
         background refusal:\n{background_refusal}"
    );
    assert_eq!(
        background_refusal, foreground_refusal,
        "story 10: the refusal of a background start has the words of a foreground refusal, also \
         for a relative state directory"
    );
    let stop_command = format!("popstop --stop --state-dir '{}'", dir.display());
    assert!(
        foreground_refusal.contains(&stop_command),
        "the refusal does not name {stop_command:?}:\n{foreground_refusal}"
    );

    // The command of the hint, from the working directory of this test.
    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);
    assert_eq!(
        status.code(),
        Some(0),
        "the stop that the hint gives ended the copy: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(
        report,
        format!("popstop: the copy stopped (pid {})\n", record.pid),
        "the stop ended the copy that the relative path started"
    );
    assert_eq!(holder(&dir), None, "the copy released the lock");
}

#[test]
fn a_relative_state_directory_in_a_working_directory_that_is_gone_is_an_error() {
    let temp = tempfile::tempdir().expect("a temporary directory");
    let gone = temp.path().join("gone");
    fs::create_dir(&gone).expect("make the directory that goes");

    // The shell goes into the directory, removes it, and then becomes
    // popstop. The working directory of popstop then has no path, thus a
    // relative state directory names no directory. A status opens no device
    // and takes no lock, thus it needs no time limit.
    let mut command = start_of("/bin/sh", &[]);
    command
        .arg("-c")
        .arg(r#"cd -- "$1" && rmdir -- "$1" && exec "$2" --state-dir state --status"#)
        .arg("sh")
        .arg(&gone)
        .arg(env!("CARGO_BIN_EXE_popstop"));
    let (status, report, errors) = outcome_of(&mut command);

    assert_eq!(
        status.code(),
        Some(1),
        "a state directory that names no directory is an error: {status}. Its stdout:\n{report}\nIts \
         stderr:\n{errors}"
    );
    assert_eq!(
        report, "",
        "a problem goes to stderr, thus a script that reads stdout sees nothing"
    );
    assert!(
        errors.starts_with("popstop: the full path of the state directory state cannot be found:"),
        "the error names the state directory whose full path popstop cannot find:\n{errors}"
    );
}

#[test]
fn the_copy_that_takes_the_lock_empties_the_log_of_the_copy_before_it() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let log = StateDir::new(dir.clone()).log_path();

    {
        let first = BackgroundStart::make(&turn, &dir);
        assert_eq!(
            first.status.code(),
            Some(0),
            "the first background start worked: {}. Its stderr:\n{}",
            first.status,
            first.errors
        );
        assert!(log.is_file(), "the start made the log of the copy: {log:?}");
        // The drop stops the copy, and a stop reports only after the copy
        // released the lock.
    }
    assert_eq!(holder(&dir), None, "the first copy stopped");

    // What many runs of a copy that fails leave behind. A log that only grows
    // fills the disk of the user.
    let old_line = "an old line of a copy that ran before";
    fs::write(&log, format!("{old_line}\n").repeat(500)).expect("write the old log");

    let second = BackgroundStart::make(&turn, &dir);

    assert_eq!(
        second.status.code(),
        Some(0),
        "the second background start worked: {}. Its stderr:\n{}",
        second.status,
        second.errors
    );
    let text = fs::read_to_string(&log).expect("read the log");
    assert!(
        !text.contains(old_line),
        "the log still holds {} bytes of the copy before it",
        text.len()
    );
}

#[test]
fn a_refused_background_start_leaves_the_log_of_the_copy_that_runs_alone() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let log = StateDir::new(dir.clone()).log_path();
    let first = BackgroundStart::make(&turn, &dir);
    assert_eq!(
        first.status.code(),
        Some(0),
        "the first background start worked: {}. Its stderr:\n{}",
        first.status,
        first.errors
    );
    let record = holder(&dir).expect("the first copy holds the lock");

    // A line that stands for the output of the copy that runs. The log
    // belongs to that copy while it holds the lock.
    let own_line = "a line of the copy that runs";
    let mut writer = OpenOptions::new()
        .append(true)
        .open(&log)
        .expect("open the log of the copy that runs");
    writeln!(writer, "{own_line}").expect("write into the log of the copy that runs");
    drop(writer);
    let before = fs::read_to_string(&log).expect("read the log");

    // The second start does not take the lock, thus it does not play and it
    // does not stay. Its time limit is the backstop of a start that works.
    let (status, report, refusal) =
        ask_in(&turn, &dir, &background_start(HANDSHAKE_BOUND_OF_THE_TESTS));

    assert_eq!(
        status.code(),
        Some(3),
        "a background start that found a copy ends with the status of a copy that runs: \
         {status}. Its stderr:\n{refusal}"
    );
    assert_eq!(
        report, "",
        "a refusal goes to stderr, thus a script that reads stdout sees nothing"
    );
    assert!(
        refusal.contains(&format!("pid {}", record.pid)),
        "the refusal still reaches the user, and it names the copy that runs:\n{refusal}"
    );

    let after = fs::read_to_string(&log).expect("read the log");
    assert!(
        after.contains(own_line),
        "the refused start emptied the log of the copy that runs. The log is:\n{after}"
    );
    let first_line_of_the_refusal = refusal.lines().next().expect("the refusal has a line");
    assert!(
        !after.contains(first_line_of_the_refusal),
        "the refused copy wrote its refusal into the log of the copy that runs. The log \
         is:\n{after}"
    );
    assert_eq!(
        after, before,
        "the refused start changed the log of the copy that runs"
    );
    assert_eq!(
        holder(&dir),
        Some(record),
        "the first copy still holds the lock"
    );
}

#[test]
fn a_background_copy_whose_stderr_is_no_log_plays_and_warns_about_nothing() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    // A person who gives the hidden flag by hand gives the copy a terminal or
    // a pipe as its stderr, and not a log. Neither one can be emptied.
    let mut copy = Copy::start(
        &turn,
        &dir,
        &[CHILD_FLAG, "--exit-after", EXIT_AFTER_SECONDS],
    );

    let line = copy.next_line();
    let Some(Handshake::Ready { pid, .. }) = Handshake::parse(&line) else {
        panic!("the copy did not report that it plays: {line:?}");
    };
    assert_eq!(pid, copy.pid(), "the report names the copy that plays");

    copy.send(SIGTERM);
    let (status, stderr) = copy.finish();
    assert_eq!(
        status.code(),
        Some(0),
        "a stderr that is no log is no reason to fail: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(
        stderr, "",
        "a copy whose stderr is no log has nothing to empty and nothing to warn about"
    );
    assert_eq!(holder(&dir), None, "the copy released the lock");
}

#[test]
fn a_copy_that_cannot_start_says_why_on_stderr_and_in_its_log() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let state = StateDir::new(dir.clone());
    // A lock file that no copy can open: a directory with the name of the
    // lock file. The start makes its log, and the copy fails before it plays.
    fs::create_dir_all(state.lock_path()).expect("make a lock file that no copy can open");

    let (status, report, problem) =
        ask_in(&turn, &dir, &background_start(HANDSHAKE_BOUND_OF_THE_TESTS));

    assert_eq!(
        status.code(),
        Some(1),
        "story 10: a copy that cannot start ends the command that started it: {status}. Its \
         stderr:\n{problem}"
    );
    assert_eq!(
        report, "",
        "a problem goes to stderr, thus a script that reads stdout sees nothing"
    );
    assert!(
        problem.starts_with("popstop: the lock file cannot be used:"),
        "the start says what the copy could not do:\n{problem}"
    );

    let log = fs::read_to_string(state.log_path()).expect("read the log of the copy");
    assert_eq!(
        log, problem,
        "the copy wrote the same reason into its log, thus the log of a copy that said nothing \
         holds the reason too"
    );
}

#[test]
fn a_hangup_stops_a_foreground_copy() {
    a_signal_stops_a_foreground_copy(SIGHUP);
}

#[test]
fn a_termination_signal_stops_a_foreground_copy() {
    a_signal_stops_a_foreground_copy(SIGTERM);
}

/// Starts a foreground copy from a parent that set `signal` to ignore, waits
/// until the copy plays, and sends `signal` to it. The copy must play on until
/// its time limit.
///
/// `way_to_stop` gets the state directory of the copy, and gives the third line
/// that the copy must write.
///
/// Both ends of a copy give the same status, thus the time tells them apart.
/// The clock starts before the copy does, so a copy that its time limit stopped
/// always ran for that limit, on a machine of any speed. A machine that needs
/// the whole limit for the start alone gives no proof, but no failure either.
fn a_signal_that_the_parent_ignores_stops_no_copy(
    signal: libc::c_int,
    way_to_stop: impl FnOnce(&Path) -> String,
) {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let limit = SHORT_TIME_LIMIT.as_secs().to_string();
    let start = Instant::now();
    let mut copy = Copy::start_that_ignores(&turn, &[signal], &dir, &["--exit-after", &limit]);
    device_of_the_ready_lines_with(&mut copy, &way_to_stop(&dir));

    copy.send(signal);
    let (status, stderr) = copy.finish();
    let ran = start.elapsed();

    assert!(
        ran >= SHORT_TIME_LIMIT,
        "the signal {signal} stopped the copy after {ran:?}, and its time limit is \
         {SHORT_TIME_LIMIT:?}"
    );
    assert_eq!(
        status.code(),
        Some(0),
        "a copy that reaches its time limit stops with success: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(stderr, "", "a copy that stops says nothing on stderr");
    assert_eq!(holder(&dir), None, "the copy released the lock");
}

#[test]
fn a_hangup_does_not_stop_a_foreground_copy_that_nohup_protects() {
    a_signal_that_the_parent_ignores_stops_no_copy(SIGHUP, |_| PRESS_CTRL_C_LINE.to_owned());
}

#[test]
fn a_ctrl_c_does_not_stop_a_foreground_copy_whose_parent_ignores_sigint() {
    // A shell with no job control sets SIGINT to ignore for `popstop &`.
    a_signal_that_the_parent_ignores_stops_no_copy(SIGINT, stop_hint_line);
}

/// Starts popstop with `arguments` from a parent that set `SIGTERM` to ignore.
/// The copy must refuse to start, and the user must read the cause.
///
/// `popstop --stop` sends `SIGTERM`, thus it cannot stop a copy that keeps
/// that signal ignored. The arguments give the copy a time limit, which is the
/// backstop of a copy that starts.
fn a_copy_that_no_stop_can_reach_refuses_to_start(arguments: &[impl AsRef<OsStr>]) {
    let _turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut command = popstop_that_ignores(&[SIGTERM]);
    command.arg("--state-dir").arg(&dir).args(arguments);

    let (status, report, errors) = outcome_of(&mut command);

    assert_eq!(
        status.code(),
        Some(1),
        "a copy that no stop can reach is an error: {status}. Its stdout:\n{report}\nIts \
         stderr:\n{errors}"
    );
    assert_eq!(
        errors, SIGTERM_IGNORED_LINES,
        "the refusal names the cause and the next step"
    );
    assert_eq!(
        report, "",
        "a problem goes to stderr, thus a script that reads stdout sees nothing"
    );
    assert!(
        !dir.exists(),
        "a start that refuses made the state directory {}, thus it opened a log",
        dir.display()
    );
    assert_eq!(holder(&dir), None, "a copy that refused holds no lock");
}

#[test]
fn a_foreground_copy_refuses_to_start_when_its_parent_ignores_sigterm() {
    a_copy_that_no_stop_can_reach_refuses_to_start(&["--exit-after", "1"]);
}

#[test]
fn a_background_copy_refuses_to_start_when_its_parent_ignores_sigterm() {
    a_copy_that_no_stop_can_reach_refuses_to_start(&background_start(HANDSHAKE_BOUND_OF_THE_TESTS));
}

#[test]
fn a_background_start_that_no_stop_can_reach_leaves_the_log_of_the_copy_that_runs_alone() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let log = StateDir::new(dir.clone()).log_path();
    let first = BackgroundStart::make(&turn, &dir);
    assert_eq!(
        first.status.code(),
        Some(0),
        "the first background start worked: {}. Its stderr:\n{}",
        first.status,
        first.errors
    );
    let record = holder(&dir).expect("the first copy holds the lock");
    let before = fs::read_to_string(&log).expect("read the log");

    let mut command = popstop_that_ignores(&[SIGTERM]);
    command
        .arg("--state-dir")
        .arg(&dir)
        .args(background_start(HANDSHAKE_BOUND_OF_THE_TESTS));
    let (status, _, errors) = outcome_of(&mut command);

    assert_eq!(
        status.code(),
        Some(1),
        "a copy that no stop can reach is an error: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(
        errors, SIGTERM_IGNORED_LINES,
        "the refusal names the cause and the next step"
    );
    assert_eq!(
        fs::read_to_string(&log).expect("read the log"),
        before,
        "the start that refused wrote into the log of the copy that runs"
    );
    assert_eq!(
        holder(&dir),
        Some(record),
        "the copy that runs still holds the lock"
    );
}

#[test]
fn a_stop_with_no_copy_says_that_nothing_runs() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");

    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);

    assert_eq!(
        status.code(),
        Some(0),
        "a stop is idempotent, thus a stop with no copy is a success: {status}. Its \
         stderr:\n{errors}"
    );
    assert_eq!(report, "popstop: no copy runs\n");
    assert_eq!(
        errors, "",
        "a stop that finds nothing says nothing on stderr"
    );
}

#[test]
fn a_record_in_a_lock_that_nobody_holds_makes_a_stop_send_no_signal() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");

    // The record of a copy that crashed. The lock file holds it, and no
    // process holds the lock.
    write_the_record(
        &dir,
        &HolderRecord {
            pid: a_pid_that_no_process_has(),
            mode: Mode::Foreground,
            started_at: StartTime::from_unix_micros(1),
        },
    );

    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);

    assert_eq!(
        status.code(),
        Some(0),
        "the lock is the only source of truth, thus an old record is no copy: {status}. Its \
         stderr:\n{errors}"
    );
    assert_eq!(report, "popstop: no copy runs\n");
    assert_eq!(
        errors, "",
        "a stop that finds nothing says nothing on stderr"
    );

    // The same lock file, with a record that names a process which is not
    // popstop. The start time in the record is the start time of that
    // process, thus only the lock rule stands between the record and a signal
    // to somebody else.
    let mut bystander = Bystander::start();
    write_the_record(
        &dir,
        &HolderRecord {
            pid: bystander.pid(),
            mode: Mode::Foreground,
            started_at: start_time(bystander.pid()).expect("the start time of the process"),
        },
    );

    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);

    assert_eq!(
        status.code(),
        Some(0),
        "a record that names another process is no copy either: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(report, "popstop: no copy runs\n");
    assert_eq!(
        errors, "",
        "a stop that finds nothing says nothing on stderr"
    );

    assert!(
        bystander.still_runs_after_a_signal_can_arrive(),
        "the stop sent a signal to a process that is not a copy of popstop"
    );
}

#[test]
fn a_stop_sends_no_signal_to_a_pid_that_another_process_has_now() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");

    // A holder writes its record a moment after it takes the lock, thus a stop
    // can find the record of a copy that crashed in a lock that somebody
    // holds. The system gave the PID of that copy to a process that is not
    // popstop. The PID runs, and its start time is one microsecond before the
    // start time in the record, thus only the identity check stands between
    // the record and a signal to somebody else.
    let mut bystander = Bystander::start();
    let started_at = start_time(bystander.pid()).expect("the start time of the process");
    let record = HolderRecord {
        pid: bystander.pid(),
        mode: Mode::Foreground,
        started_at: StartTime::from_unix_micros(started_at.unix_micros() + 1),
    };
    let guard = acquire(&StateDir::new(dir.clone()), &record).expect("take the lock");

    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);

    assert_eq!(
        status.code(),
        Some(1),
        "a record that names another process is an error while somebody holds the lock: \
         {status}. Its stderr:\n{errors}"
    );
    assert_eq!(
        errors,
        format!("{}\n", stale_record(bystander.pid())),
        "the stop tells the user that the record names another process"
    );
    assert_eq!(report, "", "a stop that refuses writes nothing on stdout");
    assert!(
        bystander.still_runs_after_a_signal_can_arrive(),
        "the stop sent a signal to a process that has the PID of the record now"
    );
    assert_eq!(
        holder(&dir),
        Some(record),
        "a stop that refuses changes nothing in the lock"
    );

    // The lock stays held until the stop and each look after it end.
    drop(guard);
}

#[test]
fn a_stop_ends_a_foreground_copy_and_frees_the_lock() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut copy = Copy::start_in_the_foreground(&turn, &dir);
    device_of_the_ready_lines(&mut copy);

    let (status, report, errors) = ask_in(&turn, &dir, &["--stop"]);

    assert_eq!(
        status.code(),
        Some(0),
        "a stop that ended the copy is a success: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(
        report,
        format!("popstop: the copy stopped (pid {})\n", copy.pid()),
        "story 12: the report comes after the copy is gone, and it names the copy"
    );
    assert_eq!(errors, "", "a stop that worked says nothing on stderr");

    let (ended, stderr) = copy.finish();
    assert_eq!(
        ended.code(),
        Some(0),
        "the copy stops with success: {ended}. Its stderr:\n{stderr}"
    );
    assert_eq!(stderr, "", "a copy that stops says nothing on stderr");
    assert_eq!(holder(&dir), None, "the copy released the lock");

    let (status, report, errors) = ask_in(&turn, &dir, &["--status"]);
    assert_eq!(
        status.code(),
        Some(4),
        "no copy runs after the stop: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(report, "popstop: no copy runs\n");
}

#[test]
fn a_status_with_no_copy_ends_with_the_status_of_no_copy() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");

    let (status, report, errors) = ask_in(&turn, &dir, &["--status"]);

    assert_eq!(
        status.code(),
        Some(4),
        "story 14: a script reads the exit status and not the text, thus no copy gives 4: \
         {status}. Its stderr:\n{errors}"
    );
    assert_eq!(report, "popstop: no copy runs\n");
    assert_eq!(
        errors, "",
        "a status that finds nothing says nothing on stderr"
    );
}

#[test]
fn a_status_names_the_copy_that_runs_its_mode_and_its_device() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut copy = Copy::start_in_the_foreground(&turn, &dir);
    let device = device_of_the_ready_lines(&mut copy);
    let record = holder(&dir).expect("the copy holds the lock");

    let (status, report, errors) = ask_in(&turn, &dir, &["--status"]);

    assert_eq!(
        status.code(),
        Some(0),
        "a status with a copy that runs is a success: {status}. Its stderr:\n{errors}"
    );
    assert_eq!(
        errors, "",
        "a status that finds a copy says nothing on stderr"
    );
    for named in [
        format!("pid {}", copy.pid()),
        "foreground".to_owned(),
        start_time_text(record.started_at),
        format!("\"{device}\""),
    ] {
        assert!(
            report.contains(&named),
            "the status does not name {named:?}:\n{report}"
        );
    }

    // A status looks and changes nothing, thus the copy still plays.
    copy.send(SIGINT);
    let (status, stderr) = copy.finish();
    assert_eq!(
        status.code(),
        Some(0),
        "the copy stops with success after the status: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(holder(&dir), None, "the copy released the lock");
}

#[test]
fn the_help_lists_the_five_exit_statuses_and_hides_the_flags_of_the_tests() {
    let (status, help) = ask(&["--help"]);

    assert!(status.success(), "popstop --help failed: {status}");
    let statuses: Vec<&str> = help
        .lines()
        .skip_while(|line| line.trim() != "Exit status:")
        .skip(1)
        .map_while(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(
        statuses,
        ["0", "1", "2", "3", "4"],
        "the help lists each exit status, in order:\n{help}"
    );
    for hidden in [
        "--state-dir",
        "--exit-after",
        "--background-child",
        HANDSHAKE_BOUND_FLAG,
    ] {
        assert!(
            !help.contains(hidden),
            "the help shows {hidden}, which exists for the tests:\n{help}"
        );
    }

    let (status, _) = ask(&["--no-such-flag"]);
    assert_eq!(
        status.code(),
        Some(2),
        "the help calls 2 a usage error, so an unknown flag ends with 2"
    );
}

#[test]
fn the_version_names_the_build_that_runs() {
    let (status, version) = ask(&["--version"]);

    assert!(status.success(), "popstop --version failed: {status}");
    let opening = format!("popstop {} (", env!("CARGO_PKG_VERSION"));
    let build = version
        .trim_end()
        .strip_prefix(&opening)
        .and_then(|rest| rest.strip_suffix(')'))
        .unwrap_or_else(|| {
            panic!("the version is {version:?}, and not {opening}<hash>, <clean|dirty>)")
        });
    let (hash, state) = build
        .split_once(", ")
        .unwrap_or_else(|| panic!("the version shows no state of the tree: {version:?}"));
    assert!(
        // Only a release build names its commit. Each other build gives `dev`.
        matches!(hash, "dev" | "unknown") || hash.chars().all(|letter| letter.is_ascii_hexdigit()),
        "the version shows the commit {hash:?}, which is no commit hash"
    );
    assert!(
        ["clean", "dirty", "unknown"].contains(&state),
        "the version shows the state {state:?} of the tree"
    );
}

#[test]
fn a_copy_with_a_time_limit_stops_by_itself() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut copy = Copy::start(&turn, &dir, &["--exit-after", "1"]);

    device_of_the_ready_lines(&mut copy);
    let (status, stderr) = copy.finish();

    assert_eq!(
        status.code(),
        Some(0),
        "a copy that reaches its time limit stops with success: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(stderr, "", "a copy that stops says nothing on stderr");
    assert_eq!(holder(&dir), None, "the copy released the lock");
}

#[test]
fn a_second_start_refuses_and_names_the_copy_that_runs() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut first = Copy::start_in_the_foreground(&turn, &dir);
    device_of_the_ready_lines(&mut first);
    let record = holder(&dir).expect("the first copy holds the lock");

    let mut second = Copy::start_in_the_foreground(&turn, &dir);
    let (status, refusal) = second.finish();

    assert_eq!(
        status.code(),
        Some(3),
        "a second start ends with the status of a copy that runs: {status}. Its stderr:\n{refusal}"
    );
    for named in [
        format!("pid {}", first.pid()),
        "foreground".to_owned(),
        start_time_text(record.started_at),
        format!("popstop --stop --state-dir '{}'", dir.display()),
    ] {
        assert!(
            refusal.contains(&named),
            "the refusal does not name {named:?}:\n{refusal}"
        );
    }

    assert!(
        first.still_runs(),
        "the refusal of the second start ended the first copy"
    );
    assert_eq!(
        holder(&dir),
        Some(record),
        "the first copy still holds the lock"
    );

    first.send(SIGINT);
    let (status, stderr) = first.finish();
    assert_eq!(
        status.code(),
        Some(0),
        "the first copy stops with success: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(holder(&dir), None, "the first copy released the lock");
}

#[test]
fn a_foreground_copy_names_its_device_holds_the_lock_and_stops_on_sigint() {
    let turn = DeviceTurn::take();
    let temp = tempfile::tempdir().expect("a temporary directory");
    let dir = temp.path().join("state");
    let mut copy = Copy::start_in_the_foreground(&turn, &dir);

    device_of_the_ready_lines(&mut copy);

    assert_eq!(
        holder(&dir),
        Some(HolderRecord {
            pid: copy.pid(),
            mode: Mode::Foreground,
            started_at: start_time(copy.pid()).expect("the start time of the copy"),
        }),
        "the copy that plays holds the lock, and its record names it"
    );

    copy.send(SIGINT);
    let (status, stderr) = copy.finish();

    assert_eq!(
        status.code(),
        Some(0),
        "Ctrl-C ends a copy with success: {status}. Its stderr:\n{stderr}"
    );
    assert_eq!(stderr, "", "a copy that stops says nothing on stderr");
    assert_eq!(holder(&dir), None, "the copy released the lock");
}
