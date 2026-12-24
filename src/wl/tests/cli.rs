//! Black-box tests for the `wl` binary, driving the real CLI end to end.
//!
//! These tests use only ports that nothing can be listening on, and ports that
//! the kernel picks, so concurrent test runs stay isolated (see the
//! parallel-safety note in the project guidelines).

use std::net::{TcpListener, TcpStream, UdpSocket};
use std::process::Output;
use std::sync::{Mutex, MutexGuard};

/// Each test that opens a socket holds this lock.
///
/// A test reads the ports of its own process. TCP and UDP number their ports
/// apart, so without the lock the listener of one test can get the port number
/// of the UDP socket of another.
static SOCKETS: Mutex<()> = Mutex::new(());

/// Takes the lock, and takes it again after a test that panicked poisoned it.
fn lock_sockets() -> MutexGuard<'static, ()> {
    SOCKETS
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// Runs the freshly built `wl` on `port`.
fn wl(port: u16) -> Output {
    childenv::fixture_command(env!("CARGO_BIN_EXE_wl"))
        .arg(port.to_string())
        .output()
        .expect("should be able to run the freshly built wl binary")
}

/// Port 1 (`tcpmux`) is below every platform's privileged threshold and holds
/// no service on a developer machine. An unprivileged process is therefore
/// *refused* the loopback bind, while nothing is listening there — the case a
/// bind probe could never answer, and the case the kernel's own list of
/// listening sockets answers without any privilege at all.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const REFUSED_UNUSED_PORT: u16 = 1;

/// A reader of the kernel's socket table needs no privileges, so `wl` can
/// answer for a privileged port that holds no service.
///
/// This is the behaviour the socket-table reader adds. A bind probe could not
/// reach the question on a port below the privileged threshold — the kernel
/// refuses the bind first — so the answer there was always "cannot tell". The
/// kernel's own list of listening sockets is readable by any user, so a run
/// that names no process on port 1 can now say so.
///
/// Gated to the platforms that have a reader. Every other platform answers
/// "cannot tell" for every port, which is what the module documentation of
/// `socket_table` records as the remaining gap.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn unheld_privileged_port_is_reported_free() {
    let output = wl(REFUSED_UNUSED_PORT);
    let stdout = String::from_utf8_lossy(&output.stdout);

    assert!(
        stdout.contains("No processes listening"),
        "nothing is listening on port {REFUSED_UNUSED_PORT}, and reading the \
         kernel's socket table needs no privileges, so wl should have reported \
         the port free instead of declining to answer. stdout was: {stdout}"
    );
}

/// The privilege note explains an answer that names nobody. When `wl` names the
/// process the user asked about, the answer is complete and the advice is noise.
///
/// No applicability gate is needed here: under root the note never prints at
/// all, so the "stderr carries no note" half is simply true there, and the
/// listener this test holds is owned by this test's own user, so `wl` can see it
/// whatever privileges the run has.
#[test]
fn no_privilege_note_when_a_process_is_named() {
    // The kernel picks the port, so two copies of this test that run at the
    // same time never ask about the same one.
    let _guard = lock_sockets();
    let listener =
        TcpListener::bind("127.0.0.1:0").expect("should be able to bind an ephemeral port");
    let port = listener
        .local_addr()
        .expect("bound listener must have a local address")
        .port();

    let output = wl(port);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.contains("PID:"),
        "this test holds port {port}, so wl should have named the owning process. \
         stdout was: {stdout}"
    );
    assert!(
        !stderr.contains("note: running without root"),
        "wl named the process listening on port {port}, so the answer is complete \
         and the privilege note is noise. stderr was: {stderr}"
    );

    drop(listener);
}

