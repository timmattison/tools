//! End-to-end tests of the signals that stop a run. SIGINT is a cancel request
//! that a question can confirm. SIGHUP and SIGTERM are a final stop.
//!
//! Each test sends its signal in the middle of a real copy, so the copy must
//! not end before the signal. The question that `prcp` asks before it
//! overwrites a file holds the run while the test puts a FIFO at the path of
//! the source. `prcp` then reads its source from the test, and the copy goes on
//! only when the test feeds it. The test puts the source file back at once, so
//! the final check finds the file that it expects.

#![cfg(unix)]
// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![warn(clippy::panic)]
#![deny(clippy::unimplemented)]
#![warn(clippy::cast_possible_truncation)]
#![warn(clippy::cast_sign_loss)]
#![warn(clippy::cast_precision_loss)]
#![deny(clippy::print_stdout)]
#![deny(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "each unwrap and expect here acts on the temporary directory, the pipe, or the terminal that the test just made, or on the spawn of the freshly built binary. A failure of one is a broken harness, not the behavior under test"
)]

use std::ffi::{c_int, CString};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, PipeReader, PipeWriter, Read, Write};
use std::mem::MaybeUninit;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use tempfile::TempDir;

/// Terminal width that every run states, so the layout does not depend on the real terminal.
const TEST_COLUMNS: &str = "80";

/// The variable that sets the number of worker threads of the runtime. A
/// machine with one processor gives the same number.
const WORKER_THREADS: &str = "TOKIO_WORKER_THREADS";

/// The end of the question that `prcp` asks before it overwrites a file.
const OVERWRITE_QUESTION: &str = "Overwrite? (y/N): ";

/// The start of the question that confirms a cancel of the copy.
const CANCEL_QUESTION: &str = "Cancel copy?";

/// The key press that confirms a cancel at [`CANCEL_QUESTION`].
const CTRL_C: &[u8] = b"\x03";

/// The key press that declines a cancel at [`CANCEL_QUESTION`].
const ENTER: &[u8] = b"\r";

/// The exit status of a run that a person canceled.
const CANCEL_STATUS: i32 = 1;

/// What a run says when a person cancels a copy.
const COPY_CANCELLED: &str = "Copy cancelled by user";

/// The exit status of a run that SIGHUP stopped: 128 + 1.
const HANGUP_STATUS: i32 = 129;

/// The exit status of a run that SIGTERM stopped: 128 + 15.
const TERMINATE_STATUS: i32 = 143;

/// What a final stop of a move says when the originals are all there.
const NO_SOURCE_REMOVED: &str = "No source was removed, because the run stopped before the end.";

/// The number of links in the tree of the removal test. A copy of a link writes
/// no data, so the tree is cheap, but its removal takes many system calls.
const LINKS: usize = 5_000;

/// The number of links in the tree of [`cancel_between_two_links`]. The run
/// asks one question for each link.
const ASKED_LINKS: usize = 1_000;

/// What each link of the source tree points to, in [`cancel_between_two_links`].
const NEW_TARGET: &str = "new";

/// What each link at the destination points to before that run.
const OLD_TARGET: &str = "old";

/// The number of bytes in the source file. A FIFO holds more on each system.
const SOURCE_BYTES: usize = 8 * 1024;

/// The number of bytes that `prcp` copied when a test sends its signal.
const FIRST_PART: usize = 1024;

/// A size that a Blake3 check does not read to its end in the time of a test.
/// The file is sparse, so it uses almost no space on the disk.
const ENDLESS_BYTES: u64 = 1 << 40;

/// The shell that starts a run in the background.
const SHELL: &str = "/bin/sh";

/// The script that starts `prcp` as a background job of a terminal, as a person
/// does with `&`. `set -m` gives the job a process group of its own. Standard
/// input is the FIFO of `$ANSWERS`, because a job in the background must not
/// read the terminal. The shell ends with the status of the job.
const IN_THE_BACKGROUND: &str = r#"set -m; "$0" "$@" < "$ANSWERS" & wait "$!""#;

/// The variable that makes [`leader`] do its work. It holds the arguments of
/// `prcp`, one on each line.
const LEADER_ARGUMENTS: &str = "PRCP_TEST_LEADER_ARGUMENTS";

/// The variable that names the file where [`leader`] writes the process number
/// of `prcp`.
const LEADER_PID_FILE: &str = "PRCP_TEST_LEADER_PID_FILE";

/// What [`leader`] writes when it has its terminal again and `prcp` is stopped.
const LEADER_HAS_THE_TERMINAL: &str = "leader: the terminal is mine again";

/// What [`leader`] writes after the end of `prcp`, when the terminal is in raw
/// mode.
const LEFT_IN_RAW_MODE: &str = "leader: prcp left the terminal in raw mode";

/// What [`leader`] writes after the end of `prcp`, when the terminal is in the
/// mode that a shell needs.
const LEFT_IN_LINE_MODE: &str = "leader: prcp left the terminal in line mode";

/// The number that a shell adds to the number of a signal to report a process
/// that the signal ended or stopped.
const SIGNAL_EXIT_BASE: c_int = 128;

/// The pause before the signal of a run that goes into the open of a FIFO. No
/// event shows that open. A signal that comes earlier makes the test weaker, and
/// it cannot make it fail.
const UNTIL_THE_OPEN_BLOCKS: Duration = Duration::from_millis(100);

/// What the destination holds before the run.
const OLD_CONTENT: &[u8] = b"old content";

/// What a different program puts at the destination path during the run.
const REPLACEMENT: &[u8] = b"a complete file of a different program";

/// The length of a file that holds only [`REPLACEMENT`].
const REPLACEMENT_BYTES: u64 = REPLACEMENT.len() as u64;

/// What `prcp` says when it keeps such a file.
const DIFFERENT_FILE: &str = "now holds a different file";

/// The name of the second source file. See [`Other`].
const SECOND_FILE: &str = "second.bin";

/// The name of the directory that holds it. See [`Other::DirectoryBefore`].
const SECOND_DIRECTORY: &str = "second";

/// The mode of the source of that directory. `prcp` gives it to the destination
/// after the last copy.
const SECOND_DIRECTORY_MODE: u32 = 0o700;

/// The mode of the destination of that directory before the run.
const OLD_DIRECTORY_MODE: u32 = 0o755;

/// What the second source file holds.
const SECOND_CONTENT: &[u8] = b"the content of the second file";

/// The mode of the source file. `prcp` gives it to the destination as the last
/// step of the copy.
const SOURCE_MODE: u32 = 0o640;

/// The mode of the destination before the run.
const OLD_MODE: u32 = 0o600;

/// How long a wait lasts. It bounds a hang. No test asserts a duration.
const PATIENCE: Duration = Duration::from_secs(60);

/// How many single bytes the background test feeds after it types a line. A
/// pause of one [`GLANCE`] comes after each byte, and the key listener of `prcp`
/// pauses for 50 ms, so the copy stays open for several looks of the listener.
const BYTES_FOR_THE_LISTENER: usize = 100;

/// The pause between two looks at the run.
const GLANCE: Duration = Duration::from_millis(5);

/// The pause after each byte that [`HeldCopy::feed_until`] feeds. The rest of the
/// source then lasts longer than [`PATIENCE`], which must end the wait first.
const CANCEL_PAUSE: Duration = Duration::from_millis(10);

/// The pause between two tries to type a key. `prcp` changes the mode of the
/// terminal right after a question appears, and a key that comes before that
/// change can get lost.
const TYPE_AGAIN_POLL: Duration = Duration::from_secs(1);

/// Held during each spawn, and while a new terminal or pipe can still leak into
/// a child of a different test. A leaked copy keeps a closed terminal open.
static SPAWN: Mutex<()> = Mutex::new(());

