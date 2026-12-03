//! The pure decisions of the daemon: which requests exist, how much load they
//! ask for, and when each one ends.
//!
//! This module starts no process, opens no socket, and reads no clock. The
//! caller gives the time in a [`Clock`] and gives a [`Probe`] that reads the
//! start time of a process. Thus each rule has a test that needs no real
//! process and no real wait.

use std::fmt;
use std::io;
use std::num::NonZeroUsize;
use std::time::{Duration, Instant, SystemTime};

use crate::ids::{Cores, Pid, RequestName, StartTime, Uid, DEFAULT_TIMEOUT};

/// Reads the start time of a process. It gives `Ok(None)` when the process
/// does not run.
pub type Probe<'a> = dyn FnMut(Pid) -> io::Result<Option<StartTime>> + 'a;

/// The cap of busy threads for each logical core of the machine.
pub const CAP_FACTOR: u32 = 8;

/// Gives the most busy threads that one request can ask for: [`CAP_FACTOR`]
/// times the count of logical cores. The value stops at `u32::MAX`.
#[must_use]
pub fn cap_for(logical: NonZeroUsize) -> u32 {
    u32::try_from(logical.get())
        .unwrap_or(u32::MAX)
        .saturating_mul(CAP_FACTOR)
}

/// The time at the moment of a call: one monotonic reading for the deadlines
/// and one wall reading for the display.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// The monotonic time. Deadlines use it.
    pub now: Instant,
    /// The wall time. The start of a request uses it.
    pub wall: SystemTime,
}

/// A process that a request watches. The request ends when the process ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Watch {
    /// The watched process.
    pub pid: Pid,
    /// Its start time. A new process with the same PID has a different one.
    pub started: StartTime,
}

/// One request for load, as the registry stores it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    /// The user who made the request.
    pub uid: Uid,
    /// The name of the request. The pair of user and name is the key.
    pub name: RequestName,
    /// The count of busy threads that the request asks for.
    pub cores: Cores,
    /// The process that the request watches, if any.
    pub watch: Option<Watch>,
    /// The length of the timeout. An update starts it again.
    pub timeout: Duration,
    /// The wall time of the first call. An update does not change it.
    pub started_at: SystemTime,
    /// The moment when the request ends.
    pub deadline: Instant,
}

/// A call to [`Registry::set`]. A field that is `None` stays as it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetRequest {
    /// The name of the request.
    pub name: RequestName,
    /// The new count of busy threads.
    pub cores: Option<Cores>,
    /// The new process to watch.
    pub pid: Option<Pid>,
    /// The new length of the timeout.
    pub timeout: Option<Duration>,
}

/// The reason that [`Registry::set`] changed nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SetError {
    /// A new request must give a count of busy threads.
    NeedsCores {
        /// The name of the new request.
        name: RequestName,
    },
    /// The count is above the cap of the machine.
    AboveCap {
        /// The count that the call gave.
        cores: u32,
        /// The cap.
        cap: u32,
    },
    /// The process to watch does not run.
    NotRunning {
        /// The PID that the call gave.
        pid: Pid,
    },
    /// The read of the start time of the process failed.
    Probe {
        /// The PID that the call gave.
        pid: Pid,
        /// The text of the error.
        message: String,
    },
    /// The deadline is too far away to store.
    TooLong,
}

impl fmt::Display for SetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NeedsCores { name } => {
                write!(f, "the request {name} is new, so it must give -c")
            }
            Self::AboveCap { cores, cap } => {
                write!(f, "-c {cores} is above the cap of {cap} busy threads")
            }
            Self::NotRunning { pid } => write!(f, "process {pid} does not run"),
            Self::Probe { pid, message } => {
                write!(f, "cannot read the start time of process {pid}: {message}")
            }
            Self::TooLong => f.write_str("the timeout is too long"),
        }
    }
}

impl std::error::Error for SetError {}

/// The result of a [`Registry::set`] that worked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetOutcome {
    /// The count of busy threads of the request now.
    pub cores: Cores,
    /// The max of all requests after the call.
    pub max: u32,
    /// True when the call made a new request. False for an update.
    pub created: bool,
}

