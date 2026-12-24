//! `glance` — a light macOS menu bar monitor of the CPU share and the memory
//! pressure.

#![deny(unsafe_code)]

use std::ffi::OsString;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::io::{self, Write};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket};
use std::num::NonZeroU32;
use std::process::ExitCode;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::time::Duration;

use buildinfo::version_string;
use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use glance::connection::{Destination, HostNaming, Remote, RemoteBinary, DEFAULT_REMOTE_BINARY};
use glance::flags;
use glance::interval::Interval;
#[cfg(target_os = "macos")]
use glance::launch::{self, Mode, Settings};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::live::LiveHost;
use glance::matrix::Bands;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::reader::Reader;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::sample::{Reading, Sample};
use glance::selection::Selection;
use glance::sender::Address;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::sender::{self, Outside};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::text::{error_json, sample_json};

/// The one-line description that `--help` shows.
const ABOUT: &str = "A light menu bar monitor of the CPU share and the memory pressure";

/// The text that `--help` shows after the options.
const AFTER_HELP: &str = "\
Without --matrix, each target has one status item: this Mac, and each
destination of --host. When the status item of the target runs already,
glance stops it and starts no new one. Thus a second run of the same command
closes the status item.
A new status item runs in the background, and glance returns to the shell
when it is up. -f keeps the status item in the foreground.
--sample, --stream, and --matrix never stop a status item.
On Linux, only --sample, --stream, and --matrix work. A Mac shows the charts
of a Linux host with --host.";

/// The text that `glance` gives on a platform other than macOS and Linux.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const UNSUPPORTED_PLATFORM: &str = "glance supports macOS only.";

/// The exit code on a platform other than macOS and Linux.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
const EXIT_UNSUPPORTED: u8 = 1;

/// The text of a run on Linux that needs the status item: a run with no
/// `--sample`, no `--stream`, and no `--matrix`, also with `--host`.
#[cfg(target_os = "linux")]
const STATUS_ITEM_NEEDS_MACOS: &str = "glance: the status item needs macOS. \
On Linux, glance --sample, glance --stream, and glance --matrix work. \
To see the charts of this host, run glance --host with its SSH destination on a Mac.";

/// The exit code of a run on Linux that needs the status item.
#[cfg(target_os = "linux")]
const EXIT_STATUS_ITEM_NEEDS_MACOS: u8 = 1;

/// The exit code of a failed read of the kernel.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const EXIT_READ_FAILED: u8 = 1;

/// The exit code of a failed write of the stream.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const EXIT_WRITE_FAILED: u8 = 1;

/// The exit code of a run of `--matrix` that cannot start: the address does not
/// resolve, or this host gives no socket.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const EXIT_NO_MATRIX: u8 = 1;

/// The group of the modes that `--count` can stop.
const COUNTED: &str = "counted";

/// The modes that show no second host. Each flag that needs `--host` names them
/// as conflicts, because clap drops `requires = "host"` when one is present.
const NO_HOST_MODES: [&str; 2] = ["sample", "stream"];

/// The command line of `glance`.
#[derive(Parser)]
#[command(name = "glance", version = version_string!(), about = ABOUT, after_help = AFTER_HELP)]
struct Cli {
    /// The time between two samples, in seconds, at least 0.25.
    #[arg(long = flags::INTERVAL, value_name = "SECONDS", default_value_t = Interval::DEFAULT)]
    interval: Interval,

    /// Take two readings one interval apart, print one JSON object, and stop.
    #[arg(long)]
    sample: bool,

    /// Print one JSON line for each interval until the standard output closes.
    #[arg(long, conflicts_with = "sample", group = COUNTED)]
    stream: bool,

    /// Stop after N lines of --stream, or after N frames of --matrix.
    #[arg(long, value_name = "N", requires = COUNTED)]
    count: Option<u64>,

