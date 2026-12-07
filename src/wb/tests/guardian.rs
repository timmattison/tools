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
    Watched, BIN, BUSY_HELPER, DEADLINE_VARIABLE, EVENT_TIMEOUT, IDLE_HELPER,
};
use wb::ledger::{Ledger, RunRecord};
use wb::limit::Cores;
use wb::meter::{ProcessKey, StartTime};

/// The signals that the guardian ignores, as the kernel numbers them. The
/// test names them here, so a change of the guardian shows in two places.
const IGNORED: [libc::c_int; 6] = [
    libc::SIGINT,
    libc::SIGTERM,
    libc::SIGHUP,
    libc::SIGQUIT,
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
fn the_guardian_ignores_sigint_sigterm_sighup_sigquit_and_sigtstp() {
    let directory = test_directory();
    let run_file = directory.path().join("missing.jsonl");
    let stderr = directory.path().join("guardian.stderr");
    let mut guardian = start_guardian(&run_file, &stderr);
    wait_until_ignoring(&guardian);

    for signal in [
        libc::SIGINT,
        libc::SIGTERM,
        libc::SIGHUP,
        libc::SIGQUIT,
        libc::SIGTSTP,
    ] {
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

/// The bound that each `wb` of the tests below gets, in seconds.
const EXIT_AFTER: &str = "60";

/// The time in which each process must run again after a `SIGKILL` of `wb`.
const RESUME_BOUND: Duration = Duration::from_secs(1);

/// The time between two reads while a test waits.
const POLL: Duration = Duration::from_millis(10);

/// Starts `wb` from `program` with a tiny limit of the processes of `name`.
/// The run file goes into `state_dir`, and the standard error into `stderr`.
/// With `own_group`, `wb` leads a process group of its own.
fn start_wb(
    program: &Path,
    name: &str,
    state_dir: &Path,
    stderr: &Path,
    own_group: bool,
) -> Watched {
    let mut command = childenv::fixture_command(program);
    command
        .arg(name)
        .args(["-p", "0.01"])
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--system-state-dir")
        .arg(state_dir.with_file_name("system"))
        .args(["--exit-after", EXIT_AFTER])
        .stdout(Stdio::null())
        .stderr(Stdio::from(File::create(stderr).expect("the stderr file")));
    if own_group {
        std::os::unix::process::CommandExt::process_group(&mut command, 0);
    }
    Watched::start(command)
}

/// Starts a busy helper from a link of this test binary named `name` in
/// `directory`.
fn start_busy_helper(directory: &Path, name: &str) -> Watched {
    let program = link_this_binary(directory, name);
    let mut command = helper_command(&program, BUSY_HELPER);
    command
        .env(DEADLINE_VARIABLE, HELPER_DEADLINE_MS)
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Watched::start(command)
}

/// Reads the row of the process `pid`, or `None` when it is gone.
fn row_of(pid: u32) -> Option<wb::snapshot::ProcessRow> {
    let mut kernel = wb::macos::MacKernel::new().expect("open the kernel reader");
    let snapshot = wb::scan::Kernel::snapshot(&mut kernel).expect("read the process list");
    snapshot.get(pid).cloned()
}

/// Waits until `wb` has one child, and gives its pid.
fn wait_for_guardian(wb: &Watched) -> u32 {
    let deadline = Instant::now() + EVENT_TIMEOUT;
    loop {
        let children = support::children_of(pid_of(wb));
        if let [guardian] = children.as_slice() {
            return *guardian;
        }
        assert!(
            Instant::now() < deadline,
            "wb has no guardian within {EVENT_TIMEOUT:?}: {children:?}"
        );
        thread::sleep(POLL);
    }
}

/// Waits until `condition` is true, and gives the time that it took.
fn wait_until(what: &str, bound: Duration, mut condition: impl FnMut() -> bool) -> Duration {
    let started = Instant::now();
    loop {
        if condition() {
            return started.elapsed();
        }
        assert!(
            started.elapsed() < bound,
            "{what} did not happen within {bound:?}"
        );
        thread::sleep(POLL);
    }
}

#[test]
fn after_a_sigkill_of_wb_its_guardian_resumes_each_process_within_1_s_and_deletes_the_run_file() {
    let directory = test_directory();
    let name = unique_name(false);
    let state_dir = directory.path().join("state");
    let helper = start_busy_helper(directory.path(), &name);
    let wb = start_wb(
        Path::new(BIN),
        &name,
        &state_dir,
        &directory.path().join("wb.stderr"),
        false,
    );
    helper.wait_for(Event::Stopped);
    assert!(helper.is_stopped());
    let _guardian = wait_for_guardian(&wb);
    assert_eq!(run_files(&state_dir).len(), 1);

    wb.signal(libc::SIGKILL);
    let killed = Instant::now();
    assert_eq!(wb.wait_for_end(), None, "a signal ended wb");
    wait_until(
        "the resume of the helper",
        RESUME_BOUND.saturating_sub(killed.elapsed()),
        || !helper.is_stopped(),
    );
    wait_until(
        "the delete of the run file",
        RESUME_BOUND.saturating_sub(killed.elapsed()),
        || run_files(&state_dir).is_empty(),
    );
    eprintln!(
        "from the kill to the resume and the delete: {:?}",
        killed.elapsed()
    );
}

#[test]
fn a_sigint_to_the_process_group_of_wb_reaches_wb_and_not_its_guardian_and_the_run_ends_clean() {
    let directory = test_directory();
    let name = unique_name(false);
    let state_dir = directory.path().join("state");
    let stderr = directory.path().join("wb.stderr");
    let helper = start_busy_helper(directory.path(), &name);
    let wb = start_wb(Path::new(BIN), &name, &state_dir, &stderr, true);
    helper.wait_for(Event::Stopped);
    assert!(helper.is_stopped());
    let guardian_pid = wait_for_guardian(&wb);
    let guardian = row_of(guardian_pid).expect("the guardian runs");
    let wb_row = row_of(pid_of(&wb)).expect("wb runs");
    assert_eq!(
        guardian.pgid, guardian_pid,
        "the guardian leads its own group"
    );
    assert_ne!(
        guardian.pgid, wb_row.pgid,
        "the guardian is outside the group of wb"
    );
    let started = wb::scan::Kernel::task(
        &mut wb::macos::MacKernel::new().expect("open the kernel reader"),
        guardian_pid,
    )
    .expect("the kernel knows the guardian")
    .started;

    // SAFETY: the kill sends a signal and touches no memory. The group of wb
    // holds wb only, and this test process is not in it.
    let sent = unsafe { libc::kill(-wb.pid, libc::SIGINT) };
    assert_eq!(sent, 0, "send SIGINT to the group");
    assert_eq!(wb.wait_for_end(), Some(0));
    wait_until("the resume of the helper", EVENT_TIMEOUT, || {
        !helper.is_stopped()
    });
    assert!(run_files(&state_dir).is_empty(), "the run file is gone");
    wait_until("the end of the guardian", EVENT_TIMEOUT, || {
        wb::scan::Kernel::task(
            &mut wb::macos::MacKernel::new().expect("open the kernel reader"),
            guardian_pid,
        )
        .is_none_or(|task| task.started != started)
    });
    let report = fs::read_to_string(&stderr).expect("the stderr file");
    assert!(
        !report.lines().any(|line| line.starts_with("wb: guardian:")),
        "{report}"
    );
}

#[test]
fn when_wb_cannot_start_its_guardian_it_exits_1_before_any_stop() {
    let directory = test_directory();
    let name = unique_name(false);
    let state_dir = directory.path().join("state");
    let stderr = directory.path().join("wb.stderr");
    let helper = start_busy_helper(directory.path(), &name);
    let mut command = childenv::fixture_command(BIN);
    command
        .arg(&name)
        .args(["-p", "0.01"])
        .arg("--state-dir")
        .arg(&state_dir)
        .arg("--system-state-dir")
        .arg(state_dir.with_file_name("system"))
        .args(["--exit-after", EXIT_AFTER])
        .stdout(Stdio::null())
        .stderr(Stdio::from(File::create(&stderr).expect("the stderr file")));
    // SAFETY: the closure runs between fork and exec. It calls only
    // `getrlimit` and `setrlimit`, which are async-signal-safe, and it
    // touches no memory of the parent.
    unsafe {
        std::os::unix::process::CommandExt::pre_exec(&mut command, || {
            let mut limit = libc::rlimit {
                rlim_cur: 0,
                rlim_max: 0,
            };
            if libc::getrlimit(libc::RLIMIT_NPROC, &raw mut limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            limit.rlim_cur = 1;
            if libc::setrlimit(libc::RLIMIT_NPROC, &raw const limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let wb = Watched::start(command);
    assert_eq!(wb.wait_for_end(), Some(1));
    let report = fs::read_to_string(&stderr).expect("the stderr file");
    assert!(
        report.contains("cannot start the guardian, thus wb stopped no process"),
        "{report}"
    );
    thread::sleep(QUIET);
    let events = helper.pending_events();
    assert!(!events.contains(&Event::Stopped), "{events:?}");
    assert!(!helper.is_stopped(), "wb stopped the helper");
    assert!(run_files(&state_dir).is_empty(), "the run file is gone");
}

#[test]
fn wb_never_limits_its_own_guardian() {
    let directory = test_directory();
    let other = test_directory();
    let name = unique_name(false);
    let state_dir = directory.path().join("state");
    let program = support::link(directory.path(), &name, Path::new(BIN));
    let helper = start_busy_helper(other.path(), &name);
    let wb = start_wb(
        &program,
        &name,
        &state_dir,
        &directory.path().join("wb.stderr"),
        false,
    );
    helper.wait_for(Event::Stopped);
    let guardian_pid = wait_for_guardian(&wb);

    let deadline = Instant::now() + Duration::from_millis(500);
    while Instant::now() < deadline {
        let row = row_of(guardian_pid).expect("the guardian runs");
        assert!(!row.stopped, "wb stopped its guardian");
        thread::sleep(POLL);
    }
    wait_until(
        "the skip of the guardian in the run file",
        EVENT_TIMEOUT,
        || {
            wb::ledger::read_runs(&state_dir)
                .expect("read the runs")
                .into_iter()
                .flatten()
                .any(|run| {
                    run.skips
                        .iter()
                        .any(|skip| skip.pid == guardian_pid && skip.reason == "the guardian of wb")
                })
        },
    );
    wb.signal(libc::SIGTERM);
    assert_eq!(wb.wait_for_end(), Some(0));
}

/// The time in which `wb` must replace a guardian that ended.
const RESTART_BOUND: Duration = Duration::from_secs(2);

#[test]
fn when_the_guardian_is_killed_wb_starts_a_new_one_within_2_s() {
    let directory = test_directory();
    let name = unique_name(false);
    let state_dir = directory.path().join("state");
    let stderr = directory.path().join("wb.stderr");
    let helper = start_busy_helper(directory.path(), &name);
    let wb = start_wb(Path::new(BIN), &name, &state_dir, &stderr, false);
    helper.wait_for(Event::Stopped);
    let first = wait_for_guardian(&wb);

    // SAFETY: the kill sends a signal and touches no memory.
    let sent = unsafe { libc::kill(libc::pid_t::try_from(first).expect("a pid"), libc::SIGKILL) };
    assert_eq!(sent, 0, "kill the guardian");
    let killed = Instant::now();
    let mut second = 0;
    let took = wait_until(
        "the new guardian",
        RESTART_BOUND,
        || match support::children_of(pid_of(&wb)).as_slice() {
            [child] if *child != first => {
                second = *child;
                true
            }
            _ => false,
        },
    );
    eprintln!(
        "from the kill to the new guardian: {took:?} ({:?})",
        killed.elapsed()
    );
    wait_until("the report of the restart", RESTART_BOUND, || {
        fs::read_to_string(&stderr).is_ok_and(|text| {
            text.contains(&format!(
                "wb: the guardian pid {first} is gone, thus wb started a new guardian, pid {second}."
            ))
        })
    });

    wb.signal(libc::SIGKILL);
    assert_eq!(wb.wait_for_end(), None, "a signal ended wb");
    wait_until("the resume of the helper", RESUME_BOUND, || {
        !helper.is_stopped()
    });
    wait_until("the delete of the run file", RESUME_BOUND, || {
        run_files(&state_dir).is_empty()
    });
}

#[test]
fn when_wb_cannot_start_a_new_guardian_it_resumes_the_group_and_exits_1() {
    let directory = test_directory();
    let name = unique_name(false);
    let state_dir = directory.path().join("state");
    let stderr = directory.path().join("wb.stderr");
    let helper = start_busy_helper(directory.path(), &name);
    let program = support::link(directory.path(), "wb-copy", Path::new(BIN));
    let wb = start_wb(&program, &name, &state_dir, &stderr, false);
    helper.wait_for(Event::Stopped);
    let first = wait_for_guardian(&wb);

    fs::remove_file(&program).expect("delete the link of wb");
    // SAFETY: the kill sends a signal and touches no memory.
    let sent = unsafe { libc::kill(libc::pid_t::try_from(first).expect("a pid"), libc::SIGKILL) };
    assert_eq!(sent, 0, "kill the guardian");
    assert_eq!(wb.wait_for_end(), Some(1));
    wait_until("the resume of the helper", EVENT_TIMEOUT, || {
        !helper.is_stopped()
    });
    assert!(run_files(&state_dir).is_empty(), "the run file is gone");
    let report = fs::read_to_string(&stderr).expect("the stderr file");
    assert!(
        report.contains(&format!(
            "the guardian pid {first} is gone, and wb cannot start a new guardian"
        )),
        "{report}"
    );
}
