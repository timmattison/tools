#![deny(unsafe_code)]
#![cfg(any(target_os = "macos", target_os = "linux"))]
//! Tests of the connection to a second host. A fake script stands in for `ssh`
//! and runs the built `glance --stream`, so no test changes `PATH`.

use gitscratch::testing::executable::write_executable;
use glance::connection::{
    Connection, Destination, Event, Feed, HostNaming, Remote, RemoteBinary, FIRST_RETRY_DELAY,
};
use glance::host::HostName;
use glance::interval::Interval;
use glance::live::LiveHost;
use glance::load::Load;
use glance::matrix::{Band, Bands, Frame, COLUMNS};
use glance::reader::Reader;
use glance::sample::Sample;
use glance::sender::{self, Outside};
use glance::text::{parse_line, StreamLine};
use std::fs;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Once;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The time that a test waits for one event.
const EVENT_WAIT: Duration = testwait::EVENT_BOUND;

/// The interval of the stream.
const INTERVAL: &str = "0.25";

/// The destination that the fake `ssh` gets.
const DESTINATION: &str = "m1-ts";

/// The number of samples that a finite stream gives.
const THREE: usize = 3;

/// The real binary.
const GLANCE: &str = env!("CARGO_BIN_EXE_glance");

/// The count of the directories that this process made.
static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Starts the binary once, so the first test does not measure its first load.
static WARM: Once = Once::new();

/// A temporary directory that goes away with the value.
struct Scratch(PathBuf);

impl Scratch {
    /// Makes a directory that no other test and no other run shares.
    fn new() -> Scratch {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_nanos();
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!(
            "glance-connection-{}-{nanos}-{number}",
            std::process::id()
        ));
        fs::create_dir_all(&path).expect("the directory is made");
        Scratch(path)
    }

    /// A path inside the directory.
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Writes an executable `#!/bin/sh` script and returns its path.
    fn script(&self, name: &str, body: &str) -> PathBuf {
        let path = self.path(name);
        write_script(&path, body);
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes an executable `#!/bin/sh` script at `path`, and makes its directory.
fn write_script(path: &Path, body: &str) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("the directory is made");
    }
    write_executable(path, format!("#!/bin/sh\n{body}\n")).expect("the script is written");
}

/// The path as quoted text for a script.
fn quoted(path: &Path) -> String {
    shellquote::shell_quote(path.to_str().expect("the path is UTF-8"))
}

/// The real `glance` as quoted text for a script.
fn glance() -> String {
    quoted(Path::new(GLANCE))
}

/// The interval of the tests.
fn interval() -> Interval {
    INTERVAL.parse().expect("an interval")
}

/// Starts the binary once in this process, so no test measures its first load.
fn warm() {
    WARM.call_once(|| {
        let status = childenv::fixture_command(GLANCE)
            .arg("--version")
            .output()
            .expect("the binary starts")
            .status;
        assert!(status.success(), "{status}");
    });
}

/// Starts a connection through `program` after the binary is warm.
fn start(program: &Path, remote_binary: &RemoteBinary) -> Connection {
    warm();
    let destination: Destination = DESTINATION.parse().expect("a destination");
    Connection::start(program, &destination, interval(), remote_binary).expect("the child starts")
}

/// Reads events until `Ended`, and panics with the events so far on a timeout.
fn events_until_end(connection: &Connection) -> Vec<Event> {
    let mut events = Vec::new();
    loop {
        match connection.receiver().recv_timeout(EVENT_WAIT) {
            Ok(event) => {
                let ended = matches!(event, Event::Ended { .. });
                events.push(event);
                if ended {
                    return events;
                }
            }
            Err(error) => panic!("no end after {error}: {events:?}"),
        }
    }
}

/// The number of `Sample` events.
fn sample_count(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| matches!(event, Event::Sample { .. }))
        .count()
}