    /// Show the charts of this host, or of the hosts of --host, on a WLED LED
    /// matrix of 64x64 pixels, on macOS or on Linux. The matrix shows from 1 to 3
    /// hosts, with one band for each host. The band of a host that glance cannot
    /// read has a red frame, and the other bands continue. glance sends the frames
    /// through DDP until you stop it. ADDRESS is a host or host:port, and the
    /// default port is 4048.
    #[arg(
        long,
        value_name = "ADDRESS",
        group = COUNTED,
        conflicts_with_all = ["sample", "stream", "foreground", "spawned_copy"]
    )]
    matrix: Option<Address>,

    /// Show the charts of a second host: a Mac or a Linux host. glance opens
    /// one ssh connection to DESTINATION and runs `glance --stream` there.
    /// The charts name the host DESTINATION, as you typed it. With --matrix,
    /// --host can occur more than one time, and the matrix shows only those
    /// hosts. The bands are in the order of the command line, from the top.
    #[arg(
        long = flags::HOST,
        value_name = "DESTINATION",
        conflicts_with_all = NO_HOST_MODES
    )]
    host: Vec<Destination>,

    /// Show this host too, in the top band, above the hosts of --host. Needs
    /// --matrix and --host.
    // `Selection` holds that rule, because its message tells the limit of the
    // matrix, and clap has no message of our own for `requires`.
    #[arg(long)]
    local: bool,

    /// Put the CPU chart of one host above its memory chart on the matrix. Each
    /// chart is then as wide as the matrix and shows the last 62 samples, not 30,
    /// but it has 30 rows, not 62. Shows one host: this host, or the host of one
    /// --host. Needs --matrix.
    // `Selection` holds these rules. clap has no message of our own for them, and
    // it drops `requires = "matrix"` beside a mode that conflicts with --matrix.
    #[arg(long)]
    wide: bool,

    /// The path of glance on each host of --host. A leading ~/ names the home
    /// directory of the remote user, so put quotes around it.
    #[arg(
        long = flags::REMOTE_BINARY,
        value_name = "PATH",
        requires = "host",
        conflicts_with_all = NO_HOST_MODES,
        default_value = DEFAULT_REMOTE_BINARY
    )]
    remote_binary: RemoteBinary,

    /// Show the name that each host of --host reports, as `hostname -s` gives it
    /// there, in place of DESTINATION. Before the first line arrives, the
    /// charts show DESTINATION. Needs --host.
    #[arg(long = flags::RESOLVE, requires = "host", conflicts_with_all = NO_HOST_MODES)]
    resolve: bool,

    /// Run the status item in this process, which keeps the terminal until
    /// the status item stops. Give it to a LaunchAgent. With no -f, glance
    /// starts the status item in the background and returns to the shell.
    #[arg(short, long, conflicts_with_all = ["stream", "sample"])]
    foreground: bool,

    /// The mark of the copy that a background start makes. A person never
    /// gives it.
    #[arg(
        long = flags::SPAWNED_COPY,
        hide = true,
        conflicts_with_all = ["stream", "sample", "foreground"]
    )]
    spawned_copy: bool,

    /// End the status item this many seconds after it is up. The tests give
    /// it to each status item that they start, so that a status item that a
    /// failed test leaves behind ends by itself.
    #[arg(long = flags::EXIT_AFTER, hide = true, value_name = "SECONDS")]
    exit_after: Option<NonZeroU32>,
}

impl Cli {
    /// The second hosts of this command line, in its order. `--remote-binary` and
    /// `--resolve` apply to each one.
    fn remotes(&self) -> Vec<Remote> {
        let naming = if self.resolve {
            HostNaming::Reported
        } else {
            HostNaming::Destination
        };
        let remote = |destination: &Destination| Remote {
            destination: destination.clone(),
            remote_binary: self.remote_binary.clone(),
            naming,
        };
        self.host.iter().map(remote).collect()
    }
}

/// Reads the flags from the command line `arguments`, and the hosts that they
/// select, from the top band. `None` is this host.
///
/// # Errors
///
/// Returns the usage error of clap, also for a selection that clap accepts and
/// [`Selection::hosts`] refuses.
fn parse<A>(
    arguments: impl IntoIterator<Item = A>,
) -> Result<(Cli, Bands<Option<Remote>>), clap::Error>
where
    A: Into<OsString> + Clone,
{
    let cli = Cli::try_parse_from(arguments)?;
    let selection = Selection {
        matrix: cli.matrix.is_some(),
        local: cli.local,
        wide: cli.wide,
        remotes: cli.remotes(),
    };
    match selection.hosts() {
        Ok(hosts) => Ok((cli, hosts)),
        Err(error) => Err(Cli::command().error(ErrorKind::ArgumentConflict, error)),
    }
}