/// What the standard streams of a run are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Streams {
    /// Pipes, in a session with no terminal, as a service runs `prcp`.
    Pipes,
    /// One terminal, which also is the controlling terminal of the run.
    Terminal,
    /// The same terminal, but a shell has it and the run is a job in the background.
    Background,
    /// The same terminal, and the run is the foreground job of [`leader`], which
    /// can move it to the background.
    LeaderJob,
}

/// One run of `prcp`. The process is killed when the test lets it go.
struct Run {
    child: Child,
    /// The end that gives what the run writes. A read of it does not block.
    output: Option<File>,
    /// The end that takes the answers of the test.
    input: Option<File>,
    /// A copy of the end that the run writes its messages to, when that is a pipe.
    pipe: Option<PipeWriter>,
    /// The end of the terminal that a program has. It gives the mode of the
    /// terminal while `child` runs. macOS revokes it at the end of `child`, which
    /// is the session leader.
    terminal: Option<OwnedFd>,
    /// Each byte that the run wrote so far.
    seen: Vec<u8>,
    /// The process of `prcp`, when it is a job of the [`leader`] that `child` is.
    job: Option<libc::pid_t>,
}

impl Drop for Run {
    fn drop(&mut self) {
        // The leader reaps its job only before its own end. So the number of the
        // job is safe to use while the leader runs.
        if let (Some(job), Ok(None)) = (self.job, self.child.try_wait()) {
            // SAFETY: `kill` takes both arguments by value.
            unsafe { libc::kill(job, libc::SIGKILL) };
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Run {
    /// Start `command` with its streams on `streams`, and with each stop signal
    /// at its default action, except the ones of `ignored`.
    fn start(mut command: Command, streams: Streams, ignored: &[c_int]) -> Self {
        stopsignals::testing::start_with_dispositions(&mut command, ignored);
        let _alone = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
        match streams {
            Streams::Pipes => {
                // SAFETY: `setsid` is async-signal-safe, and an error of the
                // system holds only a number, thus the closure does not allocate.
                unsafe {
                    command.pre_exec(|| {
                        if libc::setsid() == -1 {
                            return Err(io::Error::last_os_error());
                        }
                        Ok(())
                    });
                }
                let (reader, writer) = io::pipe().unwrap();
                command
                    .stdin(Stdio::piped())
                    .stderr(writer.try_clone().unwrap());
                let mut child = command.spawn().expect("the prcp binary must start");
                let input = File::from(OwnedFd::from(child.stdin.take().unwrap()));
                Self::new(
                    child,
                    File::from(OwnedFd::from(reader)),
                    input,
                    Some(writer),
                )
            }
            Streams::Terminal | Streams::Background | Streams::LeaderJob => {
                let (master, slave) = open_terminal();
                let terminal = slave.try_clone().unwrap();
                // SAFETY: `login_tty` makes a session, claims the terminal, and
                // copies the descriptor to the three streams. Each step is one
                // system call, and the closure does not allocate.
                unsafe {
                    command.pre_exec(move || {
                        if libc::login_tty(slave.as_raw_fd()) == -1 {
                            return Err(io::Error::last_os_error());
                        }
                        Ok(())
                    });
                }
                let child = command.spawn().expect("the prcp binary must start");
                let input = master.try_clone().unwrap();
                let mut run = Self::new(child, master, input, None);
                run.terminal = Some(terminal);
                run
            }
        }
    }

    /// Hold a started process and the two ends of its streams.
    fn new(child: Child, output: File, input: File, pipe: Option<PipeWriter>) -> Self {
        set_blocking(&output, false);
        Self {
            child,
            output: Some(output),
            input: Some(input),
            pipe,
            terminal: None,
            seen: Vec::new(),
            job: None,
        }
    }

    /// Keep what the run wrote since the last look.
    fn look(&mut self) {
        let mut chunk = [0_u8; 4096];
        while let Some(Ok(count @ 1..)) = self.output.as_mut().map(|end| end.read(&mut chunk)) {
            self.seen.extend(chunk.iter().take(count));
        }
    }

    /// Give what the run wrote so far, as text without ANSI codes.
    fn text(&self) -> String {
        testcolor::strip_ansi(&String::from_utf8_lossy(&self.seen))
    }

    /// Look at the run until `is_done` says yes. `what` names the event.
    fn wait_until(&mut self, what: &str, mut is_done: impl FnMut(&mut Self) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        loop {
            self.look();
            if is_done(self) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "the wait took too long: {what}. The run wrote: {}",
                self.text()
            );
            thread::sleep(GLANCE);
        }
    }

    /// Type `keys` until `is_done` says yes. See [`TYPE_AGAIN_POLL`].
    fn type_until(&mut self, keys: &[u8], what: &str, mut is_done: impl FnMut(&mut Self) -> bool) {
        let mut next = Instant::now();
        self.wait_until(what, |run| {
            if is_done(run) {
                return true;
            }
            if Instant::now() >= next {
                // The run can end between the look and the write.
                let _ = run.input.as_mut().unwrap().write_all(keys);
                next = Instant::now() + TYPE_AGAIN_POLL;
            }
            false
        });
    }

    /// Give the process number of `prcp`.
    fn pid(&self) -> libc::pid_t {
        self.job
            .unwrap_or_else(|| libc::pid_t::try_from(self.child.id()).unwrap())
    }

    /// Send `signal` to the process of `prcp`.
    fn send(&self, signal: c_int) {
        let pid = self.pid();
        // SAFETY: `kill` takes both arguments by value. The process is a child,
        // or the job of a leader that waits for it. No wait reaped it, so the
        // number still belongs to it.
        assert_eq!(unsafe { libc::kill(pid, signal) }, 0, "the signal must go");
    }

    /// Stop the process, send `signals`, and let it continue. All of them then
    /// wait for the process at the same time.
    fn send_together(&self, signals: &[c_int]) {
        self.send(libc::SIGSTOP);
        let pid = libc::pid_t::try_from(self.child.id()).unwrap();
        let mut status = 0;
        // SAFETY: `waitpid` writes one number to a live variable. With
        // `WUNTRACED`, it returns for the stop and does not reap the process.
        let waited = unsafe { libc::waitpid(pid, &raw mut status, libc::WUNTRACED) };
        assert!(
            waited == pid && libc::WIFSTOPPED(status),
            "the run must stop: {}",
            io::Error::last_os_error()
        );
        for &signal in signals {
            self.send(signal);
        }
        self.send(libc::SIGCONT);
    }

    /// Tell whether the process ended.
    fn ended(&mut self) -> bool {
        self.child.try_wait().unwrap().is_some()
    }

    /// Wait until the process ends, and give its status.
    fn wait_for_end(&mut self) -> ExitStatus {
        self.wait_until("the run must end", Self::ended);
        self.look();
        self.child.wait().unwrap()
    }
}

/// Tell whether `terminal` is in raw mode. A shell needs the other mode.
fn is_in_raw_mode(terminal: &impl AsRawFd) -> bool {
    let mut mode = MaybeUninit::<libc::termios>::uninit();
    // SAFETY: `tcgetattr` writes one `termios` to a live variable, and the
    // result says if it did.
    let mode = unsafe {
        let read = libc::tcgetattr(terminal.as_raw_fd(), mode.as_mut_ptr());
        assert_eq!(read, 0, "tcgetattr: {}", io::Error::last_os_error());
        mode.assume_init()
    };
    mode.c_lflag & libc::ICANON == 0
}

/// Set whether a read or a write of `end` blocks.
fn set_blocking(end: &impl AsRawFd, blocking: bool) {
    // SAFETY: `fcntl` with these two commands reads no pointer, and the
    // descriptor is open, because the caller holds its owner.
    let done = unsafe {
        let flags = libc::fcntl(end.as_raw_fd(), libc::F_GETFL);
        let flags = if blocking {
            flags & !libc::O_NONBLOCK
        } else {
            flags | libc::O_NONBLOCK
        };
        libc::fcntl(end.as_raw_fd(), libc::F_SETFL, flags)
    };
    assert_ne!(done, -1, "fcntl: {}", io::Error::last_os_error());
}

/// Open a terminal. Give the end of the person and the end of the program.
fn open_terminal() -> (File, OwnedFd) {
    let (mut master, mut slave): (c_int, c_int) = (-1, -1);
    // SAFETY: `openpty` writes one descriptor to each of the first two pointers,
    // and both point at a live variable. A null pointer asks for the default.
    let result = unsafe {
        libc::openpty(
            &raw mut master,
            &raw mut slave,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    assert_eq!(result, 0, "openpty: {}", io::Error::last_os_error());
    for end in [master, slave] {
        // SAFETY: `fcntl` with `F_SETFD` reads no pointer, and `openpty` just
        // opened the descriptor.
        let flagged = unsafe { libc::fcntl(end, libc::F_SETFD, libc::FD_CLOEXEC) };
        assert_ne!(flagged, -1, "fcntl: {}", io::Error::last_os_error());
    }
    // SAFETY: `openpty` opened both descriptors for this call, and nothing else
    // owns them.
    unsafe { (File::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) }
}

/// Make a FIFO at `path`.
fn make_fifo(path: &Path) {
    let name = CString::new(path.as_os_str().as_bytes()).unwrap();
    // SAFETY: `name` is a C string that lives for the whole call.
    let made = unsafe { libc::mkfifo(name.as_ptr(), 0o600) };
    assert_eq!(made, 0, "mkfifo: {}", io::Error::last_os_error());
}

/// Open the FIFO at `path` for a write. Give `None` until a reader opens it.
fn open_fifo(path: &Path) -> Option<File> {
    OpenOptions::new()
        .write(true)
        .custom_flags(libc::O_NONBLOCK)
        .open(path)
        .ok()
}

/// Write to the pipe `end` until it holds no more, so that the next write of
/// the run blocks.
fn fill_pipe(end: &mut PipeWriter) {
    set_blocking(end, false);
    while end.write(&[b'.'; 512]).is_ok() {}
    // A pipe that has no space for the large part can have space for a message.
    while end.write(b".").is_ok() {}
    set_blocking(end, true);
}

/// What the destination path is before the run.
#[derive(Clone, Copy)]
enum Destination {
    /// A regular file.
    File,
    /// A symlink to a regular file.
    Link,
    /// A FIFO that nobody reads. Its open for a write blocks.
    Fifo,
}

/// What the run copies apart from the file that the test holds. With one more
/// source, the destination argument is a directory. Only the held file has an old
/// destination file, thus only one overwrite question comes.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Other {
    Nothing,
    /// The file [`SECOND_FILE`], after the held file.
    FileAfter,
    /// The directory [`SECOND_DIRECTORY`], which holds [`SECOND_FILE`]. The held
    /// file is then the last entry of the run.
    DirectoryBefore,
}

/// How a test starts its copy.
struct Setup<'a> {
    flags: &'a [&'a str],
    /// The answer to a question that comes before the overwrite question.
    first_answer: &'a [u8],
    streams: Streams,
    ignored: &'a [c_int],
    worker_threads: Option<&'a str>,
    /// Standard output is a pipe that is full and that nobody reads.
    full_stdout: bool,
    destination: Destination,
    other: Other,
}

impl Default for Setup<'_> {
    fn default() -> Self {
        Self {
            flags: &[],
            first_answer: b"",
            streams: Streams::Pipes,
            ignored: &[],
            worker_threads: None,
            full_stdout: false,
            destination: Destination::File,
            other: Other::Nothing,
        }
    }
}