/// Free is the answer of a complete read of the kernel's socket table, which
/// lists the sockets of every user. After Free no hidden process can exist, so
/// the privilege note would be false, and `sudo` gives the same answer.
///
/// No applicability gate is needed: under root the note never prints, so "no
/// note" is true there too. Gated to the platforms that have a reader that can
/// answer Free.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn no_privilege_note_when_the_port_is_free() {
    let output = wl(REFUSED_UNUSED_PORT);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        stdout.contains("No processes listening"),
        "this test needs the Free answer for port {REFUSED_UNUSED_PORT}. \
         stdout was: {stdout}"
    );
    assert!(
        !stderr.contains("note: running without root"),
        "wl read the whole kernel socket table and found port {REFUSED_UNUSED_PORT} \
         free, so no hidden process exists and the privilege note is false. \
         stderr was: {stderr}"
    );
}

/// `wl` answers which process *listens* on a port. A client holds a local port
/// too, and so does a UDP socket, but neither one listens. A user who stops the
/// process that `wl` names must not stop a client.
#[test]
fn a_socket_that_does_not_listen_is_not_named() {
    let _guard = lock_sockets();
    let listener =
        TcpListener::bind("127.0.0.1:0").expect("should be able to bind an ephemeral port");
    let client = TcpStream::connect(
        listener
            .local_addr()
            .expect("bound listener must have a local address"),
    )
    .expect("the listener accepts a connection");
    let datagram = UdpSocket::bind("127.0.0.1:0").expect("should be able to bind a UDP port");

    for (kind, socket) in [
        ("connected TCP socket", client.local_addr()),
        ("UDP socket", datagram.local_addr()),
    ] {
        let port = socket.expect("the socket has a local address").port();
        let output = wl(port);
        let stdout = String::from_utf8_lossy(&output.stdout);

        assert!(
            output.status.success(),
            "wl should succeed; stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            !stdout.contains(&format!("PID: {} ", std::process::id())),
            "this test holds port {port} with a {kind}, which does not listen. \
             stdout was: {stdout}"
        );
    }
}

/// How many times the test of the race runs `wl`.
///
/// `listeners` 0.2.1 failed in 145 of 150 runs under the same churn of
/// processes, so one run that passes proves little and this many prove enough.
#[cfg(target_os = "linux")]
const RUNS_IN_CHURN: usize = 20;

/// How many threads start short processes while `wl` runs.
#[cfg(target_os = "linux")]
const CHURN_THREADS: usize = 2;

/// Stops the churn when it leaves its scope, also when the test panics.
/// Without it, a panic leaves the churn threads in their loop, and the scope
/// that holds them never ends.
#[cfg(target_os = "linux")]
struct StopChurn<'a>(&'a std::sync::atomic::AtomicBool);

#[cfg(target_os = "linux")]
impl Drop for StopChurn<'_> {
    fn drop(&mut self) {
        self.0.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// On Linux, the search for the owner of a socket reads each `/proc/<pid>`. A
/// process that ends after the search listed it, and before the search opens
/// it, says nothing about the port. `wl` must skip it and still answer.
#[cfg(target_os = "linux")]
#[test]
fn a_process_that_ends_during_the_search_does_not_stop_the_answer() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let stop = AtomicBool::new(false);
    let failures: Vec<String> = std::thread::scope(|scope| {
        let _stop_churn = StopChurn(&stop);
        for _ in 0..CHURN_THREADS {
            scope.spawn(|| {
                while !stop.load(Ordering::Relaxed) {
                    childenv::fixture_command("true")
                        .status()
                        .expect("should be able to run true");
                }
            });
        }
        (0..RUNS_IN_CHURN)
            .map(|_| wl(REFUSED_UNUSED_PORT))
            .filter(|output| !output.status.success())
            .map(|output| String::from_utf8_lossy(&output.stderr).into_owned())
            .collect()
    });

    assert!(
        failures.is_empty(),
        "{} of {RUNS_IN_CHURN} runs gave no answer, because a process ended \
         during the search. The first error was: {}",
        failures.len(),
        failures.first().map_or("", String::as_str)
    );
}
