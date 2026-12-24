//! The run of `glance --matrix`: where the frames go, when they go, and what the
//! run says when a host or a send fails.
//!
//! The run updates each host, draws a [`Frame`] with one band for each host, and
//! sends its [packets](crate::ddp::packets), one time for each interval. The
//! socket, the wait, and the standard error are behind the trait [`Outside`], and
//! the kernel is behind the trait [`Kernel`]. So a test drives the run with no
//! host, no network, and no wait.

use std::fmt;
use std::io;
use std::net::{Ipv6Addr, SocketAddr, ToSocketAddrs};
use std::num::NonZeroU16;
use std::str::FromStr;
use std::time::{Duration, Instant};

use crate::ddp;
use crate::interval::Interval;
use crate::live::{Kernel, LiveHost};
use crate::matrix::{Band, Bands, Frame};
use crate::text::Origin;
use crate::view::{Cause, Failure};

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

/// What the run needs from the host that it runs on, other than its kernel.
pub trait Outside {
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

/// Where one run sends its frames, how often, and for how long.
#[derive(Debug, Clone, Copy)]
pub struct Settings<'a> {
    /// The place of the matrix, for the messages.
    pub address: &'a Address,
    /// The time between two updates of the hosts.
    pub interval: Interval,
    /// The number of frames after which the run ends. `None` is no limit.
    pub count: Option<u64>,
}

/// Runs until `settings.count` frames went out. Each host has one band, in the
/// order of `hosts` from the top.
///
/// Each interval updates each host one time and gives one frame. The first
/// frame is at the start, and its charts are empty: one sample of this host needs
/// two reads, and the connection to a second host starts with the first update. A
/// frame that goes out again in a long interval counts one time.
///
/// A host whose view holds an error has the failure mark in its band, and the
/// other bands continue. A failed host and a failed send do not stop the run.
/// Each one says one line when the failure starts and one line when it ends. A
/// failure of a host also says one line for each other [`Cause`] that it gets
/// before it ends, because each cause has its own next step. A failure of the
/// sends ends when the sends work for 10 seconds in a row.
pub fn run<K: Kernel>(
    outside: &mut impl Outside,
    hosts: &mut Bands<LiveHost<K>>,
    settings: &Settings<'_>,
) {
    let mut failures = hosts.map(|_| Outage::ends_after(Duration::ZERO));
    let mut sends = Outage::ends_after(SEND_PROOF);
    // The time of the run: the time of its start and the sum of its waits.
    let mut now = Instant::now();
    let mut packets = Vec::new();
    let mut frames: u64 = 0;
    while settings.count.is_none_or(|count| frames < count) {
        if frames > 0 {
            let mut gaps = send_gaps(settings.interval.duration()).peekable();
            while let Some(gap) = gaps.next() {
                outside.wait(gap);
                now += gap;
                if gaps.peek().is_some() {
                    send(outside, &packets, settings.address, &mut sends, now);
                }
            }
        }

        for (host, failure) in hosts.iter_mut().zip(failures.iter_mut()) {
            host.update(now);
            let error = host.view().failure().map(|error| (error.cause, error));
            if let Some(change) = failure.observe(error, now) {
                outside.say(&host_line(&change, &host.origin()));
            }
        }

        let frame = Frame::draw(&hosts.map(|host| Band {
            name: host.origin().host,
            history: host.view().history(),
            load: host.view().load(),
            failed: host.view().error().is_some(),
        }));
        packets = ddp::packets(frame.rgb());
        send(outside, &packets, settings.address, &mut sends, now);
        frames = frames.saturating_add(1);
    }
}

