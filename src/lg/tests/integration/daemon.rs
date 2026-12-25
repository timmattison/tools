//! End-to-end tests of lg with a real daemon.
//!
//! Each test has its own `LG_DIR` and the life limit of `LIFE_LIMIT`. The
//! fixture lock makes these tests and the tests of `lock_refusal.rs` run one at a
//! time.

#![cfg(unix)]

use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::os::unix::process::ExitStatusExt;
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::support::{
    self, busy_threads, code, daemons_of, process_is_gone, stderr, stdout, wait_until, Fixture,
    LIFE_LIMIT, REQUEST_TIMEOUT, WAIT_BOUND,
};
use lg::ids::Uid;
use lg::place::LgDir;
use lg::process::current_uid;
use serde_json::{json, Value};

/// The bound for a daemon that the life limit must end.
const LIFE_LIMIT_WAIT: Duration = testwait::EVENT_BOUND;

/// The number of clients that send one byte at a time, all at once.
const SLOW_CLIENTS: usize = 4;

/// The pause between two bytes of a slow client.
const SLOW_BYTE_PAUSE: Duration = Duration::from_millis(50);

/// The most time that a slow client runs, when the test does not stop it. It is
/// longer than one wait of the test, so the clients stay for that wait.
const SLOW_CLIENT_LIFE: Duration = testwait::EVENT_BOUND.saturating_mul(2);

/// Starts a thread of a client that never ends its line. It sends one byte
/// each `SLOW_BYTE_PAUSE`, and it connects again when the daemon drops it. It
/// stops when `stop` is set or after `SLOW_CLIENT_LIFE`.
fn slow_client(socket: PathBuf, stop: Arc<AtomicBool>) -> JoinHandle<()> {
    std::thread::spawn(move || {
        let start = Instant::now();
        let running = || !stop.load(Ordering::Relaxed) && start.elapsed() < SLOW_CLIENT_LIFE;
        while running() {
            let Ok(mut stream) = UnixStream::connect(&socket) else {
                std::thread::sleep(SLOW_BYTE_PAUSE);
                continue;
            };
            while running() {
                if stream.write_all(b"{").is_err() {
                    break;
                }
                std::thread::sleep(SLOW_BYTE_PAUSE);
            }
        }
    })
}