fn main() -> ExitCode {
    match parse(std::env::args_os()) {
        Ok((cli, hosts)) => run(cli, &hosts),
        Err(error) => error.exit(),
    }
}

/// Runs `glance` on macOS.
#[cfg(target_os = "macos")]
fn run(cli: Cli, hosts: &Bands<Option<Remote>>) -> ExitCode {
    if cli.sample {
        return sample(cli.interval);
    }
    if cli.stream {
        return stream(cli.interval, cli.count);
    }
    if let Some(address) = &cli.matrix {
        return matrix(address, hosts, cli.interval, cli.count);
    }
    let remote = cli.remotes().into_iter().next();
    let mode = if cli.spawned_copy {
        Mode::SpawnedCopy
    } else if cli.foreground {
        Mode::Foreground
    } else {
        Mode::Background
    };
    launch::run(
        mode,
        Settings {
            interval: cli.interval,
            remote,
            exit_after: cli.exit_after,
        },
    )
}

/// Takes two readings one interval apart and prints the sample as JSON.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn sample(interval: Interval) -> ExitCode {
    let reader = Reader::new();
    let readings = reader.read().and_then(|first| {
        std::thread::sleep(interval.duration());
        reader.read().map(|second| (first, second))
    });
    match readings {
        Ok((first, second)) => {
            let sample = Sample::between(&first, &second);
            println!("{}", sample_json(reader.host_name(), &sample));
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("glance: {error}");
            ExitCode::from(EXIT_READ_FAILED)
        }
    }
}

/// Prints one JSON line for each interval, at most `count` lines.
///
/// The stream takes a reading at the start. After each interval, it takes a
/// reading again and prints the sample between the last two good readings. A
/// failed read prints an error line, and the stream continues. A closed
/// standard output stops the stream with status 0 and no text.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn stream(interval: Interval, count: Option<u64>) -> ExitCode {
    let reader = Reader::new();
    let host = reader.host_name();
    let mut previous: Option<Reading> = None;
    let mut written: u64 = 0;
    let mut first = true;
    loop {
        if count.is_some_and(|limit| written >= limit) {
            return ExitCode::SUCCESS;
        }
        let line = if first {
            first = false;
            match reader.read() {
                Ok(reading) => {
                    previous = Some(reading);
                    None
                }
                Err(error) => Some(error_json(host, &error.to_string())),
            }
        } else {
            std::thread::sleep(interval.duration());
            match reader.read() {
                Ok(reading) => {
                    let line = previous
                        .as_ref()
                        .map(|earlier| sample_json(host, &Sample::between(earlier, &reading)));
                    previous = Some(reading);
                    line
                }
                Err(error) => Some(error_json(host, &error.to_string())),
            }
        };
        if let Some(line) = line {
            if let Err(error) = write_line(&line) {
                return end_of_failed_write(&error);
            }
            written += 1;
        }
    }
}

/// Writes one line to the standard output and flushes it at once.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn write_line(line: &str) -> io::Result<()> {
    let mut out = io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()
}

/// Gives the exit code for a failed write of the stream.
///
/// A closed pipe is the normal end of a stream, so it prints nothing.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn end_of_failed_write(error: &io::Error) -> ExitCode {
    if error.kind() == io::ErrorKind::BrokenPipe {
        return ExitCode::SUCCESS;
    }
    eprintln!("glance: cannot write the stream: {error}");
    ExitCode::from(EXIT_WRITE_FAILED)
}

