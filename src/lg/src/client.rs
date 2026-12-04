//! The client side of lg: find the daemon, start one when none runs, and
//! exchange one message.
//!
//! The client never takes the lock. The daemon takes it, and the client finds
//! the daemon through it: the holder of the lock is the daemon, and its user
//! owns the socket.

use std::fmt;
use std::io::{self, BufReader};
use std::os::unix::net::UnixStream;
use std::process::{Child, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::place::{self, LgDir, PlaceError};
use crate::process;
use crate::protocol::{self, Message, Reply};

/// The time that the client tries to reach a daemon before it gives up.
pub const START_BOUND: Duration = Duration::from_secs(30);

/// The pause between two tries.
pub const RETRY_PAUSE: Duration = Duration::from_millis(20);

/// The most daemons that one call starts.
///
/// A daemon that exits 0 lost the race for the lock to a different daemon, so
/// a call starts a new one only when the lock then has no holder. This bound
/// stops a loop of starts when that occurs again and again.
const MAX_STARTS: u32 = 10;

/// The time that the client waits to read or write on a connected socket.
const EXCHANGE_BOUND: Duration = Duration::from_secs(10);

/// The result of a call that reached no error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// The daemon answered.
    Reply(Reply),
    /// No daemon runs, and the call did not ask to start one.
    NoDaemon,
}

/// The reason that a call did not give a reply.
#[derive(Debug)]
pub enum ClientError {
    /// The directory of lg is not valid.
    Place(PlaceError),
    /// A read or a write failed, and a new try does not help.
    Io(io::Error),
    /// The client could not start the daemon.
    Start(io::Error),
    /// The daemon that the client started ended with a failure.
    DaemonFailed(ExitStatus),
    /// No daemon answered before [`START_BOUND`] ended.
    TimedOut,
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Place(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "the call to the daemon failed: {error}"),
            Self::Start(error) => write!(f, "lg cannot start the daemon: {error}"),
            Self::DaemonFailed(status) => write!(f, "the daemon ended with {status}"),
            Self::TimedOut => write!(f, "no daemon answered in {} seconds", START_BOUND.as_secs()),
        }
    }
}

impl std::error::Error for ClientError {}

impl From<PlaceError> for ClientError {
    fn from(error: PlaceError) -> Self {
        Self::Place(error)
    }
}

/// Sends `message` to the daemon of `dir` and gives its reply.
///
/// When no daemon runs and `may_start` is true, the function starts one. When
/// `may_start` is false, it gives [`Delivery::NoDaemon`] instead. A daemon
/// that starts or exits during the call is not an error: the function tries
/// again until [`START_BOUND`] ends.
///
/// # Errors
///
/// Returns [`ClientError::Io`] when the lock or the exchange fails in a way
/// that a new try does not fix. Returns [`ClientError::Start`] when the
/// daemon cannot start, [`ClientError::DaemonFailed`] when the daemon that it
/// started ends with a failure, and [`ClientError::TimedOut`] when no daemon
/// answers in time.
pub fn send(dir: &LgDir, message: &Message, may_start: bool) -> Result<Delivery, ClientError> {
    let end = Instant::now() + START_BOUND;
    let mut started: Option<Child> = None;
    let mut starts: u32 = 0;
    loop {
        match find_daemon(dir).map_err(ClientError::Io)? {
            Some(socket_owner) => match exchange(&dir.socket_path(socket_owner), message) {
                Ok(reply) => return Ok(Delivery::Reply(reply)),
                Err(error) if is_try_again(&error) => {}
                Err(error) => return Err(ClientError::Io(error)),
            },
            None if !may_start => return Ok(Delivery::NoDaemon),
            None => {
                let start_one = match started.as_mut() {
                    None => true,
                    Some(child) => match child.try_wait().map_err(ClientError::Io)? {
                        None => false,
                        Some(status) if status.success() => true,
                        // A daemon that fails at its start fails again at the
                        // next start, so a new start does not help.
                        Some(status) => return Err(ClientError::DaemonFailed(status)),
                    },
                };
                if start_one && starts < MAX_STARTS {
                    starts += 1;
                    started = Some(start_daemon(dir).map_err(ClientError::Start)?);
                }
            }
        }
        if Instant::now() >= end {
            return Err(ClientError::TimedOut);
        }
        thread::sleep(RETRY_PAUSE);
    }
}

/// Gives the user of the daemon that runs now, or `None` when no daemon
/// holds the lock.
fn find_daemon(dir: &LgDir) -> io::Result<Option<crate::ids::Uid>> {
    let Some(pid) = place::holder(&dir.lock_path())? else {
        return Ok(None);
    };
    process::uid_of(pid)
}

/// Tells if an error of the exchange means that the daemon does not serve yet
/// or is on its way out.
fn is_try_again(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::NotFound
            | io::ErrorKind::ConnectionRefused
            | io::ErrorKind::PermissionDenied
            | io::ErrorKind::ConnectionReset
            | io::ErrorKind::ConnectionAborted
            | io::ErrorKind::BrokenPipe
            | io::ErrorKind::UnexpectedEof
    )
}

/// Connects to a socket, writes the message, and reads the reply. An end of
/// the stream before a reply is [`io::ErrorKind::UnexpectedEof`].
fn exchange(socket: &std::path::Path, message: &Message) -> io::Result<Reply> {
    let stream = UnixStream::connect(socket)?;
    stream.set_read_timeout(Some(EXCHANGE_BOUND))?;
    stream.set_write_timeout(Some(EXCHANGE_BOUND))?;
    protocol::write_line(&mut &stream, message)?;
    protocol::read_line::<Reply>(&mut BufReader::new(&stream))?.ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "the daemon closed the socket before it answered",
        )
    })
}

/// Starts the daemon as a child of this process, with no terminal streams.
/// The daemon leaves this session itself, so the child is not a group
/// leader.
fn start_daemon(dir: &LgDir) -> io::Result<Child> {
    childenv::command(std::env::current_exe()?)
        .arg("daemon")
        .arg("--dir")
        .arg(dir.path())
        .current_dir("/")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
}
