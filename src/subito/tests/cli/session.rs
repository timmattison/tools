//! The session of `subito`, driven against a broker inside the test process.
//!
//! The transport is a plain WebSocket. The presigner and TLS carry their own
//! tests, and neither belongs in a test of the session.

use crate::broker::{accept_stream, listening, Broker, STEP_TIMEOUT};
use rumqttc::{MqttOptions, QoS, Transport};
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::{Duration, SystemTime};
use subito::session::{run_forever_with, run_until, Backoff, SessionError};
use tokio::io::AsyncWrite;
use tokio::net::TcpListener;

/// The longest time a whole test waits for the session and the broker.
///
/// This limit is much longer than [`STEP_TIMEOUT`], so a step that waits for
/// something that never arrives fails with its own message and this one stays
/// as the last guard against a test that never ends.
const RUN_TIMEOUT: Duration = testwait::EVENT_BOUND.saturating_mul(5);

/// The path of the MQTT WebSocket.
const MQTT_PATH: &str = "mqtt";

/// Gives a client identifier that no other run of this test shares.
///
/// Two copies of this test can run at one time. The identifier holds the
/// process and the moment, so neither copy takes the name of the other.
fn client_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .expect("the clock of this machine is before 1970")
        .as_nanos();

    format!("subito-test-{}-{nanos}", std::process::id())
}

/// Builds the connection options that reach the broker of this test.
fn options_for(port: u16) -> MqttOptions {
    let mut options = MqttOptions::new(
        client_id(),
        format!("ws://127.0.0.1:{port}/{MQTT_PATH}"),
        port,
    );
    options.set_transport(Transport::ws());
    options
}

/// One sink the session writes to.
///
/// The session takes two of these: one for the messages and one for the
/// reports. A test builds one of each, so it reads which of the two streams
/// of the tool carries each line.
///
/// Each write goes into a channel, so the test reads what the session printed
/// while the session is still running. A test that could only read a sink
/// after the run would have to guess when to end the run, and a guess is a
/// race.
struct Recorder {
    sender: tokio::sync::mpsc::UnboundedSender<Vec<u8>>,
}

impl AsyncWrite for Recorder {
    fn poll_write(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let sent = self.sender.send(buffer.to_vec()).map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "the test dropped the reader of this sink",
            )
        });

        Poll::Ready(sent.map(|()| buffer.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// The text one sink took, as the session wrote it.
struct Printed {
    receiver: tokio::sync::mpsc::UnboundedReceiver<Vec<u8>>,
    text: String,
}

impl Printed {
    /// Waits until this sink took `count` whole lines, and gives them.
    ///
    /// The text stays, so a later call waits for more lines and gives every
    /// line from the first one.
    async fn lines(&mut self, count: usize) -> Vec<String> {
        while self.text.matches('\n').count() < count {
            let so_far = self.text.clone();

            let chunk = match tokio::time::timeout(STEP_TIMEOUT, self.receiver.recv()).await {
                Err(_) => panic!("the session did not print {count} lines. It printed: {so_far:?}"),
                Ok(None) => panic!(
                    "the session stopped printing before it printed {count} lines. It printed: {so_far:?}"
                ),
                Ok(Some(chunk)) => chunk,
            };

            self.text.push_str(
                &String::from_utf8(chunk).expect("the session printed bytes that are not UTF-8"),
            );
        }

        self.text.lines().take(count).map(str::to_string).collect()
    }

    /// Gives every byte this sink took up to this moment.
    ///
    /// The call takes what arrived already and waits for nothing, so a test
    /// that asserts one sink took nothing must first wait for a line on the
    /// other sink. The session writes the lines of one event before it reads
    /// the next event, so a line that arrived on the other sink says this sink
    /// took every byte the events up to that line give it. A call that waited
    /// for a line that never arrives could only end in the timeout of a step,
    /// which is no assertion at all.
    fn so_far(&mut self) -> String {
        while let Ok(chunk) = self.receiver.try_recv() {
            self.text.push_str(
                &String::from_utf8(chunk).expect("the session printed bytes that are not UTF-8"),
            );
        }

        self.text.clone()
    }
}

/// Builds one sink for the session and the reader of that sink.
///
/// A test calls this twice: once for the messages and once for the reports.
fn recording() -> (Recorder, Printed) {
    let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();

    (
        Recorder { sender },
        Printed {
            receiver,
            text: String::new(),
        },
    )
}

/// A shutdown that never answers, for a test that ends the run another way.
fn never() -> impl std::future::Future<Output = std::io::Result<()>> {
    std::future::pending()
}

/// Runs a session and the script of its broker together, and gives the answer
/// of the session.
///
/// Neither of the two finishes without the other, so the limit covers both. A
/// test that waits forever blocks every commit of this repository.
async fn together(
    session: impl std::future::Future<Output = Result<(), SessionError>>,
    script: impl std::future::Future<Output = ()>,
) -> Result<(), SessionError> {
    let (result, ()) = tokio::time::timeout(RUN_TIMEOUT, async { tokio::join!(session, script) })
        .await
        .expect("the session and the script of the broker did not both finish");

    result
}

#[tokio::test]
async fn a_suback_names_the_topic_of_its_own_packet_identifier() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/one".to_string(), "sensors/two".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let first = broker.read_subscribe().await;
        let second = broker.read_subscribe().await;
        assert_eq!(first.topic, "sensors/one");
        assert_eq!(second.topic, "sensors/two");

        // The broker answers the second subscription first. A tool that pairs
        // an answer with a topic by the order the answers arrive names the
        // wrong topic here. A tool that reads the packet identifier does not.
        broker.grant(second.pkid, QoS::AtMostOnce).await;
        broker.grant(first.pkid, QoS::AtMostOnce).await;

        assert_eq!(
            reported.lines(2).await,
            [
                "Subscribed: sensors/two (QoS 0)",
                "Subscribed: sensors/one (QoS 0)"
            ]
        );

        // The connection ends, so the run gives control back to the test.
        drop(broker);
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::Connection(_))),
        "a connection that ends is a failure of the connection: {result:?}"
    );
}

