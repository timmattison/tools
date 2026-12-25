// `println!` and `eprintln!` panic when the terminal is gone, and a panic can
// stop the save. A message goes through `tell`, or it ignores its error.
#![deny(clippy::print_stdout, clippy::print_stderr)]

use anyhow::{Context, Result};
use crossterm::{terminal, tty::IsTty};
use portable_pty::{native_pty_system, Child, CommandBuilder, ExitStatus, MasterPty, PtySize};
use std::ffi::c_int;
use std::fs::File;
use std::io::{self, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
use termvideo::{Event, EventType};

use crate::screen::Screen;
use crate::{get_timestamp, Recording};

/// The byte of Ctrl-C, which makes a line editor drop its line, in each of its
/// modes.
const DROP_LINE: u8 = 0x03;

/// The byte of Ctrl-U, which removes the line that a terminal collects.
const KILL_LINE: u8 = 0x15;

/// The byte of Ctrl-D, which ends the input of a program on a terminal.
const END_OF_INPUT: u8 = 0x04;

/// The pause before each look that can send the end of the input.
const END_OF_INPUT_PAUSE: Duration = Duration::from_secs(1);

/// The time that a line editor gets to drop its line. A Ctrl-C also discards
/// the input that the editor did not read, thus the next key waits.
const DROP_LINE_PAUSE: Duration = Duration::from_millis(200);

/// The time between two looks at the recorded program.
const GLANCE: Duration = Duration::from_millis(50);

/// The pause before a read that must try again.
const RETRY_PAUSE: Duration = Duration::from_millis(10);

/// The time that the recorded program and its foreground command get to end
/// after a SIGHUP, for example to save a history. After this time, each gets a
/// SIGKILL.
const HANGUP_GRACE: Duration = Duration::from_secs(3);

/// The longest wait for that end after a SIGKILL. The wait has no end when
/// `beta` has no permission to signal a process.
const KILL_GRACE: Duration = Duration::from_secs(1);

/// The longest wait for the last output of a program that ended, and then for
/// the terminal to take it. The output has no end when a process that the
/// program left behind holds the terminal open. The terminal can be slow, or it
/// can take no output.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);

/// The longest wait for the write of the last message. The write blocks when
/// the terminal takes no output.
const MESSAGE_GRACE: Duration = Duration::from_secs(1);

// Guard to ensure raw mode is disabled on drop
struct RawModeGuard;

impl Drop for RawModeGuard {
    fn drop(&mut self) {
        let _ = terminal::disable_raw_mode();
    }
}

/// Turns the bytes of one stream of a terminal into the text of its events.
#[derive(Default)]
struct TextDecoder {
    /// The first bytes of a character that the last part did not complete.
    rest: Vec<u8>,
}

impl TextDecoder {
    /// Gives the text of `bytes`, the next part of the stream. An invalid
    /// sequence becomes U+FFFD. A character that `bytes` does not complete
    /// stays for the next part, so the text can be empty.
    fn decode(&mut self, bytes: &[u8]) -> String {
        self.rest.extend_from_slice(bytes);
        let incomplete = self
            .rest
            .utf8_chunks()
            .last()
            .map(|chunk| chunk.invalid())
            .filter(|end| std::str::from_utf8(end).is_err_and(|e| e.error_len().is_none()))
            .map_or(0, <[u8]>::len);
        let next = self.rest.split_off(self.rest.len() - incomplete);
        let whole = std::mem::replace(&mut self.rest, next);
        String::from_utf8_lossy(&whole).into_owned()
    }

    /// Gives the text of what stays when the stream ends.
    fn finish(self) -> String {
        String::from_utf8_lossy(&self.rest).into_owned()
    }
}

struct RecordingSession {
    output_path: PathBuf,
    compress: bool,
    recording: Arc<Mutex<Recording>>,
    start_time: Instant,
}

impl RecordingSession {
    fn new(output_path: PathBuf, compress: bool, width: u16, height: u16, command: String) -> Self {
        let recording = Recording {
            version: 2,
            width,
            height,
            timestamp: get_timestamp(),
            duration: 0.0,
            command,
            title: format!("Terminal recording at {}", chrono::Local::now()),
            env: std::collections::HashMap::new(),
            chapters: Vec::new(),
            annotations: Vec::new(),
            zooms: Vec::new(),
            events: Vec::new(),
        };

        Self {
            output_path,
            compress,
            recording: Arc::new(Mutex::new(recording)),
            start_time: Instant::now(),
        }
    }

    /// Adds an event, when `data` holds text.
    fn add_event(&self, event_type: EventType, data: String) {
        if data.is_empty() {
            return;
        }
        let elapsed = self.start_time.elapsed().as_secs_f64();
        let event = Event {
            time: elapsed,
            event_type,
            data,
        };

        let mut recording = self.recording.lock().unwrap_or_else(|e| e.into_inner());
        recording.events.push(event);
        recording.duration = elapsed;
    }

    fn save(&self) -> Result<()> {
        let recording = self.recording.lock().unwrap_or_else(|e| e.into_inner());

        let file = File::create(&self.output_path)?;
        write_recording(file, &recording, self.compress)
    }
}

/// Writes `recording` to `file`, as gzip when `compress` is true.
///
/// # Errors
///
/// Returns the error of the serialization or of a write to `file`.
fn write_recording(file: impl Write, recording: &Recording, compress: bool) -> Result<()> {
    if compress {
        let mut encoder = flate2::write::GzEncoder::new(file, flate2::Compression::default());
        serde_json::to_writer(&mut encoder, recording)?;
        // A drop writes the rest and ignores its error.
        encoder.finish()?;
    } else {
        let mut writer = BufWriter::new(file);
        serde_json::to_writer_pretty(&mut writer, recording)?;
        writer.flush()?;
    }

    Ok(())
}

/// How a recording ended.
struct Ending {
    /// The signal that stopped the recording, if a signal stopped it.
    stopped_by: Option<c_int>,
    /// The exit status of the recorded program. `None` when the program did not
    /// end, also after a SIGKILL.
    status: Option<ExitStatus>,
}

/// The name of the thread that reads the stop signals.
const SIGNAL_THREAD_NAME: &str = "beta-signals";

/// Starts a thread that sends each stop signal of `beta` to `stop`.
///
/// # Errors
///
/// Returns an error when the system does not register a signal. That signal
/// can then end `beta` with no recording.
fn report_stop_signals(stop: Sender<c_int>) -> Result<()> {
    stopsignals::read_in_thread(SIGNAL_THREAD_NAME, move |signal| {
        // No receiver means that the recording is over, thus nothing to stop.
        let _ = stop.send(signal);
    })
    .context("Failed to read the signals that stop a recording")
}

/// Starts a thread that copies the output of the recorded program from `reader`
/// to the recording and to `screen`, until the output ends. Then it closes
/// `screen`.
///
/// The program waits for a terminal that is slower than its output, until
/// [`Screen::stop_waiting`]. The recording gets each part first.
fn record_output(
    session: Arc<RecordingSession>,
    mut reader: Box<dyn Read + Send>,
    screen: Arc<Screen>,
) -> JoinHandle<()> {
    thread::spawn(move || {
        let mut buffer = vec![0; 4096];
        let mut decoder = TextDecoder::default();
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break, // EOF
                Ok(n) => {
                    session.add_event(EventType::Output, decoder.decode(&buffer[..n]));
                    screen.show(buffer[..n].to_vec(), RETRY_PAUSE);
                }
                Err(e) if is_temporary(&e) => thread::sleep(RETRY_PAUSE),
                Err(e) => {
                    tell(&format!("Error reading from PTY: {e}"));
                    break;
                }
            }
        }
        session.add_event(EventType::Output, decoder.finish());
        screen.close();
    })
}