/// A move whose last entry is the held file. With one more source,
/// `--continue-on-error` asks a question first.
fn move_that_ends_with_the_held_file() -> Setup<'static> {
    Setup {
        flags: &["--rm", "-R", "--continue-on-error"],
        first_answer: b"y\n",
        other: Other::DirectoryBefore,
        ..Setup::default()
    }
}

/// A copy of one file over an old file. See [`Other`] for a run that copies one
/// more file.
struct HeldCopy {
    _temp: TempDir,
    /// The end that reads a full standard output. A close of it ends the block.
    _unread: Option<PipeReader>,
    source: PathBuf,
    destination: PathBuf,
    content: Vec<u8>,
    run: Run,
    /// Types into the terminal of the run. Without a terminal, this is standard input.
    keys: Option<File>,
    /// The end of the FIFO that `prcp` reads as its source.
    feed: Option<File>,
    /// The number of bytes that went into `feed`.
    fed: usize,
}

impl HeldCopy {
    /// Start `prcp`, and wait until it asks to overwrite the old file.
    fn at_the_overwrite_question(setup: &Setup<'_>) -> Self {
        let temp = TempDir::new().unwrap();
        // `prcp` names a file by its canonical path, and `/var` of macOS is a link.
        let root = temp.path().canonicalize().unwrap();
        let source = root.join("source.bin");
        let copies = root.join("copies");
        let destination = if setup.other == Other::Nothing {
            root.join("destination.bin")
        } else {
            fs::create_dir(&copies).unwrap();
            copies.join("source.bin")
        };
        let old_file = match setup.destination {
            Destination::File | Destination::Fifo => destination.clone(),
            Destination::Link => root.join("real.bin"),
        };
        let content: Vec<u8> = (b'a'..=b'z').cycle().take(SOURCE_BYTES).collect();
        fs::write(&source, &content).unwrap();
        fs::set_permissions(&source, Permissions::from_mode(SOURCE_MODE)).unwrap();
        if let Destination::Fifo = setup.destination {
            // It gets no old content, because a write to a FIFO blocks.
            make_fifo(&destination);
        } else {
            fs::write(&old_file, OLD_CONTENT).unwrap();
            fs::set_permissions(&old_file, Permissions::from_mode(OLD_MODE)).unwrap();
        }
        if let Destination::Link = setup.destination {
            std::os::unix::fs::symlink(&old_file, &destination).unwrap();
        }

        let mut arguments = setup.flags.to_vec();
        let second = root.join(SECOND_FILE);
        let second_directory = root.join(SECOND_DIRECTORY);
        let paths = match setup.other {
            Other::Nothing => vec![&source, &destination],
            Other::FileAfter => {
                fs::write(&second, SECOND_CONTENT).unwrap();
                vec![&source, &second, &copies]
            }
            Other::DirectoryBefore => {
                let old_directory = copies.join(SECOND_DIRECTORY);
                for (directory, mode) in [
                    (&second_directory, SECOND_DIRECTORY_MODE),
                    (&old_directory, OLD_DIRECTORY_MODE),
                ] {
                    fs::create_dir(directory).unwrap();
                    fs::set_permissions(directory, Permissions::from_mode(mode)).unwrap();
                }
                fs::write(second_directory.join(SECOND_FILE), SECOND_CONTENT).unwrap();
                vec![&second_directory, &source, &copies]
            }
        };
        arguments.extend(paths.iter().map(|path| path.to_str().unwrap()));
        let answers = root.join("answers");
        let pid_file = root.join("pid");
        let mut command = match setup.streams {
            Streams::Background => {
                make_fifo(&answers);
                let mut shell = childenv::fixture_command(SHELL);
                shell.env("ANSWERS", &answers).args([
                    "-c",
                    IN_THE_BACKGROUND,
                    env!("CARGO_BIN_EXE_prcp"),
                ]);
                shell
            }
            Streams::LeaderJob => {
                let mut leader = childenv::fixture_command(std::env::current_exe().unwrap());
                leader
                    .env(LEADER_ARGUMENTS, arguments.join("\n"))
                    .env(LEADER_PID_FILE, &pid_file)
                    .args(["--exact", "leader", "--test-threads=1", "--nocapture"]);
                leader
            }
            Streams::Pipes | Streams::Terminal => {
                childenv::fixture_command(env!("CARGO_BIN_EXE_prcp"))
            }
        };
        if setup.streams != Streams::LeaderJob {
            command.args(&arguments);
        }
        command
            .env("COLUMNS", TEST_COLUMNS)
            .env("TERM", "xterm-256color")
            .env_remove(WORKER_THREADS)
            .stdout(Stdio::null());
        if let Some(count) = setup.worker_threads {
            command.env(WORKER_THREADS, count);
        }
        let unread = setup.full_stdout.then(|| {
            let _alone = SPAWN.lock().unwrap_or_else(PoisonError::into_inner);
            let (reader, mut writer) = io::pipe().unwrap();
            fill_pipe(&mut writer);
            command.stdout(writer);
            reader
        });
        let mut run = Run::start(command, setup.streams, setup.ignored);
        let input = run.input.as_mut().unwrap();
        input.write_all(setup.first_answer).unwrap();
        let keys = input.try_clone().unwrap();
        if setup.streams == Streams::Background {
            run.wait_until("the job must open its answers", |run| {
                let writer = open_fifo(&answers);
                let is_open = writer.is_some();
                run.input = writer.or(run.input.take());
                is_open
            });
        }
        if setup.streams == Streams::LeaderJob {
            run.wait_until(
                "the leader must write the process number of its job",
                |run| {
                    run.job = fs::read_to_string(&pid_file)
                        .ok()
                        .and_then(|line| line.strip_suffix('\n')?.parse().ok());
                    run.job.is_some()
                },
            );
        }
        run.wait_until("prcp must ask to overwrite", |run| {
            run.text().contains(OVERWRITE_QUESTION)
        });
        Self {
            _temp: temp,
            _unread: unread,
            source,
            destination,
            content,
            run,
            keys: Some(keys),
            feed: None,
            fed: 0,
        }
    }