/// Reads the start time of `pid` and makes a watch from it.
fn watch_of(pid: Pid, probe: &mut Probe<'_>) -> Result<Watch, SetError> {
    match probe(pid) {
        Ok(Some(started)) => Ok(Watch { pid, started }),
        Ok(None) => Err(SetError::NotRunning { pid }),
        Err(error) => Err(SetError::Probe {
            pid,
            message: error.to_string(),
        }),
    }
}

/// All requests of the machine, in the order of their first call.
#[derive(Clone, Debug, Default)]
pub struct Registry {
    requests: Vec<Request>,
}

impl Registry {
    /// Makes a request, or updates the request with the same user and name.
    ///
    /// The call computes each new value first, and then stores them. Thus an
    /// error changes nothing.
    ///
    /// # Errors
    ///
    /// Gives a [`SetError`] when the call is not valid. See that type.
    pub fn set(
        &mut self,
        uid: Uid,
        request: SetRequest,
        clock: Clock,
        cap: u32,
        probe: &mut Probe<'_>,
    ) -> Result<SetOutcome, SetError> {
        if let Some(asked) = request.cores {
            if asked.get() > cap {
                return Err(SetError::AboveCap {
                    cores: asked.get(),
                    cap,
                });
            }
        }
        let existing = self
            .requests
            .iter()
            .position(|stored| stored.uid == uid && stored.name == request.name);
        let stored = existing.and_then(|index| self.requests.get(index));
        let cores = request
            .cores
            .or_else(|| stored.map(|stored| stored.cores))
            .ok_or_else(|| SetError::NeedsCores {
                name: request.name.clone(),
            })?;
        let watch = match request.pid {
            Some(pid) => Some(watch_of(pid, probe)?),
            None => stored.and_then(|stored| stored.watch),
        };
        let timeout = request
            .timeout
            .or_else(|| stored.map(|stored| stored.timeout))
            .unwrap_or(DEFAULT_TIMEOUT);
        let deadline = clock.now.checked_add(timeout).ok_or(SetError::TooLong)?;
        let started_at = stored.map_or(clock.wall, |stored| stored.started_at);
        let next = Request {
            uid,
            name: request.name,
            cores,
            watch,
            timeout,
            started_at,
            deadline,
        };
        match existing.and_then(|index| self.requests.get_mut(index)) {
            Some(slot) => *slot = next,
            None => self.requests.push(next),
        }
        Ok(SetOutcome {
            cores,
            max: self.max(),
            created: existing.is_none(),
        })
    }

    /// Removes the request of this user with this name. It gives `true` when
    /// the request existed.
    pub fn stop(&mut self, uid: Uid, name: &RequestName) -> bool {
        let before = self.requests.len();
        self.requests
            .retain(|request| !(request.uid == uid && request.name == *name));
        self.requests.len() != before
    }

    /// Removes the requests of all users. It gives the count removed.
    pub fn stop_all(&mut self) -> usize {
        let count = self.requests.len();
        self.requests.clear();
        count
    }

    /// Removes each request that ended: its deadline came, or its watched
    /// process does not run any more. It gives the count removed.
    pub fn expire(&mut self, now: Instant, probe: &mut Probe<'_>) -> usize {
        let before = self.requests.len();
        self.requests.retain(|request| {
            now < request.deadline
                && request.watch.is_none_or(|watch| {
                    matches!(probe(watch.pid), Ok(Some(started)) if started == watch.started)
                })
        });
        before - self.requests.len()
    }

    /// Gives the max of the counts of all requests, or 0 when there is none.
    #[must_use]
    pub fn max(&self) -> u32 {
        self.requests
            .iter()
            .map(|request| request.cores.get())
            .max()
            .unwrap_or(0)
    }

    /// Tells if the registry holds no request.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }

    /// Gives all requests, in the order of their first call.
    #[must_use]
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::io;
    use std::num::NonZeroUsize;
    use std::time::{Duration, Instant, SystemTime};

    use super::{cap_for, Clock, Probe, Registry, SetError, SetOutcome, SetRequest};
    use crate::ids::{Cores, Pid, RequestName, StartTime, Uid, DEFAULT_TIMEOUT};

    const CAP: u32 = 112;
    const ALICE: Uid = Uid::new(501);
    const BOB: Uid = Uid::new(502);

    /// One reading of the real clock. Each test adds offsets to it.
    fn base() -> Instant {
        use std::sync::OnceLock;
        static BASE: OnceLock<Instant> = OnceLock::new();
        *BASE.get_or_init(Instant::now)
    }

