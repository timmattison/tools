//! The run of `glance --matrix`: where the frames go, when they go, and what the
//! run says when a read or a send fails.
//!
//! The run reads the kernel, draws a [`Frame`], and sends its
//! [packets](crate::ddp::packets), one time for each interval. The kernel, the
//! socket, the clock, and the standard error are behind the trait [`Outside`].
//! So a test drives the run with no host, no network, and no wait.

use std::fmt;
use std::io;
use std::net::{Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::num::NonZeroU16;
use std::str::FromStr;
use std::time::Duration;

use crate::ddp;
use crate::interval::Interval;
use crate::matrix::{Band, Bands, Frame, COLUMNS};
use crate::sample::Reading;
use crate::view::{KernelInput, View};

/// The longest time between two sends of a frame. The realtime timeout of the
/// matrix is 2.5 seconds, and after it the matrix shows its own effect.
pub const MAX_SEND_GAP: Duration = Duration::from_secs(1);

/// How long the sends must work in a row before a failure of the sends is over.
///
/// For a matrix that has no power, macOS accepts the sends for about 5 seconds
/// while it looks for the matrix, and then refuses them for 20 seconds, again
/// and again. So one send that works does not show that the failure is over.
const SEND_PROOF: Duration = Duration::from_secs(10);

/// The last sentence of each refusal of an address: what a person can give.
const ADDRESS_FORM: &str = "Give a host or host:port, for example 192.0.2.10 or wled.local:4048";

/// The place of the matrix: a host and a UDP port.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    /// A host name or an IP address. An IPv6 address has no brackets here.
    host: String,
    port: u16,
}

impl Address {
    /// The host name or the IP address.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    /// The UDP port.
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    /// Finds the socket address of the host. It is the first one that the
    /// resolver of this host gives.
    ///
    /// # Errors
    ///
    /// Returns the error of the resolver, also when the host has no address.
    pub fn resolve(&self) -> io::Result<SocketAddr> {
        (self.host.as_str(), self.port)
            .to_socket_addrs()?
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "the host has no address"))
    }
}

impl fmt::Display for Address {
    /// Writes `host:port`, with brackets around an IPv6 address.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.host.contains(':') {
            write!(f, "[{}]:{}", self.host, self.port)
        } else {
            write!(f, "{}:{}", self.host, self.port)
        }
    }
}

/// The reason that a text is not the address of a matrix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressError {
    /// The text is empty.
    Empty,
    /// The text starts with a dash, so it is a flag with a typo and not a host.
    LeadingDash {
        /// The text that the person gave.
        text: String,
    },
    /// The text has a port and no host.
    NoHost {
        /// The text that the person gave.
        text: String,
    },
    /// The text after the last colon is not a port.
    BadPort {
        /// The text after the last colon.
        port: String,
    },
    /// The host has a colon or a bracket, and it is not an IPv6 address.
    BadIpv6 {
        /// The text that the person gave.
        text: String,
    },
}

impl fmt::Display for AddressError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AddressError::Empty => write!(f, "the address of the matrix must not be empty")?,
            AddressError::LeadingDash { text } => write!(
                f,
                "the address of the matrix must not start with \"-\", and \"{text}\" does"
            )?,
            AddressError::NoHost { text } => write!(
                f,
                "the address of the matrix must name a host, and \"{text}\" names none"
            )?,
            AddressError::BadPort { port } => write!(
                f,
                "the port of the matrix must be a number from 1 to 65535, and \"{port}\" is not"
            )?,
            AddressError::BadIpv6 { text } => write!(
                f,
                "an address of the matrix with more than one colon or with a bracket must be an \
                 IPv6 address, and \"{text}\" is not. Put brackets around an IPv6 address that has \
                 a port, for example [2001:db8::10]:4048"
            )?,
        }
        write!(f, ". {ADDRESS_FORM}")
    }
}

impl std::error::Error for AddressError {}

/// Tells if the text is an IPv6 address, with or without a zone, for example
/// `fe80::1%lo`.
fn is_ipv6(text: &str) -> bool {
    let (address, zone) = match text.split_once('%') {
        Some((address, zone)) => (address, Some(zone)),
        None => (text, None),
    };
    address.parse::<Ipv6Addr>().is_ok()
        && zone.is_none_or(|zone| !zone.is_empty() && !zone.contains([':', '[', ']']))
}

impl FromStr for Address {
    type Err = AddressError;

