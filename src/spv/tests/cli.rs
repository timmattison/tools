//! Black-box tests for the `spv` binary, driving the real CLI end to end.
//!
//! Every test starts its own child process and inspects that child by its PID,
//! so a run never depends on what else runs on the machine. The name of the
//! child carries the process id of the test and a nanosecond timestamp, so two
//! concurrent runs of the same test stay apart.

// Every child of this file starts in a process group of its own, through
// `CommandExt::process_group`, and `Drop` kills that group with `libc::kill`.
// Windows has neither call. `spv` itself still builds there, because it keeps a
// `#[cfg(not(unix))]` path for the user name and for the root check. So the
// crate stays portable and this test target stands on Unix only.
#![cfg(unix)]

use std::net::TcpListener;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use gitscratch::testing::executable::write_executable;

/// Keeps a socket of this test process out of the children this file starts.
///
/// macOS has no `SOCK_CLOEXEC`, so the standard library creates a socket and
/// then marks it close-on-exec in a second call. A `spawn` on another thread
/// between the two calls hands the socket to the child, and `lsof` then reports
/// a listening port for a process that never opened one. That is what a run of
/// this file did: the sleeping shell held file descriptor 46, the loopback
/// listener of the test below it.
///
/// Every start of a child and every bind of a socket takes this lock, so the
/// two never overlap.
static SPAWN_LOCK: Mutex<()> = Mutex::new(());

/// Takes the lock, and takes it again after a test that panicked poisoned it.
fn spawn_lock() -> MutexGuard<'static, ()> {
    SPAWN_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Invoke the freshly-built `spv` binary.
fn spv() -> Command {
    childenv::fixture_command(env!("CARGO_BIN_EXE_spv"))
}

/// Builds a token that no concurrent run of this test can also build.
fn unique_token(prefix: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock stands after the epoch")
        .as_nanos();
    format!("{prefix}{}_{nanos}", std::process::id())
}