/// The network and the terminal of this host, for the run of `--matrix`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
struct ThisHost {
    /// The socket is not connected to the matrix. A connected socket gives the
    /// ICMP answer to one packet as the error of a later send, and that send
    /// sends nothing. When the answer comes after the end of the frame, each
    /// second frame is lost.
    socket: UdpSocket,
    matrix: SocketAddr,
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl Outside for ThisHost {
    fn send(&mut self, packets: &[Vec<u8>]) -> io::Result<()> {
        packets
            .iter()
            .try_for_each(|packet| self.socket.send_to(packet, self.matrix).map(drop))
    }

    fn wait(&mut self, gap: Duration) {
        std::thread::sleep(gap);
    }

    fn say(&mut self, line: &str) {
        // A standard error that is closed must not stop the charts, so the run
        // drops the error of this write. `eprintln!` panics on it.
        let _ = writeln!(io::stderr().lock(), "glance: {line}");
    }
}

/// Opens each host of a matrix. `None` is this host. The history of each one holds
/// as many samples as its band shows.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn live_hosts(hosts: &Bands<Option<Remote>>, interval: Interval) -> Bands<LiveHost<Reader>> {
    hosts.map(|host| LiveHost::open(host.clone(), interval, hosts.columns()))
}

/// Shows the charts of `hosts` on the LED matrix at `address`, for at most `count`
/// frames. The hosts are in the order of the bands from the top, and `None` is
/// this host.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn matrix(
    address: &Address,
    hosts: &Bands<Option<Remote>>,
    interval: Interval,
    count: Option<u64>,
) -> ExitCode {
    let matrix = match address.resolve() {
        Ok(matrix) => matrix,
        Err(error) => {
            eprintln!(
                "glance: cannot resolve the address {} of the matrix: {error}. \
                 Make sure that the name is correct, or give the IP address of the matrix.",
                address.host()
            );
            return ExitCode::from(EXIT_NO_MATRIX);
        }
    };
    // A socket sends only to addresses of its own family.
    let any_address: IpAddr = if matrix.is_ipv4() {
        Ipv4Addr::UNSPECIFIED.into()
    } else {
        Ipv6Addr::UNSPECIFIED.into()
    };
    let socket = match UdpSocket::bind((any_address, 0)) {
        Ok(socket) => socket,
        Err(error) => {
            eprintln!(
                "glance: cannot open a UDP socket to send to {matrix}: {error}. \
                 Make sure that this host lets glance use the network, and run glance again."
            );
            return ExitCode::from(EXIT_NO_MATRIX);
        }
    };
    sender::run(
        &mut ThisHost { socket, matrix },
        &mut live_hosts(hosts, interval),
        &sender::Settings {
            address,
            interval,
            count,
        },
    );
    ExitCode::SUCCESS
}

/// Runs `glance` on Linux, where only `--sample`, `--stream`, and `--matrix`
/// work.
///
/// A Linux host has no status item. A Mac shows its charts with
/// `glance --host`, which runs `glance --stream` on the Linux host.
#[cfg(target_os = "linux")]
fn run(cli: Cli, hosts: &Bands<Option<Remote>>) -> ExitCode {
    if cli.sample {
        return sample(cli.interval);
    }
    if cli.stream {
        return stream(cli.interval, cli.count);
    }
    if let Some(address) = &cli.matrix {
        return matrix(address, hosts, cli.interval, cli.count);
    }
    eprintln!("{STATUS_ITEM_NEEDS_MACOS}");
    ExitCode::from(EXIT_STATUS_ITEM_NEEDS_MACOS)
}