/// Checks `THREE` samples and then one end.
fn assert_three_samples_then_end(events: &[Event]) {
    assert_eq!(events.len(), THREE + 1, "{events:?}");
    assert_eq!(sample_count(events), THREE, "{events:?}");
    assert!(
        matches!(events.last(), Some(Event::Ended { .. })),
        "{events:?}"
    );
}

/// The fake that runs the command of `ssh` with `HOME` set to `home`.
fn home_fake(scratch: &Scratch, home: &Path) -> PathBuf {
    scratch.script(
        "ssh-home",
        &format!(
            "for last; do :; done\nHOME={} exec /bin/sh -c \"$last\"",
            quoted(home)
        ),
    )
}

#[test]
fn the_fake_gets_the_exact_arguments_and_the_samples_arrive() {
    let scratch = Scratch::new();
    let args = scratch.path("args.txt");
    let fake = scratch.script(
        "ssh",
        &format!(
            "printf '%s\\n' \"$@\" > {}\nexec {} --stream --count 3 --interval 0.25",
            quoted(&args),
            glance()
        ),
    );
    let connection = start(&fake, &RemoteBinary::default());
    assert_three_samples_then_end(&events_until_end(&connection));
    let text = fs::read_to_string(&args).expect("the arguments file");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines,
        [
            "-T",
            "-o",
            "BatchMode=yes",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=2",
            "--",
            DESTINATION,
            "~/'.cargo/bin/glance' --stream --interval 0.25",
        ]
    );
}

#[test]
fn the_remote_shell_expands_the_tilde_of_the_default() {
    let scratch = Scratch::new();
    write_script(
        &scratch.path(".cargo/bin/glance"),
        &format!("exec {} \"$@\" --count 3", glance()),
    );
    let fake = home_fake(&scratch, &scratch.0);
    let connection = start(&fake, &RemoteBinary::default());
    assert_three_samples_then_end(&events_until_end(&connection));
}

#[test]
fn a_space_and_a_quote_in_the_remote_binary_stay_in_one_word() {
    let scratch = Scratch::new();
    let wrapper = format!("exec {} \"$@\" --count 3", glance());
    write_script(&scratch.path("it's a bin/glance"), &wrapper);
    write_script(&scratch.path("a b/glance"), &wrapper);
    let fake = home_fake(&scratch, &scratch.0);
    let tilde: RemoteBinary = "~/it's a bin/glance".parse().expect("a binary");
    let connection = start(&fake, &tilde);
    assert_three_samples_then_end(&events_until_end(&connection));
    let absolute: RemoteBinary = scratch
        .path("a b/glance")
        .to_str()
        .expect("UTF-8")
        .parse()
        .expect("a binary");
    let connection = start(&fake, &absolute);
    assert_three_samples_then_end(&events_until_end(&connection));
}

#[test]
fn the_last_line_of_standard_error_is_the_reason() {
    let scratch = Scratch::new();
    let fake = scratch.script(
        "ssh",
        "printf '%s\\n' 'zsh:1: command not found: glance' >&2\nexit 127",
    );
    let connection = start(&fake, &RemoteBinary::default());
    assert_eq!(
        events_until_end(&connection),
        [Event::Ended {
            reason: "zsh:1: command not found: glance".to_owned()
        }]
    );
}

#[test]
fn a_silent_child_ends_with_its_exit_status() {
    let scratch = Scratch::new();
    let fake = scratch.script("ssh", "exit 3");
    let connection = start(&fake, &RemoteBinary::default());
    assert_eq!(
        events_until_end(&connection),
        [Event::Ended {
            reason: "the connection ended with exit status: 3".to_owned()
        }]
    );
}

#[test]
fn a_line_that_is_not_json_is_a_read_error_and_the_stream_goes_on() {
    let scratch = Scratch::new();
    let fake = scratch.script(
        "ssh",
        &format!(
            "echo 'not json'\nexec {} --stream --count 1 --interval 0.25",
            glance()
        ),
    );
    let connection = start(&fake, &RemoteBinary::default());
    let events = events_until_end(&connection);
    assert_eq!(events.len(), 3, "{events:?}");
    assert!(
        matches!(&events[0], Event::ReadError { host: None, .. }),
        "{events:?}"
    );
    assert!(matches!(&events[1], Event::Sample { .. }), "{events:?}");
    assert!(matches!(&events[2], Event::Ended { .. }), "{events:?}");
}