#[tokio::test]
async fn a_refused_subscription_says_so_and_the_run_goes_on() {
    let (listener, port) = listening().await;
    let topics = vec!["allowed/#".to_string(), "denied/#".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtLeastOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let allowed = broker.read_subscribe().await;
        let denied = broker.read_subscribe().await;

        broker.grant(allowed.pkid, QoS::AtLeastOnce).await;
        broker.refuse(denied.pkid).await;

        // The Go tool this one replaces printed `Subscribed` before the broker
        // answered, so a topic the policy denies looked the same as a topic
        // that works.
        assert_eq!(
            reported.lines(2).await,
            [
                "Subscribed: allowed/# (QoS 1)",
                "Subscription refused: denied/#"
            ]
        );

        drop(broker);
    };

    let result = together(session, script).await;

    // One topic of the two works, so the run goes on until the connection
    // ends. A run that stopped at the refusal gives another failure here.
    assert!(
        matches!(result, Err(SessionError::Connection(_))),
        "a refusal of one topic of two does not end the run: {result:?}"
    );
}

#[tokio::test]
async fn a_run_whose_every_subscription_is_refused_stops() {
    let (listener, port) = listening().await;
    let topics = vec!["denied/one".to_string(), "denied/two".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let first = broker.read_subscribe().await;
        let second = broker.read_subscribe().await;

        broker.refuse(first.pkid).await;
        broker.refuse(second.pkid).await;

        assert_eq!(
            reported.lines(2).await,
            [
                "Subscription refused: denied/one",
                "Subscription refused: denied/two"
            ]
        );

        // The broker holds the connection open. A session that subscribed to
        // nothing must stop on its own, because it can never print a message.
        broker.read_nothing_more().await;
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::AllSubscriptionsRefused)),
        "a run that subscribed to nothing stops and says so: {result:?}"
    );
}

/// A payload of sixteen bytes that no terminal can print without damage.
///
/// The bytes hold `\x1b[31m`, which is the escape sequence that paints a
/// terminal red. A tool that writes such a payload to a terminal changes the
/// terminal of the user, which is the corruption the hex dump stops.
const UNPRINTABLE_PAYLOAD: &[u8] = b"binary\x00\x1b[31m\xff\xfe\xfd\xfc";

#[tokio::test]
async fn a_publish_prints_its_topic_and_its_payload() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, mut printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let filter = broker.read_subscribe().await;
        broker.grant(filter.pkid, QoS::AtMostOnce).await;

        assert_eq!(reported.lines(1).await, ["Subscribed: sensors/# (QoS 0)"]);

        broker
            .publish("sensors/kitchen", br#"{"temperature":21}"#)
            .await;
        broker.publish("sensors/hallway", UNPRINTABLE_PAYLOAD).await;

        assert_eq!(
            printed.lines(6).await,
            [
                // The topic of the message, and not the filter of the
                // subscription.
                "Topic: sensors/kitchen",
                r#"Message: {"temperature":21}"#,
                "",
                "Topic: sensors/hallway",
                // The payload printer is on this path, so a payload that no
                // terminal can print arrives as a hex dump.
                "Message: 00000000  62 69 6e 61 72 79 00 1b  5b 33 31 6d ff fe fd fc  |binary..[31m....|",
                "",
            ]
        );

        drop(broker);
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::Connection(_))),
        "a connection that ends is a failure of the connection: {result:?}"
    );
}

