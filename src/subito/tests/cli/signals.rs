//! The signals that stop a run, sent to the real binary.
//!
//! A run that a stop signal ends tells the broker so with a DISCONNECT, and it
//! exits 0. A process that dies of the signal sends nothing, and the broker then
//! waits for the keepalive to expire.
//!
//! No test here can run in the process of the test, because a signal goes to a
//! whole process.

use crate::connected::Connected;
use std::ffi::c_int;

/// The count of the messages that prove that a run outlived a signal.
///
/// The broker sends each message only after the run printed the one before. The
/// kernel gives the signal to the run before the run prints the first message.
/// The runtime reads the signal, at the latest, in the turn that reads the
/// second message. A run that obeys the signal thus ends before the last one.
const MESSAGES_AFTER_SIGNAL: usize = 10;

/// Waits until the run says goodbye to the broker and ends with success.
///
/// The broker accepts one DISCONNECT and nothing after it.
async fn assert_clean_end(mut run: Connected) {
    run.broker.read_disconnect().await;
    run.broker.read_nothing_more().await;

    let (status, reported) = run.end().await;
    assert_eq!(
        status.code(),
        Some(0),
        "a stop signal is the usual end of a run: {status:?}, stderr: {reported}"
    );
    assert_eq!(
        reported, "",
        "a run that a stop signal ends reports nothing"
    );
}

/// Sends `signal` to a run that holds a session, and expects a clean end.
async fn assert_signal_ends_the_session(signal: c_int) {
    let run = Connected::start(&[]).await;

    run.signal(signal);

    assert_clean_end(run).await;
}

/// A closed terminal window and a dropped SSH session send this signal.
#[tokio::test]
async fn a_hangup_sends_a_disconnect_and_ends_the_run() {
    assert_signal_ends_the_session(libc::SIGHUP).await;
}

/// `kill` sends this signal.
#[tokio::test]
async fn a_termination_sends_a_disconnect_and_ends_the_run() {
    assert_signal_ends_the_session(libc::SIGTERM).await;
}

/// Ctrl-C sends this signal.
#[tokio::test]
async fn an_interrupt_sends_a_disconnect_and_ends_the_run() {
    assert_signal_ends_the_session(libc::SIGINT).await;
}

/// `nohup` starts its child with SIGHUP set to ignore.
#[tokio::test]
async fn a_hangup_that_the_parent_ignores_does_not_end_the_session() {
    let mut run = Connected::start(&[libc::SIGHUP]).await;

    run.signal(libc::SIGHUP);
    for number in 0..MESSAGES_AFTER_SIGNAL {
        run.deliver(&format!("message {number} after the hangup"))
            .await;
    }

    run.signal(libc::SIGINT);
    assert_clean_end(run).await;
}