/// The terminal of the recorded program, which two threads look at. Each lock
/// is for one call only.
type Master = Arc<Mutex<Box<dyn MasterPty + Send>>>;

/// How the recorded program reads its terminal now.
#[derive(Clone, Copy)]
enum Reading {
    /// The terminal collects lines.
    Lines {
        /// The process group of the program is in the foreground. A command of
        /// an interactive shell has a process group of its own, but a command
        /// of a script does not.
        for_program: bool,
    },
    /// The program reads single keys, and its process group is in the
    /// foreground, for example a shell at its prompt. A script has no job
    /// control, so a command of a script is also in this state.
    Prompt,
    /// A different process group is in the foreground and reads single keys,
    /// for example an editor or a second shell.
    ForegroundKeys,
}

/// Gives how the program `program` reads `master`, its terminal. Gives `None`
/// when the terminal is gone.
fn reading(master: &Master, program: Option<u32>) -> Option<Reading> {
    let lock = || master.lock().unwrap_or_else(|e| e.into_inner());
    let termios = lock().get_termios()?;
    let foreground = lock().process_group_leader();
    // The program leads a session, so the ID of its group is its process ID.
    let for_program = foreground.and_then(|group| u32::try_from(group).ok()) == program;
    Some(if termios.local_flags.bits() & libc::ICANON != 0 {
        Reading::Lines { for_program }
    } else if for_program {
        Reading::Prompt
    } else {
        Reading::ForegroundKeys
    })
}

/// What the end of the input of `beta` means.
enum InputEnd {
    /// The input is a pipe. The program gets a newline and the end of its
    /// input, from the drop of its writer.
    Pipe,
    /// The terminal closed. The recording stops, and nothing is typed.
    Hangup,
    /// The terminal closed, and the parent of `beta` set SIGHUP to ignore. The
    /// program gets the end of its input again and again, until `beta` exits.
    /// The values find how the program reads its terminal.
    IgnoredHangup {
        master: Master,
        program: Option<u32>,
    },
}