    /// Reads an address from `host` or `host:port`. With no port, the port is
    /// [`ddp::PORT`].
    ///
    /// An IPv6 address with a port needs brackets, for example `[::1]:4048`.
    ///
    /// # Errors
    ///
    /// Returns an error if the text is empty, starts with `-`, has no host, has
    /// a colon or a bracket in a host that is not an IPv6 address, or has a port
    /// that is not a number from 1 to 65535.
    fn from_str(text: &str) -> Result<Address, AddressError> {
        let owned = || text.to_owned();
        if text.is_empty() {
            return Err(AddressError::Empty);
        }
        if text.starts_with('-') {
            return Err(AddressError::LeadingDash { text: owned() });
        }
        // An IPv6 address holds colons, so the last colon divides a host from a
        // port only when the text is not such an address.
        let (host, port) = match text.rsplit_once(':') {
            Some((host, port)) if !is_ipv6(text) && !port.ends_with(']') => (host, Some(port)),
            _ => (text, None),
        };
        let host = host
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .unwrap_or(host);
        if host.is_empty() {
            return Err(AddressError::NoHost { text: owned() });
        }
        // Before the port: the last colon of a bad address can be inside it.
        if host.contains([':', '[', ']']) && !is_ipv6(host) {
            return Err(AddressError::BadIpv6 { text: owned() });
        }
        let port = match port {
            Some(port) => port
                .parse::<NonZeroU16>()
                .map_err(|_| AddressError::BadPort {
                    port: port.to_owned(),
                })?
                .get(),
            None => ddp::PORT,
        };
        Ok(Address {
            host: host.to_owned(),
            port,
        })
    }
}

/// Gives the waits of one interval, in order. Their sum is the interval.
///
/// The run sends a frame before the first wait. It sends that frame again after
/// each wait but the last one, and the next frame after the last wait. No wait
/// is longer than [`MAX_SEND_GAP`], so the matrix always gets a frame before its
/// realtime timeout.
pub fn send_gaps(interval: Duration) -> impl Iterator<Item = Duration> {
    let mut rest = interval;
    std::iter::from_fn(move || {
        let gap = rest.min(MAX_SEND_GAP);
        rest = rest.saturating_sub(gap);
        (!gap.is_zero()).then_some(gap)
    })
}

/// What the run needs from the host that it runs on.
pub trait Outside {
    /// The reason that a read of the kernel failed.
    type ReadError: fmt::Display;

    /// Reads the kernel one time.
    ///
    /// # Errors
    ///
    /// Returns the reason when the read fails.
    fn read(&mut self) -> Result<Reading, Self::ReadError>;

    /// Sends the packets of one frame to the matrix.
    ///
    /// # Errors
    ///
    /// Returns the first error of the network.
    fn send(&mut self, packets: &[Vec<u8>]) -> io::Result<()>;

    /// Waits for `gap`.
    fn wait(&mut self, gap: Duration);

    /// Shows one line to the person.
    fn say(&mut self, line: &str);
}

/// What one run shows, and for how long.
#[derive(Debug, Clone, Copy)]
pub struct Settings<'a> {
    /// The name of the band.
    pub name: &'a str,
    /// The place of the matrix, for the messages.
    pub address: &'a Address,
    /// The time between two reads of the kernel.
    pub interval: Interval,
    /// The number of frames after which the run ends. `None` is no limit.
    pub count: Option<u64>,
}