#[test]
fn an_error_line_of_the_remote_mac_names_its_host() {
    let scratch = Scratch::new();
    let fake = scratch.script(
        "ssh",
        "printf '%s\\n' '{\"host\":\"m1\",\"error\":\"cannot read x: y\"}'\nexit 0",
    );
    let connection = start(&fake, &RemoteBinary::default());
    let events = events_until_end(&connection);
    assert_eq!(
        events[0],
        Event::ReadError {
            host: Some(HostName::from_raw(b"m1")),
            reason: "cannot read x: y".to_owned()
        }
    );
    assert_eq!(events.len(), 2, "{events:?}");
    assert!(matches!(&events[1], Event::Ended { .. }), "{events:?}");
}

#[test]
fn a_stop_kills_and_reaps_the_child() {
    let scratch = Scratch::new();
    let pid_file = scratch.path("pid.txt");
    let fake = scratch.script(
        "ssh",
        &format!(
            "echo $$ > {}\nexec {} --stream --count 240 --interval 0.25",
            quoted(&pid_file),
            glance()
        ),
    );
    let connection = start(&fake, &RemoteBinary::default());
    let first = connection
        .receiver()
        .recv_timeout(EVENT_WAIT)
        .expect("a first event");
    assert!(matches!(first, Event::Sample { .. }), "{first:?}");
    let pid = fs::read_to_string(&pid_file).expect("the pid file");
    connection.stop();
    let output = childenv::fixture_command("ps")
        .args(["-p", pid.trim(), "-o", "pid="])
        .output()
        .expect("ps starts");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "",
        "the child {pid} still exists"
    );
}

/// The pause between two polls of a feed while a test waits for an event.
const POLL_PAUSE: Duration = Duration::from_millis(20);

/// One step of time just before a connection is due.
const JUST_BEFORE: Duration = Duration::from_millis(1);

/// The reason of the end of the fake that exits with status 3.
const EXIT_3: &str = "the connection ended with exit status: 3";

/// The second host of the feed tests, with the default remote binary.
fn remote() -> Remote {
    Remote {
        destination: DESTINATION.parse().expect("a destination"),
        remote_binary: RemoteBinary::default(),
        naming: HostNaming::Destination,
    }
}

/// Polls `feed` at the time `now` until an `Ended` event arrives.
///
/// Gives all of the events, and panics with them after `EVENT_WAIT`.
fn poll_until_end(feed: &mut Feed, now: Instant) -> Vec<Event> {
    let deadline = Instant::now() + EVENT_WAIT;
    let mut events = Vec::new();
    while Instant::now() < deadline {
        let batch = feed.poll(now);
        let ended = batch
            .iter()
            .any(|event| matches!(event, Event::Ended { .. }));
        events.extend(batch);
        if ended {
            return events;
        }
        std::thread::sleep(POLL_PAUSE);
    }
    panic!("no end within {EVENT_WAIT:?}: {events:?}");
}

/// The number of starts that a fake wrote into `starts`.
fn start_count(starts: &Path) -> usize {
    fs::read_to_string(starts).map_or(0, |text| text.lines().count())
}

/// The script line that adds one start to the file `starts`.
fn count_start(starts: &Path) -> String {
    format!("printf 'x\\n' >> {}", quoted(starts))
}