    /// A clock `seconds` after the base. The wall time follows the same offset.
    fn clock(seconds: u64) -> Clock {
        Clock {
            now: base() + Duration::from_secs(seconds),
            wall: SystemTime::UNIX_EPOCH + Duration::from_secs(1_000 + seconds),
        }
    }

    fn name(text: &str) -> RequestName {
        text.parse().unwrap()
    }

    fn pid(raw: i32) -> Pid {
        Pid::new(raw).unwrap()
    }

    fn cores(raw: u32) -> Cores {
        Cores::new(raw).unwrap()
    }

    /// A probe over a table of running processes. A missing PID does not run.
    fn table(entries: &[(i32, u64)]) -> HashMap<Pid, StartTime> {
        entries
            .iter()
            .map(|&(raw, started)| (pid(raw), StartTime::from_raw(started)))
            .collect()
    }

    fn probe_of(
        table: &HashMap<Pid, StartTime>,
    ) -> impl FnMut(Pid) -> io::Result<Option<StartTime>> + '_ {
        move |pid| Ok(table.get(&pid).copied())
    }

    fn ask(name_text: &str, count: Option<u32>) -> SetRequest {
        SetRequest {
            name: name(name_text),
            cores: count.map(cores),
            pid: None,
            timeout: None,
        }
    }

    /// Sets a request of `uid` with no watch, at the base clock.
    fn set_plain(registry: &mut Registry, uid: Uid, name_text: &str, count: u32) -> SetOutcome {
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let probe: &mut Probe<'_> = &mut probe;
        registry
            .set(uid, ask(name_text, Some(count)), clock(0), CAP, probe)
            .unwrap()
    }

    #[test]
    fn the_cap_is_eight_busy_threads_for_each_logical_core() {
        assert_eq!(cap_for(NonZeroUsize::MIN), 8);
        assert_eq!(cap_for(NonZeroUsize::new(14).unwrap()), 112);
    }

    #[test]
    fn a_huge_count_of_cores_stops_the_cap_at_the_largest_value() {
        assert_eq!(cap_for(NonZeroUsize::MAX), u32::MAX);
    }

    #[test]
    fn a_new_request_gets_the_default_timeout_and_the_time_of_its_first_call() {
        let mut registry = Registry::default();
        let outcome = set_plain(&mut registry, ALICE, "bench", 2);
        assert_eq!(
            outcome,
            SetOutcome {
                cores: cores(2),
                max: 2,
                created: true
            }
        );
        let request = registry.requests().first().unwrap();
        assert_eq!(request.uid, ALICE);
        assert_eq!(request.name, name("bench"));
        assert_eq!(request.cores, cores(2));
        assert_eq!(request.watch, None);
        assert_eq!(request.timeout, DEFAULT_TIMEOUT);
        assert_eq!(request.started_at, clock(0).wall);
        assert_eq!(request.deadline, clock(0).now + DEFAULT_TIMEOUT);
    }

    #[test]
    fn a_new_request_uses_the_timeout_that_the_call_gives() {
        let mut registry = Registry::default();
        let mut call = ask("bench", Some(1));
        call.timeout = Some(Duration::from_secs(30));
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        registry
            .set(ALICE, call, clock(5), CAP, &mut probe)
            .unwrap();
        let request = registry.requests().first().unwrap();
        assert_eq!(request.timeout, Duration::from_secs(30));
        assert_eq!(request.deadline, clock(35).now);
    }

    #[test]
    fn a_new_request_with_a_running_pid_watches_it_with_its_start_time() {
        let mut registry = Registry::default();
        let mut call = ask("bench", Some(1));
        call.pid = Some(pid(1234));
        let running = table(&[(1234, 777)]);
        let mut probe = probe_of(&running);
        registry
            .set(ALICE, call, clock(0), CAP, &mut probe)
            .unwrap();
        let watch = registry.requests().first().unwrap().watch.unwrap();
        assert_eq!(watch.pid, pid(1234));
        assert_eq!(watch.started, StartTime::from_raw(777));
    }

    #[test]
    fn the_max_is_the_largest_request_and_not_the_sum() {
        let mut registry = Registry::default();
        assert_eq!(registry.max(), 0);
        assert!(registry.is_empty());
        set_plain(&mut registry, ALICE, "one", 2);
        let second = set_plain(&mut registry, ALICE, "two", 1);
        assert_eq!(second.max, 2);
        assert_eq!(registry.max(), 2);
        assert!(!registry.is_empty());
        assert_eq!(registry.requests().len(), 2);
    }

    #[test]
    fn a_new_name_with_no_cores_gives_needs_cores_and_changes_nothing() {
        let mut registry = Registry::default();
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let error = registry
            .set(ALICE, ask("bench", None), clock(0), CAP, &mut probe)
            .unwrap_err();
        assert_eq!(
            error,
            SetError::NeedsCores {
                name: name("bench")
            }
        );
        assert!(registry.is_empty());
    }

    #[test]
    fn cores_above_the_cap_give_above_cap_and_change_nothing() {
        let mut registry = Registry::default();
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let error = registry
            .set(ALICE, ask("bench", Some(113)), clock(0), CAP, &mut probe)
            .unwrap_err();
        assert_eq!(
            error,
            SetError::AboveCap {
                cores: 113,
                cap: CAP
            }
        );
        assert!(registry.is_empty());
        let outcome = set_plain(&mut registry, ALICE, "edge", CAP);
        assert_eq!(outcome.max, CAP);
    }

    #[test]
    fn a_pid_that_does_not_run_gives_not_running_and_changes_nothing() {
        let mut registry = Registry::default();
        let mut call = ask("bench", Some(1));
        call.pid = Some(pid(4321));
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let error = registry
            .set(ALICE, call, clock(0), CAP, &mut probe)
            .unwrap_err();
        assert_eq!(error, SetError::NotRunning { pid: pid(4321) });
        assert!(registry.is_empty());
    }

    #[test]
    fn a_probe_error_gives_probe_and_changes_nothing() {
        let mut registry = Registry::default();
        let mut call = ask("bench", Some(1));
        call.pid = Some(pid(4321));
        let mut probe =
            |_: Pid| -> io::Result<Option<StartTime>> { Err(io::Error::other("no access")) };
        let error = registry
            .set(ALICE, call, clock(0), CAP, &mut probe)
            .unwrap_err();
        assert_eq!(
            error,
            SetError::Probe {
                pid: pid(4321),
                message: "no access".to_owned()
            }
        );
        assert!(registry.is_empty());
    }

    #[test]
    fn a_timeout_that_overflows_the_clock_gives_too_long_and_changes_nothing() {
        let mut registry = Registry::default();
        let mut call = ask("bench", Some(1));
        call.timeout = Some(Duration::MAX);
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let error = registry
            .set(ALICE, call, clock(0), CAP, &mut probe)
            .unwrap_err();
        assert_eq!(error, SetError::TooLong);
        assert!(registry.is_empty());
    }

    #[test]
    fn a_stop_removes_the_request_and_the_max_falls() {
        let mut registry = Registry::default();
        set_plain(&mut registry, ALICE, "big", 2);
        set_plain(&mut registry, ALICE, "small", 1);
        assert!(registry.stop(ALICE, &name("big")));
        assert_eq!(registry.max(), 1);
        assert!(!registry.stop(ALICE, &name("big")));
        assert!(registry.stop(ALICE, &name("small")));
        assert_eq!(registry.max(), 0);
        assert!(registry.is_empty());
    }

    #[test]
    fn two_users_can_each_have_a_request_with_the_same_name() {
        let mut registry = Registry::default();
        let first = set_plain(&mut registry, ALICE, "bench", 2);
        let second = set_plain(&mut registry, BOB, "bench", 3);
        assert!(first.created);
        assert!(second.created);
        assert_eq!(registry.requests().len(), 2);
    }

    #[test]
    fn a_stop_by_one_user_removes_only_the_request_of_that_user() {
        let mut registry = Registry::default();
        set_plain(&mut registry, ALICE, "bench", 2);
        set_plain(&mut registry, BOB, "bench", 3);
        assert!(registry.stop(BOB, &name("bench")));
        let left = registry.requests();
        assert_eq!(left.len(), 1);
        assert_eq!(left.first().unwrap().uid, ALICE);
    }

    #[test]
    fn a_stop_of_a_name_that_only_another_user_has_removes_nothing() {
        let mut registry = Registry::default();
        set_plain(&mut registry, ALICE, "mine", 2);
        assert!(!registry.stop(BOB, &name("mine")));
        assert_eq!(registry.requests().len(), 1);
    }

    #[test]
    fn stop_all_removes_the_requests_of_all_users_and_counts_them() {
        let mut registry = Registry::default();
        set_plain(&mut registry, ALICE, "bench", 2);
        set_plain(&mut registry, BOB, "bench", 3);
        set_plain(&mut registry, BOB, "other", 1);
        assert_eq!(registry.stop_all(), 3);
        assert!(registry.is_empty());
        assert_eq!(registry.stop_all(), 0);
    }

    /// Makes a request that watches pid 100 and has a timeout of 60 seconds.
    fn registry_with_watched_request() -> Registry {
        let mut registry = Registry::default();
        let mut call = ask("bench", Some(2));
        call.pid = Some(pid(100));
        call.timeout = Some(Duration::from_secs(60));
        let running = table(&[(100, 11)]);
        let mut probe = probe_of(&running);
        registry
            .set(ALICE, call, clock(0), CAP, &mut probe)
            .unwrap();
        registry
    }

    #[test]
    fn an_update_with_only_cores_changes_only_the_cores_and_restarts_the_deadline() {
        let mut registry = registry_with_watched_request();
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let outcome = registry
            .set(ALICE, ask("bench", Some(5)), clock(40), CAP, &mut probe)
            .unwrap();
        assert!(!outcome.created);
        assert_eq!(outcome.cores, cores(5));
        assert_eq!(outcome.max, 5);
        assert_eq!(registry.requests().len(), 1);
        let request = registry.requests().first().unwrap();
        assert_eq!(request.cores, cores(5));
        assert_eq!(request.watch.unwrap().pid, pid(100));
        assert_eq!(request.timeout, Duration::from_secs(60));
        assert_eq!(request.deadline, clock(100).now);
        assert_eq!(request.started_at, clock(0).wall);
    }

    #[test]
    fn an_update_with_only_a_pid_moves_the_watch_and_keeps_cores_and_timeout() {
        let mut registry = registry_with_watched_request();
        let call = SetRequest {
            name: name("bench"),
            cores: None,
            pid: Some(pid(200)),
            timeout: None,
        };
        let running = table(&[(200, 22)]);
        let mut probe = probe_of(&running);
        let outcome = registry
            .set(ALICE, call, clock(10), CAP, &mut probe)
            .unwrap();
        assert_eq!(outcome.cores, cores(2));
        let request = registry.requests().first().unwrap();
        let watch = request.watch.unwrap();
        assert_eq!(watch.pid, pid(200));
        assert_eq!(watch.started, StartTime::from_raw(22));
        assert_eq!(request.cores, cores(2));
        assert_eq!(request.timeout, Duration::from_secs(60));
        assert_eq!(request.deadline, clock(70).now);
    }

    #[test]
    fn an_update_with_a_timeout_uses_the_new_length_from_now() {
        let mut registry = registry_with_watched_request();
        let call = SetRequest {
            name: name("bench"),
            cores: None,
            pid: None,
            timeout: Some(Duration::from_secs(10)),
        };
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        registry
            .set(ALICE, call, clock(30), CAP, &mut probe)
            .unwrap();
        let request = registry.requests().first().unwrap();
        assert_eq!(request.timeout, Duration::from_secs(10));
        assert_eq!(request.deadline, clock(40).now);
        assert_eq!(request.watch.unwrap().pid, pid(100));
    }

    #[test]
    fn an_update_that_gives_an_error_changes_nothing() {
        let none = HashMap::new();
        let cases = [
            // Above the cap.
            SetRequest {
                cores: Some(cores(113)),
                ..ask("bench", None)
            },
            // A pid that does not run.
            SetRequest {
                pid: Some(pid(999)),
                cores: Some(cores(7)),
                ..ask("bench", None)
            },
            // A timeout that overflows the clock.
            SetRequest {
                timeout: Some(Duration::MAX),
                cores: Some(cores(7)),
                ..ask("bench", None)
            },
        ];
        for call in cases {
            let mut registry = registry_with_watched_request();
            let before = registry.requests().to_vec();
            let mut probe = probe_of(&none);
            assert!(registry
                .set(ALICE, call, clock(30), CAP, &mut probe)
                .is_err());
            assert_eq!(registry.requests(), before.as_slice());
        }
    }

    #[test]
    fn an_update_by_another_user_makes_a_new_request() {
        let mut registry = registry_with_watched_request();
        let none = HashMap::new();
        let mut probe = probe_of(&none);
        let outcome = registry
            .set(BOB, ask("bench", Some(1)), clock(0), CAP, &mut probe)
            .unwrap();
        assert!(outcome.created);
        assert_eq!(registry.requests().len(), 2);
    }

    /// Runs `expire` at `seconds` after the base, with these running processes.
    fn expire_with(registry: &mut Registry, seconds: u64, running: &[(i32, u64)]) -> usize {
        let running = table(running);
        let mut probe = probe_of(&running);
        registry.expire(clock(seconds).now, &mut probe)
    }

    #[test]
    fn expire_removes_a_request_whose_deadline_is_now_or_past() {
        let mut registry = Registry::default();
        set_plain(&mut registry, ALICE, "bench", 1);
        let end = DEFAULT_TIMEOUT.as_secs();
        assert_eq!(expire_with(&mut registry, end - 1, &[]), 0);
        assert_eq!(registry.requests().len(), 1);
        assert_eq!(expire_with(&mut registry, end, &[]), 1);
        assert!(registry.is_empty());

        set_plain(&mut registry, ALICE, "late", 1);
        assert_eq!(expire_with(&mut registry, end + 50, &[]), 1);
    }

    #[test]
    fn expire_keeps_a_request_with_no_watch_and_a_deadline_in_the_future() {
        let mut registry = Registry::default();
        set_plain(&mut registry, ALICE, "bench", 1);
        assert_eq!(expire_with(&mut registry, 1, &[(5, 5)]), 0);
        assert_eq!(registry.requests().len(), 1);
    }

    #[test]
    fn expire_keeps_a_request_whose_watched_process_still_runs() {
        let mut registry = registry_with_watched_request();
        assert_eq!(expire_with(&mut registry, 1, &[(100, 11)]), 0);
        assert_eq!(registry.requests().len(), 1);
    }

    #[test]
    fn expire_removes_a_request_whose_watched_process_has_gone() {
        let mut registry = registry_with_watched_request();
        assert_eq!(expire_with(&mut registry, 1, &[]), 1);
        assert!(registry.is_empty());
    }

    #[test]
    fn expire_removes_a_request_whose_pid_belongs_to_a_new_process() {
        let mut registry = registry_with_watched_request();
        assert_eq!(expire_with(&mut registry, 1, &[(100, 12)]), 1);
        assert!(registry.is_empty());
    }

    #[test]
    fn expire_removes_a_request_when_the_probe_gives_an_error() {
        let mut registry = registry_with_watched_request();
        let mut probe =
            |_: Pid| -> io::Result<Option<StartTime>> { Err(io::Error::other("no access")) };
        assert_eq!(registry.expire(clock(1).now, &mut probe), 1);
        assert!(registry.is_empty());
    }

    #[test]
    fn expire_counts_only_the_requests_that_it_removes() {
        let mut registry = registry_with_watched_request();
        set_plain(&mut registry, BOB, "stays", 1);
        assert_eq!(expire_with(&mut registry, 1, &[]), 1);
        let left = registry.requests();
        assert_eq!(left.len(), 1);
        assert_eq!(left.first().unwrap().uid, BOB);
    }

    #[test]
    fn each_set_error_has_a_short_message() {
        assert_eq!(
            SetError::NeedsCores {
                name: name("bench")
            }
            .to_string(),
            "the request bench is new, so it must give -c"
        );
        assert_eq!(
            SetError::AboveCap {
                cores: 200,
                cap: 112
            }
            .to_string(),
            "-c 200 is above the cap of 112 busy threads"
        );
        assert_eq!(
            SetError::NotRunning { pid: pid(1234) }.to_string(),
            "process 1234 does not run"
        );
        assert_eq!(
            SetError::Probe {
                pid: pid(1234),
                message: "no access".to_owned()
            }
            .to_string(),
            "cannot read the start time of process 1234: no access"
        );
        assert_eq!(SetError::TooLong.to_string(), "the timeout is too long");
    }
}