    /// Start `prcp`, and wait until it copied [`FIRST_PART`] and wants more.
    fn in_progress(setup: &Setup<'_>) -> Self {
        let mut copy = Self::with_the_source_open(setup);
        copy.feed_and_wait(FIRST_PART);
        copy
    }

    /// Start `prcp`, allow the overwrite, and wait until it has its source open.
    fn with_the_source_open(setup: &Setup<'_>) -> Self {
        let mut copy = Self::at_the_overwrite_question(setup);
        let aside = copy.source.with_extension("aside");
        fs::rename(&copy.source, &aside).unwrap();
        make_fifo(&copy.source);
        let fifo = copy.source.clone();
        let mut feed = None;
        copy.run
            .type_until(b"y\n", "prcp must open its source", |_| {
                feed = open_fifo(&fifo);
                feed.is_some()
            });
        copy.feed = feed;
        fs::rename(&aside, &copy.source).unwrap();
        copy
    }

    /// Start `prcp`, and wait until the Blake3 check of the held file comes next.
    /// The check cannot come to its end in the time of a test.
    fn in_an_endless_hash_check(setup: &Setup<'_>) -> Self {
        let mut copy = Self::in_progress(setup);
        OpenOptions::new()
            .write(true)
            .open(&copy.destination)
            .unwrap()
            .set_len(ENDLESS_BYTES)
            .unwrap();
        copy.feed_the_rest();
        let destination = copy.destination.clone();
        copy.run.wait_until("the copy must come to its end", |_| {
            fs::metadata(&destination).unwrap().permissions().mode() & 0o777 == SOURCE_MODE
        });
        copy
    }

    /// Rename a complete file of `length` bytes over the destination, as a
    /// different program does. Give the inode number of that file.
    fn replace_destination(&self, length: u64) -> u64 {
        let other = self.destination.with_extension("other");
        fs::write(&other, REPLACEMENT).unwrap();
        let file = OpenOptions::new().write(true).open(&other).unwrap();
        file.set_len(length).unwrap();
        let inode = file.metadata().unwrap().ino();
        fs::rename(&other, &self.destination).unwrap();
        inode
    }

    /// Assert that the run ended with `status`, that it kept the file of
    /// [`Self::replace_destination`], and that it said so.
    fn assert_the_replacement_stays(&mut self, inode: u64, status: i32) {
        let ended = self.run.wait_for_end();
        let text = self.run.text();
        assert_eq!(ended.code(), Some(status), "{ended}. prcp wrote: {text}");
        assert_eq!(
            fs::metadata(&self.destination).ok().map(|node| node.ino()),
            Some(inode),
            "the file of the different program must stay. prcp wrote: {text}"
        );
        let mut start = vec![0; REPLACEMENT.len()];
        File::open(&self.destination)
            .unwrap()
            .read_exact(&mut start)
            .unwrap();
        assert_eq!(start, REPLACEMENT);
        assert!(text.contains(DIFFERENT_FILE), "prcp wrote: {text}");
    }

    /// Move the job of a [`Streams::LeaderJob`] run to the background, and give
    /// one byte to it, which shows that it runs again.
    fn move_to_background(&mut self) {
        self.send_to_background();
        self.feed_and_wait(1);
    }

    /// Stop the job of a [`Streams::LeaderJob`] run, and wait until the leader has
    /// its terminal again. The leader then continues the job in the background.
    fn send_to_background(&mut self) {
        self.run.send(libc::SIGSTOP);
        self.run
            .wait_until("the leader must take its terminal back", |run| {
                run.text().contains(LEADER_HAS_THE_TERMINAL)
            });
    }

    /// Close each copy of the terminal that the test holds, as a closed window does.
    fn close_terminal(&mut self) {
        self.keys = None;
        self.run.input = None;
        self.run.output = None;
        self.run.terminal = None;
    }

    /// Give `count` more bytes of the source to `prcp`.
    fn feed(&mut self, count: usize) {
        self.try_feed(count).unwrap();
    }

    /// [`Self::feed`], for a run that can end before the write.
    fn try_feed(&mut self, count: usize) -> io::Result<()> {
        let end = (self.fed + count).min(self.content.len());
        let part = self.content.get(self.fed..end).unwrap();
        self.feed.as_mut().unwrap().write_all(part)?;
        self.fed = end;
        Ok(())
    }

    /// Give `count` more bytes to `prcp`, and wait until the destination holds
    /// them.
    fn feed_and_wait(&mut self, count: usize) {
        self.feed(count);
        let copied = self.content.get(..self.fed).unwrap();
        let destination = &self.destination;
        self.run
            .wait_until("the destination must hold each byte that prcp got", |_| {
                fs::read(destination).is_ok_and(|bytes| bytes == copied)
            });
    }

    /// Give the rest of the source to `prcp`, and end the source.
    fn feed_the_rest(&mut self) {
        self.feed(SOURCE_BYTES);
        self.feed = None;
    }

    /// Press Ctrl-C as a signal, and wait until `prcp` asks to confirm the
    /// cancel.
    fn cancel(&mut self) {
        self.run.send(libc::SIGINT);
        self.feed_until("prcp must ask to confirm the cancel", |run| {
            run.text().contains(CANCEL_QUESTION)
        });
    }

    /// Wait until `prcp` has its terminal in raw mode. A copy of one file and an
    /// open [`CANCEL_QUESTION`] use that mode.
    fn wait_for_raw_mode(&mut self) {
        self.run
            .wait_until("the terminal must be in raw mode", |run| {
                is_in_raw_mode(run.terminal.as_ref().unwrap())
            });
    }

