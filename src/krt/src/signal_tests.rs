//! What a stop signal does to a run, in a process that starts with a real
//! disposition of each signal.
//!
//! A disposition belongs to a whole process, and `cargo test` runs the tests of
//! one binary on many threads. Each test here therefore starts a child and
//! reads the file that the child recorded. The child is this test binary again:
//! [`child`] does nothing in a usual run, and it records a run when the
//! variable [`KIND`] names one.
//!
//! The child calls [`record_trace`], which is the part of `krt` that stands
//! behind the privilege gate, and it hands that function rounds that no tracer
//! sent. The tests therefore run on Linux too, where the gate stops the real
//! binary. The tests of the real binary stand in `tests/integration/terminal.rs`, on macOS
//! alone.

#![cfg(unix)]

use crate::record::{
    EndReason, Family, HuntId, Privilege, Record, Recording, RoundRecord, RunId, RunRecord,
    SourceKind, SourceLabel, Target, Writer,
};
use crate::testing::{address, hold_the_forks, round};
use crate::{
    hunt, names, record_hunt, record_trace, report_hunt, report_trace, run_config, trace, Cli,
    ResolvedConfig,
};
use clap::Parser;
use portable_pty::{native_pty_system, CommandBuilder, MasterPty, PtySize};
use rustix::process::{kill_process, Pid, Signal};
use std::cell::Cell;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, process, thread};
use stopsignals::testing::start_with_dispositions;

/// The variable that names the kind of the run that [`child`] records.
const KIND: &str = "KRT_SIGNAL_TEST_KIND";

/// The kind of a trace of one destination.
const TRACE: &str = "trace";

/// The kind of a hunt.
const HUNT: &str = "hunt";

/// The kind of a trace whose reverse lookup waits for the file [`SETTLE`]. The
/// child of this kind reads [`TYPED`] from its terminal after the run.
const WAITING: &str = "waiting";

/// The variable that names the directory of the files of one child.
const DIRECTORY: &str = "KRT_SIGNAL_TEST_DIRECTORY";

/// The variable that holds the more flags of the command line of one child,
/// with a space between two of them.
const FLAGS: &str = "KRT_SIGNAL_TEST_FLAGS";

/// The name of the recorded file in the directory of a child.
const RECORDING: &str = "run.jsonl";

/// The name of the file whose arrival lets a child take its second round.
const GO: &str = "go";

/// The name of the file whose arrival ends the reverse lookup of a child of
/// the kind [`WAITING`].
const SETTLE: &str = "settle";

/// The name of the file whose arrival tells that the run of such a child waits
/// for the name. The run then stopped.
const DRAINING: &str = "draining";

/// The name of the file that holds what such a child read after its run.
const LEFT: &str = "left";

/// The text that a test types after the run stopped.
const TYPED: &[u8] = b"ls -la";

/// The sequence that clears the screen. Each frame of the table starts with
/// one.
const CLEAR: &str = "\x1b[2J";

/// The text in the header of a frame that holds the first round.
const FIRST_ROUND: &str = "round 1";

/// The destination of each trace. No probe goes there.
const DESTINATION: &str = "192.0.2.7";

/// The source address of each trace.
const SOURCE: &str = "192.0.2.1";

/// The round limit of a run that a signal must not stop.
const ROUND_LIMIT: u64 = 5;

/// The shell that sets a signal to ignore and then replaces itself with the
/// child. An ignored signal stays ignored after `exec`.
const SHELL: &str = "/bin/sh";

/// The script that starts a child on a terminal as `nohup` does. `nohup` itself
/// moves standard output off the terminal, and the run then draws no table.
const IGNORE_A_HANGUP: &str = "trap '' HUP; exec \"$0\" \"$@\"";

/// The size of the terminal of a run.
const SIZE: PtySize = PtySize {
    rows: 40,
    cols: 120,
    pixel_width: 0,
    pixel_height: 0,
};

/// The byte of the key that shows the list of the keys. The table draws a frame
/// at that key.
const LIST_KEY: u8 = b'?';

/// The byte of the key that stops a run.
const QUIT_KEY: u8 = b'q';

