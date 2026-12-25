//! The MQTT session of `subito`.
//!
//! The module connects, subscribes, prints every message that arrives, and
//! stops. It takes the connection options rather than builds them, so a test
//! points it at a local broker and the presigner and TLS stay out of the test.
//!
//! Two defects of the Go tool this one replaces live here. The Go tool printed
//! `Subscribed` before the broker answered, so a topic the policy denied looked
//! the same as a topic that works, and the tool then stayed silent forever.
//! The Go tool also ended with `select {}`, so an interrupt killed the process
//! with the MQTT session open. This module prints what the broker answered, it
//! stops when the broker refuses every topic, and it sends a DISCONNECT for a
//! session that is open before it gives control back.
//!
//! [`run_forever`] holds one more part of the Go tool: the MQTT client under
//! it reconnects on its own, so the tool runs until the user stops it. A
//! signed AWS IoT URL covers one handshake, so each attempt of the supervisor
//! builds its options again, from credentials it reads again.
//!
//! Every function that prints takes two sinks. The messages take the topic and
//! the payload of each message, and nothing else. The reports take what the
//! broker answered about each subscription, and what the supervisor does after
//! a failure. The binary gives standard output for the messages and standard
//! error for the reports, so a user who sends the messages of a run into
//! another program gets the messages alone.
//!
//! The two sinks are asynchronous. A program that does not read its pipe holds a
//! write to a sink, and the session still reads the stop signal in that time.

use crate::payload::{format_payload, format_topic};
use rumqttc::{
    AsyncClient, Event, MqttOptions, Outgoing, Packet, Publish, QoS, SubAck, SubscribeReasonCode,
};
use std::collections::HashMap;
use std::future::Future;
use std::time::Duration;
use tokio::io::{AsyncWrite, AsyncWriteExt};

/// The count of requests the channel holds above the count of the topics.
///
/// The channel takes one request for each topic, and one more for the
/// DISCONNECT of the clean shutdown. A channel that is full holds the sender
/// until the event loop takes a request, and the shutdown path sends the
/// DISCONNECT while nothing polls the event loop, so the one spare place is
/// what keeps that path from a deadlock.
const SPARE_CAPACITY: usize = 1;

/// The wait after the first failure of a connection.
const FIRST_WAIT: Duration = Duration::from_secs(1);

/// The longest wait between one attempt to connect and the next.
const LONGEST_WAIT: Duration = Duration::from_secs(30);

/// The quality of service "at most once", as a number.
const QOS_AT_MOST_ONCE: u8 = 0;

/// The quality of service "at least once", as a number.
const QOS_AT_LEAST_ONCE: u8 = 1;

/// The quality of service "exactly once", as a number.
const QOS_EXACTLY_ONCE: u8 = 2;

