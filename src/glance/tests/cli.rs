#![deny(unsafe_code)]
//! Tests that run the built `glance` binary.

#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::io::{self, BufRead, BufReader, Read};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::net::UdpSocket;
use std::process::Output;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::process::Stdio;

/// The exit code that clap gives for a usage error.
const USAGE_ERROR: i32 = 2;

/// The tolerance of the sum of the three CPU shares.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const SUM_TOLERANCE: f64 = 1e-9;

/// The number of keys in the JSON line of `--sample`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const KEY_COUNT: usize = 7;

/// The variable that makes clap paint its usage errors.
const FORCE_PAINT_VARIABLE: &str = "CLICOLOR_FORCE";

/// The value that turns the paint on.
const FORCE_PAINT_ON: &str = "1";

/// The visible glyphs of `bytes`, with the paint removed. Each read of
/// standard error in this file goes through here. See "Colored Output in
/// Tests" in CLAUDE.md.
fn glyphs(bytes: &[u8]) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(bytes))
}

/// Runs the binary with `args` and returns what it wrote and how it ended.
fn run(args: &[&str]) -> Output {
    childenv::fixture_command(env!("CARGO_BIN_EXE_glance"))
        // The paint is always on, so a read of stderr that skips `glyphs`
        // fails in every run, not only under the hook.
        .env(FORCE_PAINT_VARIABLE, FORCE_PAINT_ON)
        .args(args)
        .output()
        .expect("the glance binary starts")
}