/// The byte that a terminal in raw mode sends for Ctrl-C.
const CTRL_C: u8 = 0x03;

/// The longest that a wait of a test runs. It bounds a hang, and no test
/// asserts a duration.
const PATIENCE: Duration = testwait::EVENT_BOUND;

/// The time between two looks at the state that a wait waits for.
const GLANCE: Duration = Duration::from_millis(10);

/// The time after which a child ends itself. It is longer than all of the waits
/// of one test together.
///
/// The drop of a child ends it too. A test run that somebody kills drops
/// nothing, and this bound then ends the child.
const LIFE_OF_A_CHILD: Duration = testwait::PARTNER_LIFE;

/// The exit code of a child that reached [`LIFE_OF_A_CHILD`].
const EXIT_TOO_OLD: i32 = 99;

/// The directory that holds the files of one child. The drop removes it.
struct Files {
    /// The path of the directory.
    directory: PathBuf,
}

impl Files {
    /// Makes a directory that no other test and no other test run uses.
    fn new() -> Self {
        let moment = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock must sit after the epoch")
            .as_nanos();
        let thread = thread::current().id();
        let directory =
            env::temp_dir().join(format!("krt-signal-{}-{moment}-{thread:?}", process::id()));
        fs::create_dir(&directory).expect("the directory of the child must be new");
        Self { directory }
    }

    /// Lets the child take its second round, and each round after it.
    fn release_the_rounds(&self) {
        fs::write(self.directory.join(GO), "").expect("the file must write");
    }

    /// The records that the child wrote so far.
    fn records(&self) -> Vec<Record> {
        Recording::read(&self.directory.join(RECORDING))
            .map(|recording| recording.records().to_vec())
            .unwrap_or_default()
    }

    /// Why each closed run of the file stopped, and its count of rounds.
    fn ends(&self) -> Vec<(EndReason, u64)> {
        self.records()
            .into_iter()
            .filter_map(|record| match record {
                Record::End(end) => Some((end.reason, end.rounds)),
                _ => None,
            })
            .collect()
    }

    /// Waits until the file holds a round.
    fn wait_for_a_round(&self) {
        wait_until("the child must record a round", || {
            self.records()
                .iter()
                .any(|record| matches!(record, Record::Round(_)))
        });
    }

    /// Waits until the run of a child of the kind [`WAITING`] stopped and waits
    /// for the name of its hop.
    fn wait_for_the_drain(&self) {
        let draining = self.directory.join(DRAINING);
        wait_until("the run must wait for the name", || draining.exists());
    }

    /// Ends the reverse lookup of a child of the kind [`WAITING`].
    fn settle_the_lookup(&self) {
        fs::write(self.directory.join(SETTLE), "").expect("the file must write");
    }
}

/// Waits until `arrived` answers `true`.
///
/// # Panics
///
/// Panics with `what` when [`PATIENCE`] runs out.
fn wait_until(what: &str, arrived: impl Fn() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !arrived() {
        assert!(Instant::now() < deadline, "{what} inside {PATIENCE:?}");
        thread::sleep(GLANCE);
    }
}

impl Drop for Files {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.directory);
    }
}

/// The arguments that make this test binary run [`child`] alone.
const CHILD_ARGUMENTS: [&str; 4] = [
    "--exact",
    "signal_tests::child",
    "--test-threads=1",
    "--nocapture",
];