/// A failure of the MQTT session.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    /// The event loop did not accept a request.
    ///
    /// The client sends a subscription and a disconnection to the event loop
    /// through a channel. This failure says the event loop stopped, so no
    /// request reaches the broker.
    #[error("the MQTT event loop did not accept a request")]
    Request(#[source] rumqttc::ClientError),

    /// The connection to the broker failed.
    ///
    /// The box keeps the variant small. The connection error holds a whole
    /// MQTT packet in one of its variants, which makes it larger than every
    /// other failure of this enum together.
    #[error("the MQTT connection failed")]
    Connection(#[source] Box<rumqttc::ConnectionError>),

    /// The broker refused every subscription.
    ///
    /// A tool that subscribed to nothing prints nothing, and a user cannot see
    /// the difference between a policy that denies the topic and a topic that
    /// no publisher writes to. So this is a failure and not a quiet wait.
    #[error("the broker refused every subscription")]
    AllSubscriptionsRefused,

    /// A sink did not take a line the session printed.
    ///
    /// The session writes the messages to one sink and the reports to another,
    /// and this failure covers both. A user reads the one line the tool prints
    /// at the end of a run, and that line names the step that failed. Which of
    /// the two sinks refused the line adds nothing to it, because a sink that
    /// refuses a line refuses every line after it.
    #[error("the session could not print to its output")]
    Output(#[source] std::io::Error),

    /// The process could not wait for the signal that stops the run.
    #[error("the process could not wait for the signal that stops the run")]
    Signal(#[source] std::io::Error),

    /// The tool could not build the connection of an attempt.
    ///
    /// Reading the credentials and signing the URL both happen before the
    /// tool opens a connection, so neither failure is a failure of the
    /// connection. The box takes the failure of whichever step it was, and
    /// [`SessionError::connect`] is the one entrance.
    #[error("the tool could not open a connection to the broker")]
    Connect(#[source] Box<dyn std::error::Error + Send + Sync>),
}

impl SessionError {
    /// Gives the failure of a tool that never reached a broker.
    ///
    /// The supervisor builds the options of each attempt, and that work reads
    /// credentials and signs a URL. Neither step touches the broker, so a
    /// failure of either one is not a failure of the connection. A new attempt
    /// repairs both, so the supervisor waits and tries again.
    #[must_use]
    pub fn connect(source: Box<dyn std::error::Error + Send + Sync>) -> Self {
        SessionError::Connect(source)
    }
}

/// The wait between one attempt to run a session and the next.
///
/// The wait starts at `first`, doubles after each failure, and stops at
/// `longest`. A connection that subscribes takes the wait back to `first`.
///
/// The type is a parameter of [`run_forever_with`] because a test cannot wait
/// a second for each attempt. [`run_forever`] takes [`Backoff::default`],
/// which is the policy the tool ships.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Backoff {
    /// The wait after the first failure.
    first: Duration,

    /// The longest wait this policy ever asks for.
    longest: Duration,
}

impl Backoff {
    /// Builds a policy that starts at `first` and doubles up to `longest`.
    #[must_use]
    pub const fn new(first: Duration, longest: Duration) -> Self {
        Self { first, longest }
    }
}

impl Default for Backoff {
    /// Gives the policy the tool ships: one second, doubling, up to thirty.
    fn default() -> Self {
        Self::new(FIRST_WAIT, LONGEST_WAIT)
    }
}

/// Runs a session again after every failure a new connection can repair.
///
/// AWS IoT Core signs the WebSocket URL of a connection, and the signature
/// covers the handshake alone. A second attempt with the same URL therefore
/// presents a stale signature, so `connect` builds the options again for each
/// attempt, from credentials it reads again.
///
/// The Go tool this one replaces runs until the user stops it, because the
/// MQTT client under it reconnects on its own. This function keeps that.
///
/// `shutdown` ends the run at each step of the supervisor: while `connect`
/// builds the options of an attempt, while the attempt connects, while the
/// session runs, and while the tool waits between two attempts. Only an open
/// session has a connection to close, and its step sends a DISCONNECT before it
/// gives control back. The session step and the report of a retry also end while
/// they wait for a sink that takes no bytes.
///
/// `messages` takes the topic and the payload of each message. `reports` takes
/// what the broker answered about each subscription, and the line that names a
/// failure and the wait before the next attempt.
///
/// # Errors
///
/// Gives [`SessionError::AllSubscriptionsRefused`] when the broker refuses
/// every topic, because a policy that denies every topic denies it again,
/// [`SessionError::Output`] when a sink refuses a line, because a sink that
/// refuses a line refuses every line after it, and [`SessionError::Signal`] when
/// the process cannot wait for the stop signal. Every other failure starts
/// another attempt.
pub async fn run_forever<F, Fut>(
    connect: F,
    topics: &[String],
    qos: QoS,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
    shutdown: impl Future<Output = std::io::Result<()>>,
) -> Result<(), SessionError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<MqttOptions, SessionError>>,
{
    run_forever_with(
        connect,
        topics,
        qos,
        pretty_json,
        messages,
        reports,
        shutdown,
        Backoff::default(),
    )
    .await
}

/// Runs a session again after every failure a new connection can repair, and
/// waits as `backoff` states.
///
/// `backoff` is a parameter, and not the policy the tool ships, so a test does
/// not wait a second for each attempt. `messages` and `reports` are the two
/// sinks of [`run_forever`].
///
/// # Errors
///
/// Gives the failures of [`run_forever`].
#[expect(
    clippy::too_many_arguments,
    reason = "the eight arguments are the whole of one supervised run: what to connect to, which topics to ask for, which quality of service, whether a payload of JSON gets indentation, where the messages go, where the reports go, what ends the run, and how long each wait is. A struct that held them would hide nothing, because every caller states every one of them, and it would add a name for each field to the name each argument carries already. `run_forever` is the entrance the binary takes, and it takes seven"
)]
pub async fn run_forever_with<F, Fut>(
    connect: F,
    topics: &[String],
    qos: QoS,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
    shutdown: impl Future<Output = std::io::Result<()>>,
    backoff: Backoff,
) -> Result<(), SessionError>
where
    F: Fn() -> Fut,
    Fut: Future<Output = Result<MqttOptions, SessionError>>,
{
    let mut shutdown = std::pin::pin!(shutdown);
    let mut waits = Waits::new(backoff);

    loop {
        // The shutdown ends the work that builds a connection. That work
        // reads credentials, and a chain that reads them over the network
        // holds the tool for seconds, so a user who presses Ctrl-C in that
        // time waits for nothing more. No session is open at this point, so
        // the end of the run sends no DISCONNECT.
        let prepared = tokio::select! {
            signal = shutdown.as_mut() => {
                signal.map_err(SessionError::Signal)?;
                return Ok(());
            }
            prepared = connect() => prepared,
        };

        let failure = match prepared {
            Ok(options) => {
                let ended = attempt(
                    options,
                    topics,
                    qos,
                    pretty_json,
                    messages,
                    reports,
                    shutdown.as_mut(),
                )
                .await;

                // The connection worked far enough to pass the policy of the
                // broker, so the next failure starts from the first wait.
                if ended.granted {
                    waits.reset();
                }

                match ended.result {
                    Ok(()) => return Ok(()),
                    Err(failure) => failure,
                }
            }
            Err(failure) => failure,
        };

        if is_terminal(&failure) {
            return Err(failure);
        }

        let wait = waits.take();
        // The shutdown ends the report and the wait between two attempts. A
        // user who presses Ctrl-C while the tool waits waits for nothing more,
        // also when nobody reads the reports.
        tokio::select! {
            signal = shutdown.as_mut() => {
                signal.map_err(SessionError::Signal)?;
                return Ok(());
            }
            reported = async {
                report_retry(&failure, wait, reports).await?;
                tokio::time::sleep(wait).await;
                Ok::<(), SessionError>(())
            } => reported?,
        }
    }
}

/// Says whether a failure ends the run instead of starting another attempt.
///
/// A broker that refuses every topic refuses them again, so another attempt
/// only reads the same answer, and a tool that keeps trying prints the same
/// two lines for as long as it runs.
///
/// A sink that refuses a line refuses every line after it, for example the pipe
/// of a `head` that ended, so another attempt only loses the next message in the
/// same way.
///
/// A failure of the stop signal ends the run for a different reason: the
/// shutdown gave its one answer already, and a supervisor that waited on it
/// again would wait on a future that has no second answer.
fn is_terminal(failure: &SessionError) -> bool {
    matches!(
        failure,
        SessionError::AllSubscriptionsRefused | SessionError::Output(_) | SessionError::Signal(_)
    )
}

/// The wait of the next attempt, as one [`Backoff`] states it.
struct Waits {
    /// The policy this state follows.
    policy: Backoff,

    /// The wait the next failure takes.
    next: Duration,
}

impl Waits {
    /// Starts a policy at its first wait.
    fn new(policy: Backoff) -> Self {
        Self {
            policy,
            next: policy.first,
        }
    }

    /// Gives the wait of this failure, and doubles the wait of the next one.
    fn take(&mut self) -> Duration {
        let wait = self.next;
        self.next = wait.saturating_mul(2).min(self.policy.longest);

        wait
    }

    /// Takes the wait back to the first one.
    fn reset(&mut self) {
        self.next = self.policy.first;
    }
}

/// Prints what failed and how long the tool waits before the next attempt.
///
/// The line goes to the reports, because it says what the tool does and not
/// what a broker sent. A user who reads the messages of a run through a pipe
/// gets the messages alone.
///
/// # Errors
///
/// Gives [`SessionError::Output`] when the reports refuse the line.
async fn report_retry(
    failure: &SessionError,
    wait: Duration,
    reports: &mut (impl AsyncWrite + Unpin),
) -> Result<(), SessionError> {
    let line = format!("{}. Trying again in {wait:?}.\n", describe(failure));

    print_text(reports, &line).await
}

/// Gives the message of a failure, and of every failure under it.
///
/// The message of [`SessionError`] alone names the part that failed and not
/// the reason, because the reason belongs to the error under it. A user who
/// reads one line of a reconnect needs both.
fn describe(failure: &SessionError) -> String {
    let mut text = failure.to_string();
    let mut under = std::error::Error::source(failure);

    while let Some(error) = under {
        text.push_str(": ");
        text.push_str(&error.to_string());
        under = error.source();
    }

    text
}

/// Waits for a signal that stops a run: SIGHUP, SIGINT or SIGTERM.
///
/// A closed terminal window and a dropped SSH session send SIGHUP, and `kill`
/// sends SIGTERM. The default action of each one ends the process with the
/// session open. A signal that the parent set to ignore stays ignored, so
/// `nohup subito` keeps its session when the terminal closes.
///
/// The answer does not name the signal, because each one ends the run in the
/// same way: a DISCONNECT for an open session, and success.
///
/// The future reads the signals from its first poll. [`run_forever`] and
/// [`run_until`] poll it before a connection is open, so no signal finds an open
/// session and takes its default action.
///
/// # Errors
///
/// Gives the error of the system when the process cannot read a signal.
pub async fn stop_signal() -> std::io::Result<()> {
    stopsignals::first_stop_signal().await.map(|_signal| ())
}

/// Connects, subscribes, and prints every message until a stop signal arrives.
///
/// The run waits for [`stop_signal`]. That signal ends an open session with a
/// DISCONNECT, so the broker sees the session close instead of a connection that
/// stops answering.
///
/// `messages` and `reports` are the two sinks of [`run_until`].
///
/// # Errors
///
/// Gives the failures of [`run_until`].
pub async fn run(
    options: MqttOptions,
    topics: &[String],
    qos: QoS,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
) -> Result<(), SessionError> {
    run_until(
        options,
        topics,
        qos,
        pretty_json,
        messages,
        reports,
        stop_signal(),
    )
    .await
}

/// Connects, subscribes, and prints every message until `shutdown` answers.
///
/// `shutdown` is a parameter, and not a call to [`stop_signal`], so a
/// test ends the run through a channel. A signal sent to the test process would
/// end the whole test run.
///
/// The run stops for one of four reasons: `shutdown` answered, the broker
/// refused every subscription, the connection failed, or a sink refused a
/// line.
///
/// `messages` takes the topic and the payload of each message. `reports` takes
/// what the broker answered about each subscription.
///
/// # Errors
///
/// Gives [`SessionError::Request`] when the event loop stops before it takes a
/// request, [`SessionError::Connection`] when the connection to the broker
/// fails, [`SessionError::AllSubscriptionsRefused`] when the broker refuses
/// every topic, [`SessionError::Output`] when a sink refuses a line, and
/// [`SessionError::Signal`] when the process cannot wait for the stop signal.
pub async fn run_until(
    options: MqttOptions,
    topics: &[String],
    qos: QoS,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
    shutdown: impl Future<Output = std::io::Result<()>>,
) -> Result<(), SessionError> {
    attempt(
        options,
        topics,
        qos,
        pretty_json,
        messages,
        reports,
        shutdown,
    )
    .await
    .result
}

/// What one attempt to run a session did.
struct Attempt {
    /// The end of the attempt.
    result: Result<(), SessionError>,

    /// Whether the broker accepted one subscription of this attempt.
    ///
    /// An attempt that got this far reached the broker and passed its policy,
    /// so the supervisor takes its wait back to the first one.
    granted: bool,
}

/// Runs one session, from the connection to the end.
///
/// [`run_until`] gives the answer of this function, and the supervisor reads
/// the whole answer, because a failure alone does not say whether the attempt
/// ever worked.
async fn attempt(
    mut options: MqttOptions,
    topics: &[String],
    qos: QoS,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
    shutdown: impl Future<Output = std::io::Result<()>>,
) -> Attempt {
    // `rumqttc` rolls `last_pkid` back to zero at `max_inflight`, so a run
    // with more topics than that limit reuses a packet identifier before the
    // first SUBACK arrives, and the answer then names the wrong topic.
    raise_inflight_limit(&mut options, topics.len());

    let (client, mut eventloop) = AsyncClient::new(options, topics.len() + SPARE_CAPACITY);

    for topic in topics {
        if let Err(error) = client.subscribe(topic.clone(), qos).await {
            return Attempt {
                result: Err(SessionError::Request(error)),
                granted: false,
            };
        }
    }

    let mut subscriptions = Subscriptions::new(topics);

    let result = drive(
        &client,
        &mut eventloop,
        &mut subscriptions,
        pretty_json,
        messages,
        reports,
        shutdown,
    )
    .await;

    Attempt {
        result,
        granted: subscriptions.any_granted(),
    }
}

/// Gives `options` one packet identifier for each topic of the run.
///
/// `rumqttc` counts its packet identifiers up to `max_inflight` and then
/// starts again at one. A run with more topics than that limit therefore gives
/// one identifier to two topics, and the second SUBACK to arrive names the
/// wrong one. The identifiers of a subscription are free of the flow control
/// this limit exists for, because this tool sends no message of its own.
///
/// The limit never goes down. A caller that asked for a larger one keeps it.
fn raise_inflight_limit(options: &mut MqttOptions, topics: usize) {
    let needed = u16::try_from(topics).unwrap_or(u16::MAX);

    if options.inflight() < needed {
        options.set_inflight(needed);
    }
}

/// Drives the event loop until the run stops.
///
/// The shutdown and [`handle_next_event`] wait together. So a stop signal ends
/// the run while nothing is on the wire, and also while a sink takes no bytes,
/// for example a pipe to a `less` that shows an early page. A stop in that state
/// can cut the message that waits for the reader. A stop signal then goes
/// through [`say_goodbye`], and every other end of the run gives its own
/// failure.
async fn drive(
    client: &AsyncClient,
    eventloop: &mut rumqttc::EventLoop,
    subscriptions: &mut Subscriptions,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
    shutdown: impl Future<Output = std::io::Result<()>>,
) -> Result<(), SessionError> {
    let mut shutdown = std::pin::pin!(shutdown);

    loop {
        tokio::select! {
            signal = shutdown.as_mut() => {
                signal.map_err(SessionError::Signal)?;
                return say_goodbye(client, eventloop).await;
            }
            handled = handle_next_event(
                eventloop,
                subscriptions,
                pretty_json,
                messages,
                reports,
            ) => handled?,
        }
    }
}

/// Waits for the next event of the event loop, and prints what it says.
///
/// The two steps are one future, so the shutdown of [`drive`] ends each of them.
///
/// # Errors
///
/// Gives [`SessionError::Connection`] when the connection fails,
/// [`SessionError::AllSubscriptionsRefused`] when the broker refused every
/// topic, and [`SessionError::Output`] when a sink refuses a line.
async fn handle_next_event(
    eventloop: &mut rumqttc::EventLoop,
    subscriptions: &mut Subscriptions,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
    reports: &mut (impl AsyncWrite + Unpin),
) -> Result<(), SessionError> {
    let event = eventloop
        .poll()
        .await
        .map_err(|error| SessionError::Connection(Box::new(error)))?;

    match event {
        Event::Outgoing(Outgoing::Subscribe(pkid)) => subscriptions.record(pkid),
        Event::Incoming(Packet::SubAck(ack)) => {
            subscriptions.answer(&ack, reports).await?;

            if subscriptions.every_subscription_refused() {
                return Err(SessionError::AllSubscriptionsRefused);
            }
        }
        Event::Incoming(Packet::Publish(publish)) => {
            print_message(&publish, pretty_json, messages).await?;
        }
        _ => (),
    }

    Ok(())
}

/// Closes the MQTT session and waits until the DISCONNECT is on the wire.
///
/// A run with no open session sends nothing. The event loop holds a network only
/// after the broker accepted the connection, and a poll without one opens a new
/// connection.
///
/// The Go tool this one replaces ended with `select {}`, so an interrupt
/// killed the process with the session open, and the broker learned of the end
/// only when the connection timed out. This function sends the DISCONNECT the
/// protocol states, and it waits, because a process that exits before the
/// packet leaves the machine sends nothing.
///
/// The event loop writes the packet and flushes it before it gives the
/// `Outgoing::Disconnect` event, so that event says the broker holds the
/// packet. A connection that ends first carries the same meaning: nothing more
/// can go out, and there is nothing left to wait for.
///
/// # Errors
///
/// Gives [`SessionError::Request`] when the event loop stops before it takes
/// the disconnection.
async fn say_goodbye(
    client: &AsyncClient,
    eventloop: &mut rumqttc::EventLoop,
) -> Result<(), SessionError> {
    if eventloop.network.is_none() {
        return Ok(());
    }

    client.disconnect().await.map_err(SessionError::Request)?;

    loop {
        match eventloop.poll().await {
            Ok(Event::Outgoing(Outgoing::Disconnect)) | Err(_) => return Ok(()),
            Ok(_) => (),
        }
    }
}

/// Writes `text` to `sink`, and waits until the sink has all of it.
///
/// The flush is necessary. The standard output of `tokio` gives control back
/// from a write before its thread wrote the bytes, and only the flush gives the
/// error of that write.
///
/// # Errors
///
/// Gives [`SessionError::Output`] when the sink refuses the text.
async fn print_text(sink: &mut (impl AsyncWrite + Unpin), text: &str) -> Result<(), SessionError> {
    sink.write_all(text.as_bytes())
        .await
        .map_err(SessionError::Output)?;
    sink.flush().await.map_err(SessionError::Output)
}

/// Prints one message: its topic, its payload, and a blank line.
///
/// The topic goes through [`format_topic`] and the payload goes through
/// [`format_payload`], so neither one changes the terminal of the user. A
/// broker gives the topic the publisher chose, and a run that subscribes with
/// a wildcard prints that topic, so a topic carries the text of a stranger the
/// same way a payload does. A topic that holds an escape sequence, or a
/// character that changes the direction of the text, or a line feed, arrives
/// as a hex dump.
///
/// The three lines go to the messages, which is the one stream a user reads
/// through a pipe. Every other line the session prints goes to the reports.
///
/// # Errors
///
/// Gives [`SessionError::Output`] when the messages refuse a line.
async fn print_message(
    publish: &Publish,
    pretty_json: bool,
    messages: &mut (impl AsyncWrite + Unpin),
) -> Result<(), SessionError> {
    let topic = format_topic(&publish.topic);
    let message = format_payload(&publish.payload, pretty_json);

    print_text(messages, &format!("Topic: {topic}\nMessage: {message}\n\n")).await
}

/// What the broker answered about one topic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The broker accepted the subscription.
    Granted,

    /// The broker refused the subscription.
    Refused,
}