/// Each pair of a level name and a raw level that a sample of this host can
/// give.
///
/// A Linux kernel that gives no pressure text gives the unknown level, raw 0.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn expected_levels() -> Vec<(&'static str, i64)> {
    let known = [("normal", 1), ("warn", 2), ("critical", 4)];
    let no_pressure_text = cfg!(target_os = "linux")
        && std::fs::read_to_string(glance::procfs::PRESSURE_PATH).is_err();
    let unknown = ("unknown", i64::from(glance::procfs::RAW_UNKNOWN));
    known
        .into_iter()
        .chain(no_pressure_text.then_some(unknown))
        .collect()
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn sample_prints_one_json_line() {
    let output = run(&["--sample", "--interval", "0.25"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(stdout.ends_with('\n'), "{stdout:?}");
    assert_eq!(stdout.lines().count(), 1, "{stdout:?}");
    let value: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is JSON");
    assert_eq!(value.as_object().expect("an object").len(), KEY_COUNT);
    let host = value["host"].as_str().expect("host");
    assert!(!host.is_empty() && !host.contains('.'), "{host}");
    let fraction = |key: &str| {
        let number = value[key].as_f64().expect(key);
        assert!((0.0..=1.0).contains(&number), "{key} {number}");
        number
    };
    let sum = fraction("user") + fraction("system") + fraction("idle");
    assert!((sum - 1.0).abs() < SUM_TOLERANCE, "sum {sum}");
    let name = value["pressure_level"].as_str().expect("pressure_level");
    let raw = value["pressure_level_raw"].as_i64().expect("raw level");
    assert!(expected_levels().contains(&(name, raw)), "{name} {raw}");
    let percent = value["pressure_percent"].as_u64().expect("percent");
    assert!(percent <= 100, "{percent}");
}

/// The number of lines that the stream test asks for.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const STREAM_LINES: usize = 3;

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn stream_prints_one_sample_line_for_each_interval() {
    let hostname = childenv::fixture_command("hostname")
        .arg("-s")
        .output()
        .expect("hostname starts");
    let expected = String::from_utf8(hostname.stdout).expect("hostname is UTF-8");
    let count = STREAM_LINES.to_string();
    let output = run(&["--stream", "--count", &count, "--interval", "0.25"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert_eq!(stdout.lines().count(), STREAM_LINES, "{stdout:?}");
    for line in stdout.lines() {
        match glance::text::parse_line(line).expect("a stream line") {
            glance::text::StreamLine::Sample { host, .. } => {
                assert_eq!(host.as_str(), expected.trim());
            }
            other => panic!("not a sample: {other:?}"),
        }
    }
    let first = stdout.lines().next().expect("a first line");
    let value: serde_json::Value = serde_json::from_str(first).expect("JSON");
    assert_eq!(value.as_object().expect("an object").len(), KEY_COUNT);
}

/// The number of lines that the closed pipe test asks for, as a bound.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const BOUND_LINES: &str = "40";

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_closed_pipe_ends_the_stream_with_status_0_and_no_text() {
    // The first start of a fresh binary can be slow, so start it once here.
    let _ = run(&["--version"]);
    let mut child = childenv::fixture_command(env!("CARGO_BIN_EXE_glance"))
        .args(["--stream", "--count", BOUND_LINES, "--interval", "0.25"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the glance binary starts");
    let stdout = child.stdout.take().expect("a piped stdout");
    let mut first = String::new();
    BufReader::new(stdout)
        .read_line(&mut first)
        .expect("a first line");
    assert!(first.ends_with('\n'), "{first:?}");
    // The reader is gone at the end of the statement above, so the pipe is closed.
    let mut stderr_text = String::new();
    child
        .stderr
        .take()
        .expect("a piped stderr")
        .read_to_string(&mut stderr_text)
        .expect("stderr is UTF-8");
    let status = child.wait().expect("the child ends");
    assert_eq!(status.code(), Some(0), "{status:?} {stderr_text:?}");
    assert_eq!(stderr_text, "");
}

#[test]
fn stream_and_sample_together_are_a_usage_error() {
    let output = run(&["--stream", "--sample"]);
    assert_eq!(output.status.code(), Some(USAGE_ERROR), "{output:?}");
}

#[test]
fn count_without_stream_is_a_usage_error() {
    let output = run(&["--count", "3"]);
    assert_eq!(output.status.code(), Some(USAGE_ERROR), "{output:?}");
}

/// An SSH destination that the tests give.
const DESTINATION: &str = "m1-ts";

/// A destination that `ssh` reads as an option.
const DASH_DESTINATION: &str = "-oProxyCommand=x";

/// Asserts that `args` is a usage error whose text holds `words`.
fn assert_usage_error(args: &[&str], words: &str) {
    let output = run(args);
    assert_eq!(
        output.status.code(),
        Some(USAGE_ERROR),
        "{args:?} {output:?}"
    );
    let stderr = glyphs(&output.stderr);
    assert!(stderr.contains(words), "{args:?} {stderr}");
}

#[test]
fn host_with_stream_or_sample_is_a_usage_error() {
    assert_usage_error(&["--host", DESTINATION, "--stream"], "--stream");
    assert_usage_error(&["--host", DESTINATION, "--sample"], "--sample");
}

#[test]
fn resolve_without_host_is_a_usage_error() {
    assert_usage_error(&["--resolve"], "--host <DESTINATION>");
}

#[test]
fn a_destination_that_starts_with_a_dash_is_a_usage_error() {
    // Apart from its flag, the value reaches clap as a flag of its own.
    assert_usage_error(&["--host", DASH_DESTINATION], "unexpected argument '-o'");
    let joined = format!("--host={DASH_DESTINATION}");
    assert_usage_error(
        &[joined.as_str()],
        &format!("must not start with \"-\", and \"{DASH_DESTINATION}\" does"),
    );
}

#[test]
fn an_empty_destination_is_a_usage_error() {
    assert_usage_error(&["--host", ""], "the destination must not be empty");
}

#[test]
fn remote_binary_without_host_is_a_usage_error() {
    assert_usage_error(&["--remote-binary", "glance"], "--host");
}

#[test]
fn an_empty_remote_binary_is_a_usage_error() {
    assert_usage_error(
        &["--host", DESTINATION, "--remote-binary", ""],
        "the remote binary must not be empty",
    );
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn an_interval_below_the_minimum_is_a_usage_error() {
    let output = run(&["--sample", "--interval", "0.1"]);
    assert_eq!(output.status.code(), Some(USAGE_ERROR), "{output:?}");
    let stderr = glyphs(&output.stderr);
    assert!(stderr.contains("0.25"), "{stderr}");
}

#[test]
fn version_names_the_build() {
    let output = run(&["--version"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stdout = String::from_utf8(output.stdout).expect("stdout is UTF-8");
    assert!(stdout.starts_with("glance 0.1.0 ("), "{stdout:?}");
    assert!(
        [", clean)\n", ", dirty)\n", ", unknown)\n"]
            .iter()
            .any(|end| stdout.ends_with(end)),
        "{stdout:?}"
    );
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
#[test]
fn another_platform_refuses_sample() {
    let output = run(&["--sample"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert_eq!(glyphs(&output.stderr), "glance supports macOS only.\n");
}

/// The exit code of a run that needs the status item on Linux.
#[cfg(target_os = "linux")]
const STATUS_ITEM_REFUSED: i32 = 1;

#[cfg(target_os = "linux")]
#[test]
fn a_run_that_needs_the_status_item_on_linux_names_the_modes_that_work() {
    let runs: [&[&str]; 4] = [
        &[],
        &["--foreground"],
        &["--host", DESTINATION],
        &["--host", DESTINATION, "--resolve"],
    ];
    for args in runs {
        let output = run(args);
        assert_eq!(
            output.status.code(),
            Some(STATUS_ITEM_REFUSED),
            "{args:?} {output:?}"
        );
        assert!(output.stdout.is_empty(), "{args:?} {output:?}");
        let stderr = glyphs(&output.stderr);
        for words in [
            "the status item needs macOS",
            "--sample",
            "--stream",
            "--matrix",
        ] {
            assert!(stderr.contains(words), "{args:?} {words} {stderr}");
        }
    }
}

#[test]
fn an_address_that_is_not_a_place_is_a_usage_error() {
    assert_usage_error(
        &["--matrix", ""],
        "the address of the matrix must not be empty",
    );
    // Apart from its flag, the value reaches clap as a flag of its own.
    assert_usage_error(&["--matrix", "-oops"], "unexpected argument '-o'");
    assert_usage_error(
        &["--matrix=-oops"],
        "the address of the matrix must not start with \"-\", and \"-oops\" does",
    );
    assert_usage_error(
        &["--matrix", "wled.local:http"],
        "the port of the matrix must be a number from 1 to 65535, and \"http\" is not",
    );
}

#[test]
fn a_matrix_with_a_different_mode_is_a_usage_error() {
    let modes: [&[&str]; 4] = [
        &["--sample"],
        &["--stream"],
        &["--host", DESTINATION],
        &["--foreground"],
    ];
    for mode in modes {
        let args = [&["--matrix", "127.0.0.1:1"], mode].concat();
        assert_usage_error(&args, "cannot be used with");
    }
}

/// The flags of the first byte of a DDP packet.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const DDP_VERSION_1: u8 = 0x40;

/// The flags of the last packet of a frame.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const DDP_VERSION_1_AND_PUSH: u8 = 0x41;

/// Reads one frame of the matrix from `socket`, as a matrix does. Each packet
/// must continue the frame where the packet before it ended.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn receive_frame(socket: &UdpSocket) -> io::Result<Vec<u8>> {
    let mut frame = Vec::new();
    let mut buffer = [0; 2048];
    loop {
        let length = socket.recv(&mut buffer)?;
        let (header, data) = buffer[..length]
            .split_first_chunk::<{ glance::ddp::HEADER_BYTES }>()
            .expect("a packet has a header");
        let &[flags, _, data_type, output, o0, o1, o2, o3, l0, l1] = header;
        assert_eq!((data_type, output), (1, 1));
        let offset = u32::from_be_bytes([o0, o1, o2, o3]);
        assert_eq!(usize::try_from(offset).unwrap(), frame.len());
        assert_eq!(usize::from(u16::from_be_bytes([l0, l1])), data.len());
        frame.extend_from_slice(data);
        match flags {
            DDP_VERSION_1 => {}
            DDP_VERSION_1_AND_PUSH => return Ok(frame),
            other => panic!("the flags {other:#x}"),
        }
    }
}

/// The first frame is at the start, and it has empty charts, because one sample
/// needs two readings. The second frame has the first sample.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_matrix_gets_one_frame_for_each_interval() {
    use glance::history::History;
    use glance::matrix::{Band, Bands, Frame, COLUMNS, PANEL_SIDE};

    let socket = UdpSocket::bind("127.0.0.1:0").expect("a free port");
    socket
        .set_read_timeout(Some(testwait::EVENT_BOUND))
        .expect("a time limit");
    let address = socket.local_addr().expect("an address").to_string();
    let mut child = childenv::fixture_command(env!("CARGO_BIN_EXE_glance"))
        .args(["--matrix", &address, "--interval", "0.25", "--count", "2"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the glance binary starts");
    let frames = receive_frame(&socket).and_then(|first| Ok((first, receive_frame(&socket)?)));
    if frames.is_err() {
        // The run did not send its frames, so its count does not end it.
        let _ = child.kill();
    }
    let output = child.wait_with_output().expect("the run ends");
    let (first, second) =
        frames.unwrap_or_else(|error| panic!("no two frames: {error}: {output:?}"));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");

    let reader = glance::reader::Reader::new();
    let empty = Frame::draw(&Bands::one(Band {
        name: reader.host_name().as_str(),
        history: &History::new(COLUMNS.into()),
        failed: false,
    }));
    assert!(
        first == empty.rgb(),
        "the first frame is not two empty charts"
    );

    // The bottom row of the memory chart. A host uses at least 1% of its
    // memory, so the newest column has a pixel there, at the right edge.
    let bottom = |frame: &[u8]| -> Vec<[u8; 3]> {
        let row = frame.as_chunks().0.chunks(PANEL_SIDE).nth(PANEL_SIDE - 2);
        row.expect("the row above the frame").to_vec()
    };
    assert_eq!(second.len(), first.len());
    let (first, second) = (bottom(&first), bottom(&second));
    assert_eq!(first[61], [0; 3], "a column in the first frame");
    assert_ne!(second[61], [0; 3], "no column in the second frame");
    assert_eq!(second[60], [0; 3], "two columns in the second frame");
}

/// A host name that no resolver can resolve. A label has a maximum of 63
/// characters, so the resolver refuses the name and asks no server.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn unresolvable_host() -> String {
    format!("{}.invalid", "a".repeat(64))
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn an_address_that_does_not_resolve_stops_the_run_and_says_what_to_do() {
    let host = unresolvable_host();
    let output = run(&["--matrix", &host, "--count", "1"]);
    assert_eq!(output.status.code(), Some(1), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    let stderr = glyphs(&output.stderr);
    let start = format!("glance: cannot resolve the address {host} of the matrix: ");
    assert!(stderr.starts_with(&start), "{stderr}");
    let step = "Make sure that the name is correct, or give the IP address of the matrix.\n";
    assert!(stderr.ends_with(step), "{stderr}");
}

/// The kernel refuses a send to the broadcast address from a socket that did not
/// ask for it, so no packet leaves this host.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_failed_send_prints_one_line_and_the_run_continues() {
    let args = ["--matrix", "255.255.255.255", "--interval", "0.25"];
    let output = run(&[&args[..], &["--count", "3"]].concat());
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    let stderr = glyphs(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    let start = "glance: cannot send to the matrix at 255.255.255.255:4048: ";
    assert!(stderr.starts_with(start), "{stderr}");
    assert!(
        stderr.contains("make sure that this host can reach"),
        "{stderr}"
    );
}

/// The words of `glance --help`, with one space between each two words. Thus a
/// wrap of the help text does not change the result.
fn help_words() -> String {
    let output = run(&["--help"]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    glyphs(&output.stdout)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn help_describes_the_matrix_and_the_platforms_of_each_mode() {
    let words = help_words();
    for expected in [
        "--matrix <ADDRESS>",
        "WLED LED matrix of 64x64 pixels",
        "the default port is 4048",
        "after N lines of --stream, or after N frames of --matrix",
        "--sample, --stream, and --matrix never stop a status item",
        "On Linux, only --sample, --stream, and --matrix work",
    ] {
        assert!(words.contains(expected), "{expected:?} is not in {words}");
    }
}

#[test]
fn help_says_that_the_host_of_host_can_be_a_mac_or_a_linux_host() {
    let words = help_words();
    assert!(words.contains("a Mac or a Linux host"), "{words}");
}
