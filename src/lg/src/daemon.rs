//! The daemon of lg.
//!
//! [`Daemon`] holds the logic that needs no socket: it applies each message
//! to the registry, keeps the busy threads at the max of all requests, and
//! tells when the daemon must exit.
//!
//! The limit on the life of the daemon is a safety bound for the tests: a
//! daemon that a test leaves behind ends on its own. The first act of [`run`]
//! sets it, so it holds in every state of the daemon.

use std::num::NonZeroU32;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::exit_code;
use crate::ids::{Cores, Pid, RequestName, Timeout, Uid};
use crate::load::BusyThreads;
use crate::protocol::{ListReply, ListedRequest, Message, Reply};
use crate::registry::{Clock, Probe, Registry, SetRequest};

/// The time between two ticks of the daemon.
pub const TICK: Duration = Duration::from_millis(500);

/// The time that a new daemon waits for its first request before it exits.
pub const START_GRACE: Duration = Duration::from_secs(30);

/// The time that the daemon gives to read from or write to one client.
pub const CONNECTION_BOUND: Duration = Duration::from_secs(2);

/// The state of the daemon and its rules. It has no socket and no clock of
/// its own: each call gives the time.
pub struct Daemon {
    registry: Registry,
    load: BusyThreads,
    daemon_pid: Pid,
    cap: u32,
    had_request: bool,
    started: Instant,
}

impl Daemon {
    /// Makes a daemon with no request. `cap` is the most busy threads that
    /// one request can ask for. `started` is the time of the start.
    #[must_use]
    pub fn new(daemon_pid: Pid, cap: u32, started: Instant) -> Self {
        Self {
            registry: Registry::default(),
            load: BusyThreads::new(),
            daemon_pid,
            cap,
            had_request: false,
            started,
        }
    }

    /// Applies one message of the user `peer` and gives the reply. The reply
    /// holds the count of busy threads that run after the call.
    ///
    /// A value on the wire that is not valid gives [`Reply::Error`] and
    /// changes nothing.
    pub fn answer(
        &mut self,
        peer: Uid,
        message: Message,
        clock: Clock,
        probe: &mut Probe<'_>,
    ) -> Reply {
        match message {
            Message::Set {
                name,
                cores,
                pid,
                timeout_secs,
            } => match parse_set(name, cores, pid, timeout_secs) {
                Ok(request) => self.set(peer, request, clock, probe),
                Err(message) => Reply::Error { message },
            },
            Message::Stop { name } => match RequestName::try_from(name) {
                Ok(name) => {
                    let removed = self.registry.stop(peer, &name);
                    match self.resize() {
                        Ok(()) => Reply::Stop {
                            name: name.to_string(),
                            removed,
                            load: self.running(),
                        },
                        Err(message) => Reply::Error { message },
                    }
                }
                Err(error) => Reply::Error {
                    message: format!("the name is not valid: {error}"),
                },
            },
            Message::StopAll => {
                let removed = self.registry.stop_all();
                match self.resize() {
                    Ok(()) => Reply::StopAll { removed },
                    Err(message) => Reply::Error { message },
                }
            }
            Message::List => Reply::List(self.list(clock)),
        }
    }

    /// Makes or updates a request, and gives the reply.
    fn set(
        &mut self,
        peer: Uid,
        request: SetRequest,
        clock: Clock,
        probe: &mut Probe<'_>,
    ) -> Reply {
        match self
            .registry
            .set(peer, request.clone(), clock, self.cap, probe)
        {
            Ok(outcome) => {
                self.had_request = true;
                match self.resize() {
                    Ok(()) => Reply::Set {
                        name: request.name.to_string(),
                        cores: outcome.cores.get(),
                        load: self.running(),
                    },
                    Err(message) => Reply::Error { message },
                }
            }
            Err(error) => Reply::Error {
                message: error.to_string(),
            },
        }
    }

    /// Gives the list of all requests of all users.
    fn list(&self, clock: Clock) -> ListReply {
        let requests = self
            .registry
            .requests()
            .iter()
            .map(|request| {
                let left = request.deadline.saturating_duration_since(clock.now);
                ListedRequest {
                    uid: request.uid.get(),
                    name: request.name.to_string(),
                    cores: request.cores.get(),
                    pid: request.watch.map(|watch| watch.pid.get()),
                    started_at_unix_ms: unix_ms(request.started_at),
                    seconds_left: left.as_secs(),
                    expires_at_unix_ms: clock.wall.checked_add(left).map_or(i64::MAX, unix_ms),
                }
            })
            .collect();
        ListReply {
            load: self.running(),
            daemon_pid: self.daemon_pid.get(),
            requests,
        }
    }

