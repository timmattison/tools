//! Tests that run `wb --guardian <RUN_FILE>`, the process that releases a run
//! file when the input of the guardian ends.
//!
//! A test plays the part of `wb`: it holds the write end of the pipe on the
//! standard input of the guardian, and it closes that end to say that `wb`
//! ended. The run file of each test names this test process as its `wb`, with
//! a forged start time, thus the release treats that `wb` as gone.
#![cfg(target_os = "macos")]

mod support;

use std::fs::{self, File};
use std::mem;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::Ordering;
use std::thread;
use std::time::{Duration, Instant};

use support::{
    helper_command, link_this_binary, pid_of, run_files, test_directory, unique_name, Event,
    Watched, BIN, DEADLINE_VARIABLE, EVENT_TIMEOUT, IDLE_HELPER,
};
use wb::ledger::{Ledger, RunRecord};
use wb::limit::Cores;
use wb::meter::{ProcessKey, StartTime};

/// The signals that the guardian ignores, as the kernel numbers them. The
/// test names them here, so a change of the guardian shows in two places.
const IGNORED: [libc::c_int; 5] = [
    libc::SIGINT,
    libc::SIGTERM,
    libc::SIGHUP,
    libc::SIGTSTP,
    libc::SIGTTOU,
];

/// The time that a test waits to see that nothing happens.
const QUIET: Duration = Duration::from_millis(300);

/// The deadline of each helper, so that a test that fails leaves no helper.
const HELPER_DEADLINE_MS: &str = "120000";

/// The byte offset of `p_sigignore` in the `kinfo_proc` that
/// `sysctl(CTL_KERN, KERN_PROC, KERN_PROC_PID, pid)` gives. The `libc` crate
/// has no `kinfo_proc` for macOS, thus the test reads the field by offset.
/// The first test below checks the offset against `SIGPIPE`, which the Rust
/// runtime ignores in each process.
const SIGIGNORE_OFFSET: usize = 232;

/// The room for the `kinfo_proc` of one process. The structure has 648 bytes.
const KINFO_PROC_ROOM: usize = 1024;