impl InputEnd {
    /// Finds the meaning of the end of standard input. `master` is the terminal
    /// of the recorded program, and `program` is its process ID.
    fn of_stdin(master: &Master, program: Option<u32>) -> Self {
        if !io::stdin().is_tty() {
            Self::Pipe
        } else if stopsignals::signals_to_read().contains(&libc::SIGHUP) {
            Self::Hangup
        } else {
            Self::IgnoredHangup {
                master: Arc::clone(master),
                program,
            }
        }
    }
}

/// The keys that the program can hold, because the user typed them but did not
/// submit them.
#[derive(Default)]
struct UnsubmittedKeys {
    /// A key came while a line editor or a command with a process group of its
    /// own had the terminal, so the program can be a shell. No Enter clears this,
    /// because a shell can hold the first lines of an unfinished command. It also
    /// reads the lines that came during its own work, for example during a
    /// command substitution, and those look like lines for a script.
    in_shell: bool,
    /// The last line that the terminal collected for the program has no Enter.
    in_line: bool,
}

impl UnsubmittedKeys {
    /// Adds `part`, keys that the program gets while it reads its terminal as
    /// `reading` says.
    fn add(&mut self, part: &[u8], reading: Option<Reading>) {
        if matches!(reading, Some(Reading::Lines { for_program: true })) {
            self.in_line = !part.ends_with(b"\r") && !part.ends_with(b"\n");
        } else {
            self.in_shell = true;
        }
    }

    /// Tells whether the program can hold such a key.
    fn any(&self) -> bool {
        self.in_shell || self.in_line
    }
}

/// Starts a thread that copies `keys` to `writer`, the input of the recorded
/// program. At the end of `keys`, it does what `end` says.
///
/// A write that fails stops the thread.
fn forward_input(mut writer: Box<dyn Write + Send>, keys: Receiver<Vec<u8>>, end: InputEnd) {
    thread::spawn(move || {
        let mut unsubmitted = UnsubmittedKeys::default();
        let written = keys.iter().try_for_each(|data| {
            if let InputEnd::IgnoredHangup { master, program } = &end {
                // Before the write, because the keys can change the reading.
                unsubmitted.add(&data, reading(master, *program));
            }
            writer.write_all(&data).and_then(|()| writer.flush())
        });
        if let Err(e) = written {
            tell(&format!("Failed to write to PTY: {e}"));
        } else {
            match end {
                // The drop of the writer types a newline and the end of the input.
                InputEnd::Pipe => return,
                InputEnd::Hangup => {}
                InputEnd::IgnoredHangup { master, program } => {
                    type_end_of_input(&mut writer, unsubmitted.any(), || reading(&master, program));
                }
            }
        }
        // The newline of the drop runs a half-typed line. The terminal of a
        // person does not do that when it closes.
        std::mem::forget(writer);
    });
}

/// Types the end of the input into `writer` until a write fails, or until
/// `look` finds no terminal. A half-typed line goes away first, so it does not
/// run. A command that reads single keys gets no key when it has a process group
/// of its own in the foreground.
///
/// `unsubmitted` tells whether the program can hold keys that the user typed but
/// did not submit. If it cannot, a program in [`Reading::Prompt`] gets only the
/// Ctrl-D, because a Ctrl-C can interrupt a whole script.
///
/// A closed terminal gives the end of the input to each read. Thus one send is
/// not sufficient, because a command in the foreground can take it.
fn type_end_of_input(
    writer: &mut impl Write,
    unsubmitted: bool,
    look: impl Fn() -> Option<Reading>,
) {
    let mut send = |keys: &[u8]| writer.write_all(keys).and_then(|()| writer.flush());
    loop {
        // The program first uses the keys that the user typed.
        thread::sleep(END_OF_INPUT_PAUSE);
        let sent = match look() {
            None => break,
            // No Ctrl-C here, because it ends the command in the foreground.
            Some(Reading::Lines { .. }) => send(&[KILL_LINE, END_OF_INPUT]),
            Some(Reading::Prompt) if unsubmitted => send(&[DROP_LINE]).and_then(|()| {
                thread::sleep(DROP_LINE_PAUSE);
                send(&[END_OF_INPUT])
            }),
            Some(Reading::Prompt) => send(&[END_OF_INPUT]),
            Some(Reading::ForegroundKeys) => Ok(()),
        };
        if sent.is_err() {
            break;
        }
    }
}

/// The parts of a pipe that can wait for the recorded program.
const WAITING_PIPE_PARTS: usize = 4;