/// Splits the output of a command into its success flag, its stdout, and its stderr.
fn run(output: Output) -> (bool, String, String) {
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// How long a child waits before it stops on its own.
///
/// `Drop` kills the child when the test ends, so this bound only matters when a
/// run is killed outright. It must still outlast the slowest run of this file:
/// a bound of 30 seconds lost its children under load, and three tests then
/// reported that the process they had just started did not exist.
const SLEEPER_SECONDS: u32 = 300;

/// The `PATH` that every child of this file starts with.
///
/// The child is a shell that runs `sleep`, so it needs a `PATH` that holds the
/// standard tools of the system.
const CHILD_PATH: &str = "/usr/bin:/bin";

/// A child process that the test starts, inspects, and kills.
///
/// The shell holds the marker in its own command line, because `sleep` is not
/// the last command of the script and the shell thus keeps its own process.
struct Sleeper {
    child: Child,
}

impl Sleeper {
    /// Starts a child whose command line holds `marker`.
    ///
    /// The environment starts empty. A test below reads the environment of this
    /// child with `--env`, and it prints the whole standard output in its
    /// failure message. The environment of the test runner holds the real
    /// credentials of whoever runs the suite, so an inherited environment puts
    /// them in the output of the tool and then in the log. macOS hides that
    /// leak today, because it refuses the environment of another process. One
    /// change in that behavior turns the leak loose, so this helper clears the
    /// environment itself rather than trust the kernel.
    ///
    /// `PATH` then comes back with a fixed value, because `/bin/sh` must still
    /// find `sleep`. A shell that gets no `PATH` falls back to a default of its
    /// own, and a test must depend on no such hidden default. The caller sets
    /// its own variables last, so a caller that gives a `PATH` wins.
    ///
    /// # Arguments
    ///
    /// * `marker` - Text to put in the command line of the child
    /// * `env` - Extra environment variables for the child
    fn spawn(marker: &str, env: &[(&str, &str)]) -> Self {
        Self::start(marker, env, None)
    }

    /// Starts a child like `spawn`, with `dir` as its working directory.
    ///
    /// # Arguments
    ///
    /// * `marker` - Text to put in the command line of the child
    /// * `env` - Extra environment variables for the child
    /// * `dir` - The working directory of the child
    fn spawn_in(marker: &str, env: &[(&str, &str)], dir: &Path) -> Self {
        Self::start(marker, env, Some(dir))
    }

    /// Starts the child for `spawn` and `spawn_in`.
    fn start(marker: &str, env: &[(&str, &str)], dir: Option<&Path>) -> Self {
        let mut command = childenv::fixture_command("/bin/sh");
        command
            .arg("-c")
            .arg(format!("sleep {SLEEPER_SECONDS}; : {marker}"))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .env_clear()
            .env("PATH", CHILD_PATH)
            // The shell forks `sleep`, so killing the shell alone leaves the
            // grandchild behind, reparented to process 1. A group of its own
            // lets `Drop` kill both with one call.
            .process_group(0);
        for (name, value) in env {
            command.env(name, value);
        }
        if let Some(dir) = dir {
            command.current_dir(dir);
        }
        // `spawn` returns after the child has replaced itself with /bin/sh: a
        // failed exec comes back as an error here. So the command line of the
        // child already stands, and no test needs to wait for it.
        let child = {
            let _guard = spawn_lock();
            command.spawn().expect("/bin/sh starts")
        };
        Self { child }
    }

    /// The process id of the child.
    fn pid(&self) -> u32 {
        self.child.id()
    }
}

impl Drop for Sleeper {
    fn drop(&mut self) {
        if let Ok(group) = i32::try_from(self.child.id()) {
            // SAFETY: kill is a POSIX call that takes no pointer. A negative
            // argument names the process group of that number, which
            // `process_group(0)` made equal to the process id of the shell. So
            // this reaches the shell and the `sleep` it forked.
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A directory that the test makes and removes.
///
/// Declare it before the `Sleeper` that runs in it. Rust drops the locals in
/// the reverse order, so the child dies before the directory goes.
struct ScratchDir {
    path: PathBuf,
}

impl ScratchDir {
    /// Makes an empty directory with a name no other run can also build.
    fn new(prefix: &str) -> Self {
        let path = std::env::temp_dir().join(unique_token(prefix));
        std::fs::create_dir(&path).expect("the temporary directory accepts a new directory");
        Self { path }
    }

    /// The path as the test built it.
    fn path(&self) -> &Path {
        &self.path
    }

    /// The path as the kernel reports it. On macOS the temporary directory
    /// lies under `/var`, a link to `/private/var`.
    fn canonical(&self) -> PathBuf {
        std::fs::canonicalize(&self.path).expect("the directory exists")
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

/// Starts a child, waits for it to finish, and returns the id it no longer uses.
fn reaped_pid() -> u32 {
    let mut child = childenv::fixture_command("/bin/sh")
        .arg("-c")
        .arg("exit 0")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("/bin/sh starts");
    let pid = child.id();
    let _ = child.wait();
    pid
}

#[test]
fn a_name_that_matches_nothing_is_reported_and_the_run_fails() {
    let name = unique_token("spv_no_such_process_");
    let (ok, _stdout, stderr) = run(spv().arg(&name).output().expect("spv runs"));

    assert!(!ok, "a search that matches nothing fails");
    assert!(
        stderr.contains(&name),
        "the message names the pattern; stderr: {stderr}"
    );
}

#[test]
fn no_argument_prints_the_usage_text_and_fails() {
    let (ok, _stdout, stderr) = run(spv().output().expect("spv runs"));

    assert!(!ok, "a run without a pattern fails");
    assert!(
        stderr.contains("Usage"),
        "the run prints the usage text; stderr: {stderr}"
    );
}

#[test]
fn the_long_help_says_that_one_pid_prints_the_detail_card() {
    let (ok, stdout, stderr) = run(spv().arg("--help").output().expect("spv runs"));

    assert!(ok, "--help succeeds; stderr: {stderr}");
    assert!(
        stdout.contains("spv 77763           - Show the detail card of PID 77763"),
        "the example of one PID names the card; stdout: {stdout}"
    );
}

#[test]
fn a_process_id_that_is_gone_gives_a_message_and_not_a_panic() {
    let pid = reaped_pid();
    let (ok, _stdout, stderr) = run(spv()
        .args(["--all", &pid.to_string()])
        .output()
        .expect("spv runs"));

    assert!(!ok, "a process that is gone is not found");
    assert!(
        stderr.contains(&pid.to_string()),
        "the message names the process id; stderr: {stderr}"
    );
    assert!(
        !stderr.contains("panicked"),
        "the run never panics; stderr: {stderr}"
    );
}

#[test]
fn the_two_searches_disagree_on_a_name_whose_case_differs() {
    let mixed = unique_token("SpvCase_");
    let lowered = mixed.to_lowercase();
    let _child = Sleeper::spawn(&mixed, &[]);

    let found_ignoring_case = spv()
        .args(["--full", &lowered])
        .output()
        .expect("spv runs")
        .status
        .success();
    assert!(
        found_ignoring_case,
        "the default search ignores case, so {lowered} finds {mixed}"
    );

    let found_respecting_case = spv()
        .args(["--full", "--case-sensitive", &lowered])
        .output()
        .expect("spv runs")
        .status
        .success();
    assert!(
        !found_respecting_case,
        "--case-sensitive respects case, so {lowered} misses {mixed}"
    );

    let found_exactly = spv()
        .args(["--full", "--case-sensitive", &mixed])
        .output()
        .expect("spv runs")
        .status
        .success();
    assert!(
        found_exactly,
        "--case-sensitive finds the exact name {mixed}"
    );
}

#[test]
fn a_command_line_of_multi_byte_characters_is_found_and_shown() {
    let marker = format!("日本語🎉{}", unique_token(""));
    let _child = Sleeper::spawn(&marker, &[]);

    let (ok, stdout, stderr) = run(spv().args(["--full", &marker]).output().expect("spv runs"));

    assert!(ok, "spv finds the child; stderr: {stderr}");
    assert!(
        stdout.contains("日本語"),
        "the command column shows the characters; stdout: {stdout}"
    );
}

/// Runs `spv` so that it inspects its own process.
///
/// The shell expands `$$` to its own process id and then replaces itself with
/// `spv`, which keeps that id. Every platform gives a process its own
/// environment, and macOS gives the environment of another process to root
/// only, so this is the one way a test without root reads a real environment.
///
/// The environment starts empty. `--show-secrets` prints every value in full,
/// and the environment of the test runner holds the real credentials of whoever
/// runs the suite. An inherited environment would put them in the output of the
/// tool, and a failure message would then carry them into the log.
///
/// # Arguments
///
/// * `flags` - The flags to pass to `spv`, before the process id
/// * `env` - The whole environment for `spv`
fn spv_on_itself(flags: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = childenv::fixture_command("/bin/sh");
    command
        .arg("-c")
        .arg(format!("exec \"$0\" {} $$", flags.join(" ")))
        .arg(env!("CARGO_BIN_EXE_spv"))
        .env_clear();
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().expect("spv runs")
}

#[test]
fn the_environment_section_shows_a_chosen_variable() {
    let name = unique_token("SPV_MARK_");
    let (ok, stdout, stderr) = run(spv_on_itself(&["--env"], &[(name.as_str(), "hello")]));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains(&name),
        "the environment section names the variable; stdout: {stdout}"
    );
    assert!(
        stdout.contains("hello"),
        "the environment section shows the value; stdout: {stdout}"
    );
}

#[test]
fn the_environment_section_hides_a_credential() {
    let name = unique_token("SPV_TOKEN_");
    let (ok, stdout, stderr) = run(spv_on_itself(&["--env"], &[(name.as_str(), "s3cret")]));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains(&name),
        "the environment section names the variable; stdout: {stdout}"
    );
    assert!(
        stdout.contains("<redacted>"),
        "the value is hidden; stdout: {stdout}"
    );
    assert!(
        !stdout.contains("s3cret"),
        "the value never reaches the terminal; stdout: {stdout}"
    );
}

#[test]
fn show_secrets_prints_the_credential_in_full() {
    let name = unique_token("SPV_TOKEN_");
    let (ok, stdout, stderr) = run(spv_on_itself(
        &["--env", "--show-secrets"],
        &[(name.as_str(), "s3cret")],
    ));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    // The failure message names no output. This run prints every value in full,
    // so the output is the one place in this file that must not reach a log.
    assert!(stdout.contains("s3cret"), "--show-secrets prints the value");
}

#[test]
fn the_network_section_shows_a_socket_this_test_opened() {
    // Port 0 asks the operating system for a free port, so two concurrent runs
    // of this test never claim the same one. The lock keeps this socket out of
    // any child that another test starts while it is open.
    let _guard = spawn_lock();
    let listener = TcpListener::bind("127.0.0.1:0").expect("the loopback interface accepts a bind");
    let port = listener
        .local_addr()
        .expect("a bound listener carries an address")
        .port();

    let (ok, stdout, stderr) = run(spv()
        .args(["--net", &std::process::id().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Network connections for"),
        "the section names itself; stdout: {stdout}"
    );
    assert!(
        stdout.contains(&port.to_string()),
        "the section shows the port this test opened ({port}); stdout: {stdout}"
    );
}

#[test]
fn the_network_section_says_it_found_nothing() {
    let child = Sleeper::spawn("quiet", &[]);

    let (ok, stdout, stderr) = run(spv()
        .args(["--net", &child.pid().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Network connections for"),
        "the section names itself even with nothing to show; stdout: {stdout}"
    );
    assert!(
        stdout.contains("none found"),
        "the section says it found nothing; stdout: {stdout}"
    );
}

#[test]
fn a_process_owned_by_another_user_raises_a_warning() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root every process is readable, so there is nothing to warn about.
        return;
    }

    // PID 1 belongs to root on every Unix.
    let (ok, _stdout, stderr) = run(spv().args(["--net", "1"]).output().expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stderr.contains("Warning"),
        "the run warns about the owner; stderr: {stderr}"
    );
    assert!(
        stderr.contains("root") && stderr.contains("sudo"),
        "the warning names the owner and the remedy; stderr: {stderr}"
    );
    assert!(
        stderr.contains("card above") && stderr.contains("section below"),
        "the card and the section both print, so the warning names both; stderr: {stderr}"
    );
}

#[test]
fn a_table_without_a_section_raises_no_warning() {
    // Two PIDs make a table. A table comes from sysctl and reads nothing that
    // the kernel guards. The card of one PID reads the executable and the
    // directory, so it can warn. The test of the card covers that case.
    let pids = format!("1,{}", std::process::id());
    let (ok, _stdout, stderr) = run(spv().arg(pids).output().expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        !stderr.contains("Warning"),
        "a plain listing needs no permission, so it warns about none; stderr: {stderr}"
    );
}

/// macOS usually hands the environment of another process to root only. A run
/// without root must say so rather than print an empty section, because an
/// empty section teaches the reader that the process carries no environment.
///
/// Some Macs hand the environment to the owner of the process too. A GitHub
/// Actions runner is one. There the section must show the environment. Thus
/// the test takes each of the two honest answers, and it refuses the false one.
#[cfg(target_os = "macos")]
#[test]
fn the_environment_of_another_process_is_shown_or_refused_with_a_reason() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root the kernel hands the environment over, so there is nothing to refuse.
        return;
    }
    let child = Sleeper::spawn("plain", &[("SPV_PLAIN", "hello")]);

    let (ok, stdout, stderr) = run(spv()
        .args(["--env", &child.pid().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Environment for"),
        "the section names itself; stdout: {stdout}"
    );
    let section = after_heading(&stdout, "Environment for");
    let shown = section.contains("SPV_PLAIN") && section.contains("hello");
    let refused = section.contains("unavailable:") && section.contains("sudo");
    assert!(
        shown || refused,
        "the section shows the environment, or it says why it is empty and names the remedy; \
         stdout: {stdout}"
    );
    assert!(
        !section.contains("none found"),
        "a refusal never reads as an empty environment; stdout: {stdout}"
    );
}

/// A PATH that holds no `lsof`.
const PATH_WITHOUT_LSOF: &str = "/nonexistent";

/// Runs `spv` on one process with a PATH that holds no `lsof`.
///
/// `spv()` names the binary by its absolute path, so an empty PATH leaves `spv`
/// itself alone and stops only the sections that read `lsof`. `spv` looks for
/// `lsof` once and keeps that answer for the life of the process, so each run
/// needs a child of its own.
///
/// # Arguments
///
/// * `flag` - The section flag to pass to `spv`
/// * `pid` - The process to inspect
///
/// # Returns
///
/// The output of the run.
fn spv_without_lsof(flag: &str, pid: u32) -> Output {
    spv()
        .args([flag, &pid.to_string()])
        .env("PATH", PATH_WITHOUT_LSOF)
        .output()
        .expect("spv runs")
}

/// Finds the line of a section that says the section is unavailable.
///
/// # Arguments
///
/// * `stdout` - The whole standard output of a run
/// * `heading` - The heading of the section. The search starts after it.
///
/// # Returns
///
/// The line, or `None` when the section printed no such line.
fn unavailable_line<'a>(stdout: &'a str, heading: &str) -> Option<&'a str> {
    after_heading(stdout, heading)
        .lines()
        .find(|line| line.contains("unavailable:"))
}

/// Gives the text of a run after a heading.
///
/// The card prints its own text above the sections. A search of the whole
/// output can thus match the card and not the section.
///
/// # Panics
///
/// Panics with the whole output when the heading is missing.
fn after_heading<'a>(stdout: &'a str, heading: &str) -> &'a str {
    stdout
        .split_once(heading)
        .unwrap_or_else(|| panic!("the output holds the heading {heading}; stdout: {stdout}"))
        .1
}

#[test]
fn the_open_files_section_names_the_missing_lsof() {
    // The marker never holds the name of the tool, because the command column
    // of the table prints the marker back into the same output.
    let child = Sleeper::spawn(&unique_token("spv_no_tool_files_"), &[]);

    let (ok, stdout, stderr) = run(spv_without_lsof("--lsof", child.pid()));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Open files for"),
        "the section names itself; stdout: {stdout}"
    );
    let note = unavailable_line(&stdout, "Open files for")
        .unwrap_or_else(|| panic!("the section says it is unavailable; stdout: {stdout}"));
    assert!(
        note.contains("lsof"),
        "the section names the tool it cannot find: {note}"
    );
}

#[test]
fn the_network_section_names_the_missing_lsof() {
    // The marker never holds the name of the tool, because the command column
    // of the table prints the marker back into the same output.
    let child = Sleeper::spawn(&unique_token("spv_no_tool_net_"), &[]);

    let (ok, stdout, stderr) = run(spv_without_lsof("--net", child.pid()));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Network connections for"),
        "the section names itself; stdout: {stdout}"
    );
    let note = unavailable_line(&stdout, "Network connections for")
        .unwrap_or_else(|| panic!("the section says it is unavailable; stdout: {stdout}"));
    assert!(
        note.contains("lsof"),
        "the section names the tool it cannot find: {note}"
    );
}