    /// Decline the cancel at [`CANCEL_QUESTION`], and wait until the copy
    /// continues.
    fn decline_the_cancel(&mut self) {
        // prcp reads nothing at the question, so these bytes arrive only after a no.
        self.feed(FIRST_PART);
        let copied = self.content.get(..self.fed).unwrap();
        let destination = &self.destination;
        self.run
            .type_until(ENTER, "the copy must continue after a no", |_| {
                fs::read(destination).is_ok_and(|bytes| bytes == copied)
            });
    }

    /// Give single bytes to `prcp` until `is_done` says yes. `what` names the
    /// event. `prcp` looks at a cancel request each time that it gets a part of
    /// the source.
    fn feed_until(&mut self, what: &str, mut is_done: impl FnMut(&mut Run) -> bool) {
        let deadline = Instant::now() + PATIENCE;
        while !is_done(&mut self.run) {
            assert!(
                Instant::now() < deadline && self.fed + 1 < SOURCE_BYTES,
                "{what}. The run wrote: {}",
                self.run.text()
            );
            // The run can end between the look and the write.
            if let Err(error) = self.try_feed(1) {
                assert_eq!(error.kind(), io::ErrorKind::BrokenPipe, "{error}");
            }
            thread::sleep(CANCEL_PAUSE);
            self.run.look();
        }
    }

    /// Press Ctrl-C as a signal for a run that cannot use a terminal, and assert
    /// that it cancels and asks nothing.
    fn assert_a_cancel_with_no_question(&mut self) {
        self.run.send(libc::SIGINT);
        self.feed_until("prcp must end", |run| {
            run.ended() || run.text().contains(CANCEL_QUESTION)
        });
        self.run.look();
        let text = self.run.text();
        assert!(
            !text.contains(CANCEL_QUESTION),
            "nobody can answer a question. prcp wrote: {text}"
        );
        self.assert_final_stop(CANCEL_STATUS);
    }

    /// Assert that the run ended with `status`, and that it left no part of the
    /// destination and the whole source.
    fn assert_final_stop(&mut self, status: i32) {
        let ended = self.run.wait_for_end();
        let text = self.run.text();
        assert_eq!(ended.code(), Some(status), "{ended}. prcp wrote: {text}");
        assert!(
            !self.destination.exists(),
            "the partial destination file must be gone. prcp wrote: {text}"
        );
        assert_eq!(
            fs::read(&self.source).unwrap(),
            self.content,
            "the source must stay"
        );
    }

    /// Assert that a canceled run of [`move_that_ends_with_the_held_file`] kept the
    /// source that it copied, and that it said so. Call this after the end of the
    /// run.
    fn assert_the_canceled_move_kept_the_other_source(&self) {
        let text = self.run.text();
        let other = self.source.with_file_name(SECOND_DIRECTORY);
        assert_eq!(
            fs::read(other.join(SECOND_FILE)).ok().as_deref(),
            Some(SECOND_CONTENT),
            "a canceled move must remove no source. prcp wrote: {text}"
        );
        assert!(text.contains(NO_SOURCE_REMOVED), "prcp wrote: {text}");
        assert!(
            text.contains(&format!("Error: {COPY_CANCELLED}")),
            "prcp wrote: {text}"
        );
        let copied = self.destination.with_file_name(SECOND_DIRECTORY);
        assert_eq!(
            fs::metadata(copied).unwrap().permissions().mode() & 0o777,
            OLD_DIRECTORY_MODE,
            "a run that stops early leaves the mode of each directory. prcp wrote: {text}"
        );
    }

    /// Assert that the [`leader`] found its terminal in line mode after the end
    /// of `prcp`. Call this after the end of the run.
    fn assert_line_mode_at_the_end(&self) {
        let text = self.run.text();
        assert!(
            text.contains(LEFT_IN_LINE_MODE) && !text.contains(LEFT_IN_RAW_MODE),
            "the shell of the user must get its terminal back. prcp wrote: {text}"
        );
    }

    /// Assert that the run ended well, and that the destination is complete.
    fn assert_complete(&mut self) {
        let ended = self.run.wait_for_end();
        let text = self.run.text();
        assert_eq!(ended.code(), Some(0), "{ended}. prcp wrote: {text}");
        assert!(
            fs::read(&self.destination).unwrap() == self.content,
            "the destination must be complete. prcp wrote: {text}"
        );
    }
}

/// The session leader of a [`Streams::LeaderJob`] run. In a usual run of the
/// tests, it does nothing.
///
/// It does the job control of an interactive shell, because the `/bin/sh` of macOS
/// did not take its terminal back in these tests. The leader starts `prcp` in the
/// foreground. When `prcp` stops, the leader takes the terminal back and continues
/// `prcp` in the background. When the system suspends `prcp` again, the leader
/// kills it.
///
/// After the end of `prcp`, the leader tells the mode of the terminal, because the
/// terminal of macOS does not live longer than its session leader. The leader ends
/// with the status of `prcp`, or with 128 + the number of the signal that ended or
/// suspended it.
#[test]
fn leader() {
    let Ok(arguments) = std::env::var(LEADER_ARGUMENTS) else {
        return;
    };
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_prcp"));
    command.args(arguments.lines()).process_group(0);
    // SAFETY: each call of the closure is async-signal-safe, and an error of the
    // system holds only a number, thus the closure does not allocate.
    unsafe { command.pre_exec(take_the_terminal) };
    let mut prcp = command.spawn().expect("the prcp binary must start");
    let job = libc::pid_t::try_from(prcp.id()).unwrap();
    fs::write(
        std::env::var_os(LEADER_PID_FILE).unwrap(),
        format!("{job}\n"),
    )
    .unwrap();

    let mut status = wait_for_a_change(job);
    if libc::WIFSTOPPED(status) {
        take_the_terminal().expect("the leader must get its terminal back");
        tell_the_test(LEADER_HAS_THE_TERMINAL);
        // SAFETY: `kill` takes both arguments by value, and no wait reaped the job.
        assert_eq!(unsafe { libc::kill(job, libc::SIGCONT) }, 0);
        status = wait_for_a_change(job);
    }
    let code = if libc::WIFEXITED(status) {
        libc::WEXITSTATUS(status)
    } else if libc::WIFSTOPPED(status) {
        prcp.kill().unwrap();
        SIGNAL_EXIT_BASE + libc::WSTOPSIG(status)
    } else {
        SIGNAL_EXIT_BASE + libc::WTERMSIG(status)
    };
    tell_the_test(if is_in_raw_mode(&io::stdin()) {
        LEFT_IN_RAW_MODE
    } else {
        LEFT_IN_LINE_MODE
    });
    std::process::exit(code);
}

/// Put the process group of this process in the foreground of its terminal, which
/// is standard input. The system suspends a process in the background that does
/// this, unless the process ignores SIGTTOU. Each call here is async-signal-safe.
fn take_the_terminal() -> io::Result<()> {
    // SAFETY: each call takes its arguments by value, and `SIG_IGN` and `SIG_DFL`
    // name no function.
    unsafe {
        libc::signal(libc::SIGTTOU, libc::SIG_IGN);
        let taken = libc::tcsetpgrp(libc::STDIN_FILENO, libc::getpgrp());
        let error = io::Error::last_os_error();
        libc::signal(libc::SIGTTOU, libc::SIG_DFL);
        if taken == -1 {
            return Err(error);
        }
    }
    Ok(())
}

/// Wait until the child `job` ends or stops, and give its wait status.
fn wait_for_a_change(job: libc::pid_t) -> c_int {
    let mut status = 0;
    // SAFETY: `waitpid` writes one number to a live variable.
    let waited = unsafe { libc::waitpid(job, &raw mut status, libc::WUNTRACED) };
    assert_eq!(waited, job, "waitpid: {}", io::Error::last_os_error());
    status
}

