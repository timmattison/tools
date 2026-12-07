//! The daemon of lg.
//!
//! [`Daemon`] holds the logic that needs no socket: it applies each message
//! to the registry, keeps the busy threads at the max of all requests, and
//! tells when the daemon must exit.
//!
//! The limit on the life of the daemon is a safety bound for the tests: a
//! daemon that a test leaves behind ends on its own. The first act of [`run`]
//! sets it, so it holds in every state of the daemon.

use std::fs;
use std::io::{self, BufReader, Read, Write};
use std::num::{NonZeroU32, NonZeroUsize};
use std::os::fd::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use crate::exit_code;
use crate::ids::{Cores, Pid, RequestName, Timeout, Uid};
use crate::load::{BusyThreads, Load};
use crate::place::{self, ClaimError, LgDir};
use crate::process;
use crate::protocol::{self, ListReply, ListedRequest, Message, Reply};
use crate::refusal;
use crate::registry::{cap_for, Clock, Probe, Registry, SetRequest};

/// The time between two ticks of the daemon.
pub const TICK: Duration = Duration::from_millis(500);

/// The time that a new daemon waits for its first set message before it
/// exits.
///
/// The client that starts a daemon sends a set message. Thus the grace ends
/// when the daemon answers a set message, also with an error: that client has
/// its answer, and no request is on its way.
pub const START_GRACE: Duration = Duration::from_secs(30);

/// The time that the daemon gives one client to send its message, and again
/// to take its reply. Thus one client holds the loop of the daemon for at most
/// two of these bounds.
pub const CONNECTION_BOUND: Duration = Duration::from_millis(200);

/// A client stream whose reads and writes all end at one moment.
struct Bounded<'a> {
    stream: &'a UnixStream,
    deadline: Instant,
}

impl<'a> Bounded<'a> {
    /// Wraps `stream`. Each read and write ends `bound` after this call.
    fn new(stream: &'a UnixStream, bound: Duration) -> Self {
        Self {
            stream,
            deadline: Instant::now() + bound,
        }
    }

    /// Gives the time left, or a timeout error when no time is left. A zero
    /// duration is not a valid timeout of a socket.
    fn left(&self) -> io::Result<Duration> {
        let left = self.deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            Err(io::ErrorKind::TimedOut.into())
        } else {
            Ok(left)
        }
    }
}

impl Read for Bounded<'_> {
    /// Reads from the stream, for at most the time that is left.
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(Some(self.left()?))?;
        (&*self.stream).read(buf)
    }
}

impl Write for Bounded<'_> {
    /// Writes to the stream, for at most the time that is left.
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(Some(self.left()?))?;
        (&*self.stream).write(buf)
    }

    /// Flushes the stream.
    fn flush(&mut self) -> io::Result<()> {
        (&*self.stream).flush()
    }
}

/// The state of the daemon and its rules. It has no socket and no clock of
/// its own: each call gives the time.
pub struct Daemon {
    registry: Registry,
    load: Box<dyn Load>,
    daemon_pid: Pid,
    cap: u32,
    answered_a_set: bool,
    started: Instant,
}

impl Daemon {
    /// Makes a daemon with no request. `cap` is the most busy threads that
    /// one request can ask for. `started` is the time of the start.
    #[must_use]
    pub fn new(daemon_pid: Pid, cap: u32, started: Instant) -> Self {
        Self {
            registry: Registry::default(),
            load: Box::new(BusyThreads::new()),
            daemon_pid,
            cap,
            answered_a_set: false,
            started,
        }
    }