/// A fake `lsof` that finds nothing on a host with a mount that it cannot stat.
///
/// The real `lsof` writes one warning for each such mount, for example for each
/// overlay mount of Docker, and `-w` stops the warnings. It then exits 1,
/// because it found nothing.
const LSOF_THAT_WARNS_AND_FINDS_NOTHING: &str = r#"#!/bin/sh
for argument in "$@"; do
    if [ "$argument" = "-w" ]; then
        exit 1
    fi
done
echo "lsof: WARNING: can't stat() overlay file system /var/lib/docker/rootfs/overlayfs/x" >&2
echo "      Output information may be incomplete." >&2
exit 1
"#;

/// An error of `lsof`, which `-w` does not stop.
const LSOF_ERROR: &str = "lsof: status error on /nonexistent: No such file or directory";

/// The sections that read `lsof`: the flag, and the heading of the section.
const LSOF_SECTIONS: [(&str, &str); 2] = [
    ("--lsof", "Open files for"),
    ("--net", "Network connections for"),
];

/// Runs `spv` on one process with a fake `lsof` as the only program on PATH.
///
/// # Arguments
///
/// * `flag` - The section flag to pass to `spv`
/// * `pid` - The process to inspect
/// * `script` - The text of the fake `lsof`
///
/// # Returns
///
/// The output of the run.
fn spv_with_fake_lsof(flag: &str, pid: u32, script: &str) -> Output {
    let bin = tempfile::tempdir().expect("create the directory of the fake lsof");
    write_executable(bin.path().join("lsof"), script).expect("write the fake lsof");
    spv()
        .args([flag, &pid.to_string()])
        .env("PATH", bin.path())
        .output()
        .expect("spv runs")
}