/// Runs until `settings.count` frames went out.
///
/// Each read of the kernel gives one frame. The first read is at the start, and
/// its frame has empty charts, because one sample needs two readings. A frame
/// that goes out again in a long interval counts one time.
///
/// A failed read gives the band its failure mark. A failed read and a failed
/// send do not stop the run. Each one says one line when the failure starts and
/// one line when it ends. A failure of the sends ends when the sends work for
/// 10 seconds in a row.
pub fn run(outside: &mut impl Outside, settings: &Settings<'_>) {
    let mut input = KernelInput::new();
    let mut view = View::new(COLUMNS.into());
    let mut reads = Outage::ends_after(Duration::ZERO);
    let mut sends = Outage::ends_after(SEND_PROOF);
    // The time of the run: the sum of its waits.
    let mut now = Duration::ZERO;
    let mut packets = Vec::new();
    let mut frames: u64 = 0;
    while settings.count.is_none_or(|count| frames < count) {
        if frames > 0 {
            let mut gaps = send_gaps(settings.interval.duration()).peekable();
            while let Some(gap) = gaps.next() {
                outside.wait(gap);
                now = now.saturating_add(gap);
                if gaps.peek().is_some() {
                    send(outside, &packets, settings.address, &mut sends, now);
                }
            }
        }

        input.apply(outside.read(), &mut view);
        match reads.observe(view.error(), now) {
            Some(Change::Started(reason)) => outside.say(&format!(
                "{reason}. The frame of the charts is red until a read works. \
                 glance reads again after each interval. \
                 If the failure stays, make sure that this host lets glance read that value, \
                 for example that a container does not hide /proc."
            )),
            Some(Change::Ended) => outside.say("the read of the kernel works again."),
            None => {}
        }

        let frame = Frame::draw(&Bands::one(Band {
            name: settings.name,
            history: view.history(),
            failed: view.error().is_some(),
        }));
        packets = ddp::packets(frame.rgb());
        send(outside, &packets, settings.address, &mut sends, now);
        frames = frames.saturating_add(1);
    }
}

/// Sends the packets of one frame, and says when a failure of the sends starts
/// and when it ends. `now` is the time of the run.
fn send(
    outside: &mut impl Outside,
    packets: &[Vec<u8>],
    address: &Address,
    sends: &mut Outage,
    now: Duration,
) {
    let error = outside.send(packets).err().map(|error| error.to_string());
    match sends.observe(error.as_deref(), now) {
        Some(Change::Started(reason)) => outside.say(&format!(
            "cannot send to the matrix at {address}: {reason}. \
             glance sends again at least one time each second. \
             If the failure stays, make sure that this host can reach {}, \
             for example with ping.",
            address.host()
        )),
        Some(Change::Ended) => {
            outside.say(&format!("the send to the matrix at {address} works again."));
        }
        None => {}
    }
}

/// The start or the end of a failure.
enum Change<'a> {
    /// The failure started, for this reason.
    Started(&'a str),
    /// The failure ended.
    Ended,
}

/// Watches one thing that the run does again and again, so that a failure which
/// stays says one line and not one line each time.
#[derive(Debug)]
struct Outage {
    /// How long the tries must work in a row before a failure is over.
    proof: Duration,
    state: State,
}

/// What the last tries of an [`Outage`] showed.
#[derive(Debug)]
enum State {
    /// There is no failure.
    Works,
    /// The last try failed.
    Fails,
    /// The tries work since this time of the run, and the failure is not over.
    WorksSince(Duration),
}

impl Outage {
    /// A watch whose failure is over after the tries work for `proof` in a row.
    fn ends_after(proof: Duration) -> Outage {
        Outage {
            proof,
            state: State::Works,
        }
    }