/// Write `line` from the leader to its terminal, where the test reads it.
fn tell_the_test(line: &str) {
    let mut out = io::stdout().lock();
    write!(out, "\n{line}\n").unwrap();
    out.flush().unwrap();
}

/// Send `signal` in the middle of a copy, and assert the final stop.
fn assert_that_a_signal_stops_the_copy(signal: c_int, name: &str, status: i32) {
    assert_that_a_signal_stops(
        HeldCopy::in_progress(&Setup::default()),
        signal,
        name,
        status,
    );
}

/// Send `signal` to the run of `copy`, and assert the final stop and its message.
fn assert_that_a_signal_stops(mut copy: HeldCopy, signal: c_int, name: &str, status: i32) {
    copy.run.send(signal);

    copy.assert_final_stop(status);
    let text = copy.run.text();
    assert!(
        !text.contains(CANCEL_QUESTION),
        "a final stop must ask nothing. prcp wrote: {text}"
    );
    let report = format!(
        "prcp stopped because of {name}. prcp removed the incomplete file '{}'.",
        copy.destination.display()
    );
    assert!(text.contains(&report), "prcp wrote: {text}");
}

#[test]
fn a_hangup_removes_the_partial_file_and_asks_nothing() {
    assert_that_a_signal_stops_the_copy(libc::SIGHUP, "SIGHUP", HANGUP_STATUS);
}

#[test]
fn a_terminate_signal_removes_the_partial_file_and_asks_nothing() {
    assert_that_a_signal_stops_the_copy(libc::SIGTERM, "SIGTERM", TERMINATE_STATUS);
}

// At the process limit of the user, the system makes no more threads. It does not
// hold root to that limit, so a run of this test as root shows nothing.
#[cfg(target_os = "linux")]
#[test]
fn a_terminate_signal_removes_the_partial_file_when_the_system_makes_no_thread() {
    let copy = HeldCopy::in_progress(&Setup::default());
    let limit = libc::rlimit {
        rlim_cur: 1,
        rlim_max: 1,
    };
    // SAFETY: `prlimit` reads one limit from a live variable. A null pointer asks
    // for no copy of the old limit.
    let changed = unsafe {
        libc::prlimit(
            copy.run.pid(),
            libc::RLIMIT_NPROC,
            &raw const limit,
            std::ptr::null_mut(),
        )
    };
    assert_eq!(changed, 0, "prlimit: {}", io::Error::last_os_error());

    assert_that_a_signal_stops(copy, libc::SIGTERM, "SIGTERM", TERMINATE_STATUS);
}

// The task that reads the signals gets SIGINT first, and SIGTERM is ready at the
// same time. A wait that drops SIGTERM there loses it in most runs, but not in
// each one. Thus the test does more than one copy.
#[test]
fn a_terminate_signal_that_arrives_with_an_interrupt_is_not_lost() {
    for _ in 0..5 {
        let mut copy = HeldCopy::in_progress(&Setup::default());

        copy.run.send_together(&[libc::SIGINT, libc::SIGTERM]);

        copy.assert_final_stop(TERMINATE_STATUS);
    }
}

#[test]
fn a_terminate_signal_removes_the_file_behind_a_link_and_keeps_the_link() {
    let mut copy = HeldCopy::in_progress(&Setup {
        destination: Destination::Link,
        ..Setup::default()
    });
    let real = copy.destination.with_file_name("real.bin");

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
    let text = copy.run.text();
    assert!(
        fs::symlink_metadata(&copy.destination).is_ok_and(|node| node.is_symlink()),
        "the link of the user must stay. prcp wrote: {text}"
    );
    assert!(
        fs::symlink_metadata(&real).is_err(),
        "the partial file behind the link must be gone. prcp wrote: {text}"
    );
    let report = format!("prcp removed the incomplete file '{}'.", real.display());
    assert!(text.contains(&report), "prcp wrote: {text}");
}

#[test]
fn a_terminate_signal_keeps_a_file_that_replaced_the_destination() {
    let mut copy = HeldCopy::in_progress(&Setup::default());
    let inode = copy.replace_destination(REPLACEMENT_BYTES);

    copy.run.send(libc::SIGTERM);

    copy.assert_the_replacement_stays(inode, TERMINATE_STATUS);
}

#[test]
fn a_cancel_keeps_a_file_that_replaced_the_destination() {
    let mut copy = HeldCopy::in_progress(&Setup::default());
    let inode = copy.replace_destination(REPLACEMENT_BYTES);

    copy.run.send(libc::SIGINT);
    copy.feed_until("prcp must end", Run::ended);

    copy.assert_the_replacement_stays(inode, CANCEL_STATUS);
    let text = copy.run.text();
    assert!(!text.contains("deleted"), "prcp wrote: {text}");
}

// The check can open the file of the test or the file of `prcp`, because no event
// shows the open. Both are too long to come to their end before the signal.
#[test]
fn a_cancel_of_the_hash_check_keeps_a_file_that_replaced_the_destination() {
    let mut copy = HeldCopy::in_an_endless_hash_check(&Setup {
        flags: &["--rm"],
        ..Setup::default()
    });
    let inode = copy.replace_destination(ENDLESS_BYTES);

    copy.run.send(libc::SIGINT);

    copy.assert_the_replacement_stays(inode, CANCEL_STATUS);
}

// A machine with one processor has one worker thread. The key listener must not
// keep the task that reads the signals from it. The listener needs a terminal,
// because it ends at once without one.
#[test]
fn a_terminate_signal_stops_a_run_that_has_one_worker_thread() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Terminal,
        worker_threads: Some("1"),
        ..Setup::default()
    });

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
}

#[test]
fn a_terminate_signal_gives_the_terminal_back() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::LeaderJob,
        ..Setup::default()
    });
    copy.wait_for_raw_mode();

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
    copy.assert_line_mode_at_the_end();
}

// This test also passes without the final stop. It fails after a plain
// registration of SIGHUP, which replaces the ignored signal with a handler.
#[test]
fn a_hangup_that_the_parent_ignores_does_not_stop_the_copy() {
    let mut copy = HeldCopy::in_progress(&Setup {
        ignored: &[libc::SIGHUP],
        ..Setup::default()
    });

    copy.run.send(libc::SIGHUP);
    for _ in 0..5 {
        copy.feed_and_wait(FIRST_PART);
    }
    copy.feed_the_rest();

    copy.assert_complete();
}

// `crossterm` never returns from a read of a closed terminal, and each write to
// that terminal fails. Neither one can stop a run whose parent ignores the hangup.
#[test]
fn a_closed_terminal_does_not_stop_a_move_whose_parent_ignores_the_hangup() {
    let mut copy = HeldCopy::in_progress(&Setup {
        flags: &["--rm"],
        streams: Streams::Terminal,
        ignored: &[libc::SIGHUP],
        ..Setup::default()
    });

    copy.close_terminal();
    copy.feed_and_wait(FIRST_PART);
    copy.feed_the_rest();

    copy.assert_complete();
    assert!(!copy.source.exists(), "the move must remove its source");
}

// The system suspends a job in the background that changes the mode of its
// terminal or reads it. A shell that exits sends SIGTERM to a suspended job, and
// `nohup` does not protect from that signal.
#[test]
fn a_run_in_the_background_does_not_touch_the_terminal() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Background,
        ..Setup::default()
    });

    let keys = copy.keys.as_mut().unwrap();
    keys.write_all(b"a line for the shell\n").unwrap();
    for _ in 0..BYTES_FOR_THE_LISTENER {
        copy.feed_and_wait(1);
        thread::sleep(GLANCE);
    }
    copy.feed_the_rest();

    copy.assert_complete();
}