/// Sends a part of the input to the thread that writes. It gives `false` when
/// that thread takes no more parts.
type SendPart = Box<dyn Fn(Vec<u8>) -> bool + Send>;

/// Gives the two ends of the way from the thread that reads to the thread that
/// writes.
///
/// Only a read finds the end of a terminal, so the read of a terminal must not
/// wait, and the channel has no bound. A pipe can be endless, so a program that
/// does not read must hold it back.
fn input_channel(end: &InputEnd) -> (SendPart, Receiver<Vec<u8>>) {
    match end {
        InputEnd::Pipe => {
            let (typed, keys) = mpsc::sync_channel(WAITING_PIPE_PARTS);
            (Box::new(move |part| typed.send(part).is_ok()), keys)
        }
        InputEnd::Hangup | InputEnd::IgnoredHangup { .. } => {
            let (typed, keys) = mpsc::channel();
            (Box::new(move |part| typed.send(part).is_ok()), keys)
        }
    }
}

/// Starts two threads. One reads `input`, what the user types, into the
/// recording. The other one copies it to `writer`, the input of the recorded
/// program.
///
/// A write blocks while the program reads no input. With [`InputEnd::Pipe`], the
/// read then waits too, after [`WAITING_PIPE_PARTS`] parts, and it stops after a
/// write that fails. With the other values of `end`, only the read finds the end
/// of the terminal. Thus it does not wait for the write, and it continues after
/// a write that fails.
///
/// The read can block with no limit, so nothing waits for these threads.
///
/// The end of the keys of a terminal is a hangup, because raw mode gives a
/// Ctrl-D as a byte. With [`InputEnd::Hangup`], `stop` then gets a SIGHUP, also
/// when the system sends no signal to `beta`. With the other values of `end`,
/// the recording continues, and the program gets the end of its input. With
/// [`InputEnd::IgnoredHangup`], it gets that end until `beta` exits, but not
/// while a command with a process group of its own reads single keys in the
/// foreground.
fn record_input(
    session: Arc<RecordingSession>,
    mut input: impl Read + Send + 'static,
    writer: Box<dyn Write + Send>,
    end: InputEnd,
    stop: Sender<c_int>,
) {
    let (send, keys) = input_channel(&end);
    let stops_with_writer = matches!(end, InputEnd::Pipe);
    let hangup_stops = matches!(end, InputEnd::Hangup);
    forward_input(writer, keys, end);
    thread::spawn(move || {
        let mut buffer = vec![0; 4096];
        let mut decoder = TextDecoder::default();
        loop {
            match input.read(&mut buffer) {
                Ok(0) => break, // EOF
                Ok(n) => {
                    let data = &buffer[..n];
                    session.add_event(EventType::Input, decoder.decode(data));
                    if !send(data.to_vec()) && stops_with_writer {
                        break;
                    }
                }
                Err(e) if is_temporary(&e) => thread::sleep(RETRY_PAUSE),
                Err(e) => {
                    tell(&format!("Error reading from stdin: {e}"));
                    break;
                }
            }
        }
        session.add_event(EventType::Input, decoder.finish());

        if hangup_stops {
            let _ = stop.send(libc::SIGHUP);
        }
    });
}

/// Tells the user where the recording goes and how to stop it.
#[expect(
    clippy::print_stdout,
    reason = "no recording exists yet, so a panic loses no data"
)]
fn announce(output_path: &Path) {
    println!("Recording session to: {}", output_path.display());
    println!("To stop the recording, end the recorded program. In a shell, type 'exit'.");
    println!("Ctrl-C goes to the recorded program.");
    println!();
}

/// Writes `message` to the terminal, on a line of its own.
///
/// After a hangup, the terminal is gone and each write to it fails. `println!`
/// panics then, so a message that comes after the start of a recording goes
/// through this function, which ignores the error.
fn tell(message: &str) {
    let _ = writeln!(io::stderr(), "{message}");
}

/// Tells whether a read that failed with `error` can succeed later.
fn is_temporary(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
    )
}

/// Waits until `program` ends, or until a signal arrives in `stops`. A signal
/// ends the program.
///
/// `master` is the terminal of the program. A signal stops the wait of `screen`
/// before the program ends, so the last output does not wait for the terminal
/// of the user.
///
/// # Errors
///
/// Returns the error of a look at the program.
fn wait_for_end(
    program: &mut dyn Child,
    master: &Master,
    stops: &Receiver<c_int>,
    screen: &Screen,
) -> io::Result<Ending> {
    loop {
        if let Some(status) = program.try_wait()? {
            return Ok(Ending {
                stopped_by: None,
                status: Some(status),
            });
        }
        if let Some(signal) = next_stop(stops) {
            screen.stop_waiting();
            return Ok(Ending {
                stopped_by: Some(signal),
                status: end_program(program, master)?,
            });
        }
    }
}