/// The variables that tell [`child`] what to record.
fn variables(kind: &str, files: &Files, flags: &str) -> [(&'static str, String); 3] {
    let directory = files
        .directory
        .to_str()
        .expect("the temporary path must be text");
    [
        (KIND, kind.to_owned()),
        (DIRECTORY, directory.to_owned()),
        (FLAGS, flags.to_owned()),
    ]
}

/// The path of this test binary.
fn this_binary() -> PathBuf {
    env::current_exe().expect("the path of this test binary")
}

/// A run that draws no table, because its standard output is no terminal.
struct Piped {
    /// The files of the run.
    files: Files,
    /// The process of the run.
    child: process::Child,
}

impl Piped {
    /// Starts a trace with `flags`, with each signal of `ignored` set to
    /// ignore, and waits until it recorded its first round.
    fn start(ignored: &[Signal], flags: &str) -> Self {
        let files = Files::new();
        let mut command: Command = childenv::fixture_command(this_binary());
        command
            .args(CHILD_ARGUMENTS)
            .envs(variables(TRACE, &files, flags))
            .stdin(Stdio::null())
            .stdout(Stdio::null());
        let ignored: Vec<i32> = ignored.iter().map(|signal| signal.as_raw()).collect();
        start_with_dispositions(&mut command, &ignored);
        let forks = hold_the_forks();
        let child = command.spawn().expect("the child must start");
        drop(forks);
        let run = Self { files, child };
        run.files.wait_for_a_round();
        run
    }

    /// Sends `signal` to the run.
    fn send(&self, signal: Signal) {
        kill_process(Pid::from_child(&self.child), signal).expect("the signal must go out");
    }

    /// Waits for the end of the run, and gives its exit code. A run that a
    /// signal ended has none.
    fn exit_code(&mut self) -> Option<i32> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.child.try_wait().expect("the state of the child") {
                return status.code();
            }
            assert!(
                Instant::now() < deadline,
                "the run must stop inside {PATIENCE:?}"
            );
            thread::sleep(GLANCE);
        }
    }
}

impl Drop for Piped {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A run whose standard streams are a pseudo-terminal of its own. The terminal
/// is the controlling terminal of the run, so a close of it is a hangup.
struct OnATerminal {
    /// The files of the run.
    files: Files,
    /// The process of the run.
    child: Box<dyn portable_pty::Child + Send + Sync>,
    /// The end of the terminal that the test holds open.
    master: Option<Box<dyn MasterPty + Send>>,
    /// Takes the keys that the test types.
    keys: Option<Box<dyn Write + Send>>,
    /// The bytes that the terminal showed so far.
    shown: Arc<Mutex<Vec<u8>>>,
    /// Makes the reader stop at its next read.
    stop_reading: Arc<AtomicBool>,
    /// The thread that reads the terminal, so that no write of the run blocks.
    reader: Option<JoinHandle<()>>,
}

impl OnATerminal {
    /// Starts a run of `kind` with `flags`, and waits until it recorded its
    /// first round.
    fn start(kind: &str, flags: &str) -> Self {
        let binary = this_binary();
        Self::spawn(&binary, &CHILD_ARGUMENTS, kind, flags)
    }

    /// Starts such a run with `SIGHUP` set to ignore.
    fn start_ignoring_a_hangup(kind: &str, flags: &str) -> Self {
        let binary = this_binary();
        let binary = binary.to_str().expect("the path must be text");
        let arguments: Vec<&str> = ["-c", IGNORE_A_HANGUP, binary]
            .into_iter()
            .chain(CHILD_ARGUMENTS)
            .collect();
        Self::spawn(Path::new(SHELL), &arguments, kind, flags)
    }

    /// Starts `program` on a new terminal. `portable-pty` puts each stop signal
    /// at its default action first.
    fn spawn(program: &Path, arguments: &[&str], kind: &str, flags: &str) -> Self {
        let files = Files::new();
        let forks = hold_the_forks();
        let pair = native_pty_system()
            .openpty(SIZE)
            .expect("the pseudo-terminal must open");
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
        for (name, value) in variables(kind, &files, flags) {
            command.env(name, value);
        }
        let child = pair
            .slave
            .spawn_command(command)
            .expect("the child must start on the pseudo-terminal");
        drop(forks);
        drop(pair.slave);
        let mut output = pair
            .master
            .try_clone_reader()
            .expect("the pseudo-terminal must give a reader");
        let keys = pair
            .master
            .take_writer()
            .expect("the pseudo-terminal must give a writer");
        let stop_reading = Arc::new(AtomicBool::new(false));
        let stopped = Arc::clone(&stop_reading);
        let shown = Arc::new(Mutex::new(Vec::new()));
        let filled = Arc::clone(&shown);
        let reader = thread::spawn(move || {
            let mut chunk = [0_u8; 4096];
            while !stopped.load(Ordering::SeqCst) {
                let Ok(read @ 1..) = output.read(&mut chunk) else {
                    break;
                };
                filled
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .extend(chunk.iter().take(read));
            }
        });
        let run = Self {
            files,
            child,
            master: Some(pair.master),
            keys: Some(keys),
            shown,
            stop_reading,
            reader: Some(reader),
        };
        run.files.wait_for_a_round();
        run
    }

