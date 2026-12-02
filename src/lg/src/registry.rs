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

use crate::ids::{Cores, Pid, RequestName, StartTime, Uid};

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
        let _ = f;
        Ok(())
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

/// All requests of the machine, in the order of their first call.
#[derive(Debug, Default)]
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
        let _ = (uid, request, clock, cap, probe);
        Err(SetError::TooLong)
    }

    /// Removes the request of this user with this name. It gives `true` when
    /// the request existed.
    pub fn stop(&mut self, uid: Uid, name: &RequestName) -> bool {
        let _ = (uid, name);
        false
    }

    /// Removes the requests of all users. It gives the count removed.
    pub fn stop_all(&mut self) -> usize {
        0
    }

    /// Removes each request that ended: its deadline came, or its watched
    /// process does not run any more. It gives the count removed.
    pub fn expire(&mut self, now: Instant, probe: &mut Probe<'_>) -> usize {
        let _ = (now, probe);
        0
    }

    /// Gives the max of the counts of all requests, or 0 when there is none.
    #[must_use]
    pub fn max(&self) -> u32 {
        0
    }

    /// Tells if the registry holds no request.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        true
    }

    /// Gives all requests, in the order of their first call.
    #[must_use]
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroUsize;

    use super::cap_for;

    #[test]
    fn the_cap_is_eight_busy_threads_for_each_logical_core() {
        assert_eq!(cap_for(NonZeroUsize::MIN), 8);
        assert_eq!(cap_for(NonZeroUsize::new(14).unwrap()), 112);
    }

    #[test]
    fn a_huge_count_of_cores_stops_the_cap_at_the_largest_value() {
        assert_eq!(cap_for(NonZeroUsize::MAX), u32::MAX);
    }
}
