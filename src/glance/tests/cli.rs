#![deny(unsafe_code)]
//! Tests that run the built `glance` binary.

#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::io::{self, BufRead, BufReader, Read};
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::net::UdpSocket;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::os::unix::process::CommandExt;
use std::process::Output;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use std::process::{Child, Stdio};

#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::history::History;
#[cfg(any(target_os = "macos", target_os = "linux"))]
use glance::matrix::{Band, Bands, Frame, COLUMNS, FRAME_BYTES, PANEL_SIDE};

/// The exit code that clap gives for a usage error.
const USAGE_ERROR: i32 = 2;

/// The tolerance of the sum of the three CPU shares.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const SUM_TOLERANCE: f64 = 1e-9;

/// The number of keys in the JSON line of `--sample`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const KEY_COUNT: usize = 9;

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
    let load = value["load_1m"].as_f64().expect("load_1m");
    assert!(load >= 0.0, "{load}");
    let cores = value["cores"].as_u64().expect("cores");
    assert!(cores >= 1, "{cores}");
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
    for mode in ["--sample", "--stream", "--foreground"] {
        assert_usage_error(&["--matrix", "127.0.0.1:1", mode], "cannot be used with");
    }
}

#[test]
fn more_than_three_hosts_on_a_matrix_are_a_usage_error() {
    let args = ["--matrix", "127.0.0.1:1", "--local", "--host", "a"];
    let args = [&args[..], &["--host", "b", "--host", "c"]].concat();
    assert_usage_error(&args, "from 1 to 3 hosts, and 4 is not in that range");
}

/// If glance accepts one of these command lines, the run ends by itself, so the
/// test fails and does not wait.
#[test]
fn wide_shows_only_one_host_on_a_matrix() {
    let wide = ["--matrix", "127.0.0.1:1", "--count", "1", "--wide"];
    for hosts in [
        ["--host", "a", "--host", "b"].as_slice(),
        &["--host", "a", "--local"],
    ] {
        let args = [&wide[..], hosts].concat();
        assert_usage_error(&args, "--wide shows one host, and the flags select 2");
    }
    assert_usage_error(&["--wide", "--sample"], "--wide needs --matrix");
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
        let length = match socket.recv(&mut buffer) {
            // On Linux, a stop and a continue of this process interrupt a read that
            // has a time limit. No packet is lost.
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            received => received?,
        };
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

/// Starts `glance --matrix` for `count` frames, with the flags `flags` and with
/// `path` as its `PATH`. The test is the matrix, at the socket. The run leads its
/// own process group, so [`end_group`] also ends its `ssh`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn start_glance(flags: &[&str], path: &std::ffi::OsStr, count: &str) -> (UdpSocket, Child) {
    let socket = UdpSocket::bind("127.0.0.1:0").expect("a free port");
    socket
        .set_read_timeout(Some(testwait::EVENT_BOUND))
        .expect("a time limit");
    let address = socket.local_addr().expect("an address").to_string();
    let child = childenv::fixture_command(env!("CARGO_BIN_EXE_glance"))
        .args(["--matrix", &address, "--interval", "0.25", "--count", count])
        .args(flags)
        .env("PATH", path)
        .process_group(0)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the glance binary starts");
    (socket, child)
}

/// Kills each process of the group of `child`, and gives what `child` wrote.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn end_group(child: Child) -> Output {
    let group = format!("-{}", child.id());
    // Without `--`, some versions of `kill` do not read the group as a group.
    let killed = childenv::fixture_command("kill")
        .args(["-KILL", "--", &group])
        .status();
    let output = child.wait_with_output().expect("the run ends");
    assert!(
        killed.as_ref().is_ok_and(std::process::ExitStatus::success),
        "cannot kill the group {group}: {killed:?}: {output:?}"
    );
    output
}

/// Runs `glance --matrix` for two frames, with the flags `hosts` and with `path`
/// as its `PATH`. Gives the two frames and what the run wrote. The test waits for
/// the packets of each frame.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn two_frames(hosts: &[&str], path: &std::ffi::OsStr) -> (Vec<u8>, Vec<u8>, Output) {
    let (socket, child) = start_glance(hosts, path, "2");
    let frames = receive_frame(&socket).and_then(|first| Ok((first, receive_frame(&socket)?)));
    let output = if frames.is_ok() {
        child.wait_with_output().expect("the run ends")
    } else {
        // The run did not send its frames, so its count does not end it.
        end_group(child)
    };
    let (first, second) =
        frames.unwrap_or_else(|error| panic!("no two frames: {error}: {output:?}"));
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    assert!(output.stdout.is_empty(), "{output:?}");
    assert_eq!((first.len(), second.len()), (FRAME_BYTES, FRAME_BYTES));
    (first, second, output)
}