/// Waits one [`GLANCE`] for a signal in `stops`, also when no sender stays.
fn next_stop(stops: &Receiver<c_int>) -> Option<c_int> {
    match stops.recv_timeout(GLANCE) {
        Ok(signal) => Some(signal),
        Err(RecvTimeoutError::Timeout) => None,
        Err(RecvTimeoutError::Disconnected) => {
            thread::sleep(GLANCE);
            None
        }
    }
}

/// Ends `program` as a terminal that closes does, and gives its exit status.
///
/// Each process group of the session of the program gets SIGHUP, and then
/// SIGCONT, because a suspended process does nothing with a SIGHUP. The group of
/// the program and the foreground group of `master`, its terminal, get SIGKILL
/// if one still has a process after [`HANGUP_GRACE`], also when the program
/// itself ended. A background job in a group of its own continues if it ignores
/// SIGHUP, for example a `nohup` job.
///
/// # Errors
///
/// Returns the error of a look at the program.
fn end_program(program: &mut dyn Child, master: &Master) -> io::Result<Option<ExitStatus>> {
    let own = program
        .process_id()
        .and_then(|pid| libc::pid_t::try_from(pid).ok());
    // The foreground group is a different one when the program is a shell that
    // runs a command.
    let foreground = || {
        master
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .process_group_leader()
            .filter(|&group| Some(group) != own)
    };
    // The terminal can forget its foreground group when the program ends.
    let first: Vec<libc::pid_t> = own.into_iter().chain(foreground()).collect();
    let mut groups = first.clone();

    // A shell that is not interactive, and `dash`, do not pass the SIGHUP on to
    // their background jobs.
    let mut all = first.clone();
    if let Some(leader) = own {
        all.extend(
            session_groups(leader)
                .into_iter()
                .filter(|group| !first.contains(group)),
        );
    }
    signal_groups(&all, libc::SIGHUP);
    signal_groups(&all, libc::SIGCONT);
    wait_for_groups(program, &mut groups, HANGUP_GRACE)?;

    // A shell can start a new foreground command after the SIGHUP.
    groups.extend(foreground().filter(|group| !first.contains(group)));
    signal_groups(&groups, libc::SIGKILL);
    wait_for_groups(program, &mut groups, KILL_GRACE)
}

/// Gives each process group of the session that `leader` leads, sorted and
/// without duplicates. The session ID is the process ID of its leader.
fn session_groups(leader: libc::pid_t) -> Vec<libc::pid_t> {
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::All,
        false,
        ProcessRefreshKind::nothing(),
    );
    let mut groups: Vec<libc::pid_t> = system
        .processes()
        .values()
        .filter(|process| {
            process
                .session_id()
                .is_some_and(|session| libc::pid_t::try_from(session.as_u32()) == Ok(leader))
        })
        .filter_map(|process| libc::pid_t::try_from(process.pid().as_u32()).ok())
        .filter_map(|pid| {
            // SAFETY: `getpgid` takes one integer and touches no memory.
            let group = unsafe { libc::getpgid(pid) };
            // A process that ended has no group. `killpg` takes 0 as the group
            // of `beta`.
            (group > 0).then_some(group)
        })
        .collect();
    groups.sort_unstable();
    groups.dedup();
    groups
}

/// Waits until `program` ends and no group in `groups` has a process, but no
/// longer than `limit`. Gives the exit status of the program, or `None` when it
/// still runs.
///
/// A group with no process leaves `groups` and does not come back, because the
/// system can give its ID to a different group.
///
/// # Errors
///
/// Returns the error of a look at the program.
fn wait_for_groups(
    program: &mut dyn Child,
    groups: &mut Vec<libc::pid_t>,
    limit: Duration,
) -> io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + limit;
    loop {
        // The look reaps the program. Linux counts a zombie as a process of its
        // group.
        let status = program.try_wait()?;
        groups.retain(|&group| has_process(group));
        if (status.is_some() && groups.is_empty()) || Instant::now() >= deadline {
            return Ok(status);
        }
        thread::sleep(GLANCE);
    }
}

/// Tells whether the process group `group` has a process that `beta` can signal.
fn has_process(group: libc::pid_t) -> bool {
    // SAFETY: `killpg` takes two integers and touches no memory. The signal 0
    // sends nothing.
    unsafe { libc::killpg(group, 0) == 0 }
}

/// Sends `signal` to each process group in `groups`.
fn signal_groups(groups: &[libc::pid_t], signal: c_int) {
    for &group in groups {
        // SAFETY: `killpg` takes two integers and touches no memory. The program
        // leads a session of its own, so no group is the group of `beta`.
        unsafe { libc::killpg(group, signal) };
    }
}

/// Waits until `thread` ends, but no longer than `limit`.
fn wait_for_thread(thread: &JoinHandle<()>, limit: Duration) {
    let deadline = Instant::now() + limit;
    while !thread.is_finished() && Instant::now() < deadline {
        thread::sleep(GLANCE);
    }
}