    /// Types one key.
    fn press(&mut self, key: u8) {
        self.type_text(&[key]);
    }

    /// Types each byte of `text`.
    fn type_text(&mut self, text: &[u8]) {
        let keys = self.keys.as_mut().expect("the terminal is open");
        keys.write_all(text).expect("the terminal takes the keys");
        keys.flush().expect("the keys arrive");
    }

    /// The text that the terminal showed so far.
    fn shown(&self) -> String {
        String::from_utf8_lossy(&self.shown.lock().unwrap_or_else(PoisonError::into_inner))
            .into_owned()
    }

    /// The number of frames that the terminal showed so far.
    fn frames(&self) -> usize {
        self.shown().matches(CLEAR).count()
    }

    /// Types `key`, and waits for the frame that the table draws at the turn
    /// that took it. The thread of the keys then read that key, so it cannot
    /// take the key in one read with a text that follows.
    fn press_and_wait_for_its_frame(&mut self, key: u8) {
        wait_until("the terminal must show the first round", || {
            self.shown().contains(FIRST_ROUND)
        });
        let before = self.frames();
        self.press(key);
        wait_until("the table must draw a frame at the key", || {
            self.frames() > before
        });
    }

    /// Types [`TYPED`] while the run waits for its lookup, ends the lookup,
    /// and gives the exit code of the run and what the child read after it.
    fn type_in_the_wait_for_the_names(&mut self) -> (Option<u32>, Vec<u8>) {
        self.type_text(TYPED);
        self.files.settle_the_lookup();
        let left = self.files.directory.join(LEFT);
        wait_until(
            "the typed text must reach the program that reads the terminal after the run",
            || left.exists(),
        );
        let code = self.exit_code();
        let text = fs::read(&left).expect("the file of the child must read");
        (code, text)
    }

    /// Closes the terminal, as a closed terminal window does.
    ///
    /// Each copy of its descriptor must close, and the thread of the reader
    /// holds one. That thread waits in a read, so a key makes the terminal show
    /// something: a table draws a frame, and a terminal that is not in raw mode
    /// echoes the key.
    fn close_the_terminal(&mut self) {
        self.stop_reading.store(true, Ordering::SeqCst);
        self.press(LIST_KEY);
        let reader = self.reader.take().expect("the terminal closes one time");
        let deadline = Instant::now() + PATIENCE;
        while !reader.is_finished() {
            assert!(Instant::now() < deadline, "the reader must stop");
            thread::sleep(GLANCE);
        }
        let _forks = hold_the_forks();
        drop(self.keys.take());
        drop(self.master.take());
    }