/// One topic of a run, and what the broker answered about it.
struct Topic {
    /// The topic filter, as the caller gave it.
    name: String,

    /// What the broker answered, or nothing while no answer arrived.
    answer: Option<Answer>,
}

/// The topics of one run, and the packet identifier each one carries.
///
/// MQTT names a subscription by a packet identifier, and the broker answers
/// with that identifier and no topic. A broker answers in any order, so the
/// order the answers arrive names nothing. This type holds the one pairing that
/// does: the identifier the client chose for each topic.
struct Subscriptions {
    /// The topics, in the order the caller gave them.
    topics: Vec<Topic>,

    /// The topic each packet identifier belongs to, as an index into `topics`.
    by_pkid: HashMap<u16, usize>,

    /// The index of the topic that takes the next packet identifier.
    ///
    /// The event loop takes one subscription at a time, in the order the
    /// client sent them, so the identifiers arrive in the order of the topics.
    next: usize,
}

impl Subscriptions {
    /// Takes the topics of one run, in the order the caller gave them.
    fn new(topics: &[String]) -> Self {
        Self {
            topics: topics
                .iter()
                .map(|name| Topic {
                    name: name.clone(),
                    answer: None,
                })
                .collect(),
            by_pkid: HashMap::new(),
            next: 0,
        }
    }

