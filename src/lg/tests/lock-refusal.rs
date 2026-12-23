//! End-to-end tests of the text that lg gives when it refuses the thing at
//! its lock path.
//!
//! Each test puts a thing that lg refuses at the lock path, reads the text,
//! and runs each command of the text in the order of the text. Then a new
//! request must work. Each test has its own `LG_DIR`, and the user of the
//! test owns each file, so no command needs `sudo`. The unit tests of
//! `lg::refusal` give a different user.

#![cfg(unix)]

#[expect(
    dead_code,
    reason = "each test binary uses a different part of the shared helpers"
)]
mod support;

use std::fs::{self, File, OpenOptions};
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Output;
use std::time::{SystemTime, UNIX_EPOCH};

use gitscratch::testing::executable::write_executable;
use lg::place::LOCK_FILE_NAME;
use support::{
    code, daemons_of, process_is_gone, stderr, wait_until, Fixture, REQUEST_TIMEOUT, WAIT_BOUND,
};

/// The arguments of a request that must work after the fix.
const REQUEST: &[&str] = &["-c", "1", "--name", "after", "--timeout", REQUEST_TIMEOUT];

/// The indent of each command line of the text.
const COMMAND_INDENT: &str = "  ";

/// Gives the lock path of the fixture.
fn lock_of(fixture: &Fixture) -> PathBuf {
    fixture.dir.join(LOCK_FILE_NAME)
}

/// Runs a request that lg must refuse, and gives the text of the refusal
/// without the prefix `lg: `.
fn refusal(fixture: &Fixture) -> String {
    refusal_from(fixture, Path::new(env!("CARGO_BIN_EXE_lg")))
}

/// Runs the refused request with the lg binary at `program`, and gives the
/// text of the refusal without the prefix `lg: `.
fn refusal_from(fixture: &Fixture, program: &Path) -> String {
    let output = fixture
        .command_of(
            program,
            &["-c", "1", "--name", "refused", "--timeout", REQUEST_TIMEOUT],
        )
        .output()
        .expect("lg must start");
    assert_eq!(code(&output), 1, "lg did not refuse: {}", stderr(&output));
    let text = stderr(&output);
    let text = text.trim_end();
    text.strip_prefix("lg: ")
        .unwrap_or_else(|| panic!("the text has no prefix: {text}"))
        .to_owned()
}

/// Gives the command lines of the text, without their indent.
fn commands(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| line.strip_prefix(COMMAND_INDENT))
        .map(str::to_owned)
        .collect()
}

/// The command that removes `path`, as the text gives it.
fn removal(command: &str, path: &Path) -> String {
    format!(
        "{command} {}",
        shellquote::shell_quote(&path.to_string_lossy())
    )
}

/// Runs each command in a shell, in order. Each must succeed.
fn run_each(commands: &[String]) {
    for command in commands {
        let output: Output = childenv::fixture_command("sh")
            .args(["-c", command])
            .output()
            .expect("sh must start");
        assert_eq!(code(&output), 0, "{command} failed: {}", stderr(&output));
    }
}

/// Runs the request that must work after the fix.
fn assert_request_works(fixture: &Fixture) {
    let output = fixture.lg(REQUEST);
    assert_eq!(
        code(&output),
        0,
        "the request after the fix failed: {}",
        stderr(&output)
    );
}

