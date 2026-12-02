//! End-to-end tests of lg with a real daemon.
//!
//! Each test has its own `LG_DIR` and the life limit of 60 seconds. The
//! fixture lock makes the tests of this file run one at a time.

#![cfg(unix)]

mod support;

use support::{busy_threads, code, daemons_of, stdout, wait_until, Fixture, WAIT_BOUND};

#[test]
fn a_second_request_that_asks_for_less_keeps_the_load_at_the_max() {
    let fixture = Fixture::new();

    let first = fixture.lg(&["-c", "2", "--name", "a", "--timeout", "30"]);
    assert_eq!(code(&first), 0, "stderr: {}", support::stderr(&first));
    assert_eq!(
        stdout(&first).trim(),
        "lg: the load is 2 busy threads. Request a asks for 2."
    );

    let second = fixture.lg(&["-c", "1", "--name", "b", "--timeout", "30"]);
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
        .command(&["-c", "1", "--name", "x", "--timeout", "30"])
        .spawn()
        .expect("lg must start");
    let mut second = fixture
        .command(&["-c", "1", "--name", "y", "--timeout", "30"])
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