/// Starts a request that ends with the test, and checks that it worked.
fn start(fixture: &Fixture, name: &str) {
    let output = fixture.lg(&["-c", "1", "--name", name, "--timeout", REQUEST_TIMEOUT]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
}

/// Gives the names in the list of requests.
fn names(document: &Value) -> Vec<String> {
    document["requests"]
        .as_array()
        .expect("requests is a list")
        .iter()
        .filter_map(|request| request["name"].as_str().map(str::to_owned))
        .collect()
}

#[test]
fn a_second_request_that_asks_for_less_keeps_the_load_at_the_max() {
    let fixture = Fixture::new();

    let first = fixture.lg(&["-c", "2", "--name", "a", "--timeout", REQUEST_TIMEOUT]);
    assert_eq!(code(&first), 0, "stderr: {}", support::stderr(&first));
    assert_eq!(
        stdout(&first).trim(),
        "lg: the load is 2 busy threads. Request a asks for 2."
    );

    let second = fixture.lg(&["-c", "1", "--name", "b", "--timeout", REQUEST_TIMEOUT]);
    assert_eq!(code(&second), 3, "stderr: {}", support::stderr(&second));
    assert_eq!(
        stdout(&second).trim(),
        "lg: the load stays at 2 busy threads, because a different request asks for more. \
         Request b asks for 1."
    );

    let document = fixture.json();
    assert_eq!(document["load"], 2);
    let pid = fixture.daemon_pid();
    assert!(
        wait_until(WAIT_BOUND, || busy_threads(pid) == 2),
        "the daemon has {} busy threads, not 2",
        busy_threads(pid)
    );

    let stop = fixture.lg(&["--stop", "--name", "a"]);
    assert_eq!(code(&stop), 0, "stderr: {}", support::stderr(&stop));
    assert_eq!(fixture.json()["load"], 1);
    assert!(
        wait_until(WAIT_BOUND, || busy_threads(pid) == 1),
        "the daemon has {} busy threads, not 1",
        busy_threads(pid)
    );
}

#[test]
fn two_first_calls_at_the_same_moment_give_one_daemon() {
    let fixture = Fixture::new();

    let mut first = fixture
        .command(&["-c", "1", "--name", "x", "--timeout", REQUEST_TIMEOUT])
        .spawn()
        .expect("lg must start");
    let mut second = fixture
        .command(&["-c", "1", "--name", "y", "--timeout", REQUEST_TIMEOUT])
        .spawn()
        .expect("lg must start");
    let first_status = first.wait().expect("the first call must end");
    let second_status = second.wait().expect("the second call must end");
    assert_eq!(first_status.code(), Some(0));
    assert_eq!(second_status.code(), Some(0));

    let document = fixture.json();
    let names: Vec<&str> = document["requests"]
        .as_array()
        .expect("requests is a list")
        .iter()
        .filter_map(|request| request["name"].as_str())
        .collect();
    assert_eq!(names.len(), 2, "the list is {document}");
    assert!(names.contains(&"x") && names.contains(&"y"), "{names:?}");
    let pid = fixture.daemon_pid();
    assert!(
        wait_until(WAIT_BOUND, || busy_threads(pid) == 1),
        "the daemon has {} busy threads, not 1",
        busy_threads(pid)
    );
    assert!(
        wait_until(WAIT_BOUND, || daemons_of(&fixture.dir).len() == 1),
        "daemons: {:?}",
        daemons_of(&fixture.dir)
    );
}

#[test]
fn a_stop_by_name_removes_that_request() {
    let fixture = Fixture::new();
    start(&fixture, "a");
    start(&fixture, "b");

    let output = fixture.lg(&["--stop", "--name", "a"]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output).trim(),
        "lg: removed request a. The load is now 1 busy thread."
    );
    assert_eq!(names(&fixture.json()), ["b"]);
}

#[test]
fn a_stop_with_no_name_removes_the_request_of_its_parent() {
    let fixture = Fixture::new();
    let output = fixture.lg(&["-c", "1", "--timeout", REQUEST_TIMEOUT]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let own_pid = std::process::id();
    assert_eq!(names(&fixture.json()), [own_pid.to_string()]);

    let output = fixture.lg(&["--stop"]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output).trim(),
        format!("lg: removed request {own_pid}. No load runs.")
    );
}

#[test]
fn a_stop_of_all_requests_ends_the_daemon() {
    let fixture = Fixture::new();
    start(&fixture, "a");
    start(&fixture, "b");

    let output = fixture.lg(&["--stop", "--all"]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output).trim(),
        "lg: removed 2 requests. No load runs."
    );
    assert!(
        wait_until(WAIT_BOUND, || fixture.json()["daemon_pid"].is_null()),
        "a daemon still runs: {}",
        fixture.json()
    );
}

#[test]
fn a_stop_of_a_request_that_does_not_exist_is_not_an_error() {
    let fixture = Fixture::new();
    start(&fixture, "a");

    let output = fixture.lg(&["--stop", "--name", "nothing"]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(
        stdout(&output).trim(),
        "lg: no request nothing. The load is 1 busy thread."
    );
}

#[test]
fn a_stop_with_no_daemon_says_that_no_load_runs() {
    let fixture = Fixture::new();

    let output = fixture.lg(&["--stop", "--name", "a"]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output).trim(), "lg: no request a. No load runs.");

    let output = fixture.lg(&["--stop", "--all"]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output).trim(), "lg: no load runs.");
    assert!(!fixture.dir.exists(), "a stop made the directory");
}