    /// Pairs one packet identifier with the topic it belongs to.
    fn record(&mut self, pkid: u16) {
        if self.next < self.topics.len() {
            self.by_pkid.insert(pkid, self.next);
            self.next += 1;
        }
    }

    /// Says whether the broker accepted one topic of the run.
    fn any_granted(&self) -> bool {
        self.topics
            .iter()
            .any(|topic| topic.answer == Some(Answer::Granted))
    }

    /// Says whether the broker refused every topic of the run.
    ///
    /// A run of no topics is not a run the broker refused, and the answer of a
    /// topic that no answer arrived for is not a refusal. So this gives true
    /// only after every topic has an answer and every answer is a refusal.
    fn every_subscription_refused(&self) -> bool {
        !self.topics.is_empty()
            && self
                .topics
                .iter()
                .all(|topic| topic.answer == Some(Answer::Refused))
    }

    /// Prints what the broker answered about one subscription.
    ///
    /// A grant prints the topic and the quality of service the broker gave,
    /// which is not always the one the client asked for. A refusal says so,
    /// and the run goes on, because the other topics of the run still work.
    ///
    /// An answer for an identifier this run never sent names no topic, so the
    /// session prints nothing for it.
    ///
    /// Both lines go to the reports, because each one says what the broker
    /// answered and carries no message of a topic.
    ///
    /// # Errors
    ///
    /// Gives [`SessionError::Output`] when the reports refuse a line.
    async fn answer(
        &mut self,
        ack: &SubAck,
        reports: &mut (impl AsyncWrite + Unpin),
    ) -> Result<(), SessionError> {
        let Some(topic) = self
            .by_pkid
            .get(&ack.pkid)
            .copied()
            .and_then(|index| self.topics.get_mut(index))
        else {
            return Ok(());
        };

        let name = &topic.name;

        for code in &ack.return_codes {
            match code {
                SubscribeReasonCode::Success(granted) => {
                    let line = format!("Subscribed: {name} (QoS {})\n", qos_number(*granted));
                    print_text(reports, &line).await?;
                    topic.answer = Some(Answer::Granted);
                }
                SubscribeReasonCode::Failure => {
                    print_text(reports, &format!("Subscription refused: {name}\n")).await?;
                    topic.answer = Some(Answer::Refused);
                }
            }
        }

        Ok(())
    }
}