/// The first frame is at the start, and it has empty charts, because one sample
/// needs two readings. The second frame has the first sample.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_matrix_gets_one_frame_for_each_interval() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let (first, second, output) = two_frames(&[], &path);
    assert!(output.stderr.is_empty(), "{output:?}");

    let reader = glance::reader::Reader::new();
    let empty = empty_bands(&[(reader.host_name().as_str(), false)]);
    assert!(first == empty, "the first frame is not two empty charts");

    // The bottom row of the memory chart. A host uses at least 1% of its
    // memory, so the newest column has a pixel there, at the right edge.
    assert_one_new_column(&first, &second, (61, PANEL_SIDE - 2));
}

/// Asserts that the chart whose newest column has its lowest pixel at `column` and
/// `row` has no sample in the frame `empty` and one sample in the frame `later`.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn assert_one_new_column(empty: &[u8], later: &[u8], (column, row): (usize, usize)) {
    let pixels = |frame| rows_of(frame, row..row + 1).as_chunks::<3>().0.to_vec();
    let (empty, later) = (pixels(empty), pixels(later));
    assert_eq!(empty[column], [0; 3], "a column in the empty frame");
    assert_ne!(later[column], [0; 3], "no column in the later frame");
    assert_eq!(later[column - 1], [0; 3], "two columns in the later frame");
}

/// With `--wide`, the CPU chart is in the rows 0 to 31, and the memory chart is in
/// the rows 31 to 62. Each one is as wide as the panel.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_wide_matrix_shows_the_memory_chart_below_the_cpu_chart() {
    let path = std::env::var_os("PATH").unwrap_or_default();
    let (first, second, output) = two_frames(&["--wide"], &path);
    assert!(output.stderr.is_empty(), "{output:?}");

    let reader = glance::reader::Reader::new();
    assert!(
        first == empty_wide_frame(reader.host_name().as_str()),
        "the first frame is not two empty charts, one above the other"
    );
    for frame in [&first, &second] {
        for border in [0, 31, 62] {
            assert_line(frame, border, PANEL_SIDE, FRAME_COLOR);
        }
        let last = rows_of(frame, PANEL_SIDE - 1..PANEL_SIDE);
        assert!(last.iter().all(|byte| *byte == 0), "the last row has ink");
    }
}

/// The bytes of a wide frame whose band has a name and no sample.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn empty_wide_frame(name: &str) -> Vec<u8> {
    let history = History::new(COLUMNS.into());
    let bands = Bands::wide(Band {
        name,
        history: &history,
        load: None,
        failed: false,
    });
    Frame::draw(&bands).rgb().to_vec()
}

/// The sample line of a host that uses half of its CPU and half of its memory.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const HALF_LOAD_LINE: &str = r#"{"host":"x","user":0.5,"system":0,"idle":0.5,"pressure_level":"normal","pressure_level_raw":1,"pressure_percent":50}"#;

/// The number of intervals of 0.25 s in [`testwait::EVENT_BOUND`]. A run with
/// this `--count` ends by itself, also when the test process is killed.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const FRAMES_OF_A_LONG_RUN: u64 = 4 * testwait::EVENT_BOUND.as_secs();

/// The line of the fake `ssh` can be in the first frame, or it can arrive after
/// many frames. So the test reads until a frame is different from the empty one.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_wide_matrix_shows_the_sample_of_one_second_host_in_the_two_charts() {
    let (_bin, path) = fake_ssh(HALF_LOAD_LINE);
    let count = FRAMES_OF_A_LONG_RUN.to_string();
    let (socket, child) = start_glance(&["--wide", "--host", "alpha"], &path, &count);
    let empty = empty_wide_frame("alpha");
    let sampled = loop {
        match receive_frame(&socket) {
            Ok(frame) if frame == empty => {}
            other => break other,
        }
    };
    let output = end_group(child);
    let sampled =
        sampled.unwrap_or_else(|error| panic!("no frame with a sample: {error}: {output:?}"));
    assert!(output.stderr.is_empty(), "{output:?}");
    // The bottom row of the CPU chart, then of the memory chart.
    assert_one_new_column(&empty, &sampled, (62, 30));
    assert_one_new_column(&empty, &sampled, (62, 61));
}

/// The bytes of a frame whose bands have a name, and maybe the failure mark, and
/// no sample.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn empty_bands(bands: &[(&str, bool)]) -> Vec<u8> {
    let history = History::new(COLUMNS.into());
    let bands = bands.iter().map(|&(name, failed)| Band {
        name,
        history: &history,
        load: None,
        failed,
    });
    let bands = Bands::new(bands.collect()).expect("from 1 to 3 bands");
    Frame::draw(&bands).rgb().to_vec()
}

/// The rows of the panel `rows` of a frame.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn rows_of(frame: &[u8], rows: std::ops::Range<usize>) -> &[u8] {
    let row = FRAME_BYTES / PANEL_SIDE;
    &frame[rows.start * row..rows.end * row]
}

/// The number of rows of each of two bands.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const BAND_ROWS: usize = 32;