#[test]
fn a_feed_waits_the_delay_of_the_backoff_after_each_end() {
    let scratch = Scratch::new();
    let starts = scratch.path("starts");
    let fake = scratch.script("ssh", &format!("{}\nexit 3", count_start(&starts)));
    warm();
    let mut feed = Feed::new(&fake, remote(), interval());
    let first_end = Instant::now();

    let events = poll_until_end(&mut feed, first_end);
    assert_eq!(
        events,
        [Event::Ended {
            reason: EXIT_3.to_owned()
        }]
    );
    assert_eq!(start_count(&starts), 1);

    assert!(feed
        .poll(first_end + FIRST_RETRY_DELAY - JUST_BEFORE)
        .is_empty());
    assert_eq!(start_count(&starts), 1);
    let second_end = first_end + FIRST_RETRY_DELAY;
    poll_until_end(&mut feed, second_end);
    assert_eq!(start_count(&starts), 2);

    let doubled = FIRST_RETRY_DELAY * 2;
    assert!(feed.poll(second_end + doubled - JUST_BEFORE).is_empty());
    assert_eq!(start_count(&starts), 2);
    poll_until_end(&mut feed, second_end + doubled);
    assert_eq!(start_count(&starts), 3);
}

#[test]
fn a_sample_sets_the_delay_of_the_feed_back() {
    let scratch = Scratch::new();
    let starts = scratch.path("starts");
    let fake = scratch.script(
        "ssh",
        &format!(
            "{}\nif [ $(( $(wc -l < {}) )) -ge 2 ]; then\n  exec {} --stream --count 1 --interval {INTERVAL}\nfi\nexit 3",
            count_start(&starts),
            quoted(&starts),
            glance()
        ),
    );
    warm();
    let mut feed = Feed::new(&fake, remote(), interval());
    let first_end = Instant::now();
    poll_until_end(&mut feed, first_end);

    let second_end = first_end + FIRST_RETRY_DELAY;
    let events = poll_until_end(&mut feed, second_end);
    assert_eq!(sample_count(&events), 1, "{events:?}");

    // Without the reset, the delay after the second end is 10 seconds.
    assert!(feed
        .poll(second_end + FIRST_RETRY_DELAY - JUST_BEFORE)
        .is_empty());
    poll_until_end(&mut feed, second_end + FIRST_RETRY_DELAY);
    assert_eq!(start_count(&starts), 3);
}

#[test]
fn a_program_that_does_not_start_ends_at_once_and_waits_the_backoff() {
    let scratch = Scratch::new();
    let missing = scratch.path("no-such-ssh");
    let mut feed = Feed::new(&missing, remote(), interval());
    let now = Instant::now();
    let events = feed.poll(now);
    assert_eq!(events.len(), 1, "{events:?}");
    let Event::Ended { reason } = &events[0] else {
        panic!("{events:?}");
    };
    assert!(
        reason.starts_with(&format!("cannot start {}: ", missing.display())),
        "{reason}"
    );
    assert!(feed.poll(now + FIRST_RETRY_DELAY - JUST_BEFORE).is_empty());
    assert_eq!(feed.poll(now + FIRST_RETRY_DELAY).len(), 1);
}

#[test]
fn a_stop_of_a_second_host_kills_and_reaps_the_child() {
    let scratch = Scratch::new();
    let pid_file = scratch.path("pid.txt");
    let fake = scratch.script(
        "ssh",
        &format!(
            "echo $$ > {}\nexec {} --stream --count 240 --interval {INTERVAL}",
            quoted(&pid_file),
            glance()
        ),
    );
    warm();
    let mut hosts =
        Bands::new(vec![live_host(&fake, DESTINATION, HostNaming::Destination)]).unwrap();
    update_until(&mut hosts, |hosts| !hosts[0].view().history().is_empty());
    let pid = fs::read_to_string(&pid_file).expect("the pid file");
    hosts.iter_mut().for_each(LiveHost::stop);
    let output = childenv::fixture_command("ps")
        .args(["-p", pid.trim(), "-o", "pid="])
        .output()
        .expect("ps starts");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "",
        "the child {pid} still exists"
    );
}

/// The reason that the fake of the host that fails gives.
const REFUSED: &str = "ssh: connect to host alpha port 22: Connection refused";