/// The line that tells the start, a new cause, or the end of the failure of one
/// host.
///
/// The line names a second host by its destination, also with `--resolve`. The
/// destination is the text that the person typed, and it is the same in each
/// line.
fn host_line(change: &Change<&Failure>, origin: &Origin<'_>) -> String {
    let Origin { host, destination } = origin;
    match (change, destination) {
        (Change::Started(Failure { reason, .. }), None) => format!(
            "cannot read this host, {host}: {}. \
             The frame of its charts is red until a read works. \
             glance reads again after each interval. \
             If the failure stays, make sure that this host lets glance read that value, \
             for example that a container does not hide /proc.",
            in_a_sentence(reason)
        ),
        (Change::Ended, None) => format!("the read of this host, {host}, works again."),
        (Change::Started(Failure { cause, reason }), Some(destination)) => format!(
            "cannot read {destination}: {}. \
             The frame of its charts is red until a sample arrives. {}",
            in_a_sentence(reason),
            next_step(*cause, destination)
        ),
        (Change::Ended, Some(destination)) => {
            format!("the samples of {destination} arrive again.")
        }
    }
}

/// What a person can do about a failure of the second host `destination`.
///
/// The connection stops only for [`Cause::End`]. For the other causes, `ssh`
/// logged in and the connection continues.
fn next_step(cause: Cause, destination: &str) -> String {
    match cause {
        Cause::End => format!(
            "glance tries again by itself. \
             If the failure stays, make sure that ssh logs in to {destination} with a key and \
             asks for nothing, and that glance is on that host. \
             --remote-binary gives its path there."
        ),
        Cause::Read => format!(
            "ssh works, and glance on {destination} reads again after each interval. \
             If the failure stays, make sure that {destination} lets glance read that value."
        ),
        Cause::Line => format!(
            "ssh works, and glance reads each next line. \
             If the failure stays, install the same version of glance on this host and on \
             {destination}, and make sure that the shell of {destination} prints no text when \
             ssh runs a command."
        ),
    }
}

/// The text of `reason` for the middle of a line.
///
/// The reason of a second host is text that this host did not write. So each
/// control character becomes a space: a new line cannot make a second line, and
/// an escape sequence cannot reach the terminal. The full stop at its end goes
/// away, because the line has its own.
fn in_a_sentence(reason: &str) -> String {
    reason
        .trim_end_matches('.')
        .chars()
        .map(|character| {
            if character.is_control() {
                ' '
            } else {
                character
            }
        })
        .collect()
}