/// Tells if nothing is at `path`. A symbolic link counts as a thing.
fn nothing_at(path: &Path) -> bool {
    matches!(fs::symlink_metadata(path), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

/// Makes the directory, a lock file, and a second name of the lock file.
fn lock_file_with_two_names(fixture: &Fixture) -> PathBuf {
    fixture.make_dir();
    let lock = lock_of(fixture);
    File::create(&lock).expect("make the lock file");
    fs::hard_link(&lock, fixture.dir.join("second-name")).expect("make the second name");
    lock
}

#[test]
fn a_lock_file_with_two_names_and_no_daemon_is_fixed_by_its_rm_step() {
    let fixture = Fixture::new();
    let lock = lock_file_with_two_names(&fixture);

    let text = refusal(&fixture);

    assert!(
        text.starts_with(&format!(
            "lg refuses {}: the file has 2 names, and lg uses a lock file with one name only.\n\
             No daemon holds the lock. Remove the file. ",
            lock.display()
        )),
        "{text}"
    );
    let steps = commands(&text);
    assert_eq!(steps, [removal("rm", &lock)], "{text}");
    run_each(&steps);
    assert!(nothing_at(&lock), "the rm step left the lock file");
    assert_request_works(&fixture);
}

/// The daemon reads the same facts as the client, thus a failed start of
/// the daemon gives the same steps.
#[test]
fn a_failed_start_of_the_daemon_gives_the_same_text_as_a_client() {
    let fixture = Fixture::new();
    lock_file_with_two_names(&fixture);
    let dir = fixture.dir.display().to_string();

    let daemon = fixture.lg(&["daemon", "--dir", &dir]);
    let client = refusal(&fixture);

    assert_eq!(code(&daemon), 1, "the daemon did not refuse the lock file");
    assert_eq!(stderr(&daemon).trim_end(), client);
}

#[test]
fn a_daemon_that_holds_a_lock_file_with_two_names_is_stopped_before_the_rm_step() {
    let fixture = Fixture::new();
    let output = fixture.lg(&["-c", "1", "--name", "before", "--timeout", REQUEST_TIMEOUT]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let old = fixture.daemon_pid();
    let lock = lock_of(&fixture);
    fs::hard_link(&lock, fixture.dir.join("second-name")).expect("make the second name");

    let text = refusal(&fixture);

    let user = support::tool_stdout("id", &["-un"]);
    assert!(
        text.contains(&format!(
            "\nThe daemon of {} runs as process {old} and holds the lock. Stop the daemon first. ",
            user.trim()
        )),
        "{text}"
    );
    let steps = commands(&text);
    assert_eq!(
        steps,
        [format!("kill {old}"), removal("rm", &lock)],
        "{text}"
    );
    run_each(&steps);
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(old)),
        "the kill step did not stop the daemon {old}"
    );
    assert_request_works(&fixture);
    assert_ne!(fixture.daemon_pid(), old);
    assert!(
        wait_until(WAIT_BOUND, || daemons_of(&fixture.dir).len() == 1),
        "daemons: {:?}",
        daemons_of(&fixture.dir)
    );
}

/// A directory that holds a copy of the lg binary. The drop removes it.
struct CopyDir(PathBuf);

impl Drop for CopyDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A daemon that a copy of lg with another file name started is a daemon of
/// lg for the text, thus the text gives the stop step before the rm step.
#[test]
fn a_daemon_of_a_copy_of_lg_with_another_name_is_stopped_before_the_rm_step() {
    let fixture = Fixture::new();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |time| time.as_nanos());
    let copy_dir =
        CopyDir(std::env::temp_dir().join(format!("lg-copy-{}-{nanos}", std::process::id())));
    fs::create_dir(&copy_dir.0).expect("make the directory of the copy");
    let copy = copy_dir.0.join("lg-dev");
    let binary = fs::read(env!("CARGO_BIN_EXE_lg")).expect("read the lg binary");
    write_executable(&copy, binary).expect("write the copy of the lg binary");

    let output = fixture
        .command_of(
            &copy,
            &["-c", "1", "--name", "before", "--timeout", REQUEST_TIMEOUT],
        )
        .output()
        .expect("the copy must start");
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let old = fixture.daemon_pid();
    let lock = lock_of(&fixture);
    fs::hard_link(&lock, fixture.dir.join("second-name")).expect("make the second name");

    let text = refusal_from(&fixture, &copy);

    let user = support::tool_stdout("id", &["-un"]);
    assert!(
        text.contains(&format!(
            "\nThe daemon of {} runs as process {old} and holds the lock. Stop the daemon first. ",
            user.trim()
        )),
        "{text}"
    );
    let steps = commands(&text);
    assert_eq!(
        steps,
        [format!("kill {old}"), removal("rm", &lock)],
        "{text}"
    );
    run_each(&steps);
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(old)),
        "the kill step did not stop the daemon {old}"
    );
    assert_request_works(&fixture);
    assert!(
        wait_until(WAIT_BOUND, || daemons_of(&fixture.dir).len() == 1),
        "daemons: {:?}",
        daemons_of(&fixture.dir)
    );
}

/// Gives a constant of `fcntl` as a field of a lock record. `libc` gives some
/// of them as a `c_short` on macOS and as a `c_int` on Linux. Each is a small
/// number, so the conversion never fails.
fn short(raw: impl TryInto<libc::c_short>) -> libc::c_short {
    raw.try_into().unwrap_or(0)
}

/// A lock that this process holds. The drop closes the file, and the kernel
/// then releases the lock.
struct HeldLock {
    _file: File,
}