// A copy of one file is in raw mode. The system suspends a job in the background
// that changes the mode of its terminal, and the stop gives the terminal back.
#[test]
fn a_terminate_signal_stops_a_run_that_went_to_the_background_in_raw_mode() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::LeaderJob,
        ..Setup::default()
    });
    copy.move_to_background();

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
}

// The end of the copy also gives the terminal back.
#[test]
fn a_run_that_went_to_the_background_in_raw_mode_completes() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::LeaderJob,
        ..Setup::default()
    });
    copy.move_to_background();

    copy.feed_the_rest();

    copy.assert_complete();
}

#[test]
fn a_closed_terminal_removes_the_partial_file() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Terminal,
        ..Setup::default()
    });

    copy.close_terminal();

    copy.assert_final_stop(HANGUP_STATUS);
}

#[test]
fn a_terminate_signal_at_the_overwrite_question_keeps_the_old_file() {
    let mut copy = HeldCopy::at_the_overwrite_question(&Setup::default());

    copy.run.send(libc::SIGTERM);

    let ended = copy.run.wait_for_end();
    let text = copy.run.text();
    assert_eq!(ended.code(), Some(TERMINATE_STATUS), "{ended}: {text}");
    assert_eq!(fs::read(&copy.destination).unwrap(), OLD_CONTENT);
    assert!(!text.contains("removed"), "prcp wrote: {text}");
}

#[test]
fn a_terminate_signal_at_the_cancel_question_removes_the_partial_file() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Terminal,
        ..Setup::default()
    });
    copy.cancel();
    assert!(
        copy.destination.exists(),
        "the question must come before the removal"
    );

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
}

// With no terminal, `crossterm` fails each poll at once. A question there gets
// no answer, and a loop that waits for one uses a full processor.
#[test]
fn an_interrupt_with_no_terminal_cancels_the_copy_and_asks_nothing() {
    let mut copy = HeldCopy::in_progress(&Setup::default());

    copy.assert_a_cancel_with_no_question();
}

#[test]
fn a_canceled_move_says_that_it_removed_no_source() {
    let mut copy = HeldCopy::in_progress(&Setup {
        flags: &["--rm"],
        ..Setup::default()
    });

    copy.assert_a_cancel_with_no_question();

    let text = copy.run.text();
    assert!(text.contains(NO_SOURCE_REMOVED), "prcp wrote: {text}");
}

// No entry comes after the last file, so no look before a next entry finds the
// cancel.
#[test]
fn a_cancel_during_the_copy_of_the_last_file_of_a_move_removes_no_source() {
    let mut copy = HeldCopy::in_progress(&move_that_ends_with_the_held_file());

    copy.assert_a_cancel_with_no_question();

    copy.assert_the_canceled_move_kept_the_other_source();
}

#[test]
fn a_cancel_during_the_hash_check_of_the_last_file_of_a_move_removes_no_source() {
    let mut copy = HeldCopy::in_an_endless_hash_check(&move_that_ends_with_the_held_file());

    copy.run.send(libc::SIGINT);

    copy.assert_final_stop(CANCEL_STATUS);
    copy.assert_the_canceled_move_kept_the_other_source();
}

// The keys of the terminal are for a different program, and `kill -INT` of a
// job asks it to end.
#[test]
fn an_interrupt_in_the_background_cancels_the_copy_and_asks_nothing() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::LeaderJob,
        ..Setup::default()
    });
    copy.move_to_background();

    copy.assert_a_cancel_with_no_question();
}

#[test]
fn a_run_that_goes_to_the_background_at_the_cancel_question_cancels() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::LeaderJob,
        ..Setup::default()
    });
    copy.cancel();
    // prcp enters raw mode after it writes the question. The system suspends a run
    // that goes to the background before that change and then makes it.
    copy.wait_for_raw_mode();

    copy.send_to_background();

    copy.assert_final_stop(CANCEL_STATUS);
}

// The copy gives the mode of the source to the destination as its last step, so
// that mode shows that the Blake3 check comes next. The test made the destination
// longer, so that check cannot end before the signal.
#[test]
fn a_terminate_signal_during_the_hash_check_removes_the_unverified_file() {
    let mut copy = HeldCopy::in_an_endless_hash_check(&Setup {
        flags: &["--rm"],
        ..Setup::default()
    });

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
    let text = copy.run.text();
    assert!(text.contains(NO_SOURCE_REMOVED), "prcp wrote: {text}");
}

// The full pipe holds the run at the line that reports the move.
#[test]
fn a_terminate_signal_after_the_removal_ends_the_run_and_reports_no_kept_source() {
    let mut copy = HeldCopy::in_progress(&Setup {
        flags: &["--rm"],
        full_stdout: true,
        ..Setup::default()
    });
    copy.feed_the_rest();
    let source = copy.source.clone();
    copy.run
        .wait_until("the move must remove its source", |_| !source.exists());

    copy.run.send(libc::SIGTERM);

    let ended = copy.run.wait_for_end();
    let text = copy.run.text();
    assert_eq!(ended.code(), Some(TERMINATE_STATUS), "{ended}: {text}");
    assert_eq!(fs::read(&copy.destination).unwrap(), copy.content);
    assert!(!text.contains(NO_SOURCE_REMOVED), "prcp wrote: {text}");
}

// The signal goes out when the first original is gone. The run can come to its
// end before the signal arrives, and it then exits with 0. In each case, all of
// the originals must be gone, so the speed of the machine cannot fail the test.
#[test]
fn a_terminate_signal_during_the_removal_lets_the_removal_finish() {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("source");
    let destination = temp.path().join("destination");
    fs::create_dir(&source).unwrap();
    for number in 0..LINKS {
        std::os::unix::fs::symlink("nowhere", source.join(format!("{number:04}"))).unwrap();
    }
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_prcp"));
    command
        .env("COLUMNS", TEST_COLUMNS)
        .stdout(Stdio::null())
        .args(["--rm", "-R", "-q", "-y"])
        .arg(&source)
        .arg(&destination);
    let mut run = Run::start(command, Streams::Pipes, &[]);
    let first = source.join("0000");
    let deadline = Instant::now() + PATIENCE;
    while fs::symlink_metadata(&first).is_ok() {
        assert!(Instant::now() < deadline, "the move must remove its source");
        thread::yield_now();
    }

    run.send(libc::SIGTERM);

    let ended = run.wait_for_end();
    let text = run.text();
    assert!(
        matches!(ended.code(), Some(0 | TERMINATE_STATUS)),
        "{ended}: {text}"
    );
    let kept = fs::read_dir(&source).map_or(0, Iterator::count);
    assert_eq!(kept, 0, "the removal must finish. prcp wrote: {text}");
    assert!(!source.exists(), "the directory must be gone too: {text}");
    assert_eq!(fs::read_dir(&destination).unwrap().count(), LINKS);
}

/// What a run did that got SIGINT between two links of its plan.
struct CanceledLinks {
    status: ExitStatus,
    text: String,
    /// The number of destination links that the run replaced.
    replaced: usize,
}