    /// Waits for the end of the run, and gives its exit code. A run that a
    /// signal ended has none.
    fn exit_code(&mut self) -> Option<u32> {
        let deadline = Instant::now() + PATIENCE;
        loop {
            if let Some(status) = self.child.try_wait().expect("the state of the child") {
                return status.signal().is_none().then(|| status.exit_code());
            }
            assert!(
                Instant::now() < deadline,
                "the run must stop inside {PATIENCE:?}, and its file holds {:?}",
                self.files.ends()
            );
            thread::sleep(GLANCE);
        }
    }
}

impl Drop for OnATerminal {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The command line of a run that records to `output`. `what` is the
/// destination of a trace, or the name of a command.
fn configuration(what: &str, output: &Path, flags: &str) -> ResolvedConfig {
    let output = output.to_str().expect("the temporary path must be text");
    let line = ["krt", what, "--no-dns", "--output", output];
    Cli::try_parse_from(line.into_iter().chain(flags.split_whitespace()))
        .expect("the command line must parse")
        .resolve()
        .expect("the command line must resolve")
}

/// The record that opens the trace of a child.
fn opening(config: &ResolvedConfig) -> RunRecord {
    RunRecord {
        run: RunId::at(chrono::Utc::now()),
        krt: "a test".to_owned(),
        source: SourceLabel {
            addr: address(SOURCE),
            kind: SourceKind::Local,
        },
        target: Target {
            arg: DESTINATION.to_owned(),
            addr: address(DESTINATION),
            family: Family::Ipv4,
        },
        config: run_config(config, Privilege::Unprivileged),
        host: "a test".to_owned(),
        hunt: None,
        mine: None,
    }
}

/// The rounds of a tracer that sends no probe.
///
/// The first round arrives at once. Each round after it waits for the file
/// `go`, so a test puts its signal between the two and never beside a round
/// that is under way.
fn rounds_after(go: PathBuf, run: RunId) -> Receiver<RoundRecord> {
    let (sender, rounds) = mpsc::channel();
    thread::spawn(move || {
        for seq in 1.. {
            let mut record = round(1, 1, &[(1, DESTINATION, 1.0)]);
            record.run = run.clone();
            record.seq = seq;
            if sender.send(record).is_err() {
                return;
            }
            while !go.exists() {
                thread::sleep(GLANCE);
            }
        }
    });
    rounds
}

/// The resolver of a child of the kind [`WAITING`]. Each lookup stays open
/// until the file [`SETTLE`] exists, and the address then carries no name.
///
/// The trace has one hop, thus the run asks one time each turn. With one round,
/// the second ask belongs to the first step of the wait for the names, and the
/// resolver then writes the file [`DRAINING`].
struct HeldLookups {
    /// The path of the file that ends the lookup.
    settle: PathBuf,
    /// The path of the file that the second ask writes.
    draining: PathBuf,
    /// The number of asks so far.
    asks: Cell<u32>,
}

impl names::Resolver for HeldLookups {
    fn lookup(&self, _addr: IpAddr) -> names::Lookup {
        self.asks.set(self.asks.get().saturating_add(1));
        if self.asks.get() == 2 {
            fs::write(&self.draining, "").expect("the file must write");
        }
        if self.settle.exists() {
            names::Lookup::Nameless
        } else {
            names::Lookup::Pending
        }
    }
}

/// Reads [`TYPED`] from the terminal, as the program that follows `krt` does,
/// and writes what it read to the file [`LEFT`].
///
/// The read waits for the whole text. [`PATIENCE`] of the parent and
/// [`LIFE_OF_A_CHILD`] bound that wait.
fn read_what_the_run_left(directory: &Path) {
    let mut text = [0_u8; TYPED.len()];
    crossterm::terminal::enable_raw_mode().expect("the terminal must take raw mode");
    std::io::stdin()
        .read_exact(&mut text)
        .expect("the terminal must give the text");
    crossterm::terminal::disable_raw_mode().expect("the terminal must leave raw mode");
    fs::write(directory.join(LEFT), text).expect("the file must write");
}

/// Records one trace, and gives the exit code that `krt` gives.
fn record_a_trace(directory: &Path, flags: &str, resolver: Box<dyn names::Resolver>) -> i32 {
    let path = directory.join(RECORDING);
    let config = configuration(DESTINATION, &path, flags);
    let start = opening(&config);
    let rounds = rounds_after(directory.join(GO), start.run.clone());
    let mut writer = Writer::append(&path).expect("the recorded file must open");
    report_trace(&record_trace(
        &config,
        &start,
        rounds,
        resolver,
        &path,
        &mut writer,
    ))
}

/// The tracers of a hunt that send no probe. Each destination answers one round,
/// and it then stays in flight until something stops the hunt.
struct OneRoundEach {
    /// The senders of the rounds. A closed channel reads as a tracer that died.
    senders: Vec<Sender<RoundRecord>>,
}

impl hunt::Probes for OneRoundEach {
    fn start(
        &mut self,
        target: Ipv4Addr,
        run: &RunId,
        _lane: trace::Lane,
    ) -> Result<Receiver<RoundRecord>, String> {
        let (sender, rounds) = mpsc::channel();
        let mut record = round(1, 1, &[(1, &target.to_string(), 1.0)]);
        record.run = run.clone();
        sender.send(record).map_err(|error| error.to_string())?;
        self.senders.push(sender);
        Ok(rounds)
    }
}

/// Records one hunt, and gives the exit code that `krt` gives.
fn record_a_hunt(directory: &Path, flags: &str) -> i32 {
    let path = directory.join(RECORDING);
    let config = configuration(HUNT, &path, flags);
    let plan = config.hunt.expect("the command line names a hunt");
    let facts = hunt::Facts {
        id: HuntId::at(chrono::Utc::now()),
        krt: "a test".to_owned(),
        source: SourceLabel {
            addr: address(SOURCE),
            kind: SourceKind::Local,
        },
        config: run_config(&config, Privilege::Unprivileged),
        host: "a test".to_owned(),
    };
    let mut probes = OneRoundEach {
        senders: Vec::new(),
    };
    let mut sources = hunt::Sources {
        draw: hunt::Draw::seeded(plan.seed),
        probes: &mut probes,
        resolver: Rc::new(names::NoLookups),
    };
    let mut writer = Writer::append(&path).expect("the recorded file must open");
    report_hunt(record_hunt(&plan, &facts, &mut sources, &path, &mut writer))
}

/// The child of each test here. A run with no kind does nothing.
#[test]
fn child() {
    let Ok(kind) = env::var(KIND) else {
        return;
    };
    thread::spawn(|| {
        thread::sleep(LIFE_OF_A_CHILD);
        process::exit(EXIT_TOO_OLD);
    });
    let directory = PathBuf::from(env::var_os(DIRECTORY).expect("the directory of the child"));
    let flags = env::var(FLAGS).expect("the flags of the child");
    process::exit(match kind.as_str() {
        TRACE => record_a_trace(&directory, &flags, Box::new(names::NoLookups)),
        WAITING => {
            let resolver = HeldLookups {
                settle: directory.join(SETTLE),
                draining: directory.join(DRAINING),
                asks: Cell::new(0),
            };
            let code = record_a_trace(&directory, &flags, Box::new(resolver));
            read_what_the_run_left(&directory);
            code
        }
        HUNT => record_a_hunt(&directory, &flags),
        other => panic!("unknown kind {other}"),
    });
}

/// What a trace of no table does when `signal` arrives after its first round:
/// its exit code, and the record that closes each of its runs.
fn stopped_by(signal: Signal) -> (Option<i32>, Vec<(EndReason, u64)>) {
    let mut run = Piped::start(&[], "");
    run.send(signal);
    let code = run.exit_code();
    (code, run.files.ends())
}

/// A closed terminal window and a dropped SSH session send `SIGHUP`. Its
/// default action ends the process where it stands, and the record that closes
/// the run is then lost.
#[test]
fn a_hangup_closes_the_record_and_exits_as_sigterm_does() {
    let by_sigterm = stopped_by(Signal::TERM);
    assert_eq!(by_sigterm, (Some(0), vec![(EndReason::Quit, 1)]));
    assert_eq!(stopped_by(Signal::HUP), by_sigterm);
}

#[test]
fn ctrl_c_closes_the_record_and_exits_as_sigterm_does() {
    assert_eq!(stopped_by(Signal::INT), stopped_by(Signal::TERM));
}

/// Sends `signal` to a trace whose parent set that signal to ignore, and
/// asserts that the trace reaches its round limit.
fn assert_ignored(signal: Signal) {
    let mut run = Piped::start(&[signal], &format!("--rounds {ROUND_LIMIT}"));
    run.send(signal);
    run.files.release_the_rounds();
    assert_eq!(run.exit_code(), Some(0), "{signal:?}");
    assert_eq!(
        run.files.ends(),
        [(EndReason::Rounds, ROUND_LIMIT)],
        "{signal:?}"
    );
}

/// `nohup` starts its child with `SIGHUP` set to ignore. A registration that
/// replaces that setting stops the run that `nohup` protects.
#[test]
fn a_hangup_that_the_parent_ignores_does_not_stop_the_run() {
    assert_ignored(Signal::HUP);
}

/// A shell with no job control starts a job in the background with `SIGINT`
/// set to ignore.
#[test]
fn a_ctrl_c_that_the_parent_ignores_does_not_stop_the_run() {
    assert_ignored(Signal::INT);
}

/// The keys of a live table reach the run, and each of the two that stop it
/// closes the record.
#[test]
fn each_key_that_stops_a_live_table_closes_the_record() {
    for key in [QUIT_KEY, CTRL_C] {
        let mut run = OnATerminal::start(TRACE, "");
        run.press(key);
        assert_eq!(run.exit_code(), Some(0), "key {key}");
        assert_eq!(run.files.ends(), [(EndReason::Quit, 1)], "key {key}");
    }
}

/// A run that stopped can wait for the names of its hops. The keys that the
/// user types in that time belong to the program that follows `krt`.
#[test]
fn the_keys_after_a_key_that_stops_the_run_stay_in_the_terminal() {
    for key in [QUIT_KEY, CTRL_C] {
        let mut run = OnATerminal::start(WAITING, "");
        run.press_and_wait_for_its_frame(key);
        let (code, left) = run.type_in_the_wait_for_the_names();
        assert_eq!(code, Some(0), "key {key}");
        assert_eq!(left, TYPED, "key {key}");
        assert_eq!(run.files.ends(), [(EndReason::Quit, 1)], "key {key}");
    }
}

/// A limit stops a run with no key. The keys that the user types in the wait
/// for the names also belong to the program that follows `krt`.
#[test]
fn the_keys_after_a_limit_that_stops_the_run_stay_in_the_terminal() {
    let mut run = OnATerminal::start(WAITING, "--rounds 1");
    run.files.wait_for_the_drain();
    let (code, left) = run.type_in_the_wait_for_the_names();
    assert_eq!(code, Some(0));
    assert_eq!(left, TYPED);
    assert_eq!(run.files.ends(), [(EndReason::Rounds, 1)]);
}

/// A closed terminal sends the hangup, and it also fails each write and each
/// read of the run. `crossterm` reads such a terminal again and again and never
/// returns, so a run loop that waits for that read never sees the hangup.
#[test]
fn a_live_table_whose_terminal_closes_closes_the_record() {
    let mut run = OnATerminal::start(TRACE, "");
    run.close_the_terminal();
    assert_eq!(run.exit_code(), Some(0));
    assert_eq!(run.files.ends(), [(EndReason::Quit, 1)]);
}

/// A run that ignores the hangup gets no signal when its terminal closes. The
/// recording is the purpose of the run, so it goes on to its limit.
#[test]
fn a_live_table_that_ignores_the_hangup_outlives_its_terminal() {
    let flags = format!("--rounds {ROUND_LIMIT}");
    let mut run = OnATerminal::start_ignoring_a_hangup(TRACE, &flags);
    run.close_the_terminal();
    run.files.release_the_rounds();
    assert_eq!(run.exit_code(), Some(0));
    assert_eq!(run.files.ends(), [(EndReason::Rounds, ROUND_LIMIT)]);
}

/// A hunt holds many runs at one time, and the hangup of a closed terminal
/// closes the record of each of them. The hunt then prints its summary on a
/// terminal that is gone, and a print that fails must not change the exit code.
#[test]
fn a_hunt_whose_terminal_closes_closes_each_record() {
    // No destination reaches this timeout, so the hangup alone stops the hunt.
    let mut run = OnATerminal::start(HUNT, "--target-timeout 10m");
    run.close_the_terminal();
    assert_eq!(run.exit_code(), Some(0));
    let opened = run
        .files
        .records()
        .iter()
        .filter(|record| matches!(record, Record::Run(_)))
        .count();
    let ends = run.files.ends();
    assert_eq!(ends.len(), opened, "each run that opened must close");
    assert!(
        ends.iter().all(|(reason, _)| *reason == EndReason::Quit),
        "the hangup must stop each run: {ends:?}"
    );
}