#[test]
fn the_json_with_no_daemon_has_no_requests() {
    let fixture = Fixture::new();

    let output = fixture.lg(&["--json"]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let document: Value = serde_json::from_slice(&output.stdout).expect("JSON");
    assert_eq!(
        document,
        json!({"load": 0, "daemon_pid": null, "requests": []})
    );
}

#[test]
fn the_json_of_one_request_has_each_field() {
    let fixture = Fixture::new();
    start(&fixture, "bench");

    let document = fixture.json();

    assert_eq!(document["load"], 1);
    assert_eq!(document["daemon_pid"], fixture.daemon_pid());
    let requests = document["requests"].as_array().expect("a list");
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    let user = support::tool_stdout("id", &["-un"]);
    assert_eq!(request["user"], user.trim());
    assert_eq!(request["uid"], current_uid().get());
    assert_eq!(request["name"], "bench");
    assert_eq!(request["cores"], 1);
    assert!(request["pid"].is_null(), "pid: {}", request["pid"]);
    for field in ["started_at", "expires_at"] {
        let text = request[field].as_str().expect("a string");
        assert!(
            chrono::DateTime::parse_from_rfc3339(text).is_ok(),
            "{field} is {text}"
        );
    }
    let left = request["seconds_left"].as_u64().expect("a number");
    let timeout: u64 = REQUEST_TIMEOUT.parse().expect("a number of seconds");
    assert!((1..=timeout).contains(&left), "seconds_left is {left}");
}

#[test]
fn the_daemon_exits_when_the_last_request_ends() {
    let fixture = Fixture::new();
    start(&fixture, "a");
    let pid = fixture.daemon_pid();

    let output = fixture.lg(&["--stop", "--name", "a"]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(pid)),
        "the daemon {pid} still runs"
    );
    assert!(
        !fixture
            .dir
            .join(format!("daemon-{}.sock", current_uid()))
            .exists(),
        "the socket file stays"
    );
}

#[test]
fn a_live_socket_of_another_user_does_not_stop_a_new_daemon() {
    let fixture = Fixture::new();
    fixture.make_dir();
    let other = LgDir::new(fixture.dir.clone()).socket_path(Uid::new(current_uid().get() + 1));
    let decoy = UnixListener::bind(&other).expect("the decoy must bind");
    decoy.set_nonblocking(true).expect("non-blocking mode");

    start(&fixture, "a");

    let error = decoy.accept().expect_err("no client may reach the decoy");
    assert_eq!(error.kind(), std::io::ErrorKind::WouldBlock);
}

#[test]
fn a_new_daemon_replaces_the_socket_of_a_daemon_that_was_killed() {
    let fixture = Fixture::new();
    start(&fixture, "a");
    let old = fixture.daemon_pid();
    // SAFETY: `kill` takes a PID and a signal number and has no other
    // precondition. The PID is the daemon that this test started.
    let result = unsafe { libc::kill(old, libc::SIGKILL) };
    assert_eq!(result, 0, "kill failed");
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(old)),
        "the daemon {old} still runs"
    );
    let socket = fixture.dir.join(format!("daemon-{}.sock", current_uid()));
    assert!(socket.exists(), "the killed daemon left no socket");

    start(&fixture, "b");

    let document = fixture.json();
    assert_ne!(document["daemon_pid"], old);
    assert_eq!(names(&document), ["b"]);
}

#[test]
fn a_count_above_the_cap_exits_1_and_makes_no_directory() {
    let fixture = Fixture::new();

    let output = fixture.lg(&["-c", "4000000000"]);

    assert_eq!(code(&output), 1);
    assert!(
        stderr(&output).contains("above the cap"),
        "{}",
        stderr(&output)
    );
    assert!(!fixture.dir.exists(), "the call made the directory");
}