/// A warning about a mount says nothing about the process that the user asked
/// for. So a run of `lsof` that found nothing stays a run that found nothing,
/// on a host with Docker too.
#[test]
fn a_warning_of_lsof_about_a_mount_does_not_hide_an_empty_answer() {
    let child = Sleeper::spawn(&unique_token("spv_mount_warning_"), &[]);

    for (flag, heading) in LSOF_SECTIONS {
        let (ok, stdout, stderr) = run(spv_with_fake_lsof(
            flag,
            child.pid(),
            LSOF_THAT_WARNS_AND_FINDS_NOTHING,
        ));

        assert!(ok, "{flag} should succeed; stderr: {stderr}");
        assert!(
            after_heading(&stdout, heading).contains("none found"),
            "{flag} says that it found nothing; stdout: {stdout}"
        );
        assert_eq!(
            unavailable_line(&stdout, heading),
            None,
            "{flag} does not call the section unavailable; stdout: {stdout}"
        );
    }
}

/// An error of `lsof` is not a warning. The section must show it, because an
/// empty section tells the reader that the process holds nothing.
#[test]
fn an_error_of_lsof_makes_the_section_unavailable() {
    let child = Sleeper::spawn(&unique_token("spv_tool_error_"), &[]);
    let script = format!("#!/bin/sh\necho '{LSOF_ERROR}' >&2\nexit 1\n");

    for (flag, heading) in LSOF_SECTIONS {
        let (ok, stdout, stderr) = run(spv_with_fake_lsof(flag, child.pid(), &script));

        assert!(ok, "{flag} should succeed; stderr: {stderr}");
        let note = unavailable_line(&stdout, heading)
            .unwrap_or_else(|| panic!("{flag} says it is unavailable; stdout: {stdout}"));
        assert!(
            note.contains(LSOF_ERROR),
            "{flag} shows the error of lsof: {note}"
        );
    }
}