/// Refuses to run on a platform other than macOS and Linux.
///
/// The refusal comes after clap parses the command line, so `--version` and
/// `--help` work on every platform.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn run(_cli: Cli, _hosts: &Bands<Option<Remote>>) -> ExitCode {
    eprintln!("{UNSUPPORTED_PLATFORM}");
    ExitCode::from(EXIT_UNSUPPORTED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_interval_is_the_constant_of_the_interval_module() {
        let cli = Cli::try_parse_from(["glance"]).unwrap();
        assert_eq!(cli.interval, Interval::DEFAULT);
    }

    #[test]
    fn host_with_no_remote_binary_takes_the_default_of_the_connection_module() {
        let cli = Cli::try_parse_from(["glance", "--host", "m1-ts"]).unwrap();
        assert_eq!(cli.host, ["m1-ts".parse().unwrap()]);
        assert_eq!(cli.remote_binary, RemoteBinary::default());
    }

    #[test]
    fn host_takes_the_remote_binary_that_the_user_gives() {
        let cli = Cli::try_parse_from([
            "glance",
            "--host",
            "m1-ts",
            "--remote-binary",
            "~/bin/glance",
        ])
        .unwrap();
        assert_eq!(cli.remote_binary.as_str(), "~/bin/glance");
    }

    /// Parses the arguments that a background start gives to its copy of
    /// `settings`, as the copy parses them.
    #[cfg(target_os = "macos")]
    fn parse_child(settings: &Settings) -> Cli {
        let arguments = launch::child_arguments(settings);
        super::parse(std::iter::once("glance".to_owned()).chain(arguments))
            .expect("the copy parses its arguments")
            .0
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_copy_of_a_local_start_gets_the_same_settings() {
        let interval: Interval = "0.25".parse().unwrap();
        let cli = parse_child(&Settings {
            interval,
            remote: None,
            exit_after: None,
        });
        assert!(cli.spawned_copy);
        assert!(!cli.foreground);
        assert_eq!(cli.interval, interval);
        assert_eq!(cli.exit_after, None);
        assert_eq!(cli.remotes(), []);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_copy_of_a_host_start_gets_the_same_settings() {
        let remote = Remote {
            destination: "tim@m1-ts".parse().unwrap(),
            remote_binary: "-odd bin/glance".parse().unwrap(),
            naming: HostNaming::Destination,
        };
        let cli = parse_child(&Settings {
            interval: Interval::DEFAULT,
            remote: Some(remote.clone()),
            exit_after: NonZeroU32::new(7),
        });
        assert!(cli.spawned_copy);
        assert_eq!(cli.exit_after, NonZeroU32::new(7));
        assert_eq!(cli.remotes(), [remote]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_copy_of_a_resolve_start_gets_the_same_settings() {
        let remote = Remote {
            destination: "tim@m1-ts".parse().unwrap(),
            remote_binary: "-odd bin/glance".parse().unwrap(),
            naming: HostNaming::Reported,
        };
        let cli = parse_child(&Settings {
            interval: Interval::DEFAULT,
            remote: Some(remote.clone()),
            exit_after: NonZeroU32::new(7),
        });
        assert_eq!(cli.remotes(), [remote]);
    }

    /// Parses `glance` with `arguments`.
    fn parse(arguments: &[&str]) -> Result<Cli, clap::Error> {
        Ok(super::parse(std::iter::once(&"glance").chain(arguments))?.0)
    }

    /// Parses `glance --matrix` with `arguments`, and gives the hosts from the top
    /// band.
    fn matrix_hosts(arguments: &[&str]) -> Result<Vec<Option<Remote>>, clap::Error> {
        let matrix = ["glance", "--matrix", "wled.local"];
        let (_, hosts) = super::parse(matrix.iter().chain(arguments))?;
        Ok(hosts.iter().cloned().collect())
    }

    /// The hosts `names` with the default binary. `None` is this host.
    fn hosts(names: &[Option<&str>], naming: HostNaming) -> Vec<Option<Remote>> {
        let host = |name: &Option<&str>| {
            name.map(|destination| Remote {
                destination: destination.parse().unwrap(),
                remote_binary: RemoteBinary::default(),
                naming,
            })
        };
        names.iter().map(host).collect()
    }

    #[test]
    fn a_matrix_shows_this_host_first_and_then_each_host_in_its_order() {
        let cases: [(&[&str], &[Option<&str>]); 6] = [
            (&[], &[None]),
            (&["--host", "b"], &[Some("b")]),
            (&["--host", "b", "--host", "a"], &[Some("b"), Some("a")]),
            (
                &["--host", "c", "--host", "a", "--host", "b"],
                &[Some("c"), Some("a"), Some("b")],
            ),
            (&["--host", "b", "--local"], &[None, Some("b")]),
            (
                &["--host", "b", "--host", "a", "--local"],
                &[None, Some("b"), Some("a")],
            ),
        ];
        for (arguments, names) in cases {
            let shown = matrix_hosts(arguments).unwrap_or_else(|e| panic!("{arguments:?}: {e}"));
            assert_eq!(
                shown,
                hosts(names, HostNaming::Destination),
                "{arguments:?}"
            );
        }
    }

    /// With `--resolve`, the name of each band is the name that the host reports.
    /// Without it, the name is the destination.
    #[test]
    fn resolve_and_remote_binary_apply_to_each_host_of_a_matrix() {
        let arguments = ["--host", "a", "--host", "b", "--resolve"];
        let shown = matrix_hosts(&arguments).unwrap();
        assert_eq!(shown, hosts(&[Some("a"), Some("b")], HostNaming::Reported));

        let arguments = ["--host", "a", "--host", "b", "--remote-binary", "/x/glance"];
        let shown = matrix_hosts(&arguments).unwrap();
        let binaries = shown.iter().flatten();
        let binaries: Vec<_> = binaries.map(|host| host.remote_binary.as_str()).collect();
        assert_eq!(binaries, ["/x/glance", "/x/glance"]);
    }

    #[test]
    fn a_selection_that_a_matrix_cannot_show_is_a_usage_error_that_tells_the_limit() {
        let matrix = ["--matrix", "wled.local"];
        let [a, b, c, d] = ["a", "b", "c", "d"].map(|host| ["--host", host]);
        let local = ["--local"];
        let cases: [Vec<&str>; 8] = [
            [&matrix[..], &a, &b, &c, &d].concat(),
            [&matrix[..], &local, &a, &b, &c].concat(),
            [&matrix[..], &a, &a].concat(),
            [&matrix[..], &local].concat(),
            [&a[..], &local].concat(),
            local.to_vec(),
            [&a[..], &b].concat(),
            [&["--stream"][..], &local].concat(),
        ];
        for arguments in cases {
            let refused = parse(&arguments).err();
            let refused = refused.unwrap_or_else(|| panic!("{arguments:?} parses"));
            assert_eq!(refused.exit_code(), 2, "{arguments:?}");
            let message = refused.to_string();
            assert!(message.contains("from 1 to 3 hosts"), "{message}");
            assert!(message.contains("Usage: glance"), "{message}");
        }
    }

    /// The hosts of `glance --matrix` with `arguments`, with the layout of their
    /// bands.
    fn matrix_bands(arguments: &[&str]) -> Bands<Option<Remote>> {
        let matrix = ["glance", "--matrix", "wled.local"];
        let parsed = super::parse(matrix.iter().chain(arguments));
        let (_, hosts) = parsed.unwrap_or_else(|error| panic!("{arguments:?}: {error}"));
        hosts
    }

    #[test]
    fn wide_shows_this_host_or_the_host_of_one_host_flag() {
        let [this_host, b] =
            [None, Some("b")].map(|name| hosts(&[name], HostNaming::Destination).remove(0));
        assert_eq!(matrix_bands(&["--wide"]), Bands::wide(this_host.clone()));
        assert_eq!(matrix_bands(&["--wide", "--host", "b"]), Bands::wide(b));
        // Without the flag, the charts stay side by side.
        assert_eq!(matrix_bands(&[]), Bands::new(vec![this_host]).unwrap());
    }

    #[test]
    fn wide_with_more_than_one_host_is_a_usage_error_that_tells_the_limit() {
        let matrix = ["--matrix", "wled.local", "--wide"];
        for hosts in [
            ["--host", "a", "--host", "b"].as_slice(),
            &["--local", "--host", "a"],
        ] {
            let refused = parse(&[&matrix, hosts].concat()).err();
            let refused = refused.unwrap_or_else(|| panic!("{hosts:?} parses"));
            assert_eq!(refused.exit_code(), 2, "{hosts:?}");
            let message = refused.to_string();
            for words in [
                "--wide shows one host, and the flags select 2",
                "Remove --wide, or remove the other hosts",
                "Usage: glance",
            ] {
                assert!(message.contains(words), "{hosts:?}: {message}");
            }
        }
    }

    /// Also with a mode that cannot go with `--matrix`. For such a mode, clap
    /// ignores a `requires` of the flag.
    #[test]
    fn wide_without_a_matrix_is_a_usage_error() {
        let modes: [&[&str]; 5] = [
            &[],
            &["--host", "a"],
            &["--sample"],
            &["--stream"],
            &["--foreground"],
        ];
        for mode in modes {
            let refused = parse(&[&["--wide"], mode].concat()).err();
            let refused = refused.unwrap_or_else(|| panic!("--wide {mode:?} parses"));
            assert_eq!(refused.exit_code(), 2, "{mode:?}");
            let message = refused.to_string();
            assert!(message.contains("--wide needs --matrix"), "{message}");
        }
    }

    /// The columns of the charts and the capacity of the history are one number.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_history_of_each_host_holds_the_samples_that_its_band_shows() {
        let cases: [(&[&str], usize, usize); 4] = [
            (&[], 1, 30),
            (&["--local", "--host", "a", "--host", "b"], 3, 30),
            (&["--wide"], 1, 62),
            (&["--wide", "--host", "a"], 1, 62),
        ];
        for (arguments, count, samples) in cases {
            let hosts = live_hosts(&matrix_bands(arguments), Interval::DEFAULT);
            let capacities = hosts.iter().map(|host| host.view().history().capacity());
            let capacities: Vec<_> = capacities.collect();
            assert_eq!(capacities, vec![samples; count], "{arguments:?}");
        }
    }

    #[test]
    fn a_flag_of_host_needs_a_host_beside_a_matrix() {
        use clap::error::ErrorKind::MissingRequiredArgument;
        for flag in [&["--resolve"][..], &["--remote-binary", "x"]] {
            let refused = matrix_hosts(flag).err().map(|error| error.kind());
            assert_eq!(refused, Some(MissingRequiredArgument), "{flag:?}");
        }
    }

    #[test]
    fn a_matrix_with_no_port_gets_the_port_of_ddp() {
        let cli = parse(&["--matrix", "wled.local"]).unwrap();
        let address = cli.matrix.expect("an address");
        assert_eq!((address.host(), address.port()), ("wled.local", 4048));
        let cli = parse(&["--matrix", "192.0.2.10:5000"]).unwrap();
        let address = cli.matrix.expect("an address");
        assert_eq!((address.host(), address.port()), ("192.0.2.10", 5000));
    }

    #[test]
    fn a_matrix_cannot_go_with_a_different_mode() {
        use clap::error::ErrorKind::ArgumentConflict;
        let modes: [&[&str]; 5] = [
            &["--sample"],
            &["--stream"],
            &["--foreground"],
            &["-f"],
            &["--spawned-copy"],
        ];
        for mode in modes {
            let arguments = [&["--matrix", "wled.local"], mode].concat();
            let refused = parse(&arguments).err().map(|error| error.kind());
            assert_eq!(refused, Some(ArgumentConflict), "{mode:?}");
        }
    }

    #[test]
    fn a_flag_of_host_cannot_go_with_a_mode_that_has_no_host() {
        use clap::error::ErrorKind::ArgumentConflict;
        for flag in [&["--resolve"][..], &["--remote-binary", "x"]] {
            for mode in ["--sample", "--stream"] {
                let refused = parse(&[flag, &[mode]].concat()).err().map(|e| e.kind());
                assert_eq!(refused, Some(ArgumentConflict), "{flag:?} {mode:?}");
            }
        }
    }

    #[test]
    fn count_needs_a_stream_or_a_matrix() {
        use clap::error::ErrorKind::MissingRequiredArgument;
        let refused = parse(&["--count", "3"]).err().map(|error| error.kind());
        assert_eq!(refused, Some(MissingRequiredArgument));
        for mode in [&["--stream"][..], &["--matrix", "wled.local"]] {
            let arguments = [&["--count", "3"], mode].concat();
            let cli = parse(&arguments).unwrap_or_else(|error| panic!("{mode:?}: {error}"));
            assert_eq!(cli.count, Some(3), "{mode:?}");
        }
    }

    #[test]
    fn foreground_with_stream_is_a_usage_error() {
        let refused = Cli::try_parse_from(["glance", "--foreground", "--stream"]);
        assert!(refused.is_err(), "the parse took --foreground --stream");
    }

    #[test]
    fn foreground_with_the_mark_of_the_copy_is_a_usage_error() {
        let refused = Cli::try_parse_from(["glance", "--foreground", "--spawned-copy"]);
        assert!(
            refused.is_err(),
            "the parse took --foreground --spawned-copy"
        );
    }
}