/// Reads the mask of the signals that the kernel shows as ignored by `pid`.
/// Bit `signal - 1` is set for each ignored signal.
fn ignored_mask(pid: libc::pid_t) -> Option<u32> {
    let mut names = [libc::CTL_KERN, libc::KERN_PROC, libc::KERN_PROC_PID, pid];
    let mut room = [0_u8; KINFO_PROC_ROOM];
    let mut size = room.len();
    // SAFETY: `names` holds four integers, the buffer holds `size` bytes, and
    // the call writes at most `size` bytes and updates `size`.
    let status = unsafe {
        libc::sysctl(
            names.as_mut_ptr(),
            4,
            room.as_mut_ptr().cast(),
            &raw mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    if status != 0 || size < SIGIGNORE_OFFSET + mem::size_of::<u32>() {
        return None;
    }
    let bytes = room.get(SIGIGNORE_OFFSET..SIGIGNORE_OFFSET + mem::size_of::<u32>())?;
    Some(u32::from_ne_bytes(bytes.try_into().ok()?))
}

/// Gives the bit of `signal` in a mask of ignored signals.
fn bit(signal: libc::c_int) -> u32 {
    1 << (signal - 1)
}

/// Starts the guardian for `run_file`, with its standard error in the file
/// `stderr`.
fn start_guardian(run_file: &Path, stderr: &Path) -> Watched {
    let mut command = childenv::fixture_command(BIN);
    command
        .arg("--guardian")
        .arg(run_file)
        .stdout(Stdio::null())
        .stderr(Stdio::from(File::create(stderr).expect("the stderr file")));
    Watched::start(command)
}

/// Waits until the kernel shows that `guardian` ignores each signal that the
/// guardian must ignore. A fixed sleep is not enough on a loaded machine.
///
/// # Panics
///
/// Panics when the guardian ends first, or when the wait takes longer than
/// [`EVENT_TIMEOUT`].
fn wait_until_ignoring(guardian: &Watched) {
    let wanted = IGNORED.iter().fold(0, |mask, signal| mask | bit(*signal));
    let deadline = Instant::now() + EVENT_TIMEOUT;
    loop {
        // Read the mask first. The kernel can show a mask for a process that
        // ended, thus the check of the end comes after the read.
        let ignoring = ignored_mask(guardian.pid).is_some_and(|mask| mask & wanted == wanted);
        let events = guardian.pending_events();
        assert!(
            events.is_empty() && !guardian.ended.load(Ordering::SeqCst),
            "the guardian ended before it ignored the signals: {events:?}"
        );
        if ignoring {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "the guardian ignored no signals within {EVENT_TIMEOUT:?}"
        );
        thread::sleep(Duration::from_millis(10));
    }
}

/// Starts an idle helper from a link of this test binary named `name`, and
/// stops it.
fn start_stopped_helper(directory: &Path, name: &str) -> Watched {
    let program = link_this_binary(directory, name);
    let mut command = helper_command(&program, IDLE_HELPER);
    command
        .env(DEADLINE_VARIABLE, HELPER_DEADLINE_MS)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let helper = Watched::start(command);
    helper.signal(libc::SIGSTOP);
    helper.wait_for(Event::Stopped);
    helper
}

/// Makes the run file of a `wb` that is gone, with `helper` as its one
/// stopped process, and gives its path.
fn forged_run_file(state_dir: &Path, name: &str, helper: &Watched) -> PathBuf {
    let started = wb::scan::Kernel::task(
        &mut wb::macos::MacKernel::new().expect("open the kernel reader"),
        pid_of(helper),
    )
    .expect("the kernel knows the helper")
    .started;
    let run = RunRecord {
        wb: ProcessKey {
            pid: std::process::id(),
            started: StartTime::from_unix_micros(1),
        },
        name: name.to_owned(),
        limit: Cores::new(1.0).expect("a valid limit"),
        run_started_micros: 1,
    };
    let mut ledger = Ledger::create(state_dir, run).expect("create the run file");
    ledger
        .record_stop(ProcessKey {
            pid: pid_of(helper),
            started,
        })
        .expect("record the stop");
    ledger.path().to_path_buf()
}

#[test]
fn the_test_reads_the_ignored_mask_at_the_right_offset() {
    // The Rust runtime ignores SIGPIPE, and nothing here ignores SIGUSR2.
    let mask = ignored_mask(libc::pid_t::try_from(std::process::id()).expect("a pid"))
        .expect("the kernel gives the mask");
    assert_ne!(mask & bit(libc::SIGPIPE), 0, "{mask:#x}");
    assert_eq!(mask & bit(libc::SIGUSR2), 0, "{mask:#x}");
}

#[test]
fn the_guardian_releases_its_run_file_at_the_end_of_its_input() {
    let directory = test_directory();
    let name = unique_name(false);
    let helper = start_stopped_helper(directory.path(), &name);
    let state_dir = directory.path().join("state");
    let run_file = forged_run_file(&state_dir, &name, &helper);
    let stderr = directory.path().join("guardian.stderr");
    let mut guardian = start_guardian(&run_file, &stderr);

    thread::sleep(QUIET);
    assert!(helper.is_stopped(), "the helper stays stopped");
    assert!(run_file.exists(), "the run file stays");
    assert!(guardian.pending_events().is_empty(), "the guardian runs on");

    drop(guardian.input.take());
    assert_eq!(guardian.wait_for_end(), Some(0));
    let deadline = Instant::now() + EVENT_TIMEOUT;
    while helper.is_stopped() {
        assert!(Instant::now() < deadline, "the helper is still stopped");
        thread::sleep(Duration::from_millis(10));
    }
    assert!(!run_file.exists(), "the guardian deleted the run file");
    assert!(run_files(&state_dir).is_empty());
    let report = fs::read_to_string(&stderr).expect("the stderr file");
    let pid = std::process::id();
    let helper_pid = pid_of(&helper);
    assert!(
        report.contains(&format!(
            "wb: guardian: {name}: wb pid {pid} is gone: ORPHANED"
        )),
        "{report}"
    );
    assert!(
        report.contains(&format!(
            "wb: guardian:   resumed pid {helper_pid} ({name})"
        )),
        "{report}"
    );
}

#[test]
fn the_guardian_ignores_sigint_sigterm_sighup_and_sigtstp() {
    let directory = test_directory();
    let run_file = directory.path().join("missing.jsonl");
    let stderr = directory.path().join("guardian.stderr");
    let mut guardian = start_guardian(&run_file, &stderr);
    wait_until_ignoring(&guardian);

    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGTSTP] {
        guardian.signal(signal);
    }
    thread::sleep(QUIET);
    assert_eq!(guardian.pending_events(), Vec::new());
    assert!(!guardian.is_stopped(), "SIGTSTP did not stop the guardian");

    drop(guardian.input.take());
    assert_eq!(guardian.wait_for_end(), Some(0));
}

#[test]
fn the_guardian_with_no_run_file_exits_0_and_prints_nothing() {
    let directory = test_directory();
    let run_file = directory.path().join("missing.jsonl");
    let stderr = directory.path().join("guardian.stderr");
    let mut guardian = start_guardian(&run_file, &stderr);
    drop(guardian.input.take());
    assert_eq!(guardian.wait_for_end(), Some(0));
    assert_eq!(fs::read_to_string(&stderr).expect("the stderr file"), "");
}