/// One line of `glance --stream` on the host `host`, with `percent` of the
/// memory in use.
fn stream_line(host: &str, percent: u8) -> String {
    format!(
        "{{\"host\":\"{host}\",\"user\":0.25,\"system\":0.25,\"idle\":0.5,\
         \"pressure_level\":\"normal\",\"pressure_level_raw\":1,\"pressure_percent\":{percent}}}"
    )
}

/// The line of [`stream_line`] from a `glance` that also sends its load, `load`, and
/// its 2 cores.
fn stream_line_with_load(host: &str, percent: u8, load: f64) -> String {
    let older = stream_line(host, percent);
    let start = older.strip_suffix('}').expect("an object");
    format!("{start},\"load_1m\":{load},\"cores\":2}}")
}

/// The sample that `line` holds.
fn sample_in(line: &str) -> Sample {
    match parse_line(line) {
        Ok(StreamLine::Sample { sample, .. }) => sample,
        other => panic!("not a sample: {other:?}"),
    }
}

/// The sample that [`stream_line`] holds.
fn sample_of(percent: u8) -> Sample {
    sample_in(&stream_line("x", percent))
}

/// The script line that prints `line`.
fn print(line: &str) -> String {
    format!("printf '%s\\n' {}", shellquote::shell_quote(line))
}

/// The script lines that wait until the test makes the file `path`. The wait has
/// a limit, so a script that outlives its test ends by itself.
fn wait_for_file(path: &Path) -> String {
    format!(
        "turns=0\nwhile [ ! -e {} ] && [ $turns -lt 6000 ]; do\n  sleep 0.1\n  turns=$((turns + 1))\ndone",
        quoted(path)
    )
}

/// The second host `destination`, whose connections `program` starts.
fn live_host(program: &Path, destination: &str, naming: HostNaming) -> LiveHost<Reader> {
    let remote = Remote {
        destination: destination.parse().expect("a destination"),
        naming,
        ..remote()
    };
    LiveHost::remote(program, remote, interval(), COLUMNS.into())
}

/// Updates each host again and again until `done` is true for the hosts. The
/// time of the updates does not move, so no connection starts again.
fn update_until(hosts: &mut Bands<LiveHost<Reader>>, done: impl Fn(&[&LiveHost<Reader>]) -> bool) {
    let now = Instant::now();
    let deadline = now + EVENT_WAIT;
    while !done(&hosts.iter().collect::<Vec<_>>()) {
        assert!(Instant::now() < deadline, "no end of the wait: {hosts:?}");
        std::thread::sleep(POLL_PAUSE);
        for host in hosts.iter_mut() {
            host.update(now);
        }
    }
}

/// The first host gives one sample and fails. The second host gives its last
/// sample after that failure.
#[test]
fn one_host_fails_and_the_other_host_continues() {
    let scratch = Scratch::new();
    let failure_is_seen = scratch.path("failure-is-seen");
    let fails = scratch.script(
        "ssh-fails",
        &format!(
            "{}\n{} >&2\nexit 255",
            print(&stream_line("alpha-name", 90)),
            print(REFUSED)
        ),
    );
    let works = scratch.script(
        "ssh-works",
        &format!(
            "{}\n{}\n{}\n{}\nexec sleep {}",
            print(&stream_line("beta-name", 10)),
            print(&stream_line("beta-name", 20)),
            wait_for_file(&failure_is_seen),
            print(&stream_line("beta-name", 30)),
            testwait::PARTNER_LIFE.as_secs()
        ),
    );
    let mut hosts = Bands::new(vec![
        live_host(&fails, "alpha", HostNaming::Destination),
        live_host(&works, "beta", HostNaming::Reported),
    ])
    .expect("two bands");

    update_until(&mut hosts, |hosts| hosts[0].view().error().is_some());
    fs::write(&failure_is_seen, "").expect("the file is made");
    update_until(&mut hosts, |hosts| hosts[1].view().history().len() >= THREE);

    let samples = hosts.map(|host| host.view().history().iter().collect::<Vec<_>>());
    let expected = [&[90][..], &[10, 20, 30]].map(|host| host.iter().map(|&p| sample_of(p)));
    assert_eq!(
        samples,
        Bands::new(expected.map(Iterator::collect).to_vec()).expect("two bands")
    );
    let errors = hosts.map(|host| host.view().error());
    assert_eq!(errors, Bands::new(vec![Some(REFUSED), None]).unwrap());
    let names = hosts.map(|host| host.origin().host);
    assert_eq!(names, Bands::new(vec!["alpha", "beta-name"]).unwrap());
}