/// The topic of the one message the test of the two sinks reads.
const SPLIT_TOPIC: &str = "sensors/kitchen";

/// The payload of the one message the test of the two sinks reads.
const SPLIT_PAYLOAD: &[u8] = b"21";

#[tokio::test]
async fn a_report_and_a_message_go_to_two_sinks() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, mut printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let filter = broker.read_subscribe().await;
        broker.grant(filter.pkid, QoS::AtMostOnce).await;

        // The answer of the broker is a report, so a user who reads the
        // messages of a run through a pipe never sees this line.
        assert_eq!(reported.lines(1).await, ["Subscribed: sensors/# (QoS 0)"]);

        broker.publish(SPLIT_TOPIC, SPLIT_PAYLOAD).await;

        assert_eq!(
            printed.lines(3).await,
            ["Topic: sensors/kitchen", "Message: 21", ""]
        );

        // The session wrote the report before it read the message, and the
        // message is here already, so neither sink waits for a byte that is
        // still on the way.
        assert_eq!(
            reported.so_far(),
            "Subscribed: sensors/# (QoS 0)\n",
            "the reports hold the answer of the broker and no message"
        );
        assert_eq!(
            printed.so_far(),
            "Topic: sensors/kitchen\nMessage: 21\n\n",
            "the messages hold the message and no report"
        );

        drop(broker);
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::Connection(_))),
        "a connection that ends is a failure of the connection: {result:?}"
    );
}

/// A topic of nine bytes that no terminal can print without damage.
///
/// The last byte is the escape byte, which starts a terminal escape sequence.
/// MQTT forbids the null character in a topic name and forbids no other
/// control character, so a publisher can send this topic, and a run that
/// subscribes with a wildcard reads it.
const UNPRINTABLE_TOPIC: &str = "sensors/\u{1b}";

#[tokio::test]
async fn a_publish_prints_a_topic_that_no_terminal_can_print_as_a_hex_dump() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, mut printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let filter = broker.read_subscribe().await;
        broker.grant(filter.pkid, QoS::AtMostOnce).await;

        assert_eq!(reported.lines(1).await, ["Subscribed: sensors/# (QoS 0)"]);

        broker.publish(UNPRINTABLE_TOPIC, b"hello").await;

        assert_eq!(
            printed.lines(3).await,
            [
                // The topic printer is on this path, so a topic that no
                // terminal can print arrives as a hex dump, and the escape
                // byte of the publisher reaches no terminal.
                "Topic: 00000000  73 65 6e 73 6f 72 73 2f  1b                       |sensors/.|",
                "Message: hello",
                "",
            ]
        );

        drop(broker);
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::Connection(_))),
        "a connection that ends is a failure of the connection: {result:?}"
    );
}

#[tokio::test]
async fn the_interrupt_sends_a_disconnect_and_ends_the_run() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        async move {
            stopped.await.ok();
            Ok(())
        },
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let filter = broker.read_subscribe().await;
        broker.grant(filter.pkid, QoS::AtMostOnce).await;

        assert_eq!(reported.lines(1).await, ["Subscribed: sensors/# (QoS 0)"]);

        // A real signal would end the whole test run, so the interrupt of this
        // test arrives through the channel that `run_until` waits on.
        stop.send(())
            .expect("the session stopped before the interrupt arrived");

        // The Go tool this one replaces ended with `select {}`, so an
        // interrupt killed the process with the MQTT session open. This tool
        // says goodbye first.
        broker.read_disconnect().await;
    };

    let result = together(session, script).await;

    assert!(
        result.is_ok(),
        "a clean shutdown is the end of a run and not a failure: {result:?}"
    );
}

/// A count of topics above the in-flight limit `rumqttc` takes by default.
///
/// `rumqttc` rolls its packet identifier back to zero at the in-flight limit,
/// which is 100 unless a caller raises it. A run of more topics than that
/// therefore reuses an identifier before the first SUBACK arrives.
const MANY_TOPICS: usize = 120;

