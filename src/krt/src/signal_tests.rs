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
//! binary. The tests of the real binary stand in `tests/terminal.rs`, on macOS
//! alone.

#![cfg(unix)]

use crate::record::{
    EndReason, Family, Privilege, Record, Recording, RoundRecord, RunId, RunRecord, SourceKind,
    SourceLabel, Target, Writer,
};
use crate::testing::{address, round};
use crate::{names, record_trace, report_trace, run_config, Cli, ResolvedConfig};
use clap::Parser;
use rustix::process::{kill_process, Pid, Signal};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{env, fs, process, thread};
use stopsignals::testing::start_with_dispositions;

/// The variable that names the kind of the run that [`child`] records.
const KIND: &str = "KRT_SIGNAL_TEST_KIND";

/// The kind of a trace of one destination.
const TRACE: &str = "trace";

/// The variable that names the directory of the files of one child.
const DIRECTORY: &str = "KRT_SIGNAL_TEST_DIRECTORY";

/// The variable that holds the more flags of the command line of one child,
/// with a space between two of them.
const FLAGS: &str = "KRT_SIGNAL_TEST_FLAGS";

/// The name of the recorded file in the directory of a child.
const RECORDING: &str = "run.jsonl";

/// The name of the file whose arrival lets a child take its second round.
const GO: &str = "go";

/// The destination of each trace. No probe goes there.
const DESTINATION: &str = "192.0.2.7";

/// The source address of each trace.
const SOURCE: &str = "192.0.2.1";

/// The round limit of a run that a signal must not stop.
const ROUND_LIMIT: u64 = 5;

/// The longest that a wait of a test runs. It bounds a hang, and no test
/// asserts a duration.
const PATIENCE: Duration = Duration::from_secs(60);

/// The time between two looks at the state that a wait waits for.
const GLANCE: Duration = Duration::from_millis(10);

/// The time after which a child ends itself.
///
/// The drop of a child ends it too. A test run that somebody kills drops
/// nothing, and this bound then ends the child.
const LIFE_OF_A_CHILD: Duration = Duration::from_secs(120);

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
        let deadline = Instant::now() + PATIENCE;
        while !self
            .records()
            .iter()
            .any(|record| matches!(record, Record::Round(_)))
        {
            assert!(
                Instant::now() < deadline,
                "the child must record a round inside {PATIENCE:?}"
            );
            thread::sleep(GLANCE);
        }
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
        let child = command.spawn().expect("the child must start");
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

/// The command line of a trace that records to `output`.
fn configuration(output: &Path, flags: &str) -> ResolvedConfig {
    let output = output.to_str().expect("the temporary path must be text");
    let line = ["krt", DESTINATION, "--no-dns", "--output", output];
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

/// Records one trace, and gives the exit code that `krt` gives.
fn record_a_trace(directory: &Path, flags: &str) -> i32 {
    let path = directory.join(RECORDING);
    let config = configuration(&path, flags);
    let start = opening(&config);
    let rounds = rounds_after(directory.join(GO), start.run.clone());
    let mut writer = Writer::append(&path).expect("the recorded file must open");
    report_trace(&record_trace(
        &config,
        &start,
        rounds,
        Box::new(names::NoLookups),
        &path,
        &mut writer,
    ))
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
        TRACE => record_a_trace(&directory, &flags),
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