/// Copy a tree of links over a tree of old links, send SIGINT at the first
/// overwrite question, and give `answer` to each question.
fn cancel_between_two_links(answer: &[u8]) -> CanceledLinks {
    let temp = TempDir::new().unwrap();
    let source = temp.path().join("source");
    let destination = temp.path().join("destination");
    let landing = destination.join("source");
    fs::create_dir(&source).unwrap();
    fs::create_dir_all(&landing).unwrap();
    for number in 0..ASKED_LINKS {
        let name = format!("{number:04}");
        std::os::unix::fs::symlink(NEW_TARGET, source.join(&name)).unwrap();
        std::os::unix::fs::symlink(OLD_TARGET, landing.join(&name)).unwrap();
    }
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_prcp"));
    command
        .env("COLUMNS", TEST_COLUMNS)
        .stdout(Stdio::null())
        .args(["-R", "-q"])
        .arg(&source)
        .arg(&destination);
    let mut run = Run::start(command, Streams::Pipes, &[]);
    let questions = |run: &Run| run.text().matches(OVERWRITE_QUESTION).count();
    run.wait_until("prcp must ask before it overwrites", |run| {
        questions(run) > 0
    });

    run.send(libc::SIGINT);

    // The signal reaches the flag of `prcp` through a different thread, and no
    // event shows that. The run asks at each link, thus it cannot come to its
    // end before the signal does, also on a slow machine.
    let mut answered = 0;
    run.wait_until("the run must end", |run| {
        if questions(run) > answered {
            // The run can end between the look and the write.
            let _ = run.input.as_mut().unwrap().write_all(answer);
            answered += 1;
        }
        run.ended()
    });
    let status = run.wait_for_end();
    let replaced = (0..ASKED_LINKS)
        .filter(|number| {
            let link = landing.join(format!("{number:04}"));
            fs::read_link(link).unwrap() == Path::new(NEW_TARGET)
        })
        .count();
    CanceledLinks {
        status,
        text: run.text(),
        replaced,
    }
}

#[test]
fn an_interrupt_between_two_links_ends_the_run_with_a_failure() {
    let CanceledLinks {
        status,
        text,
        replaced,
    } = cancel_between_two_links(b"y\n");

    assert_eq!(status.code(), Some(CANCEL_STATUS), "{status}: {text}");
    assert_eq!(
        text.matches(COPY_CANCELLED).count(),
        1,
        "prcp wrote: {text}"
    );
    assert!(replaced < ASKED_LINKS, "the run must stop before the end");
}

#[test]
fn a_cancel_between_two_links_still_lists_the_failures() {
    let CanceledLinks { status, text, .. } = cancel_between_two_links(b"n\n");

    assert_eq!(status.code(), Some(CANCEL_STATUS), "{status}: {text}");
    assert!(text.contains("Failures ("), "prcp wrote: {text}");
    assert!(
        text.contains("Skipped (destination exists)"),
        "prcp wrote: {text}"
    );
    assert_eq!(
        text.matches(COPY_CANCELLED).count(),
        1,
        "prcp wrote: {text}"
    );
}

#[test]
fn an_interrupt_that_the_person_declines_does_not_stop_the_copy() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Terminal,
        ..Setup::default()
    });
    copy.cancel();

    copy.decline_the_cancel();
    // The pause key of a copy of one file needs raw mode.
    assert!(
        is_in_raw_mode(copy.run.terminal.as_ref().unwrap()),
        "the copy must get its raw mode back. prcp wrote: {}",
        copy.run.text()
    );
    copy.feed_the_rest();

    copy.assert_complete();
}

// A run of more than one file starts in line mode, and no guard gives the
// terminal back after the question.
#[test]
fn a_declined_cancel_of_two_files_gives_the_terminal_back() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::LeaderJob,
        other: Other::FileAfter,
        ..Setup::default()
    });
    copy.cancel();

    copy.decline_the_cancel();
    copy.feed_the_rest();

    copy.assert_complete();
    copy.assert_line_mode_at_the_end();
    assert_eq!(
        fs::read(copy.destination.with_file_name(SECOND_FILE)).unwrap(),
        SECOND_CONTENT
    );
}

#[test]
fn an_interrupt_that_the_person_confirms_removes_the_partial_file() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Terminal,
        ..Setup::default()
    });
    copy.cancel();

    copy.run.type_until(CTRL_C, "the run must end", Run::ended);

    copy.assert_final_stop(1);
}

// In raw mode, the terminal does not add a carriage return to a line feed. The
// next line then starts in the middle of the screen.
#[test]
fn a_confirmed_cancel_reports_in_line_mode() {
    let mut copy = HeldCopy::in_progress(&Setup {
        streams: Streams::Terminal,
        ..Setup::default()
    });
    copy.cancel();

    copy.run.type_until(CTRL_C, "the run must end", Run::ended);

    copy.assert_final_stop(CANCEL_STATUS);
    let text = copy.run.text();
    let report = format!(
        "prcp removed the incomplete file '{}'.\r\n",
        copy.destination.display()
    );
    assert!(text.contains(&report), "prcp wrote: {text:?}");
}

// The open of a FIFO for a write blocks until a reader comes. The run holds the
// lock of the final stop during that open.
#[test]
fn a_terminate_signal_stops_a_run_that_blocks_in_the_open_of_its_destination() {
    let mut copy = HeldCopy::with_the_source_open(&Setup {
        destination: Destination::Fifo,
        ..Setup::default()
    });
    thread::sleep(UNTIL_THE_OPEN_BLOCKS);

    copy.run.send(libc::SIGTERM);

    let ended = copy.run.wait_for_end();
    let text = copy.run.text();
    assert_eq!(ended.code(), Some(TERMINATE_STATUS), "{ended}: {text}");
    assert!(
        fs::symlink_metadata(&copy.destination).is_ok_and(|node| node.file_type().is_fifo()),
        "the FIFO of the user must stay. prcp wrote: {text}"
    );
    assert_eq!(
        fs::read(&copy.source).unwrap(),
        copy.content,
        "the source must stay"
    );
}

/// Give the signals that the thread of the directory `task` of `/proc` blocks. The
/// lowest bit stands for signal 1. Give `None` for a thread that ended.
#[cfg(target_os = "linux")]
fn blocked_signals(task: &Path) -> Option<u64> {
    let status = fs::read_to_string(task.join("status")).ok()?;
    let mask = status.lines().find_map(|line| line.strip_prefix("SigBlk:"));
    u64::from_str_radix(mask?.trim(), 16).ok()
}

// The system gives a signal of a process to its main thread, unless that thread
// blocks the signal. A main thread that waits for a stalled mount runs no handler,
// so the signal then has no effect. A test cannot stall a mount, so this test
// reads the masks of the threads.
//
// SIGCONT obeys the same rule. When it continues a suspended process, macOS wakes
// only the thread that takes it, thus that thread must hold the pending signal.
#[cfg(target_os = "linux")]
#[test]
fn the_main_thread_leaves_each_stop_signal_to_a_different_thread() {
    let copy = HeldCopy::in_progress(&Setup::default());
    let tasks = PathBuf::from(format!("/proc/{}/task", copy.run.pid()));
    let main = tasks.join(copy.run.pid().to_string());
    let others: Vec<PathBuf> = fs::read_dir(&tasks)
        .unwrap()
        .map(|task| task.unwrap().path())
        .filter(|task| *task != main)
        .collect();

    for signal in stopsignals::STOP_SIGNALS.into_iter().chain([libc::SIGCONT]) {
        let bit = 1_u64 << (signal - 1);
        assert_ne!(
            blocked_signals(&main).unwrap() & bit,
            0,
            "the main thread must block signal {signal}"
        );
        assert!(
            others
                .iter()
                .filter_map(|task| blocked_signals(task))
                .any(|blocked| blocked & bit == 0),
            "a different thread must take signal {signal}"
        );
    }
}

// The run must end also when nobody reads what it writes.
#[test]
fn a_message_that_nobody_reads_does_not_stop_the_end_of_the_run() {
    let mut copy = HeldCopy::in_progress(&Setup::default());
    let _unread = copy.run.output.take();
    fill_pipe(copy.run.pipe.as_mut().unwrap());

    copy.run.send(libc::SIGTERM);

    copy.assert_final_stop(TERMINATE_STATUS);
}