/// Sends the packets of one frame, and says when a failure of the sends starts
/// and when it ends. `now` is the time of the run.
fn send(
    outside: &mut impl Outside,
    packets: &[Vec<u8>],
    address: &Address,
    sends: &mut Outage<()>,
    now: Instant,
) {
    let error = outside.send(packets).err().map(|error| error.to_string());
    match sends.observe(error.as_deref().map(|reason| ((), reason)), now) {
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

/// What a person must know about a failure.
enum Change<R> {
    /// The failure started, or it has a new kind, for this reason.
    Started(R),
    /// The failure ended.
    Ended,
}

/// Watches one thing that the run does again and again, so that a failure which
/// stays says one line for each kind `K` and not one line each time.
#[derive(Debug)]
struct Outage<K> {
    /// How long the tries must work in a row before a failure is over.
    proof: Duration,
    /// The kinds that the failure told. With no kind, there is no failure.
    told: Vec<K>,
    /// The time of the run since which the tries work, during a failure.
    works_since: Option<Instant>,
}

impl<K: PartialEq> Outage<K> {
    /// A watch whose failure is over after the tries work for `proof` in a row.
    fn ends_after(proof: Duration) -> Outage<K> {
        Outage {
            proof,
            told: Vec::new(),
            works_since: None,
        }
    }

    /// Takes the result of one more try at the time `now` of the run: the kind
    /// and the reason of its failure, or `None` when it worked.
    ///
    /// Gives the reason when the failure did not tell this kind yet. A kind that
    /// comes back gives nothing, so a failure that changes its kind at each try
    /// is not a line at each try. Gives the end of the failure one time.
    fn observe<R>(&mut self, error: Option<(K, R)>, now: Instant) -> Option<Change<R>> {
        if let Some((kind, reason)) = error {
            self.works_since = None;
            if self.told.contains(&kind) {
                return None;
            }
            self.told.push(kind);
            return Some(Change::Started(reason));
        }
        if self.told.is_empty() {
            return None;
        }
        let since = *self.works_since.get_or_insert(now);
        if now.saturating_duration_since(since) < self.proof {
            return None;
        }
        self.told.clear();
        self.works_since = None;
        Some(Change::Ended)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connection::{HostNaming, Remote, RemoteBinary};
    use crate::cpu::Ticks;
    use crate::history::History;
    use crate::host::HostName;
    use crate::load::Load;
    use crate::matrix::COLUMNS;
    use crate::sample::{Reading, Sample};
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::num::NonZeroU32;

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

    /// A kernel whose reads obey a script.
    struct ScriptedKernel {
        name: HostName,
        /// The results of the reads.
        reads: RefCell<VecDeque<Result<Reading, String>>>,
    }

    impl Kernel for ScriptedKernel {
        type Error = String;

        fn read(&self) -> Result<Reading, String> {
            let next = self.reads.borrow_mut().pop_front();
            next.expect("the script has this read")
        }

        fn host_name(&self) -> &HostName {
            &self.name
        }
    }

    /// This host with the name `name`, whose reads give `reads`.
    fn local(
        name: &str,
        reads: impl IntoIterator<Item = Result<Reading, String>>,
    ) -> LiveHost<ScriptedKernel> {
        let kernel = ScriptedKernel {
            name: HostName::from_raw(name.as_bytes()),
            reads: RefCell::new(reads.into_iter().collect()),
        };
        LiveHost::local(kernel, COLUMNS.into())
    }

    /// A run of one host, whose reads and whose network obey a script.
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

    /// The load `average` of a host with 2 cores.
    fn load(average: f64) -> Load {
        Load::new(average, NonZeroU32::MIN.saturating_add(1)).unwrap()
    }

    /// The reading after `step` intervals, in which the user share is 50%. The load
    /// of each step is different.
    fn reading(step: u32) -> Reading {
        Reading {
            ticks: Ticks {
                user: 50 * step,
                idle: 50 * step,
                ..Ticks::default()
            },
            pressure_level: 1,
            free_percent: 40,
            load: load(f64::from(step)),
        }
    }

    /// The event of a frame that shows the hosts `bands`: the name, the number of
    /// samples, and the failure mark of each one. A host with the failure mark or
    /// with no sample shows no load, and each other host shows the load of its newest
    /// sample.
    fn sent_bands(bands: &[(&str, usize, bool)]) -> Event {
        let histories = bands.iter().map(|&(_, samples, _)| {
            let mut history = History::new(COLUMNS.into());
            for step in (1..).take(samples) {
                history.push(Sample::between(&reading(step - 1), &reading(step)));
            }
            history
        });
        let histories: Vec<_> = histories.collect();
        let bands = bands.iter().zip(&histories);
        let bands = bands.map(|(&(name, samples, failed), history)| Band {
            name,
            history,
            load: match (failed, samples) {
                (true, _) | (_, 0) => None,
                (false, samples) => Some(load(f64::from(u32::try_from(samples).unwrap()))),
            },
            failed,
        });
        let frame = Frame::draw(&Bands::new(bands.collect()).unwrap());
        Event::Sent(ddp::packets(frame.rgb()))
    }

    /// The event of a frame that shows `samples` samples of one host.
    fn sent(samples: usize, failed: bool) -> Event {
        sent_bands(&[(NAME, samples, failed)])
    }

    /// Runs `script` with `hosts` until `count` frames went out.
    fn play_hosts(
        script: &mut Script,
        hosts: Vec<LiveHost<ScriptedKernel>>,
        interval: &str,
        count: u64,
    ) {
        play_bands(script, &mut Bands::new(hosts).unwrap(), interval, count);
    }

    /// Runs `script` with the hosts of `bands` until `count` frames went out.
    fn play_bands(
        script: &mut Script,
        bands: &mut Bands<LiveHost<ScriptedKernel>>,
        interval: &str,
        count: u64,
    ) {
        let address = address(PLACE).unwrap();
        run(
            script,
            bands,
            &Settings {
                address: &address,
                interval: seconds(interval),
                count: Some(count),
            },
        );
    }

    /// Runs `script` with one host until `count` frames went out.
    fn play(script: &mut Script, interval: &str, count: u64) {
        let host = local(NAME, std::mem::take(&mut script.reads));
        play_hosts(script, vec![host], interval, count);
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
                "cannot read this host, m1-ts: cannot read /proc/stat: no such file. The frame of \
                 its charts is red until a read works. glance reads again after each interval. If \
                 the failure stays, make sure that this host lets glance read that value, for \
                 example that a container does not hide /proc.",
                "the read of this host, m1-ts, works again.",
            ]
        );
    }

    /// The reads of a host that never fails.
    fn good_reads(count: u32) -> impl Iterator<Item = Result<Reading, String>> {
        (0..count).map(|step| Ok(reading(step)))
    }

    #[test]
    fn each_host_has_its_own_band_in_the_order_of_the_hosts() {
        for names in [&["alpha", "beta"][..], &["gamma", "alpha", "beta"]] {
            let mut script = Script::default();
            let hosts = names.iter().map(|name| local(name, good_reads(2)));
            play_hosts(&mut script, hosts.collect(), "1", 2);
            let bands = |samples| names.iter().map(move |&name| (name, samples, false));
            let expected = [0, 1].map(|samples| sent_bands(&bands(samples).collect::<Vec<_>>()));
            assert_eq!(script.sends(), expected, "{names:?}");
            assert!(script.said().is_empty(), "{:?}", script.said());
        }
    }

    /// 71 readings whose 70 samples are different: each one has a different free
    /// percentage. A wide band shows the newest 62 samples, and a band whose charts
    /// are side by side shows the newest 30.
    #[test]
    fn the_last_frame_shows_as_many_samples_as_its_charts_have_columns() {
        let mut ticks = Ticks::default();
        let readings: Vec<Reading> = (0..71)
            .map(|step| {
                ticks.user += 20 + step % 7;
                ticks.system += 10 + step % 5;
                ticks.idle += 40;
                Reading {
                    ticks,
                    pressure_level: 1,
                    free_percent: i32::try_from(step).unwrap(),
                    load: load(0.5),
                }
            })
            .collect();
        let samples: Vec<Sample> = readings
            .windows(2)
            .map(|pair| Sample::between(&pair[0], &pair[1]))
            .collect();
        assert_eq!(samples.len(), 70);

        for (bands, shown) in [
            (Bands::wide(NAME), 62),
            (Bands::new(vec![NAME]).unwrap(), 30),
        ] {
            let mut hosts = bands.map(|name| {
                let kernel = ScriptedKernel {
                    name: HostName::from_raw(name.as_bytes()),
                    reads: RefCell::new(readings.iter().copied().map(Ok).collect()),
                };
                LiveHost::local(kernel, bands.columns())
            });
            let mut script = Script::default();
            play_bands(&mut script, &mut hosts, "1", 71);

            // The frame of the newest `count` samples.
            let newest = |count: usize| {
                let mut history = History::new(count.try_into().unwrap());
                for sample in &samples[samples.len() - count..] {
                    history.push(*sample);
                }
                let frame = Frame::draw(&bands.map(|name| Band {
                    name,
                    history: &history,
                    load: Some(load(0.5)),
                    failed: false,
                }));
                Event::Sent(ddp::packets(frame.rgb()))
            };
            let last = script.sends().pop().expect("a frame");
            assert!(last == newest(shown), "not the newest {shown} samples");
            assert!(last != newest(shown - 1), "the oldest column has no ink");
        }
    }

    /// The host in the middle fails 2 times. Its band has the failure mark and
    /// keeps its columns, and each other band gets each sample.
    #[test]
    fn a_failure_of_one_host_changes_only_its_band_and_its_lines_name_it() {
        let failed = || Err("cannot read x: y".to_owned());
        let mut script = Script::default();
        let hosts = vec![
            local("alpha", good_reads(5)),
            local(
                "beta",
                [
                    Ok(reading(0)),
                    Ok(reading(1)),
                    failed(),
                    failed(),
                    Ok(reading(2)),
                ],
            ),
            local("gamma", good_reads(5)),
        ];
        play_hosts(&mut script, hosts, "1", 5);
        let expected = [
            (0, 0, false),
            (1, 1, false),
            (2, 1, true),
            (3, 1, true),
            (4, 2, false),
        ]
        .map(|(others, samples, failed)| {
            sent_bands(&[
                ("alpha", others, false),
                ("beta", samples, failed),
                ("gamma", others, false),
            ])
        });
        assert_eq!(script.sends(), expected);
        let said = script.said();
        assert_eq!(said.len(), 2, "{said:?}");
        let start = "cannot read this host, beta: cannot read x: y. ";
        assert!(said[0].starts_with(start), "{said:?}");
        assert_eq!(said[1], "the read of this host, beta, works again.");
    }

    /// No program starts, thus each connection ends at once. The run says one line
    /// for the first end and no line for the next ones.
    #[test]
    fn a_second_host_that_fails_again_and_again_says_one_line() {
        let program = "/no-such-directory-of-glance/ssh";
        let remote = Remote {
            destination: "tim@m1".parse().unwrap(),
            remote_binary: RemoteBinary::default(),
            naming: HostNaming::Destination,
        };
        let hosts = vec![
            LiveHost::remote(program, remote, seconds("1"), COLUMNS.into()),
            local("alpha", good_reads(30)),
        ];
        let mut script = Script::default();
        play_hosts(&mut script, hosts, "1", 30);
        let expected: Vec<Event> = (0..30)
            .map(|samples| sent_bands(&[("tim@m1", 0, true), ("alpha", samples, false)]))
            .collect();
        assert!(script.sends() == expected, "the frames are not correct");
        let said = script.said();
        assert_eq!(said.len(), 1, "{said:?}");
        let start = format!("cannot read tim@m1: cannot start {program}: ");
        assert!(said[0].starts_with(&start), "{said:?}");
    }

    /// The failure of a connection that ended for `reason`.
    fn ended_for(reason: &str) -> Failure {
        Failure {
            cause: Cause::End,
            reason: reason.to_owned(),
        }
    }

    #[test]
    fn the_lines_of_a_second_host_name_its_destination() {
        for host in ["tim@m1", "reported-name"] {
            let origin = Origin {
                host,
                destination: Some("tim@m1"),
            };
            let refused = ended_for("Connection refused");
            let started = host_line(&Change::Started(&refused), &origin);
            assert_eq!(
                started,
                "cannot read tim@m1: Connection refused. The frame of its charts is red until a \
                 sample arrives. glance tries again by itself. If the failure stays, make sure \
                 that ssh logs in to tim@m1 with a key and asks for nothing, and that glance is \
                 on that host. --remote-binary gives its path there."
            );
            let ended = host_line(&Change::Ended, &origin);
            assert_eq!(ended, "the samples of tim@m1 arrive again.");
        }
    }

    /// The reason of a second host is text of that host. It stays on one line, it
    /// sends no command to the terminal, and it ends with no second full stop.
    #[test]
    fn the_reason_of_a_second_host_stays_on_one_line() {
        let origin = Origin {
            host: "m1",
            destination: Some("m1"),
        };
        for (reason, shown) in [
            (
                "Permission denied (publickey).",
                "Permission denied (publickey). The",
            ),
            ("one\ntwo\r\u{1b}[31mred", "one two  [31mred. The"),
            (
                "caf\u{e9} \u{65e5}\u{672c}",
                "caf\u{e9} \u{65e5}\u{672c}. The",
            ),
        ] {
            let line = host_line(&Change::Started(&ended_for(reason)), &origin);
            let start = format!("cannot read m1: {shown} frame");
            assert!(line.starts_with(&start), "{line:?}");
        }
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