/// The size that the recording carries, from the answer that the terminal gave.
///
/// The read of the terminal stands apart from this decision, so a test names
/// the answer of a terminal without a terminal to name it with. [`record`]
/// reads the terminal and hands the answer here.
///
/// `None` stops the recording. Two terminals answer `None`: one that the probe
/// failed to read, and one that carries no window. A recording needs a real
/// window either way, so one arm covers both.
///
/// A size of zero stops the recording as well. A recording carries the columns
/// and the rows of the window it recorded, and every reader of the file lays
/// that window out again: the player prints the two numbers, the web export
/// hands them to the terminal in the page, and the video export multiplies them
/// by the size of a character to get the size of a frame. A recording of 0x0
/// therefore holds no cell to play back, and the file says nothing about why.
/// An error the user reads at the start of the run beats a file that is useless
/// at the end of it.
///
/// `termsize` already gives `None` for a size of zero, so no zero reaches this
/// function through [`record`]. The rule stays here because this function is
/// where `beta` states what it records, and the test of the rule is what keeps
/// it true if the probe of [`record`] ever changes.
///
/// # Errors
///
/// Returns an error when the terminal reported no size.
fn recorded_size(answer: Option<(u16, u16)>) -> Result<(u16, u16)> {
    match answer {
        Some((columns, rows)) if columns > 0 && rows > 0 => Ok((columns, rows)),
        _ => anyhow::bail!(
            "The terminal reported no size. A recording carries the number of columns and the number of rows of the window it recorded, and a terminal that carries no window gives neither number."
        ),
    }
}

/// Records `command` (default: the shell of the user) until it ends or until a
/// signal stops the recording, and saves the recording to `output`.
///
/// Gives the signal that stopped the recording, or `None` when the recorded
/// program ended by itself. The recording is on the disk in both cases.
///
/// # Errors
///
/// Returns an error when standard output is not a terminal, when the output file
/// exists already, when the program does not start, or when the save fails.
pub async fn record(
    output: Option<PathBuf>,
    command: Option<String>,
    compress: bool,
) -> Result<Option<c_int>> {
    if !io::stdout().is_tty() {
        anyhow::bail!("beta record must be run in a terminal");
    }

    let output_path = output.unwrap_or_else(|| {
        let timestamp = chrono::Local::now().format("%Y%m%d_%H%M%S");
        PathBuf::from(format!("beta_{}.json", timestamp))
    });

    if output_path.exists() {
        anyhow::bail!("Output file already exists: {}", output_path.display());
    }

    let (term_width, term_height) = recorded_size(termsize::controlling_size())?;

    let shell =
        command.unwrap_or_else(|| std::env::var("SHELL").unwrap_or_else(|_| "sh".to_string()));

    // The write can block, so a stop signal must still have its default action.
    announce(&output_path);

    // From here, a stop signal does not end `beta` before the save.
    let (stop, stops) = mpsc::channel();
    report_stop_signals(stop.clone())?;

    // Enable raw mode for immediate character input
    terminal::enable_raw_mode().context("Failed to enable raw mode")?;

    // Ensure raw mode is disabled on exit
    let raw_mode_guard = RawModeGuard;

    // Create recording session
    let session = Arc::new(RecordingSession::new(
        output_path.clone(),
        compress,
        term_width,
        term_height,
        shell.clone(),
    ));

    // Set up PTY
    let pty_system = native_pty_system();
    let pty_size = PtySize {
        rows: term_height,
        cols: term_width,
        pixel_width: 0,
        pixel_height: 0,
    };

    let pair = pty_system.openpty(pty_size).context("Failed to open PTY")?;

    #[expect(
        clippy::disallowed_methods,
        reason = "portable-pty has no entrance in childenv, so the loop below applies its rule by name"
    )]
    let mut cmd = CommandBuilder::new(&shell);
    for name in childenv::inherited_git_variables(childenv::InheritedGitEnvironment::KeepUserIntent)
    {
        cmd.env_remove(name);
    }
    cmd.cwd(std::env::current_dir()?);
    cmd.env(
        "TERM",
        std::env::var("TERM").unwrap_or_else(|_| "xterm-256color".to_string()),
    );

    let mut child = pair
        .slave
        .spawn_command(cmd)
        .context("Failed to spawn shell")?;

    // Drop the slave to close it
    drop(pair.slave);

    // Get readers and writers for the PTY master
    let reader = pair
        .master
        .try_clone_reader()
        .context("Failed to clone PTY reader")?;
    let writer = pair
        .master
        .take_writer()
        .context("Failed to take PTY writer")?;

    let master: Master = Arc::new(Mutex::new(pair.master));
    let (screen, screen_thread) = Screen::start(io::stdout());
    let output_thread = record_output(session.clone(), reader, screen.clone());
    record_input(
        session.clone(),
        io::stdin(),
        writer,
        InputEnd::of_stdin(&master, child.process_id()),
        stop,
    );

    let ending = wait_for_end(&mut *child, &master, &stops, &screen);
    screen.stop_waiting();
    wait_for_thread(&output_thread, OUTPUT_GRACE);

    // The save comes before each error and each message, so neither can stop it.
    session.save().context("Failed to save recording")?;
    let ending = ending.context("Failed to wait for child process")?;
    // The message must come after the output. A process that stays behind can
    // still give output, and the message does not wait for it.
    screen.close();
    wait_for_thread(&screen_thread, OUTPUT_GRACE);

    drop(raw_mode_guard);
    let mut message = format!("\nRecording saved to: {}", output_path.display());
    if let Some(status) = ending.status {
        message.push_str(&format!("\nExit status: {status}"));
    }
    let message_thread = thread::spawn(move || {
        let _ = writeln!(io::stdout(), "{message}");
    });
    wait_for_thread(&message_thread, MESSAGE_GRACE);

    Ok(ending.stopped_by)
}