    /// Applies one message of the user `peer` and gives the reply. The reply
    /// holds the count of busy threads that run after the call.
    ///
    /// The call first removes each request that ended, so no message sees a
    /// request whose deadline came after the last tick.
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
        self.registry.expire(clock.now, probe);
        match message {
            Message::Set {
                name,
                cores,
                pid,
                timeout_secs,
            } => {
                self.answered_a_set = true;
                match parse_set(name, cores, pid, timeout_secs) {
                    Ok(request) => self.set(peer, request, clock, probe),
                    Err(message) => Reply::Error { message },
                }
            }
            Message::Stop { name } => match RequestName::try_from(name) {
                Ok(name) => {
                    let removed = self.registry.stop(peer, &name);
                    self.load.shrink_to(self.registry.max());
                    Reply::Stop {
                        name: name.to_string(),
                        removed,
                        load: self.running(),
                    }
                }
                Err(error) => Reply::Error {
                    message: format!("the name is not valid: {error}"),
                },
            },
            Message::StopAll => {
                let removed = self.registry.stop_all();
                self.load.shrink_to(self.registry.max());
                Reply::StopAll { removed }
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
        let before = self.registry.clone();
        match self
            .registry
            .set(peer, request.clone(), clock, self.cap, probe)
        {
            Ok(outcome) => match self.resize() {
                Ok(()) => Reply::Set {
                    name: request.name.to_string(),
                    cores: outcome.cores.get(),
                    load: self.running(),
                },
                Err(message) => {
                    // The reply is an error, so the call must change nothing.
                    self.registry = before;
                    self.load.shrink_to(self.registry.max());
                    Reply::Error { message }
                }
            },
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
    /// gives the text of the error. A set rolls back its request on an error.
    /// A tick tries again.
    fn resize(&mut self) -> Result<(), String> {
        self.load
            .resize(self.registry.max())
            .map_err(|error| format!("lg cannot start a busy thread: {error}"))
    }

    /// Ends each request whose deadline has come or whose watched process
    /// has ended. Then it keeps the busy threads at the max of the requests
    /// that stay.
    pub fn tick(&mut self, now: Instant, probe: &mut Probe<'_>) {
        self.registry.expire(now, probe);
        // An error here has no caller to tell. The next tick tries again.
        let _ = self.resize();
    }

    /// Tells if the daemon must exit now: no request runs, and either the
    /// daemon answered a set message or the start grace is over.
    #[must_use]
    pub fn should_exit(&self, now: Instant) -> bool {
        self.registry.is_empty()
            && (self.answered_a_set || now.saturating_duration_since(self.started) >= START_GRACE)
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

/// Gives the most busy threads that one request can ask for on this
/// machine: [`cap_for`] of the count of logical cores, or of 1 when the
/// count is not known.
#[must_use]
pub fn machine_cap() -> u32 {
    cap_for(std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN))
}

/// Runs the daemon in the directory `dir` and gives its exit code.
///
/// The first act is the life limit from [`LIFE_LIMIT_ENV`]. Then the daemon
/// leaves the session of its starter, and sets a umask that gives each file
/// it makes [`place::SHARED_FILE_MODE`]. Then it checks the directory and
/// takes the lock. If another daemon holds the lock, it exits with 0 at once.
/// Else it serves its socket until no request is left, and removes the
/// socket.
#[must_use]
pub fn run(dir: &Path) -> u8 {
    prepare_process();
    let lg_dir = LgDir::new(dir.to_path_buf());
    match lg_dir.check_existing() {
        Ok(true) => {}
        Ok(false) => {
            report(&format!("the directory {} does not exist", dir.display()));
            return exit_code::ERROR;
        }
        Err(error) => {
            report(&error.to_string());
            return exit_code::ERROR;
        }
    }
    let _claim = match place::claim(&lg_dir.lock_path()) {
        Ok(claim) => claim,
        Err(ClaimError::Held(_)) => return exit_code::SUCCESS,
        // The text of a refusal names the lock path and gives the steps that
        // fix the state. The client shows it as the cause of the failed start.
        Err(ClaimError::Io(error)) if refusal::is_refusal(&error) => {
            report(&error.to_string());
            return exit_code::ERROR;
        }
        Err(ClaimError::Io(error)) => {
            report(&format!(
                "cannot take the lock {}: {error}",
                lg_dir.lock_path().display()
            ));
            return exit_code::ERROR;
        }
    };
    match serve(&lg_dir) {
        Ok(()) => exit_code::SUCCESS,
        Err(error) => {
            report(&error.to_string());
            exit_code::ERROR
        }
    }
}

/// The umask of the daemon. It removes only the execute bits, thus the open
/// that makes the lock file and the bind that makes the socket give
/// [`place::SHARED_FILE_MODE`] at once, whatever umask the starter has.
const DAEMON_UMASK: libc::mode_t = 0o111;

/// Does the first acts of the daemon process, which change the process and
/// no file: the life limit from [`LIFE_LIMIT_ENV`], the exit from the
/// session of the starter, and [`DAEMON_UMASK`].
fn prepare_process() {
    arm_life_limit(life_limit_from(
        std::env::var(LIFE_LIMIT_ENV).ok().as_deref(),
    ));
    // SAFETY: `setsid` takes nothing. It fails for a process group leader,
    // and then the daemon stays in its group, so the error has no use.
    unsafe {
        libc::setsid();
    }
    // SAFETY: `umask` takes a number and has no other precondition. It
    // gives the old umask, which the daemon does not need.
    unsafe {
        libc::umask(DAEMON_UMASK);
    }
}

/// Writes the cause of a failed start to standard error, for the client that
/// started the daemon.
fn report(cause: &str) {
    // The client that started the daemon can be gone, so a failed write has
    // no use.
    let _ = writeln!(std::io::stderr(), "{cause}");
}

/// Adds to an error what the daemon did and the path it did it to, and keeps
/// the kind of the error.
fn with_context(error: &io::Error, what: &str, path: &Path) -> io::Error {
    io::Error::new(error.kind(), format!("{what} {}: {error}", path.display()))
}

/// Binds the socket of this user and answers clients until the daemon must
/// exit. The socket file goes away when the function returns.
fn serve(lg_dir: &LgDir) -> io::Result<()> {
    let socket = lg_dir.socket_path(process::current_uid());
    let listener = bind_socket(&socket, &mut |path: &Path| UnixListener::bind(path))?;
    let result = serve_on(&listener);
    drop(listener);
    // The file can be gone already. The daemon exits in either case.
    let _ = fs::remove_file(&socket);
    result
}

/// Removes an old socket at `socket`, and binds a new socket there through
/// `bind`. The bind gives the socket [`place::SHARED_FILE_MODE`] under
/// [`DAEMON_UMASK`]. No call changes the mode after the bind, because a
/// change by path follows a link that the owner of the directory can put at
/// the path.
///
/// `bind` is the call to the kernel. A test gives its own `bind`, so a test
/// can change the directory between the bind and the next call.
fn bind_socket(
    socket: &Path,
    bind: &mut dyn FnMut(&Path) -> io::Result<UnixListener>,
) -> io::Result<UnixListener> {
    match fs::remove_file(socket) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(with_context(&error, "cannot remove the old socket", socket));
        }
    }
    bind(socket).map_err(|error| with_context(&error, "cannot bind the socket", socket))
}

/// The loop of the daemon on a bound listener.
fn serve_on(listener: &UnixListener) -> io::Result<()> {
    listener.set_nonblocking(true)?;
    let mut daemon = Daemon::new(process::this_process(), machine_cap(), Instant::now());
    let mut probe = process::start_time;
    let mut next_tick = Instant::now() + TICK;
    loop {
        wait_for_client(
            listener,
            next_tick.saturating_duration_since(Instant::now()),
        )?;
        // Serve the waiting clients only until the tick is due.
        while Instant::now() < next_tick {
            match listener.accept() {
                Ok((stream, _)) => {
                    // A failure with one client drops that client only.
                    let _ = serve_client(&stream, &mut daemon, &mut probe);
                    if daemon.should_exit(Instant::now()) {
                        return Ok(());
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        let now = Instant::now();
        if now >= next_tick {
            daemon.tick(now, &mut probe);
            next_tick = now + TICK;
            if daemon.should_exit(now) {
                return Ok(());
            }
        }
    }
}

/// Waits until the listener has a client or `wait` ends.
fn wait_for_client(listener: &UnixListener, wait: Duration) -> io::Result<()> {
    // Round up, so the wait never ends a little before the tick.
    let millis =
        libc::c_int::try_from(wait.as_millis().saturating_add(1)).unwrap_or(libc::c_int::MAX);
    let mut record = libc::pollfd {
        fd: listener.as_raw_fd(),
        events: libc::POLLIN,
        revents: 0,
    };
    // SAFETY: `record` is valid for reads and writes, and the count is 1.
    let result = unsafe { libc::poll(&raw mut record, 1, millis) };
    if result == -1 {
        let error = io::Error::last_os_error();
        // A signal ends the wait early. The loop then waits again.
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
    Ok(())
}

/// Reads one message from a client, answers it, and writes the reply. A client
/// gets at most `CONNECTION_BOUND` to send its line, and again to take the
/// reply.
fn serve_client(stream: &UnixStream, daemon: &mut Daemon, probe: &mut Probe<'_>) -> io::Result<()> {
    // On macOS an accepted stream inherits the non-blocking mode.
    stream.set_nonblocking(false)?;
    let peer = place::peer_uid(stream)?;
    let mut reader = BufReader::new(Bounded::new(stream, CONNECTION_BOUND));
    let Some(message) = protocol::read_line::<Message>(&mut reader)? else {
        return Ok(());
    };
    let clock = Clock {
        now: Instant::now(),
        wall: SystemTime::now(),
    };
    let reply = daemon.answer(peer, message, clock, probe);
    // A new deadline: the answer can take time, and the client keeps its reply.
    protocol::write_line(&mut Bounded::new(stream, CONNECTION_BOUND), &reply)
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

    use std::os::unix::fs::PermissionsExt;
    use std::os::unix::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Stdio;

    use crate::place::SHARED_FILE_MODE;
    use crate::test_support::{mode_of, Scratch};

    /// The variable that makes a copy of this test binary run
    /// `first_acts_helper`. Its value is the directory of the copy.
    const FIRST_ACTS_DIR_ENV: &str = "LG_TEST_FIRST_ACTS_DIR";

    /// The full name of the helper, for `--exact`.
    const FIRST_ACTS_HELPER: &str = "daemon::tests::first_acts_helper";

    /// The file that the helper makes when each of its checks passed.
    const FIRST_ACTS_DONE: &str = "done";

    /// A umask that a starter of the daemon often has. It removes the write
    /// bits of the group and of the other users.
    const STARTER_UMASK: libc::mode_t = 0o022;

    /// The body of `a_daemon_under_umask_022_makes_each_file_with_the_shared_mode`.
    /// It runs in a copy of this test binary, because the umask belongs to the
    /// whole process, and the tests of one binary run on parallel threads.
    #[test]
    #[ignore = "a helper: a test of this module runs it in a copy of this binary"]
    fn first_acts_helper() {
        let dir = PathBuf::from(
            std::env::var_os(FIRST_ACTS_DIR_ENV).expect("the directory of the helper"),
        );
        prepare_process();
        let lock = dir.join(place::LOCK_FILE_NAME);
        // The daemon ends right after the open that makes the lock file.
        let mut open = |path: &Path, flags: libc::c_int| {
            let file = place::open_lock_file(path, flags)?;
            if flags & libc::O_CREAT == 0 {
                return Ok(file);
            }
            Err(io::Error::other("the daemon ends after the open"))
        };
        assert!(place::claim_with(&lock, &mut open).is_err());
        let socket = dir.join("daemon.sock");
        let _listener =
            bind_socket(&socket, &mut |path: &Path| UnixListener::bind(path)).expect("the bind");
        let shared = format!("{SHARED_FILE_MODE:04o}");
        assert_eq!(
            format!("{:04o}", mode_of(&lock)),
            shared,
            "the mode of the lock file"
        );
        assert_eq!(
            format!("{:04o}", mode_of(&socket)),
            shared,
            "the mode of the socket"
        );
        fs::write(dir.join(FIRST_ACTS_DONE), b"").expect("the helper writes its mark");
    }

    /// The daemon of each other user opens the lock file for reading and
    /// writing, and the client of each other user connects to the socket.
    /// Thus each file of the daemon needs the shared mode. A daemon can end
    /// right after the open that makes the lock file, and its starter often
    /// has the umask 022.
    #[test]
    fn a_daemon_under_umask_022_makes_each_file_with_the_shared_mode() {
        let scratch = Scratch::new();
        fs::create_dir(scratch.path()).unwrap();
        let mut command = childenv::fixture_command(std::env::current_exe().unwrap());
        command
            .args([
                "--exact",
                FIRST_ACTS_HELPER,
                "--ignored",
                "--nocapture",
                "--color",
                "never",
            ])
            .env(FIRST_ACTS_DIR_ENV, scratch.path())
            .env_remove(LIFE_LIMIT_ENV)
            .stdin(Stdio::null());
        // SAFETY: The closure runs in the child, between the fork and the
        // exec. `umask` only sets a number of the process, and it is safe to
        // call there.
        unsafe {
            command.pre_exec(|| {
                libc::umask(STARTER_UMASK);
                Ok(())
            });
        }
        let output = command.output().unwrap();
        assert!(
            output.status.success(),
            "the helper failed:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(
            scratch.path().join(FIRST_ACTS_DONE).exists(),
            "the helper did not run"
        );
    }

    /// A way to put a link to `target` at `path`.
    type Plant = fn(&Path, &Path) -> io::Result<()>;

    /// The owner of a sticky directory can remove the socket right after the
    /// bind, and put a link to a file of the user of the daemon at its path.
    /// That file must keep its mode. On macOS, a user can make a hard link to
    /// a file of a different user.
    #[test]
    fn a_link_at_the_socket_path_after_the_bind_keeps_the_mode_of_its_target() {
        let plants: [(&str, Plant); 2] = [
            ("symbolic link", |target, path| {
                std::os::unix::fs::symlink(target, path)
            }),
            ("hard link", |target, path| fs::hard_link(target, path)),
        ];
        for (kind, plant) in plants {
            let scratch = Scratch::new();
            fs::create_dir(scratch.path()).unwrap();
            let target = scratch.path().join("target");
            fs::write(&target, b"x").unwrap();
            fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
            let mut bind = |path: &Path| {
                let listener = UnixListener::bind(path)?;
                fs::remove_file(path)?;
                plant(&target, path)?;
                Ok(listener)
            };
            let _result = bind_socket(&scratch.path().join("daemon.sock"), &mut bind);
            assert_eq!(format!("{:04o}", mode_of(&target)), "0600", "a {kind}");
        }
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
    fn a_set_that_fails_ends_the_grace_because_its_client_has_its_answer() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        // A new name with no count: the registry refuses it.
        let reply = ask(&mut daemon, ALICE, set("nope", None), clock(base, 0));
        assert!(is_error(&reply), "{reply:?}");
        assert!(
            daemon.should_exit(base),
            "the daemon waits for a request that its client never sends"
        );
    }

    #[test]
    fn a_list_does_not_end_the_grace_of_a_new_daemon() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        list(&mut daemon, BOB, clock(base, 0));
        assert!(!daemon.should_exit(base));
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
        // The daemon answered set messages, so no client waits for it.
        assert!(daemon.should_exit(base));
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

    /// Makes a probe that gives the start time 7 to each process except the
    /// ones in `gone`.
    fn probe_without(gone: &'static [i32]) -> impl FnMut(Pid) -> io::Result<Option<StartTime>> {
        move |watched: Pid| {
            if gone.contains(&watched.get()) {
                Ok(None)
            } else {
                Ok(Some(StartTime::from_raw(7)))
            }
        }
    }

    fn watching(name: &str, pid: i32) -> Message {
        Message::Set {
            name: name.to_owned(),
            cores: Some(1),
            pid: Some(pid),
            timeout_secs: Some(30),
        }
    }

    #[test]
    fn a_tick_ends_a_request_whose_deadline_has_come() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, watching("bench", 4321), clock(base, 0));
        assert_eq!(daemon.running(), 1);
        let late = clock(base, 30);
        let mut probe = probe_without(&[]);
        daemon.tick(late.now, &mut probe);
        assert!(list(&mut daemon, ALICE, late).is_empty());
        assert_eq!(daemon.running(), 0);
        assert!(daemon.should_exit(late.now));
    }

    #[test]
    fn a_set_after_a_deadline_does_not_see_the_ended_request() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        let big = Message::Set {
            name: "big".to_owned(),
            cores: Some(4),
            pid: None,
            timeout_secs: Some(1),
        };
        ask(&mut daemon, ALICE, big, clock(base, 0));
        // No tick runs between the deadline of big and the calls below.
        let small = ask(&mut daemon, ALICE, set("small", Some(2)), clock(base, 2));
        let expected = Reply::Set {
            name: "small".to_owned(),
            cores: 2,
            load: 2,
        };
        assert_eq!(small, expected, "an ended request still sets the load");
        let revived = ask(&mut daemon, ALICE, set("big", None), clock(base, 2));
        assert!(
            is_error(&revived),
            "an ended request came back: {revived:?}"
        );
    }

    #[test]
    fn a_tick_before_the_deadline_changes_nothing() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, watching("bench", 4321), clock(base, 0));
        let early = clock(base, 29);
        let mut probe = probe_without(&[]);
        daemon.tick(early.now, &mut probe);
        assert_eq!(list(&mut daemon, ALICE, early).len(), 1);
        assert_eq!(daemon.running(), 1);
        assert!(!daemon.should_exit(early.now));
    }

    #[test]
    fn a_tick_ends_the_request_whose_watched_process_is_gone_and_keeps_the_rest() {
        let base = Instant::now();
        let mut daemon = daemon(base);
        ask(&mut daemon, ALICE, watching("gone", 4321), clock(base, 0));
        ask(&mut daemon, BOB, watching("kept", 4322), clock(base, 0));
        let later = clock(base, 1);
        let mut probe = probe_without(&[4321]);
        daemon.tick(later.now, &mut probe);
        let rows = list(&mut daemon, ALICE, later);
        let left: Vec<(u32, &str)> = rows.iter().map(|r| (r.uid, r.name.as_str())).collect();
        assert_eq!(left, [(502, "kept")]);
        assert_eq!(daemon.running(), 1);
        assert!(!daemon.should_exit(later.now));
    }

    /// A load that fails to start a thread past `limit`. The threads that
    /// started before the error keep running, as in `BusyThreads`.
    struct FailingLoad {
        running: u32,
        limit: u32,
    }

    impl Load for FailingLoad {
        fn resize(&mut self, count: u32) -> io::Result<()> {
            if count > self.limit {
                self.running = self.limit;
                return Err(io::Error::other("no thread can start"));
            }
            self.running = count;
            Ok(())
        }

        fn shrink_to(&mut self, count: u32) {
            self.running = self.running.min(count);
        }

        fn running(&self) -> u32 {
            self.running
        }
    }

    fn daemon_with_limit(base: Instant, limit: u32) -> Daemon {
        Daemon {
            load: Box::new(FailingLoad { running: 0, limit }),
            ..daemon(base)
        }
    }

    #[test]
    fn a_set_whose_threads_cannot_start_changes_nothing() {
        let base = Instant::now();
        let mut daemon = daemon_with_limit(base, 2);
        let first = ask(&mut daemon, ALICE, set("a", Some(1)), clock(base, 0));
        assert!(matches!(first, Reply::Set { .. }), "{first:?}");
        let new = ask(&mut daemon, ALICE, set("b", Some(3)), clock(base, 10));
        assert!(is_error(&new), "{new:?}");
        let update = ask(&mut daemon, ALICE, set("a", Some(3)), clock(base, 10));
        assert!(is_error(&update), "{update:?}");
        let rows = list(&mut daemon, ALICE, clock(base, 10));
        assert_eq!(rows.len(), 1, "{rows:?}");
        assert_eq!(rows[0].name, "a");
        assert_eq!(rows[0].cores, 1);
        assert_eq!(rows[0].seconds_left, 290);
        assert_eq!(daemon.running(), 1);
    }

    #[test]
    fn a_stop_never_gives_an_error() {
        let base = Instant::now();
        let mut daemon = daemon_with_limit(base, 0);
        for (name, cores) in [("a", 1), ("b", 2)] {
            let request = SetRequest {
                name: name.parse().unwrap(),
                cores: Cores::new(cores),
                pid: None,
                timeout: None,
            };
            let mut quiet = probe;
            let quiet: &mut Probe<'_> = &mut quiet;
            daemon
                .registry
                .set(ALICE, request, clock(base, 0), CAP, quiet)
                .unwrap();
        }
        let reply = ask(&mut daemon, ALICE, stop("a"), clock(base, 0));
        assert_eq!(
            reply,
            Reply::Stop {
                name: "a".to_owned(),
                removed: true,
                load: 0
            }
        );
    }
}