#[tokio::test]
async fn every_topic_of_a_list_longer_than_the_inflight_limit_keeps_its_own_line() {
    let (listener, port) = listening().await;
    let topics: Vec<String> = (0..MANY_TOPICS).map(|n| format!("sensors/{n}")).collect();
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let mut asked = Vec::with_capacity(MANY_TOPICS);
        for _ in 0..MANY_TOPICS {
            asked.push(broker.read_subscribe().await);
        }

        // The broker answers from the last subscription to the first, so an
        // identifier that two topics share names the wrong topic on one of the
        // two answers.
        for subscription in asked.iter().rev() {
            broker.grant(subscription.pkid, QoS::AtMostOnce).await;
        }

        let printed = reported.lines(MANY_TOPICS).await;
        let expected: Vec<String> = topics
            .iter()
            .rev()
            .map(|topic| format!("Subscribed: {topic} (QoS 0)"))
            .collect();

        let wrong: Vec<String> = expected
            .iter()
            .zip(&printed)
            .enumerate()
            .filter(|(_, (want, got))| want != got)
            .map(|(place, (want, got))| format!("line {place}: wanted {want:?}, printed {got:?}"))
            .collect();

        assert!(
            wrong.is_empty(),
            "{} of {MANY_TOPICS} lines name the wrong topic: {wrong:#?}",
            wrong.len()
        );

        drop(broker);
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::Connection(_))),
        "a connection that ends is a failure of the connection: {result:?}"
    );
}

/// The wait a test asks the supervisor for between two attempts.
///
/// The policy the tool ships starts at one second, which is a second this test
/// would spend waiting. The wait is a parameter of `run_forever_with` for that
/// reason.
const TEST_WAIT: Duration = Duration::from_millis(50);

/// The quiet time in which no second connection must arrive at a port.
///
/// The time is far above [`TEST_WAIT`], so a supervisor that tries again
/// arrives inside it.
const QUIET_WITHOUT_RETRY: Duration = Duration::from_millis(500);

/// Gives a backoff that always waits [`TEST_WAIT`].
fn quick_backoff() -> Backoff {
    Backoff::new(TEST_WAIT, TEST_WAIT)
}

/// A wait so long that only a supervisor that watches the interrupt ends.
///
/// It is longer than [`RUN_TIMEOUT`], so a supervisor that answers the interrupt
/// only when its wait ends fails its test.
const SLOW_WAIT: Duration = testwait::EVENT_BOUND.saturating_mul(10);

/// Accepts one connection and closes it at once.
///
/// The client then sees the connection fail, which is what makes the
/// supervisor wait before it tries again.
async fn drop_one_connection(listener: &TcpListener) {
    let (stream, _) = tokio::time::timeout(STEP_TIMEOUT, listener.accept())
        .await
        .expect("the supervisor never opened a connection")
        .expect("the test could not accept the connection of the supervisor");

    drop(stream);
}

/// Fails when a second connection arrives within [`QUIET_WITHOUT_RETRY`].
async fn no_second_connection(listener: &TcpListener) {
    assert!(
        tokio::time::timeout(QUIET_WITHOUT_RETRY, listener.accept())
            .await
            .is_err(),
        "the supervisor opened a second connection, and this failure must never be tried again"
    );
}

/// Counts the attempts a supervisor made to build connection options.
#[derive(Clone)]
struct Attempts(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Attempts {
    fn new() -> Self {
        Self(std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)))
    }

    fn count(&self) -> usize {
        self.0.load(std::sync::atomic::Ordering::SeqCst)
    }

    fn add_one(&self) {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    }
}