/// The number of columns of the picture when the charts are side by side.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const SIDE_BY_SIDE_WIDTH: usize = PANEL_SIDE - 1;

/// Asserts that the row `row` of a frame is a line of `color` in its first `width`
/// columns, and black in the other columns.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn assert_line(frame: &[u8], row: usize, width: usize, color: [u8; 3]) {
    let mut expected = [[0; 3]; PANEL_SIDE];
    expected[..width].fill(color);
    let pixels = rows_of(frame, row..row + 1);
    assert_eq!(pixels, expected.as_flattened(), "the row {row}");
}

/// The frame color of a host that glance can read: white at 85% on black.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const FRAME_COLOR: [u8; 3] = [217; 3];

/// The sample line of a host with no load and with 1% of its memory in use. Its
/// columns are in the lower half of a band, so the upper half shows only the frame
/// and the name.
#[cfg(any(target_os = "macos", target_os = "linux"))]
const IDLE_LINE: &str = r#"{"host":"x","user":0,"system":0,"idle":1,"pressure_level":"normal","pressure_level_raw":1,"pressure_percent":1}"#;

/// A directory with a fake `ssh`, which gives `line` and stays open, and a `PATH`
/// that finds it first. The directory lives as long as the first value.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn fake_ssh(line: &str) -> (tempfile::TempDir, std::ffi::OsString) {
    let bin = tempfile::tempdir().expect("a directory");
    let fake = format!(
        "#!/bin/sh\nprintf '%s\\n' {}\nexec sleep {}\n",
        shellquote::shell_quote(line),
        testwait::PARTNER_LIFE.as_secs()
    );
    gitscratch::testing::executable::write_executable(bin.path().join("ssh"), fake)
        .expect("the fake ssh");
    let system = ["/usr/bin", "/bin"].map(std::path::PathBuf::from);
    let path = std::env::join_paths(std::iter::once(bin.path().to_owned()).chain(system));
    (bin, path.expect("a PATH"))
}

/// Two hosts through a fake `ssh`, which gives one sample and stays open.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn a_matrix_shows_two_hosts_in_two_bands() {
    let (_bin, path) = fake_ssh(IDLE_LINE);
    let hosts = ["--host", "tim@beta", "--host", "alpha"];
    let (first, second, output) = two_frames(&hosts, &path);
    assert!(output.stderr.is_empty(), "{output:?}");
    let empty = empty_bands(&[("tim@beta", false), ("alpha", false)]);
    for frame in [&first, &second] {
        for top in [0, BAND_ROWS] {
            assert_line(frame, top, SIDE_BY_SIDE_WIDTH, FRAME_COLOR);
            let upper_half = top..top + BAND_ROWS / 2;
            assert!(
                rows_of(frame, upper_half.clone()) == rows_of(&empty, upper_half),
                "the band at the row {top} does not show its name"
            );
        }
    }
}

/// The `PATH` holds no `ssh`, so the first connection fails at once.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn local_puts_this_host_above_a_host_that_fails() {
    let no_ssh = tempfile::tempdir().expect("a directory");
    let hosts = ["--host", "alpha", "--local"];
    let (first, second, output) = two_frames(&hosts, no_ssh.path().as_os_str());

    let reader = glance::reader::Reader::new();
    let empty = empty_bands(&[(reader.host_name().as_str(), false), ("alpha", true)]);
    assert!(first == empty, "the first frame is not this host and alpha");
    let [red, green, blue, _] = glance::chart::CRITICAL;
    assert_line(&second, 0, SIDE_BY_SIDE_WIDTH, FRAME_COLOR);
    assert_line(&second, BAND_ROWS, SIDE_BY_SIDE_WIDTH, [red, green, blue]);

    let stderr = glyphs(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    let start = "glance: cannot read alpha: cannot start ssh: ";
    assert!(stderr.starts_with(start), "{stderr}");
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
fn help_describes_the_wide_picture_of_one_host() {
    let words = help_words();
    for expected in [
        "--wide Put the CPU chart of one host above its memory chart",
        "62 samples, not 30",
        "Shows one host: this host, or the host of one --host. Needs --matrix",
    ] {
        assert!(words.contains(expected), "{expected:?} is not in {words}");
    }
}

#[test]
fn help_says_that_the_host_of_host_can_be_a_mac_or_a_linux_host() {
    let words = help_words();
    assert!(words.contains("a Mac or a Linux host"), "{words}");
}

#[test]
fn help_describes_more_than_one_host_on_the_matrix() {
    let words = help_words();
    for expected in [
        "from 1 to 3 hosts",
        "one band for each host",
        "The band of a host that glance cannot read has a red frame, and the other bands continue",
        "With --matrix, --host can occur more than one time",
        "The bands are in the order of the command line",
        "--local Show this host too, in the top band, above the hosts of --host",
        "Needs --matrix and --host",
        "Without --matrix, each target has one status item",
    ] {
        assert!(words.contains(expected), "{expected:?} is not in {words}");
    }
}