/// The outside of a run that waits only until the run says `lines` lines. It
/// keeps the packets of the last frame.
#[derive(Default)]
struct UntilLines {
    lines: usize,
    /// The file that the second line makes, for a fake that waits for that line.
    second_line_is_said: Option<PathBuf>,
    said: Vec<String>,
    last_frame: Vec<Vec<u8>>,
}

impl Outside for UntilLines {
    fn send(&mut self, packets: &[Vec<u8>]) -> std::io::Result<()> {
        self.last_frame = packets.to_vec();
        Ok(())
    }

    fn wait(&mut self, _gap: Duration) {
        if self.said.len() < self.lines {
            std::thread::sleep(POLL_PAUSE);
        }
    }

    fn say(&mut self, line: &str) {
        self.said.push(line.to_owned());
        if let (2, Some(file)) = (self.said.len(), &self.second_line_is_said) {
            fs::write(file, "").expect("the file is made");
        }
    }
}

/// The number of frames of the run below. Each frame has 5 waits of
/// [`POLL_PAUSE`] until the run says the lines that the test waits for, so the
/// frames last at least [`EVENT_WAIT`] when a line does not come.
const FRAMES: u64 = 600;

/// Runs [`FRAMES`] frames of `hosts`.
fn run_frames(outside: &mut UntilLines, hosts: &mut Bands<LiveHost<Reader>>) {
    sender::run(
        outside,
        hosts,
        &sender::Settings {
            address: &"192.0.2.10".parse().expect("an address"),
            // One interval is the first delay of the backoff.
            interval: "5".parse().expect("an interval"),
            count: Some(FRAMES),
        },
    );
}

/// The line of the host `alpha`, whose connection ended for [`REFUSED`].
fn refused_line() -> String {
    format!(
        "cannot read alpha: {REFUSED}. The frame of its charts is red until a sample arrives. \
         glance tries again by itself. If the failure stays, make sure that ssh logs in to \
         alpha with a key and asks for nothing, and that glance is on that host. \
         --remote-binary gives its path there."
    )
}

/// The end of the line of the host `alpha`, which printed a line that is not a
/// line of `glance --stream`.
const STEP_FOR_A_BAD_LINE: &str = " ssh works, and glance reads each next line. If the failure \
     stays, install the same version of glance on this host and on alpha, and make sure that the \
     shell of alpha prints no text when ssh runs a command.";

/// The first connection fails, and the second one gives a sample. The band then
/// shows the name that the host reports, and its load in the color of its own cores.
/// The lines name the destination.
#[test]
fn a_host_that_comes_back_says_one_line_at_the_start_and_one_at_the_end() {
    let scratch = Scratch::new();
    let line = stream_line_with_load("alpha-name", 10, 3.9);
    let starts = scratch.path("starts");
    let fake = scratch.script(
        "ssh",
        &format!(
            "{}\nif [ $(( $(wc -l < {}) )) -ge 2 ]; then\n  {}\n  exec sleep {}\nfi\n{} >&2\nexit 255",
            count_start(&starts),
            quoted(&starts),
            print(&line),
            testwait::PARTNER_LIFE.as_secs(),
            print(REFUSED)
        ),
    );
    let mut hosts = Bands::new(vec![live_host(&fake, "alpha", HostNaming::Reported)]).unwrap();
    let mut outside = UntilLines {
        lines: 2,
        ..UntilLines::default()
    };
    run_frames(&mut outside, &mut hosts);
    let said = outside.said;
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(said[0], refused_line());
    assert_eq!(said[1], "the samples of alpha arrive again.");
    assert_eq!(start_count(&starts), 2);
    let samples = hosts.map(|host| host.view().history().iter().collect::<Vec<_>>());
    assert_eq!(samples, Bands::new(vec![vec![sample_in(&line)]]).unwrap());
    let frame = Frame::draw(&hosts.map(|host| Band {
        name: "alpha-name",
        history: host.view().history(),
        load: Load::new(3.9, NonZeroU32::MIN.saturating_add(1)),
        failed: false,
    }));
    let expected = glance::ddp::packets(frame.rgb());
    assert!(outside.last_frame == expected, "the band is not correct");
}