/// Gives the number MQTT states for one quality of service.
///
/// The match is complete, so a new quality of service in a later version of
/// the MQTT client breaks the build instead of printing the wrong number.
fn qos_number(qos: QoS) -> u8 {
    match qos {
        QoS::AtMostOnce => QOS_AT_MOST_ONCE,
        QoS::AtLeastOnce => QOS_AT_LEAST_ONCE,
        QoS::ExactlyOnce => QOS_EXACTLY_ONCE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The longest a test waits for the supervisor to answer the interrupt.
    const TEST_TIMEOUT: Duration = testwait::EVENT_BOUND;

    /// The wait the supervisor takes after the failure of an attempt.
    ///
    /// The wait is longer than [`TEST_TIMEOUT`], so the interrupt of the test
    /// arrives inside it and the supervisor never starts a second attempt.
    const LONG_WAIT: Duration = testwait::PARTNER_LIFE;

    /// The wait before the test interrupts the supervisor.
    const BEFORE_INTERRUPT: Duration = Duration::from_millis(200);

    /// What the credentials chain said when it found nothing.
    const NO_CREDENTIALS: &str = "no credentials";

    #[tokio::test]
    async fn a_failure_to_prepare_a_connection_names_only_itself() {
        let mut messages: Vec<u8> = Vec::new();
        let mut reports: Vec<u8> = Vec::new();
        let topics = ["sensors/temperature".to_string()];

        let run = run_forever_with(
            || async { Err(SessionError::connect(NO_CREDENTIALS.into())) },
            &topics,
            QoS::AtMostOnce,
            false,
            &mut messages,
            &mut reports,
            async {
                tokio::time::sleep(BEFORE_INTERRUPT).await;
                Ok(())
            },
            Backoff::new(LONG_WAIT, LONG_WAIT),
        );

        let ended = tokio::time::timeout(TEST_TIMEOUT, run)
            .await
            .expect("the supervisor held its wait and did not answer the interrupt");

        assert!(ended.is_ok(), "the interrupt ends the run: {ended:?}");

        let reported = String::from_utf8(reports).expect("the tool prints text");

        assert_eq!(
            reported,
            format!(
                "the tool could not open a connection to the broker: {NO_CREDENTIALS}. \
Trying again in {}s.\n",
                LONG_WAIT.as_secs()
            ),
            "a failure that never reached a broker must not read as a failure of the \
connection, and must not name its cause twice"
        );

        let printed = String::from_utf8(messages).expect("the tool prints text");

        assert_eq!(
            printed, "",
            "a report of a retry belongs to the reports, so a reader of the messages sees \
only the messages"
        );
    }

    #[tokio::test]
    async fn an_interrupt_ends_a_connection_that_never_answers() {
        let mut messages: Vec<u8> = Vec::new();
        let mut reports: Vec<u8> = Vec::new();
        let topics = ["sensors/temperature".to_string()];

        let run = run_forever_with(
            || async { std::future::pending::<Result<MqttOptions, SessionError>>().await },
            &topics,
            QoS::AtMostOnce,
            false,
            &mut messages,
            &mut reports,
            async {
                tokio::time::sleep(BEFORE_INTERRUPT).await;
                Ok(())
            },
            Backoff::new(LONG_WAIT, LONG_WAIT),
        );

        let ended = tokio::time::timeout(TEST_TIMEOUT, run)
            .await
            .expect("the supervisor held the connection and did not answer the interrupt");

        assert!(ended.is_ok(), "the interrupt ends the run: {ended:?}");

        let printed = String::from_utf8(messages).expect("the tool prints text");
        let reported = String::from_utf8(reports).expect("the tool prints text");

        assert_eq!(
            printed, "",
            "a run that reached no broker and started no wait has nothing to report"
        );
        assert_eq!(
            reported, "",
            "a run that reached no broker and started no wait has nothing to report"
        );
    }
}