#[tokio::test]
async fn a_connection_that_drops_comes_back_and_subscribes_again() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let attempts = Attempts::new();

    let connect = {
        let attempts = attempts.clone();

        move || {
            let attempts = attempts.clone();

            async move {
                attempts.add_one();

                // Each attempt builds the options again. An AWS IoT URL holds
                // the signature of one handshake, so a second attempt with the
                // options of the first presents a stale signature.
                Ok(options_for(port))
            }
        }
    };

    let session = run_forever_with(
        connect,
        &topics,
        QoS::AtLeastOnce,
        false,
        &mut messages,
        &mut reports,
        async move {
            stopped.await.ok();
            Ok(())
        },
        quick_backoff(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;
        let first = broker.read_subscribe().await;
        broker.grant(first.pkid, QoS::AtMostOnce).await;

        assert_eq!(reported.lines(1).await, ["Subscribed: sensors/# (QoS 0)"]);

        // The network drops the connection.
        drop(broker);

        let told = reported.lines(2).await;
        assert!(
            told[1].ends_with(&format!("Trying again in {TEST_WAIT:?}.")),
            "the supervisor says what failed and how long it waits: {:?}",
            told[1]
        );

        // The session comes back on the same port, and it subscribes again,
        // because a new MQTT session carries no subscription of the old one.
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;
        let second = broker.read_subscribe().await;
        assert_eq!(second.topic, "sensors/#");
        broker.grant(second.pkid, QoS::AtLeastOnce).await;

        assert_eq!(
            reported.lines(3).await[2],
            "Subscribed: sensors/# (QoS 1)",
            "the second connection subscribes again"
        );
        assert_eq!(attempts.count(), 2, "each attempt builds its own options");

        stop.send(())
            .expect("the supervisor stopped before the interrupt arrived");
        broker.read_disconnect().await;
    };

    let result = together(session, script).await;

    assert!(
        result.is_ok(),
        "a clean shutdown is the end of a run and not a failure: {result:?}"
    );
}

#[tokio::test]
async fn a_policy_that_denies_every_topic_is_never_tried_again() {
    let (listener, port) = listening().await;
    let topics = vec!["denied/one".to_string(), "denied/two".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();
    let attempts = Attempts::new();

    let connect = {
        let attempts = attempts.clone();

        move || {
            let attempts = attempts.clone();

            async move {
                attempts.add_one();
                Ok(options_for(port))
            }
        }
    };

    let session = run_forever_with(
        connect,
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
        quick_backoff(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let first = broker.read_subscribe().await;
        let second = broker.read_subscribe().await;
        broker.refuse(first.pkid).await;
        broker.refuse(second.pkid).await;

        assert_eq!(
            reported.lines(2).await,
            [
                "Subscription refused: denied/one",
                "Subscription refused: denied/two"
            ]
        );

        broker.read_nothing_more().await;

        // A policy that denies every topic denies it again, so another attempt
        // only reads the same answer.
        no_second_connection(&listener).await;
    };

    let result = together(session, script).await;

    assert!(
        matches!(result, Err(SessionError::AllSubscriptionsRefused)),
        "a run that subscribed to nothing stops and says so: {result:?}"
    );
    assert_eq!(attempts.count(), 1, "the supervisor connected once");
}

#[tokio::test]
async fn a_closed_message_sink_is_never_tried_again() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, printed) = recording();
    // This is the pipe of a `head` that ended.
    drop(printed);
    let (mut reports, _reported) = recording();

    let session = run_forever_with(
        move || async move { Ok(options_for(port)) },
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
        quick_backoff(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let subscribe = broker.read_subscribe().await;
        broker.grant(subscribe.pkid, QoS::AtMostOnce).await;
        broker.publish("sensors/kitchen", b"21").await;
        broker.read_nothing_more().await;

        // A sink that refused one line refuses every line after it, so another
        // attempt only loses the next message in the same way.
        no_second_connection(&listener).await;
    };

    let result = together(session, script).await;

    assert!(
        matches!(
            &result,
            Err(SessionError::Output(error)) if error.kind() == std::io::ErrorKind::BrokenPipe
        ),
        "a closed message sink ends the run and says so: {result:?}"
    );
}

#[tokio::test]
async fn an_interrupt_ends_the_wait_between_two_attempts() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, mut reported) = recording();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
    let (done, ended) = tokio::sync::oneshot::channel::<()>();

    let session = async {
        let result = run_forever_with(
            move || async move { Ok(options_for(port)) },
            &topics,
            QoS::AtMostOnce,
            false,
            &mut messages,
            &mut reports,
            async move {
                stopped.await.ok();
                Ok(())
            },
            Backoff::new(SLOW_WAIT, SLOW_WAIT),
        )
        .await;

        done.send(()).ok();

        result
    };

    let script = async {
        // The first attempt fails, so the supervisor starts its wait.
        drop_one_connection(&listener).await;

        let told = reported.lines(1).await;
        assert!(
            told[0].ends_with(&format!("Trying again in {SLOW_WAIT:?}.")),
            "the supervisor says how long it waits: {:?}",
            told[0]
        );

        // A user who presses Ctrl-C during that wait waits for nothing.
        stop.send(())
            .expect("the supervisor stopped before the interrupt arrived");

        tokio::time::timeout(STEP_TIMEOUT, ended)
            .await
            .expect("the supervisor held its wait and did not answer the interrupt")
            .expect("the supervisor ended without telling the test");
    };

    let result = together(session, script).await;

    assert!(
        result.is_ok(),
        "an interrupt ends the run and is not a failure: {result:?}"
    );
}