    /// Changes the busy threads to the max of the registry. On an error it
    /// gives the text of the error. The registry keeps its requests, so the
    /// next tick tries again.
    fn resize(&mut self) -> Result<(), String> {
        self.load
            .resize(self.registry.max())
            .map_err(|error| format!("lg cannot start a busy thread: {error}"))
    }

    /// Keeps the busy threads at the max of all requests. A later slice makes
    /// this call end the requests that expired.
    pub fn tick(&mut self, _now: Instant, _probe: &mut Probe<'_>) {
        // An error here has no caller to tell. The next tick tries again.
        let _ = self.resize();
    }

    /// Tells if the daemon must exit now: no request runs, and either a
    /// request came before or the start grace is over.
    #[must_use]
    pub fn should_exit(&self, now: Instant) -> bool {
        self.registry.is_empty()
            && (self.had_request || now.saturating_duration_since(self.started) >= START_GRACE)
    }

    /// Gives the count of busy threads that run now.
    #[must_use]
    pub fn running(&self) -> u32 {
        self.load.running()
    }
}

/// Checks the values of a `set` message and turns them into a request.
fn parse_set(
    name: String,
    cores: Option<u32>,
    pid: Option<i32>,
    timeout_secs: Option<u64>,
) -> Result<SetRequest, String> {
    let name =
        RequestName::try_from(name).map_err(|error| format!("the name is not valid: {error}"))?;
    let cores = cores
        .map(|raw| Cores::new(raw).ok_or_else(|| "-c must be 1 or more".to_owned()))
        .transpose()?;
    let pid = pid
        .map(|raw| Pid::new(raw).ok_or_else(|| format!("the PID {raw} is not valid")))
        .transpose()?;
    let timeout = timeout_secs
        .map(|raw| {
            Timeout::new(raw)
                .map(Timeout::duration)
                .ok_or_else(|| "the timeout must be 1 second or more".to_owned())
        })
        .transpose()?;
    Ok(SetRequest {
        name,
        cores,
        pid,
        timeout,
    })
}

/// Gives a wall time as Unix milliseconds. A time that does not fit gives
/// the nearest end of the range.
fn unix_ms(time: SystemTime) -> i64 {
    match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(after) => i64::try_from(after.as_millis()).unwrap_or(i64::MAX),
        Err(before) => {
            i64::try_from(before.duration().as_millis()).map_or(i64::MIN, i64::saturating_neg)
        }
    }
}

/// The variable that gives a hard limit on the life of the daemon, in
/// seconds.
pub const LIFE_LIMIT_ENV: &str = "LG_LIFE_LIMIT";

/// Reads the value of [`LIFE_LIMIT_ENV`].
///
/// A value that is absent, empty, 0, or not a whole number gives `None`,
/// which means no limit.
#[must_use]
pub fn life_limit_from(value: Option<&str>) -> Option<NonZeroU32> {
    value?.trim().parse::<u32>().ok().and_then(NonZeroU32::new)
}

/// Asks the system to send `SIGALRM` to this process after `limit` seconds.
/// The default action of `SIGALRM` ends the process. With `None`, it does
/// nothing.
fn arm_life_limit(limit: Option<NonZeroU32>) {
    if let Some(seconds) = limit {
        // SAFETY: `alarm` takes a number and has no other precondition.
        unsafe {
            libc::alarm(seconds.get());
        }
    }
}