impl HeldLock {
    /// Takes a write lock on the whole file at `path`.
    fn take(path: &Path) -> Self {
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .expect("open the file to lock");
        let record = libc::flock {
            l_start: 0,
            l_len: 0,
            l_pid: 0,
            l_type: short(libc::F_WRLCK),
            l_whence: short(libc::SEEK_SET),
        };
        // SAFETY: The descriptor is open for the life of `file`. `F_SETLK`
        // takes a pointer to one `flock` record and only reads it.
        let result = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETLK, &raw const record) };
        assert_ne!(
            result,
            -1,
            "the lock failed: {}",
            io::Error::last_os_error()
        );
        Self { _file: file }
    }
}

/// Decision D-910-1 of issue #910: a process that is not a daemon of lg can
/// hold the lock of a file with two names. The text names it, and it never
/// tells a person to stop it.
#[test]
fn a_holder_that_is_not_a_daemon_of_lg_is_named_and_only_the_rm_step_is_given() {
    let fixture = Fixture::new();
    fixture.make_dir();
    let other = fixture.dir.join("file-of-another-program");
    File::create(&other).expect("make the file of the other program");
    let held = HeldLock::take(&other);
    let lock = lock_of(&fixture);
    fs::hard_link(&other, &lock).expect("make the lock path a second name");

    let text = refusal(&fixture);

    assert!(
        text.contains(&format!("\nProcess {} (", std::process::id())),
        "{text}"
    );
    assert!(
        text.contains(" holds the lock. It is not a daemon of lg, thus do not stop it.\n"),
        "{text}"
    );
    let steps = commands(&text);
    assert_eq!(steps, [removal("rm", &lock)], "{text}");
    run_each(&steps);
    assert_request_works(&fixture);
    assert!(other.exists(), "the rm step removed the other name");
    drop(held);
}

/// Makes a FIFO at `path`.
fn make_fifo(path: &Path) {
    use std::os::unix::ffi::OsStrExt;
    let name = std::ffi::CString::new(path.as_os_str().as_bytes()).expect("a C string");
    // SAFETY: `name` is a C string that lives for the call, and `mkfifo`
    // only reads it.
    let result = unsafe { libc::mkfifo(name.as_ptr(), 0o666) };
    assert_eq!(result, 0, "mkfifo failed: {}", io::Error::last_os_error());
}

/// Runs the fix of the text for the thing at the lock path of `fixture`.
/// The text must name the thing as `noun`, and give `command` to remove it.
fn assert_kind_is_fixed(fixture: &Fixture, noun: &str, command: &str) {
    let lock = lock_of(fixture);

    let text = refusal(fixture);

    assert!(
        text.starts_with(&format!(
            "lg refuses {}: it is a {noun}, not a regular file.\nRemove the {noun}. ",
            lock.display()
        )),
        "{text}"
    );
    let steps = commands(&text);
    assert_eq!(steps, [removal(command, &lock)], "{text}");
    run_each(&steps);
    assert!(nothing_at(&lock), "the step left the {noun}");
    assert_request_works(fixture);
}

#[test]
fn a_fifo_at_the_lock_path_is_named_and_removed() {
    let fixture = Fixture::new();
    fixture.make_dir();
    make_fifo(&lock_of(&fixture));

    assert_kind_is_fixed(&fixture, "FIFO", "rm");
}

#[test]
fn a_directory_at_the_lock_path_is_named_and_removed_with_its_content() {
    let fixture = Fixture::new();
    fixture.make_dir();
    let lock = lock_of(&fixture);
    fs::create_dir(&lock).expect("make the directory");
    fs::write(lock.join("inside"), b"x").expect("make a file in the directory");

    assert_kind_is_fixed(&fixture, "directory", "rm -r");
}

#[test]
fn a_symbolic_link_at_the_lock_path_is_named_and_removed_and_its_target_stays() {
    let fixture = Fixture::new();
    fixture.make_dir();
    let target = fixture.dir.join("link-target");
    fs::write(&target, b"x").expect("make the target");
    symlink(&target, lock_of(&fixture)).expect("make the symbolic link");

    assert_kind_is_fixed(&fixture, "symbolic link", "rm");

    assert!(
        target.exists(),
        "the rm step removed the target of the link"
    );
}

#[test]
fn a_directory_with_a_space_in_its_path_gets_a_command_that_works() {
    let mut fixture = Fixture::new();
    fixture.dir = PathBuf::from(format!("{} with space", fixture.dir.display()));
    let lock = lock_file_with_two_names(&fixture);

    let text = refusal(&fixture);

    let steps = commands(&text);
    assert_eq!(steps, [removal("rm", &lock)], "{text}");
    run_each(&steps);
    assert!(nothing_at(&lock), "the rm step left the lock file");
    assert_request_works(&fixture);
}