/// `lsof` gives the same answer when it finds nothing and when the kernel
/// refuses it. So an empty section of another user's process must say on
/// standard output why it can be empty. A reader who keeps only standard
/// output otherwise keeps the false half and drops the true half.
#[test]
fn a_section_the_kernel_can_refuse_says_so_on_standard_output() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root the kernel refuses nothing, so there is nothing to say.
        return;
    }

    // PID 1 belongs to root on every Unix.
    for (flag, heading) in LSOF_SECTIONS {
        let (ok, stdout, stderr) = run(spv().args([flag, "1"]).output().expect("spv runs"));

        assert!(ok, "{flag} should succeed; stderr: {stderr}");
        assert!(
            stdout.contains(heading),
            "the section names itself; stdout: {stdout}"
        );
        let section = after_heading(&stdout, heading);
        assert!(
            section.contains("sudo"),
            "{flag} names the remedy on standard output; stdout: {stdout}"
        );
        assert!(
            !section.contains("none found"),
            "{flag} never reads as a process that holds nothing; stdout: {stdout}"
        );
    }
}

/// The characters that the `UTF8_FULL` preset of `comfy-table` draws with.
///
/// `--raw` promises output without table formatting, so a raw run prints none
/// of these anywhere.
const TABLE_BORDER_CHARACTERS: &[char] = &[
    '┌', '┬', '┐', '├', '┼', '┤', '└', '┴', '┘', '─', '│', '┆', '╞', '╪', '╡', '═',
];