/// Runs the daemon in the directory `dir` and gives its exit code.
///
/// The first act is the life limit from [`LIFE_LIMIT_ENV`].
#[must_use]
pub fn run(_dir: &Path) -> u8 {
    arm_life_limit(life_limit_from(
        std::env::var(LIFE_LIMIT_ENV).ok().as_deref(),
    ));
    exit_code::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_life_limit_reads_a_whole_number_of_seconds() {
        assert_eq!(life_limit_from(Some("60")), NonZeroU32::new(60));
        assert_eq!(life_limit_from(Some(" 5 ")), NonZeroU32::new(5));
    }

    #[test]
    fn the_life_limit_is_none_for_a_value_that_gives_no_limit() {
        for value in [
            None,
            Some(""),
            Some("0"),
            Some("x"),
            Some("-3"),
            Some("1.5"),
        ] {
            assert_eq!(life_limit_from(value), None, "{value:?}");
        }
    }

    /// The alarm is one timer for the whole process, and the tests of one
    /// binary run on parallel threads. Thus one test holds every use of the
    /// timer, and no other test may call `alarm`.
    #[test]
    fn arming_a_limit_sets_the_alarm_and_arming_no_limit_sets_none() {
        arm_life_limit(NonZeroU32::new(1000));
        // SAFETY: `alarm` takes a number and has no other precondition. The
        // call cancels the alarm, so this test binary does not end.
        let left = unsafe { libc::alarm(0) };
        assert!(left > 0 && left <= 1000, "alarm had {left} seconds left");

        arm_life_limit(None);
        // SAFETY: `alarm` takes a number and has no other precondition.
        let left = unsafe { libc::alarm(0) };
        assert_eq!(left, 0, "no limit armed an alarm");
    }

    use std::io;

    use crate::ids::StartTime;

    const CAP: u32 = 8;
    const ALICE: Uid = Uid::new(501);
    const BOB: Uid = Uid::new(502);

    fn pid(raw: i32) -> Pid {
        Pid::new(raw).unwrap()
    }

    fn daemon(started: Instant) -> Daemon {
        Daemon::new(pid(99), CAP, started)
    }

    /// A clock `seconds` after `base`. The wall time is 1000 s after the
    /// Unix epoch, plus the same offset.
    fn clock(base: Instant, seconds: u64) -> Clock {
        Clock {
            now: base + Duration::from_secs(seconds),
            wall: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 + seconds),
        }
    }

    /// Every process runs, with the start time 7.
    fn probe(_: Pid) -> io::Result<Option<StartTime>> {
        Ok(Some(StartTime::from_raw(7)))
    }

    fn ask(daemon: &mut Daemon, peer: Uid, message: Message, clock: Clock) -> Reply {
        let mut probe = probe;
        let probe: &mut Probe<'_> = &mut probe;
        daemon.answer(peer, message, clock, probe)
    }

    fn set(name: &str, cores: Option<u32>) -> Message {
        Message::Set {
            name: name.to_owned(),
            cores,
            pid: None,
            timeout_secs: None,
        }
    }

    fn stop(name: &str) -> Message {
        Message::Stop {
            name: name.to_owned(),
        }
    }

    fn list(daemon: &mut Daemon, peer: Uid, clock: Clock) -> Vec<ListedRequest> {
        match ask(daemon, peer, Message::List, clock) {
            Reply::List(reply) => reply.requests,
            other => panic!("not a list: {other:?}"),
        }
    }

    fn is_error(reply: &Reply) -> bool {
        matches!(reply, Reply::Error { .. })
    }

    #[test]
    fn the_load_is_the_max_of_the_users_and_not_their_sum() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        let first = ask(&mut daemon, ALICE, set("bench", Some(2)), clock(base, 0));
        assert_eq!(
            first,
            Reply::Set {
                name: "bench".to_owned(),
                cores: 2,
                load: 2
            }
        );
        let second = ask(&mut daemon, BOB, set("bench", Some(1)), clock(base, 0));
        assert_eq!(
            second,
            Reply::Set {
                name: "bench".to_owned(),
                cores: 1,
                load: 2
            }
        );
        assert_eq!(daemon.running(), 2);
    }

    #[test]
    fn a_list_shows_the_requests_of_all_users_in_order() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, set("bench", Some(2)), clock(base, 0));
        ask(&mut daemon, BOB, set("bench", Some(1)), clock(base, 0));
        let asked_by_bob = list(&mut daemon, BOB, clock(base, 0));
        let owners: Vec<(u32, &str, u32)> = asked_by_bob
            .iter()
            .map(|r| (r.uid, r.name.as_str(), r.cores))
            .collect();
        assert_eq!(owners, [(501, "bench", 2), (502, "bench", 1)]);
        match ask(&mut daemon, ALICE, Message::List, clock(base, 0)) {
            Reply::List(reply) => {
                assert_eq!(reply.load, 2);
                assert_eq!(reply.daemon_pid, 99);
                assert_eq!(reply.requests, asked_by_bob);
            }
            other => panic!("not a list: {other:?}"),
        }
    }

    #[test]
    fn a_listed_request_has_its_times_and_its_watched_process() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        let message = Message::Set {
            name: "bench".to_owned(),
            cores: Some(2),
            pid: Some(4321),
            timeout_secs: Some(30),
        };
        ask(&mut daemon, ALICE, message, clock(base, 0));
        let rows = list(&mut daemon, ALICE, clock(base, 10));
        assert_eq!(
            rows,
            [ListedRequest {
                uid: 501,
                name: "bench".to_owned(),
                cores: 2,
                pid: Some(4321),
                started_at_unix_ms: 1_000_000,
                expires_at_unix_ms: 1_030_000,
                seconds_left: 20,
            }]
        );
    }

    #[test]
    fn a_stop_removes_only_the_request_of_the_caller() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, set("bench", Some(2)), clock(base, 0));
        ask(&mut daemon, BOB, set("bench", Some(1)), clock(base, 0));
        let reply = ask(&mut daemon, BOB, stop("bench"), clock(base, 0));
        assert_eq!(
            reply,
            Reply::Stop {
                name: "bench".to_owned(),
                removed: true,
                load: 2
            }
        );
        let rows = list(&mut daemon, ALICE, clock(base, 0));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows.first().map(|r| r.uid), Some(501));

        let again = ask(&mut daemon, BOB, stop("bench"), clock(base, 0));
        assert_eq!(
            again,
            Reply::Stop {
                name: "bench".to_owned(),
                removed: false,
                load: 2
            }
        );
        let last = ask(&mut daemon, ALICE, stop("bench"), clock(base, 0));
        assert_eq!(
            last,
            Reply::Stop {
                name: "bench".to_owned(),
                removed: true,
                load: 0
            }
        );
    }

    #[test]
    fn a_user_cannot_update_the_request_of_another_user() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, set("solo", Some(2)), clock(base, 0));
        let reply = ask(&mut daemon, BOB, set("solo", None), clock(base, 0));
        assert!(is_error(&reply), "{reply:?}");
        let rows = list(&mut daemon, BOB, clock(base, 0));
        assert_eq!(rows.len(), 1);
        assert_eq!(rows.first().map(|r| r.cores), Some(2));
        assert_eq!(daemon.running(), 2);
    }

    #[test]
    fn a_stop_all_removes_the_requests_of_all_users_and_the_daemon_can_exit() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, set("bench", Some(2)), clock(base, 0));
        ask(&mut daemon, BOB, set("bench", Some(1)), clock(base, 0));
        assert!(!daemon.should_exit(base));
        let reply = ask(&mut daemon, BOB, Message::StopAll, clock(base, 0));
        assert_eq!(reply, Reply::StopAll { removed: 2 });
        assert_eq!(daemon.running(), 0);
        assert!(daemon.should_exit(base));
    }

    #[test]
    fn a_new_daemon_waits_for_a_request_until_the_grace_is_over() {
        let base = Instant::now();
        let daemon = daemon(base);
        assert!(!daemon.should_exit(base));
        assert!(!daemon.should_exit(base + START_GRACE - Duration::from_millis(1)));
        assert!(daemon.should_exit(base + START_GRACE));
    }

    #[test]
    fn a_daemon_that_had_a_request_exits_when_the_last_one_ends() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, set("bench", Some(1)), clock(base, 0));
        assert!(!daemon.should_exit(base + START_GRACE));
        ask(&mut daemon, ALICE, stop("bench"), clock(base, 0));
        assert!(daemon.should_exit(base));
    }

    #[test]
    fn a_value_that_is_not_valid_gives_an_error_and_changes_nothing() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        let bad = [
            set("bench", Some(0)),
            set("", Some(1)),
            set("has space", Some(1)),
            Message::Set {
                name: "bench".to_owned(),
                cores: Some(1),
                pid: Some(0),
                timeout_secs: None,
            },
            Message::Set {
                name: "bench".to_owned(),
                cores: Some(1),
                pid: Some(-5),
                timeout_secs: None,
            },
            Message::Set {
                name: "bench".to_owned(),
                cores: Some(1),
                pid: None,
                timeout_secs: Some(0),
            },
            stop(""),
        ];
        for message in bad {
            let reply = ask(&mut daemon, ALICE, message.clone(), clock(base, 0));
            assert!(is_error(&reply), "{message:?} gave {reply:?}");
        }
        assert_eq!(daemon.running(), 0);
        assert!(list(&mut daemon, ALICE, clock(base, 0)).is_empty());
        assert!(!daemon.should_exit(base));
    }

    #[test]
    fn an_error_of_the_registry_gives_an_error_reply_and_changes_nothing() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        for message in [set("bench", Some(CAP + 1)), set("bench", None)] {
            let reply = ask(&mut daemon, ALICE, message, clock(base, 0));
            match reply {
                Reply::Error { message } => assert!(!message.is_empty()),
                other => panic!("not an error: {other:?}"),
            }
        }
        assert_eq!(daemon.running(), 0);
        assert!(list(&mut daemon, ALICE, clock(base, 0)).is_empty());
    }

    #[test]
    fn a_tick_keeps_the_threads_at_the_max_of_the_registry() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        let request = SetRequest {
            name: "bench".parse().unwrap(),
            cores: Cores::new(1),
            pid: None,
            timeout: None,
        };
        let mut quiet = probe;
        let quiet: &mut Probe<'_> = &mut quiet;
        daemon
            .registry
            .set(ALICE, request, clock(base, 0), CAP, quiet)
            .unwrap();
        assert_eq!(daemon.running(), 0);
        let mut ticking = probe;
        let ticking: &mut Probe<'_> = &mut ticking;
        daemon.tick(base, ticking);
        assert_eq!(daemon.running(), 1);
    }
}