/// A sink that never takes a byte, as a pipe that nobody reads.
struct Unread {
    /// Tells the test that the session asked this sink to take its first bytes.
    asked: Option<tokio::sync::oneshot::Sender<()>>,
}

impl AsyncWrite for Unread {
    fn poll_write(
        mut self: Pin<&mut Self>,
        _context: &mut Context<'_>,
        _buffer: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if let Some(asked) = self.asked.take() {
            asked.send(()).ok();
        }

        Poll::Pending
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// The interrupt of this test arrives while the report of a retry waits.
#[tokio::test]
async fn an_interrupt_ends_a_run_whose_reports_nobody_reads() {
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, _printed) = recording();
    let (asked, waits) = tokio::sync::oneshot::channel::<()>();
    let mut reports = Unread { asked: Some(asked) };

    let run = run_forever_with(
        || async { Err(SessionError::connect("no credentials".into())) },
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        async move {
            waits.await.ok();
            Ok(())
        },
        Backoff::new(STEP_TIMEOUT, STEP_TIMEOUT),
    );

    let ended = tokio::time::timeout(STEP_TIMEOUT, run)
        .await
        .expect("the supervisor waited for its report and did not answer the interrupt");

    assert!(ended.is_ok(), "the interrupt ends the run: {ended:?}");
}

/// A lost network gives attempts that connect and get no answer.
#[tokio::test]
async fn an_interrupt_during_an_attempt_to_connect_opens_no_second_connection() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (mut messages, _printed) = recording();
    let (mut reports, _reported) = recording();
    let (stop, stopped) = tokio::sync::oneshot::channel::<()>();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        async move {
            stopped.await.ok();
            Ok(())
        },
    );
    let mut session = std::pin::pin!(session);

    // The test holds this connection open and never answers its handshake.
    let silent = tokio::select! {
        ended = session.as_mut() => panic!("the run ended before the interrupt: {ended:?}"),
        stream = accept_stream(&listener) => stream,
    };

    stop.send(())
        .expect("the session stopped before the interrupt arrived");

    // The listener comes first, so a run that connects again and then ends
    // fails here too.
    let ended = tokio::select! {
        biased;
        _ = listener.accept() => {
            panic!("the run opened a second connection after the interrupt")
        }
        ended = tokio::time::timeout(STEP_TIMEOUT, session) => {
            ended.expect("the run did not answer the interrupt")
        }
    };
    drop(silent);

    assert!(
        ended.is_ok(),
        "an interrupt ends the run and is not a failure: {ended:?}"
    );
}

/// A sink that takes each write and gives the error of that write at the flush.
///
/// The standard output of `tokio` does this after the reader closed the pipe.
struct RefusesAtFlush {
    taken: Recorder,
}

impl AsyncWrite for RefusesAtFlush {
    fn poll_write(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
        buffer: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.taken).poll_write(context, buffer)
    }

    fn poll_flush(self: Pin<&mut Self>, _context: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()))
    }

    fn poll_shutdown(
        self: Pin<&mut Self>,
        _context: &mut Context<'_>,
    ) -> Poll<std::io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

#[tokio::test]
async fn a_sink_that_gives_its_error_at_the_flush_ends_the_run() {
    let (listener, port) = listening().await;
    let topics = vec!["sensors/#".to_string()];
    let (taken, mut printed) = recording();
    let mut messages = RefusesAtFlush { taken };
    let (mut reports, _reported) = recording();

    let session = run_until(
        options_for(port),
        &topics,
        QoS::AtMostOnce,
        false,
        &mut messages,
        &mut reports,
        never(),
    );

    let script = async {
        let mut broker = Broker::accept(&listener).await;
        broker.accept_connection().await;

        let filter = broker.read_subscribe().await;
        broker.grant(filter.pkid, QoS::AtMostOnce).await;

        broker.publish("sensors/kitchen", b"21").await;

        // The session has the message before the connection ends. A run that
        // misses the error of the flush then fails at once on the connection.
        printed.lines(3).await;
        drop(broker);
    };

    let result = together(session, script).await;

    assert!(
        matches!(&result, Err(SessionError::Output(error)) if error.kind() == std::io::ErrorKind::BrokenPipe),
        "a sink that refuses the flush is a failure of the output: {result:?}"
    );
}