/// Finds the first table border character in the output of a run.
///
/// # Arguments
///
/// * `stdout` - The whole standard output of a run
///
/// # Returns
///
/// The character, or `None` when the run drew no table.
fn table_border_character(stdout: &str) -> Option<char> {
    stdout
        .chars()
        .find(|character| TABLE_BORDER_CHARACTERS.contains(character))
}

#[test]
fn raw_prints_the_open_files_section_without_a_table() {
    // The marker holds no path, because the command column prints the marker
    // back into the same output.
    let child = Sleeper::spawn(&unique_token("spv_raw_files_"), &[]);

    let (ok, stdout, stderr) = run(spv()
        .args(["--raw", "--lsof", &child.pid().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Open files for"),
        "the section names itself; stdout: {stdout}"
    );
    assert!(
        stdout.contains("/dev/null"),
        "the section shows the null device the child holds; stdout: {stdout}"
    );
    assert!(
        table_border_character(&stdout).is_none(),
        "--raw draws no table; stdout: {stdout}"
    );
}

#[test]
fn raw_prints_the_environment_section_without_a_table() {
    let name = unique_token("SPV_RAW_ENV_");
    let value = unique_token("value_");
    let (ok, stdout, stderr) = run(spv_on_itself(
        &["--raw", "--env"],
        &[(name.as_str(), value.as_str())],
    ));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains(&name),
        "the section names the variable; stdout: {stdout}"
    );
    assert!(
        stdout.contains(&value),
        "the section shows the value; stdout: {stdout}"
    );
    assert!(
        table_border_character(&stdout).is_none(),
        "--raw draws no table; stdout: {stdout}"
    );
}

#[test]
fn raw_prints_the_network_section_without_a_table() {
    // Port 0 asks the operating system for a free port, so two concurrent runs
    // of this test never claim the same one. The lock keeps this socket out of
    // any child that another test starts while it is open.
    let _guard = spawn_lock();
    let listener = TcpListener::bind("127.0.0.1:0").expect("the loopback interface accepts a bind");
    let port = listener
        .local_addr()
        .expect("a bound listener carries an address")
        .port();

    let (ok, stdout, stderr) = run(spv()
        .args(["--raw", "--net", &std::process::id().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("Network connections for"),
        "the section names itself; stdout: {stdout}"
    );
    assert!(
        stdout.contains(&port.to_string()),
        "the section shows the port this test opened ({port}); stdout: {stdout}"
    );
    assert!(
        table_border_character(&stdout).is_none(),
        "--raw draws no table; stdout: {stdout}"
    );
}

/// Drops every whitespace character and every table border character.
///
/// A table wraps a long value at the width of its terminal. The wrapped value
/// is contiguous again after this call, so a test that asserts on content
/// never depends on the width.
fn flatten(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_whitespace() && !TABLE_BORDER_CHARACTERS.contains(c))
        .collect()
}

/// Finds the `started:` line of a raw card, and makes sure it shows a time.
///
/// The line must start with `started: ` and a digit, and end with ` ago)`.
/// A row that says why the time is missing starts with a parenthesis, and a
/// missing row has no line at all. Both fail.
fn assert_raw_card_shows_a_start_time(stdout: &str) {
    let (line, value) = stdout
        .lines()
        .find_map(|line| line.strip_prefix("started: ").map(|value| (line, value)))
        .unwrap_or_else(|| panic!("the card has a started row; stdout: {stdout}"));
    assert!(
        value.chars().next().is_some_and(|c| c.is_ascii_digit()),
        "the started row shows a time and not a reason; stdout: {stdout}"
    );
    assert!(
        line.ends_with(" ago)"),
        "the started row shows the elapsed time; stdout: {stdout}"
    );
}

/// A command line of more than 200 bytes, to prove that the card never cuts it.
fn long_marker() -> String {
    let marker = format!("{}{}", unique_token("spv_card_"), "_long".repeat(45));
    assert!(marker.len() > 200, "the marker is long");
    marker
}

#[test]
fn one_pid_prints_a_card_with_the_whole_command_the_directory_the_executable_and_the_parent() {
    let marker = long_marker();
    let dir = ScratchDir::new("spv_card_dir_");
    let child = Sleeper::spawn_in(&marker, &[], dir.path());

    let (ok, stdout, stderr) = run(spv()
        .arg(child.pid().to_string())
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    let flat = flatten(&stdout);
    assert!(
        flat.contains(&flatten(&marker)),
        "the card shows the whole command; stdout: {stdout}"
    );
    let canonical = dir.canonical();
    let cwd = canonical.to_str().expect("the directory path is UTF-8");
    assert!(
        flat.contains(&format!("CWD{}", flatten(cwd))),
        "the card shows the working directory; stdout: {stdout}"
    );
    assert!(
        flat.contains("Exe/"),
        "the card shows the executable as an absolute path; stdout: {stdout}"
    );
    let parent_needle = format!("Parent{}", std::process::id());
    assert!(
        flat.split(&parent_needle)
            .skip(1)
            .any(|rest| !rest.starts_with(|c: char| c.is_ascii_digit())),
        "the card names this test as the parent; stdout: {stdout}"
    );
    assert!(
        flat.split_once("Started").is_some_and(|(_, rest)| {
            rest.starts_with(|c: char| c.is_ascii_digit()) && rest.contains("ago)")
        }),
        "the card shows the start time; stdout: {stdout}"
    );
    assert!(
        table_border_character(&stdout).is_some(),
        "the card is a table; stdout: {stdout}"
    );
}

#[test]
fn raw_prints_the_card_as_one_line_for_each_fact() {
    let marker = long_marker();
    let dir = ScratchDir::new("spv_card_raw_");
    let child = Sleeper::spawn_in(&marker, &[], dir.path());

    let (ok, stdout, stderr) = run(spv()
        .args(["--raw", &child.pid().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    let command_line = format!("command: /bin/sh -c sleep {SLEEPER_SECONDS}; : {marker}");
    assert!(
        stdout.lines().any(|line| line == command_line),
        "a line holds the whole command; stdout: {stdout}"
    );
    let cwd_line = format!("cwd: {}", dir.canonical().display());
    assert!(
        stdout.lines().any(|line| line == cwd_line),
        "a line holds the working directory; stdout: {stdout}"
    );
    let parent_prefix = format!("parent: {} ", std::process::id());
    assert!(
        stdout.lines().any(|line| line.starts_with(&parent_prefix)),
        "a line names this test as the parent; stdout: {stdout}"
    );
    assert!(
        stdout.lines().any(|line| line.starts_with("exe: /")),
        "a line holds the executable; stdout: {stdout}"
    );
    assert_raw_card_shows_a_start_time(&stdout);
    assert!(
        table_border_character(&stdout).is_none(),
        "--raw draws no table; stdout: {stdout}"
    );
}

#[test]
fn all_prints_the_card_then_every_section() {
    let child = Sleeper::spawn(&unique_token("spv_card_all_"), &[]);

    let (ok, stdout, stderr) = run(spv()
        .args(["--all", &child.pid().to_string()])
        .output()
        .expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    let positions: Vec<Option<usize>> = [
        "Parent ",
        "Open files for",
        "Environment for",
        "Network connections for",
    ]
    .iter()
    .map(|heading| stdout.find(heading))
    .collect();
    assert!(
        positions.iter().all(Option::is_some),
        "the card and the three sections all appear; stdout: {stdout}"
    );
    assert!(
        positions.windows(2).all(|pair| pair[0] < pair[1]),
        "the card comes first, then the sections in their order; stdout: {stdout}"
    );
}

#[test]
fn the_card_of_another_users_process_says_sudo_is_needed() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root the kernel refuses nothing, so there is nothing to say.
        return;
    }

    // PID 1 belongs to root on every Unix.
    let (ok, stdout, stderr) = run(spv().arg("1").output().expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.contains("(needs sudo)"),
        "the card says that sudo brings the missing rows; stdout: {stdout}"
    );
    assert!(
        stderr.contains("Warning") && stderr.contains("sudo"),
        "the run warns about the owner and names the remedy; stderr: {stderr}"
    );
}

#[test]
fn the_warning_of_a_card_with_no_section_names_the_card() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root the kernel refuses nothing, so there is no warning.
        return;
    }

    // PID 1 belongs to root on every Unix. No flag asks for a section.
    let (ok, _stdout, stderr) = run(spv().arg("1").output().expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stderr.contains("card above"),
        "the warning names the card that it means; stderr: {stderr}"
    );
    assert!(
        !stderr.contains("section below"),
        "no section prints, so the warning names none; stderr: {stderr}"
    );
}

#[cfg(target_os = "macos")]
#[test]
fn the_card_of_a_root_process_shows_its_start_time_without_sudo() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root, sysinfo reads every process. The test proves nothing there.
        return;
    }

    // PID 1 belongs to root. The kernel gives its start time to every user.
    let (ok, stdout, stderr) = run(spv().args(["--raw", "1"]).output().expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert_raw_card_shows_a_start_time(&stdout);
}

#[cfg(target_os = "macos")]
#[test]
fn the_card_of_a_root_process_says_sudo_for_cpu_and_memory() {
    // SAFETY: geteuid is a POSIX call that reads an integer out of the process
    // credentials. It takes no pointer, it cannot fail, and it changes nothing.
    let euid = unsafe { libc::geteuid() };
    if euid == 0 {
        // As root, sysinfo reads every process. The test proves nothing there.
        return;
    }

    // The kernel withholds the task info of PID 1 from another user. sysinfo
    // then gives 0 for the CPU and the memory. The card must not show those 0
    // values as facts.
    let (ok, stdout, stderr) = run(spv().args(["--raw", "1"]).output().expect("spv runs"));

    assert!(ok, "spv should succeed; stderr: {stderr}");
    assert!(
        stdout.lines().any(|line| line == "cpu: (needs sudo)"),
        "the cpu row says why it is missing; stdout: {stdout}"
    );
    assert!(
        stdout.lines().any(|line| line == "memory: (needs sudo)"),
        "the memory row says why it is missing; stdout: {stdout}"
    );
    assert!(
        !stdout.lines().any(|line| line == "memory: 0 B"),
        "the memory row does not show a false 0 B; stdout: {stdout}"
    );
}

#[test]
fn more_than_one_pid_and_a_name_still_print_the_table() {
    // This test guards the shape of the output. It passes before the card
    // exists and after it, and it fails if a later change gives a card to a
    // run that must print the table.
    let first = unique_token("spv_table_one_");
    let second = unique_token("spv_table_two_");
    let child_one = Sleeper::spawn(&first, &[]);
    let child_two = Sleeper::spawn(&second, &[]);
    let pids = format!("{},{}", child_one.pid(), child_two.pid());

    for args in [vec![pids.as_str()], vec!["--full", first.as_str()]] {
        let (ok, stdout, stderr) = run(spv().args(&args).output().expect("spv runs"));

        assert!(ok, "spv {args:?} should succeed; stderr: {stderr}");
        assert!(
            stdout.contains("COMMAND") && stdout.contains("STATUS"),
            "spv {args:?} prints the table headers; stdout: {stdout}"
        );
        assert!(
            !flatten(&stdout).contains("Parent"),
            "spv {args:?} prints no card; stdout: {stdout}"
        );
    }
}