    /// Takes the result of one more try at the time `now` of the run: the reason
    /// of its failure, or `None` when it worked. Gives the start or the end of a
    /// failure, when this try makes one.
    fn observe<'a>(&mut self, error: Option<&'a str>, now: Duration) -> Option<Change<'a>> {
        if let Some(reason) = error {
            let before = std::mem::replace(&mut self.state, State::Fails);
            return matches!(before, State::Works).then_some(Change::Started(reason));
        }
        let since = match self.state {
            State::Works => return None,
            State::Fails => now,
            State::WorksSince(since) => since,
        };
        if now.saturating_sub(since) >= self.proof {
            self.state = State::Works;
            Some(Change::Ended)
        } else {
            self.state = State::WorksSince(since);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::Ticks;
    use crate::history::History;
    use crate::sample::Sample;
    use std::collections::VecDeque;

    fn address(text: &str) -> Result<Address, AddressError> {
        text.parse()
    }

    #[test]
    fn an_address_is_a_host_with_or_without_a_port() {
        let cases = [
            ("192.0.2.10", "192.0.2.10", 4048, "192.0.2.10:4048"),
            ("192.0.2.10:5000", "192.0.2.10", 5000, "192.0.2.10:5000"),
            ("wled.local", "wled.local", 4048, "wled.local:4048"),
            ("wled.local:1", "wled.local", 1, "wled.local:1"),
            ("wled:65535", "wled", 65535, "wled:65535"),
            ("::1", "::1", 4048, "[::1]:4048"),
            ("[::1]", "::1", 4048, "[::1]:4048"),
            ("[::1]:5000", "::1", 5000, "[::1]:5000"),
            ("fe80::1%lo", "fe80::1%lo", 4048, "[fe80::1%lo]:4048"),
            ("[fe80::1%lo]", "fe80::1%lo", 4048, "[fe80::1%lo]:4048"),
            ("[fe80::1%lo]:5000", "fe80::1%lo", 5000, "[fe80::1%lo]:5000"),
        ];
        for (text, host, port, shown) in cases {
            let address = address(text).unwrap();
            assert_eq!((address.host(), address.port()), (host, port), "{text}");
            assert_eq!(address.to_string(), shown);
            assert_eq!(shown.parse(), Ok(address), "{shown} parses back");
        }
    }

    #[test]
    fn an_empty_address_and_an_address_that_starts_with_a_dash_are_refused() {
        assert_eq!(address(""), Err(AddressError::Empty));
        let text = "-oops".to_owned();
        assert_eq!(address(&text), Err(AddressError::LeadingDash { text }));
    }

    #[test]
    fn an_address_with_no_host_or_with_a_bad_port_is_refused() {
        for text in [":4048", "[]:4048", "[]"] {
            let refused = AddressError::NoHost {
                text: text.to_owned(),
            };
            assert_eq!(address(text), Err(refused));
        }
        for port in ["", "0", "65536", "-1", "http", "４０"] {
            let refused = AddressError::BadPort {
                port: port.to_owned(),
            };
            assert_eq!(address(&format!("wled:{port}")), Err(refused));
        }
    }

    /// Each refusal says what is wrong and what a person can give.
    #[test]
    fn each_refusal_of_an_address_names_the_problem_and_the_correct_form() {
        let cases = [
            ("", "must not be empty"),
            ("-oops", "must not start with \"-\", and \"-oops\" does"),
            (":4048", "must name a host, and \":4048\" names none"),
            (
                "wled:x",
                "must be a number from 1 to 65535, and \"x\" is not",
            ),
        ];
        for (text, problem) in cases {
            let message = address(text).map_or_else(|error| error.to_string(), |a| a.to_string());
            assert!(message.contains(problem), "{text:?}: {message}");
            let form = "Give a host or host:port, for example 192.0.2.10";
            assert!(message.contains(form), "{text:?}: {message}");
        }
    }

    #[test]
    fn an_ipv6_address_that_is_not_complete_is_refused_and_the_message_says_so() {
        let texts = [
            "[::1",
            "[::1:4048",
            "::1]:4048",
            "[fe80::abcd",
            "[::1%lo",
            "fe80::1%",
            "2001:db8::zz",
            "1:2:3",
            "[::1]x:5",
        ];
        for text in texts {
            let message = address(text).map_or_else(
                |error| error.to_string(),
                |a| format!("the parse gave the address {a}"),
            );
            let problem = format!("must be an IPv6 address, and \"{text}\" is not");
            assert!(message.contains(&problem), "{text:?}: {message}");
            assert!(
                message.contains("[2001:db8::10]:4048"),
                "{text:?}: {message}"
            );
        }
    }

    #[test]
    fn an_ip_address_resolves_to_itself() {
        for text in ["127.0.0.1:5000", "[::1]:5000"] {
            let resolved = address(text).unwrap().resolve().unwrap();
            assert_eq!(resolved, text.parse().unwrap());
        }
    }

    fn seconds(text: &str) -> Interval {
        text.parse().unwrap()
    }

    #[test]
    fn no_gap_between_two_sends_is_longer_than_1_second() {
        for (text, count) in [("0.25", 1), ("1", 1), ("2.5", 3), ("60", 60)] {
            let interval = seconds(text).duration();
            let gaps: Vec<Duration> = send_gaps(interval).collect();
            let limit = Duration::from_secs(1);
            assert!(gaps.iter().all(|gap| *gap <= limit), "{text}: {gaps:?}");
            assert!(gaps.iter().all(|gap| !gap.is_zero()), "{text}: {gaps:?}");
            assert_eq!(gaps.iter().sum::<Duration>(), interval, "{text}");
            assert_eq!(gaps.len(), count, "{text}: {gaps:?}");
        }
    }

    /// The largest interval that a person can give has more gaps than the memory
    /// can hold, so the plan never makes them all at the same time.
    #[test]
    fn the_plan_of_a_very_long_interval_starts_at_once() {
        let first = send_gaps(Duration::MAX).next();
        assert_eq!(first, Some(Duration::from_secs(1)));
    }

    /// The name of the band in the tests of the run.
    const NAME: &str = "m1-ts";
    /// The place of the matrix in the tests of the run.
    const PLACE: &str = "192.0.2.10:4048";

    /// One thing that the run did.
    #[derive(Debug, Clone, PartialEq, Eq)]
    enum Event {
        /// The run sent these packets, and the network took them.
        Sent(Vec<Vec<u8>>),
        /// The run sent a frame, and the network refused it.
        Refused,
        Waited(Duration),
        Said(String),
    }

    /// A host whose reads and whose network obey a script.
    #[derive(Default)]
    struct Script {
        /// The results of the reads.
        reads: VecDeque<Result<Reading, String>>,
        /// For each send, whether the network refuses it. With no entry, the
        /// network takes the send.
        refusals: VecDeque<bool>,
        events: Vec<Event>,
    }

    impl Outside for Script {
        type ReadError = String;

        fn read(&mut self) -> Result<Reading, String> {
            self.reads.pop_front().expect("the script has this read")
        }

        fn send(&mut self, packets: &[Vec<u8>]) -> io::Result<()> {
            if self.refusals.pop_front().unwrap_or(false) {
                self.events.push(Event::Refused);
                return Err(io::Error::other("the network is down"));
            }
            self.events.push(Event::Sent(packets.to_vec()));
            Ok(())
        }

        fn wait(&mut self, gap: Duration) {
            self.events.push(Event::Waited(gap));
        }

        fn say(&mut self, line: &str) {
            self.events.push(Event::Said(line.to_owned()));
        }
    }

    impl Script {
        /// The lines that the run said.
        fn said(&self) -> Vec<&str> {
            self.events
                .iter()
                .filter_map(|event| match event {
                    Event::Said(line) => Some(line.as_str()),
                    _ => None,
                })
                .collect()
        }

        /// The events that are not a line and not a wait.
        fn sends(&self) -> Vec<Event> {
            let is_send = |event: &&Event| matches!(event, Event::Sent(_) | Event::Refused);
            self.events.iter().filter(is_send).cloned().collect()
        }
    }

    /// The reading after `step` intervals, in which the user share is 50%.
    fn reading(step: u32) -> Reading {
        Reading {
            ticks: Ticks {
                user: 50 * step,
                idle: 50 * step,
                ..Ticks::default()
            },
            pressure_level: 1,
            free_percent: 40,
        }
    }

    /// The event of a frame that shows `samples` samples.
    fn sent(samples: usize, failed: bool) -> Event {
        let mut history = History::new(COLUMNS.into());
        for _ in 0..samples {
            history.push(Sample::between(&reading(0), &reading(1)));
        }
        let frame = Frame::draw(&Bands::one(Band {
            name: NAME,
            history: &history,
            failed,
        }));
        Event::Sent(ddp::packets(frame.rgb()))
    }

    /// Runs `script` until `count` frames went out.
    fn play(script: &mut Script, interval: &str, count: u64) {
        let address = address(PLACE).unwrap();
        run(
            script,
            &Settings {
                name: NAME,
                address: &address,
                interval: seconds(interval),
                count: Some(count),
            },
        );
    }

    #[test]
    fn each_read_gives_one_frame_and_the_run_ends_after_the_last_frame() {
        let mut script = Script {
            reads: (0..3).map(|step| Ok(reading(step))).collect(),
            ..Script::default()
        };
        play(&mut script, "0.25", 3);
        let wait = Event::Waited(Duration::from_millis(250));
        let expected = [
            sent(0, false),
            wait.clone(),
            sent(1, false),
            wait,
            sent(2, false),
        ];
        assert_eq!(script.events, expected);
    }

    #[test]
    fn a_long_interval_sends_the_last_frame_again_each_second() {
        let mut script = Script {
            reads: (0..2).map(|step| Ok(reading(step))).collect(),
            ..Script::default()
        };
        play(&mut script, "2.5", 2);
        let expected = [
            sent(0, false),
            Event::Waited(Duration::from_secs(1)),
            sent(0, false),
            Event::Waited(Duration::from_secs(1)),
            sent(0, false),
            Event::Waited(Duration::from_millis(500)),
            sent(1, false),
        ];
        assert_eq!(script.events, expected);
    }

    #[test]
    fn a_count_of_0_reads_nothing_and_sends_nothing() {
        let mut script = Script::default();
        play(&mut script, "1", 0);
        assert_eq!(script.events, []);
    }

    /// A failure of 2 reads says one line at its start and one line at its end.
    /// The band has the failure mark in between, and its columns stay.
    #[test]
    fn a_failed_read_marks_the_band_and_the_run_continues() {
        let failed = || Err("cannot read /proc/stat: no such file".to_owned());
        let mut script = Script {
            reads: VecDeque::from([
                Ok(reading(0)),
                Ok(reading(1)),
                failed(),
                failed(),
                Ok(reading(2)),
                Ok(reading(3)),
            ]),
            ..Script::default()
        };
        play(&mut script, "1", 6);
        let expected = [
            sent(0, false),
            sent(1, false),
            sent(1, true),
            sent(1, true),
            sent(2, false),
            sent(3, false),
        ];
        assert_eq!(script.sends(), expected);
        assert_eq!(
            script.said(),
            [
                "cannot read /proc/stat: no such file. The frame of the charts is red until a \
                 read works. glance reads again after each interval. If the failure stays, make \
                 sure that this host lets glance read that value, for example that a container \
                 does not hide /proc.",
                "the read of the kernel works again.",
            ]
        );
    }

    /// The failure starts at a repeat of a frame and ends at a repeat, so a
    /// repeat says its lines as a new frame does.
    #[test]
    fn a_failed_send_says_one_line_at_its_start_and_one_at_its_end() {
        let mut script = Script {
            reads: (0..2).map(|step| Ok(reading(step))).collect(),
            refusals: VecDeque::from([false, true, true, false]),
            ..Script::default()
        };
        play(&mut script, "15", 2);
        let mut expected = vec![sent(0, false), Event::Refused, Event::Refused];
        expected.extend(std::iter::repeat_n(sent(0, false), 12));
        expected.push(sent(1, false));
        assert_eq!(script.sends(), expected);
        assert_eq!(script.events.last(), Some(&sent(1, false)));
        assert_eq!(
            script.said(),
            [
                "cannot send to the matrix at 192.0.2.10:4048: the network is down. glance sends \
                 again at least one time each second. If the failure stays, make sure that this \
                 host can reach 192.0.2.10, for example with ping.",
                "the send to the matrix at 192.0.2.10:4048 works again.",
            ]
        );
    }

    #[test]
    fn a_second_failure_says_its_line_again() {
        let failure = || std::iter::once(true).chain(std::iter::repeat_n(false, 11));
        let mut script = Script {
            reads: (0..24).map(|step| Ok(reading(step))).collect(),
            refusals: failure().chain(failure()).collect(),
            ..Script::default()
        };
        play(&mut script, "1", 24);
        assert_eq!(script.said().len(), 4, "{:?}", script.said());
    }

    /// A Mac with a matrix that has no power accepts the sends for 5 seconds,
    /// then refuses them for 20 seconds, again and again.
    #[test]
    fn a_matrix_with_no_power_says_one_line_on_a_mac() {
        let accepted = || std::iter::repeat_n(false, 5);
        let refused = || std::iter::repeat_n(true, 20);
        let mut script = Script {
            reads: (0..55).map(|step| Ok(reading(step))).collect(),
            refusals: accepted()
                .chain(refused())
                .chain(accepted())
                .chain(refused())
                .chain(accepted())
                .collect(),
            ..Script::default()
        };
        play(&mut script, "1", 55);
        let said = script.said();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(
            said[0].starts_with("cannot send to the matrix at 192.0.2.10:4048: "),
            "{said:?}"
        );
    }

    #[test]
    fn a_failure_of_the_sends_ends_after_10_seconds_of_sends_that_work() {
        let said_after = |count: u32| {
            let mut script = Script {
                reads: (0..count).map(|step| Ok(reading(step))).collect(),
                refusals: VecDeque::from([true]),
                ..Script::default()
            };
            play(&mut script, "1", count.into());
            script
                .said()
                .into_iter()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        };
        // The first send that works is at 1 s, so the proof is 9 s and then 10 s.
        let before = said_after(11);
        assert_eq!(before.len(), 1, "{before:?}");
        let after = said_after(12);
        assert_eq!(after.len(), 2, "{after:?}");
        assert_eq!(
            after[1],
            "the send to the matrix at 192.0.2.10:4048 works again."
        );
    }
}