/// The one line that a run says for the host `alpha`, which prints `line` and
/// then continues to run.
fn line_of_a_host_that_prints(line: &str) -> String {
    let scratch = Scratch::new();
    let fake = scratch.script(
        "ssh",
        &format!(
            "{}\nexec sleep {}",
            print(line),
            testwait::PARTNER_LIFE.as_secs()
        ),
    );
    let mut hosts = Bands::new(vec![live_host(&fake, "alpha", HostNaming::Destination)]).unwrap();
    let mut outside = UntilLines {
        lines: 1,
        ..UntilLines::default()
    };
    run_frames(&mut outside, &mut hosts);
    let mut said = outside.said;
    assert_eq!(said.len(), 1, "{said:?}");
    said.remove(0)
}

/// The connection did not stop in these two cases, so the line must not send the
/// person to the connection.
#[test]
fn the_next_step_of_a_failed_host_fits_what_failed() {
    let read = line_of_a_host_that_prints(r#"{"host":"alpha-name","error":"cannot read x: y"}"#);
    assert_eq!(
        read,
        "cannot read alpha: cannot read x: y. The frame of its charts is red until a sample \
         arrives. ssh works, and glance on alpha reads again after each interval. If the failure \
         stays, make sure that alpha lets glance read that value."
    );

    let line = line_of_a_host_that_prints("Welcome to alpha");
    assert!(
        line.starts_with("cannot read alpha: the line is not JSON: "),
        "{line}"
    );
    assert!(line.ends_with(STEP_FOR_A_BAD_LINE), "{line}");
}

/// The first connection ends. The second one prints the line of a different
/// version of glance, and ends after the run said that line. So the first cause
/// comes back before the third connection gives a sample.
#[test]
fn a_failure_says_the_next_step_of_each_cause_one_time() {
    let scratch = Scratch::new();
    let starts = scratch.path("starts");
    let second_line_is_said = scratch.path("second-line-is-said");
    let other_version = stream_line("alpha-name", 10).replace("\"system\":0.25,", "");
    let fake = scratch.script(
        "ssh",
        &format!(
            "{}\ncase $(( $(wc -l < {}) )) in\n1) ;;\n2)\n{}\n{}\n;;\n*)\n{}\nexec sleep {}\n;;\nesac\n\
             {} >&2\nexit 255",
            count_start(&starts),
            quoted(&starts),
            print(&other_version),
            wait_for_file(&second_line_is_said),
            print(&stream_line("alpha-name", 10)),
            testwait::PARTNER_LIFE.as_secs(),
            print(REFUSED)
        ),
    );
    let mut hosts = Bands::new(vec![live_host(&fake, "alpha", HostNaming::Destination)]).unwrap();
    let mut outside = UntilLines {
        lines: 3,
        second_line_is_said: Some(second_line_is_said),
        ..UntilLines::default()
    };
    run_frames(&mut outside, &mut hosts);
    let said = outside.said;
    assert_eq!(said.len(), 3, "{said:?}");
    assert_eq!(said[0], refused_line());
    assert!(said[1].starts_with("cannot read alpha: "), "{said:?}");
    assert!(said[1].ends_with(STEP_FOR_A_BAD_LINE), "{said:?}");
    assert_eq!(said[2], "the samples of alpha arrive again.");
    assert_eq!(start_count(&starts), 3);
}