#[test]
fn a_new_name_with_no_count_exits_1() {
    let fixture = Fixture::new();

    let output = fixture.lg(&["--name", "nope"]);

    assert_eq!(code(&output), 1, "stdout: {}", stdout(&output));
    assert!(
        stderr(&output).contains("must give -c"),
        "{}",
        stderr(&output)
    );
    // The call started a daemon, and that daemon holds no request. It must
    // not wait for the full start grace.
    assert!(
        wait_until(WAIT_BOUND, || daemons_of(&fixture.dir).is_empty()),
        "a daemon still runs after a call that it refused: {:?}",
        daemons_of(&fixture.dir)
    );
}

#[test]
fn a_watched_process_that_does_not_run_exits_1() {
    let fixture = Fixture::new();
    let mut child = childenv::fixture_command("sleep")
        .arg("30")
        .stdin(Stdio::null())
        .spawn()
        .expect("sleep must start");
    let pid = child.id();
    child.kill().expect("kill the child");
    child.wait().expect("reap the child");

    let output = fixture.lg(&["-c", "1", "--pid", &pid.to_string()]);

    assert_eq!(code(&output), 1, "stdout: {}", stdout(&output));
    assert!(
        stderr(&output).contains("does not run"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_directory_with_a_wrong_mode_exits_1_and_names_the_directory() {
    let fixture = Fixture::new();
    fs::create_dir(&fixture.dir).expect("make the directory");
    fs::set_permissions(&fixture.dir, fs::Permissions::from_mode(0o700)).expect("set mode 0700");
    let dir = fixture.dir.display().to_string();

    for args in [&["-c", "1", "--name", "a"][..], &["--json"][..]] {
        let output = fixture.lg(args);
        assert_eq!(code(&output), 1, "{args:?}, stdout: {}", stdout(&output));
        assert!(
            stderr(&output).contains(&dir),
            "{args:?}: {}",
            stderr(&output)
        );
    }
}

#[test]
fn the_life_limit_ends_a_daemon_with_the_alarm_signal() {
    let fixture = Fixture::new();
    fixture.make_dir();
    let dir = fixture.dir.display().to_string();
    let mut child = fixture
        .command(&["daemon", "--dir", &dir])
        .env("LG_LIFE_LIMIT", "2")
        .spawn()
        .expect("the daemon must start");

    let mut status = None;
    let ended = wait_until(LIFE_LIMIT_WAIT, || {
        status = child.try_wait().expect("try_wait");
        status.is_some()
    });
    if !ended {
        // The test fails, and the daemon must not stay.
        let _ = child.kill();
        let _ = child.wait();
    }

    let status = status.expect("the life limit did not end the daemon");
    assert_eq!(status.signal(), Some(libc::SIGALRM), "{status:?}");
}

#[test]
fn the_life_limit_of_the_caller_ends_the_daemon_that_it_starts() {
    let fixture = Fixture::new();
    let output = fixture.lg_with_env(
        &["-c", "1", "--name", "a", "--timeout", REQUEST_TIMEOUT],
        &[("LG_LIFE_LIMIT", "3")],
    );
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let pid = fixture.daemon_pid();

    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(pid)),
        "the daemon {pid} still runs"
    );
    assert!(
        wait_until(WAIT_BOUND, || fixture.json()["daemon_pid"].is_null()),
        "a daemon is still listed"
    );
}

#[test]
fn a_daemon_that_fails_at_its_start_gives_its_exit_status_and_starts_no_more_copies() {
    let mut fixture = Fixture::new();
    // A socket path has a limit of 104 bytes on macOS and 108 on Linux. This
    // directory is a valid path, so lg makes it and the daemon takes the lock.
    // Then the daemon cannot bind its socket, and it exits 1.
    fixture.dir =
        std::path::PathBuf::from(format!("{}-{}", fixture.dir.display(), "x".repeat(100)));

    let output = fixture.lg(&["-c", "1", "--name", "a", "--timeout", REQUEST_TIMEOUT]);

    assert_eq!(code(&output), 1, "stdout: {}", stdout(&output));
    assert!(
        stderr(&output).contains("the daemon ended with exit status: 1"),
        "the client must report the failed daemon, not start copies until its bound: {}",
        stderr(&output)
    );
    assert!(
        stderr(&output).contains("cannot bind the socket"),
        "the client must give the cause of the failure: {}",
        stderr(&output)
    );
}

/// A child process that a test starts. The drop kills and reaps it, so no
/// path of the test leaves it behind.
struct Guarded(Option<Child>);

impl Guarded {
    /// Starts a `sleep` that lasts as long as a request of [`REQUEST_TIMEOUT`].
    fn sleeper() -> Self {
        let child = childenv::fixture_command("sleep")
            .arg(REQUEST_TIMEOUT)
            .stdin(Stdio::null())
            .spawn()
            .expect("sleep must start");
        Self(Some(child))
    }

    /// Gives the PID of the child.
    fn pid(&self) -> u32 {
        self.0.as_ref().expect("the child still exists").id()
    }

    /// Kills the child and waits until the system has reaped it.
    fn end(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for Guarded {
    fn drop(&mut self) {
        self.end();
    }
}

/// Gives the request with `name` in the list, if it exists.
fn request_named(document: &Value, name: &str) -> Option<Value> {
    document["requests"]
        .as_array()?
        .iter()
        .find(|request| request["name"] == name)
        .cloned()
}

#[test]
fn an_unnamed_request_ends_when_its_parent_ends() {
    let fixture = Fixture::new();
    let mut shell = childenv::fixture_command("sh");
    shell
        .args(["-c", r#""$0" -c 1 --timeout "$1" && read line"#])
        .arg(env!("CARGO_BIN_EXE_lg"))
        .arg(REQUEST_TIMEOUT)
        .env("LG_DIR", &fixture.dir)
        .env("LG_LIFE_LIMIT", LIFE_LIMIT)
        .stdin(Stdio::piped())
        .stdout(Stdio::null());
    let mut shell = Guarded(Some(shell.spawn().expect("sh must start")));
    let shell_pid = shell.pid();
    let name = shell_pid.to_string();

    assert!(
        wait_until(WAIT_BOUND, || request_named(&fixture.json(), &name)
            .is_some()),
        "no request is named {name}: {}",
        fixture.json()
    );
    let request = request_named(&fixture.json(), &name).expect("the request exists");
    assert_eq!(request["pid"], shell_pid);
    let daemon = fixture.daemon_pid();

    // The shell reads end of file, and then it exits. Its `read` gives the
    // status 1 at end of file, so the status is not a check.
    let mut child = shell.0.take().expect("the child still exists");
    drop(child.stdin.take());
    child.wait().expect("sh must end");

    assert!(
        wait_until(WAIT_BOUND, || request_named(&fixture.json(), &name)
            .is_none()),
        "the request {name} stays: {}",
        fixture.json()
    );
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(daemon)),
        "the daemon {daemon} still runs"
    );
}

#[test]
fn a_new_pid_moves_the_watch_and_the_load_does_not_stop() {
    let fixture = Fixture::new();
    let mut first = Guarded::sleeper();
    let mut second = Guarded::sleeper();
    let (first_pid, second_pid) = (first.pid().to_string(), second.pid().to_string());

    let output = fixture.lg(&[
        "-c",
        "1",
        "--name",
        "x",
        "--pid",
        &first_pid,
        "--timeout",
        REQUEST_TIMEOUT,
    ]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let daemon = fixture.daemon_pid();
    let output = fixture.lg(&["--name", "x", "--pid", &second_pid]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));

    let document = fixture.json();
    let request = request_named(&document, "x").expect("the request x exists");
    assert_eq!(request["pid"], second.pid());
    assert_eq!(fixture.daemon_pid(), daemon);
    assert!(
        wait_until(WAIT_BOUND, || busy_threads(daemon) == 1),
        "the daemon has {} busy threads, not 1",
        busy_threads(daemon)
    );

    // The old process ends. Three ticks pass, and the request stays.
    first.end();
    std::thread::sleep(Duration::from_millis(1500));
    let document = fixture.json();
    assert!(
        request_named(&document, "x").is_some(),
        "the request x ended with the old process: {document}"
    );
    assert_eq!(fixture.daemon_pid(), daemon);

    second.end();
    assert!(
        wait_until(WAIT_BOUND, || request_named(&fixture.json(), "x").is_none()),
        "the request x stays after its process ended"
    );
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(daemon)),
        "the daemon {daemon} still runs"
    );
}

#[test]
fn a_timeout_removes_the_request() {
    let fixture = Fixture::new();
    let output = fixture.lg(&["-c", "1", "--name", "t", "--timeout", "1"]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let daemon = fixture.daemon_pid();

    assert!(
        wait_until(WAIT_BOUND, || request_named(&fixture.json(), "t").is_none()),
        "the request t stays after its timeout"
    );
    assert!(
        wait_until(WAIT_BOUND, || process_is_gone(daemon)),
        "the daemon {daemon} still runs"
    );
}

#[test]
fn slow_clients_do_not_hold_the_daemon_past_the_last_timeout() {
    let fixture = Fixture::new();
    let output = fixture.lg(&["-c", "1", "--name", "t", "--timeout", "1"]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let daemon = fixture.daemon_pid();
    let socket = fixture.dir.join(format!("daemon-{}.sock", current_uid()));

    let stop = Arc::new(AtomicBool::new(false));
    let clients: Vec<JoinHandle<()>> = (0..SLOW_CLIENTS)
        .map(|_| slow_client(socket.clone(), Arc::clone(&stop)))
        .collect();
    let gone = wait_until(WAIT_BOUND, || process_is_gone(daemon));
    stop.store(true, Ordering::Relaxed);
    for client in clients {
        client.join().expect("a slow client thread must not panic");
    }

    assert!(
        gone,
        "slow clients held the daemon {daemon} past the timeout of its last request"
    );
}

#[test]
fn an_update_starts_the_timeout_again() {
    let fixture = Fixture::new();
    start(&fixture, "u");
    std::thread::sleep(Duration::from_millis(2500));
    let before = request_named(&fixture.json(), "u").expect("the request u exists");

    let output = fixture.lg(&["--name", "u"]);
    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));

    let after = request_named(&fixture.json(), "u").expect("the request u exists");
    let left_before = before["seconds_left"].as_u64().expect("a number");
    let left_after = after["seconds_left"].as_u64().expect("a number");
    assert!(
        left_after > left_before,
        "seconds_left went from {left_before} to {left_after}"
    );
    assert_eq!(after["started_at"], before["started_at"]);
}

#[test]
fn the_list_with_no_daemon_says_that_no_load_runs() {
    let fixture = Fixture::new();

    let output = fixture.lg(&[]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    assert_eq!(stdout(&output), "lg: no load runs.\n");
}

#[test]
fn the_list_with_a_request_has_a_load_line_and_a_row_of_the_user() {
    let fixture = Fixture::new();
    start(&fixture, "a");
    let daemon = fixture.daemon_pid();

    let output = fixture.lg(&[]);

    assert_eq!(code(&output), 0, "stderr: {}", stderr(&output));
    let text = stdout(&output);
    assert_eq!(
        text.lines().next(),
        Some(format!("Load: 1 busy thread (daemon PID {daemon})").as_str())
    );
    let user = support::tool_stdout("id", &["-un"]);
    let row = text
        .lines()
        .find(|line| line.starts_with(user.trim()) && !line.starts_with("USER"))
        .unwrap_or_else(|| panic!("no row of the user in {text:?}"));
    assert!(
        row.split_whitespace().any(|word| word == "a"),
        "row: {row:?}"
    );
}