#[cfg(test)]
mod tests {
    use super::{
        next_stop, record_input, recorded_size, write_recording, EventType, InputEnd,
        RecordingSession, TextDecoder, GLANCE,
    };
    use std::ffi::c_int;
    use std::io::{self, Read, Write};
    use std::path::PathBuf;
    use std::sync::{mpsc, Arc};
    use std::time::{Duration, Instant};

    /// The size of a window that a terminal really holds.
    const REAL: (u16, u16) = (120, 40);

    /// The bytes of a gzip header with no file name.
    const GZIP_HEADER: usize = 10;

    /// A disk that takes `room` bytes and then is full.
    struct FullDisk {
        room: usize,
    }

    impl Write for FullDisk {
        fn write(&mut self, data: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let taken = data.len().min(self.room);
            self.room -= taken;
            Ok(taken)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Writes a recording with no event, which is shorter than each buffer.
    fn write_short_recording(disk: FullDisk, compress: bool) -> anyhow::Result<()> {
        let session = RecordingSession::new(PathBuf::new(), compress, 80, 24, String::new());
        let recording = session.recording.lock().unwrap();
        write_recording(disk, &recording, compress)
    }

    #[test]
    fn a_full_disk_fails_the_save_of_a_short_plain_recording() {
        let result = write_short_recording(FullDisk { room: 0 }, false);
        assert!(result.is_err(), "the last write failed: {result:?}");
    }

    /// The disk takes the header, so only a later write can fail.
    #[test]
    fn a_full_disk_fails_the_save_of_a_short_compressed_recording() {
        let result = write_short_recording(FullDisk { room: GZIP_HEADER }, true);
        assert!(result.is_err(), "the last write failed: {result:?}");
    }

    /// A writer of a program that takes no byte. Its drop closes `_alive`.
    struct BrokenWriter {
        _alive: mpsc::Sender<()>,
    }

    impl Write for BrokenWriter {
        fn write(&mut self, _data: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    /// Records `input` with a [`BrokenWriter`].
    fn record_with_a_broken_writer(
        input: impl Read + Send + 'static,
        end: InputEnd,
    ) -> (
        Arc<RecordingSession>,
        mpsc::Receiver<c_int>,
        mpsc::Receiver<()>,
    ) {
        let session = Arc::new(RecordingSession::new(
            PathBuf::new(),
            false,
            80,
            24,
            String::new(),
        ));
        let (stop, stops) = mpsc::channel();
        let (alive, writer_drop) = mpsc::channel();
        record_input(
            session.clone(),
            input,
            Box::new(BrokenWriter { _alive: alive }),
            end,
            stop,
        );
        (session, stops, writer_drop)
    }

    /// Gives an input of two reads.
    fn two_reads() -> impl Read + Send + 'static {
        (&b"one"[..]).chain(&b"two"[..])
    }

    /// Joins the data of each input event of `session`.
    fn recorded_input(session: &RecordingSession) -> String {
        let recording = session.recording.lock().unwrap();
        recording
            .events
            .iter()
            .filter(|event| matches!(event.event_type, EventType::Input))
            .map(|event| event.data.as_str())
            .collect()
    }

    #[test]
    fn a_failed_write_to_the_program_does_not_stop_the_read_of_the_input() {
        let (session, stops, _writer_drop) =
            record_with_a_broken_writer(two_reads(), InputEnd::Hangup);
        assert_eq!(stops.recv_timeout(testwait::EVENT_BOUND), Ok(libc::SIGHUP));
        assert_eq!(recorded_input(&session), "onetwo");
    }

    /// The time in which the writer must not drop.
    const QUIET_WITHOUT_A_DROP: Duration = Duration::from_millis(500);

    /// The drop of the real writer types a newline, which runs a half-typed
    /// line.
    #[test]
    fn a_failed_write_to_the_program_does_not_drop_its_writer() {
        let (_session, _stops, writer_drop) =
            record_with_a_broken_writer(two_reads(), InputEnd::Hangup);
        assert_eq!(
            writer_drop.recv_timeout(QUIET_WITHOUT_A_DROP),
            Err(mpsc::RecvTimeoutError::Timeout)
        );
    }

    /// An endless pipe must not go into the recording at full speed.
    #[test]
    fn a_failed_write_to_the_program_stops_the_read_of_a_pipe() {
        const PIPED: u64 = 1 << 20;
        let (session, stops, _writer_drop) =
            record_with_a_broken_writer(io::repeat(b'x').take(PIPED), InputEnd::Pipe);
        // The thread that reads drops the sender of `stops` when it ends.
        assert_eq!(
            stops.recv_timeout(testwait::EVENT_BOUND),
            Err(mpsc::RecvTimeoutError::Disconnected)
        );
        let recorded = recorded_input(&session).len();
        assert!(
            u64::try_from(recorded).unwrap() < PIPED,
            "beta recorded {recorded} bytes"
        );
    }

    /// Characters of 1, 2, 3, and 4 bytes.
    const MIXED: &str = "a日本語é🎉z";

    /// Gives the text of a stream that arrives in `parts`.
    fn decode_parts<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
        let mut decoder = TextDecoder::default();
        let mut text: String = parts.into_iter().map(|part| decoder.decode(part)).collect();
        text.push_str(&decoder.finish());
        text
    }

    #[test]
    fn a_character_that_two_parts_divide_stays_whole() {
        let bytes = MIXED.as_bytes();
        for position in 0..=bytes.len() {
            let (first, second) = bytes.split_at(position);
            assert_eq!(
                decode_parts([first, second]),
                MIXED,
                "divided at {position}"
            );
        }
    }

    #[test]
    fn a_stream_of_single_bytes_keeps_each_character() {
        assert_eq!(decode_parts(MIXED.as_bytes().chunks(1)), MIXED);
    }

    #[test]
    fn an_invalid_byte_is_not_held_back() {
        let mut decoder = TextDecoder::default();
        assert_eq!(decoder.decode(b"a\xffb"), "a\u{FFFD}b");
        assert_eq!(decoder.decode(b"\xff"), "\u{FFFD}");
    }

    #[test]
    fn a_stream_that_ends_in_a_character_keeps_a_mark_of_it() {
        let mut decoder = TextDecoder::default();
        assert_eq!(decoder.decode(b"a\xe6\x97"), "a");
        assert_eq!(decoder.finish(), "\u{FFFD}");
    }

    #[test]
    fn a_part_with_no_text_adds_no_event() {
        let session = RecordingSession::new(PathBuf::new(), false, 80, 24, String::new());
        session.add_event(EventType::Output, String::new());
        assert!(session.recording.lock().unwrap().events.is_empty());
    }

    #[test]
    fn a_real_size_records_that_window() {
        assert_eq!(
            recorded_size(Some(REAL)).unwrap(),
            REAL,
            "a terminal that reports a window records the columns and the rows of it, in that order"
        );
    }

    #[test]
    fn a_run_that_measured_no_terminal_stops_the_recording() {
        assert!(
            recorded_size(None).is_err(),
            "a run that measured no terminal holds no geometry to open a pty with"
        );
    }

    #[test]
    fn a_terminal_that_reports_no_size_stops_the_recording() {
        assert!(
            recorded_size(Some((0, 0))).is_err(),
            "a terminal that carries no window answers the TIOCGWINSZ ioctl with zero columns and zero rows, and a 0x0 recording holds no cell to play back"
        );
        assert!(
            recorded_size(Some((0, 40))).is_err(),
            "a row of no columns holds no character"
        );
        assert!(
            recorded_size(Some((120, 0))).is_err(),
            "a window of no rows shows no line"
        );
    }

    /// No sender stays when the parent ignores each stop signal and the input
    /// ended. A wait that then returns at once makes its loop use a whole core.
    #[test]
    fn a_wait_with_no_sender_takes_the_time_of_a_glance() {
        let (stop, stops) = mpsc::channel();
        drop(stop);
        let start = Instant::now();
        assert_eq!(next_stop(&stops), None);
        assert!(start.elapsed() >= GLANCE, "{:?}", start.elapsed());
    }

    #[test]
    fn the_smallest_window_is_still_a_window() {
        assert_eq!(
            recorded_size(Some((1, 1))).unwrap(),
            (1, 1),
            "one column and one row hold one character, so the rule stops at zero and no higher"
        );
    }
}
