//! Black-box coverage for the `krt` command line, driving the real binary.
//!
//! The build string is what a user reads when a bug report asks which build
//! made the trace. It must name the tool and the package version. A release
//! build also names the commit and whether the tree was clean, and each other
//! build gives `(dev, unknown)`. The test reads the line the binary printed, so
//! it covers the whole path from the flag to standard output.
//!
//! The test asserts the shape of the line and not its exact text, so it holds
//! for both kinds of build.
//!
//! The rest of the file covers the resolved configuration. A command line that
//! names a destination prints the block and exits with success. A command line
//! that contradicts itself prints the reason on standard error and exits with a
//! failure. The `replay` command prints the table of the run it folded in the
//! place of the block, and `tests/replay.rs` covers that table.

// Mirrors the crate-root attributes in src/main.rs; see "Lint Configuration" in CLAUDE.md.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::missing_docs_in_private_items)]
#![deny(clippy::print_stdout, clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "each unwrap here is an assertion about the harness, not an unhandled error: the spawn of the freshly built binary, and the decode of the output that binary wrote. A failure of either one is a broken harness, and a panic names it at once"
)]

use std::process::Command;

// Only the macOS tests write a recorded file, thus only they use these.
#[cfg(target_os = "macos")]
use std::path::PathBuf;
#[cfg(target_os = "macos")]
use std::process;
#[cfg(target_os = "macos")]
use std::time::{SystemTime, UNIX_EPOCH};
#[cfg(target_os = "macos")]
use std::{env, fs};

/// The text before the commit hash of the build string.
const BUILD_STRING_PREFIX: &str = "krt 0.1.0 (";

/// The separator between the commit hash and the status.
const FIELD_SEPARATOR: &str = ", ";

/// The number of characters of an abbreviated commit hash.
const HASH_LENGTH: usize = 7;

/// The text `buildinfo` writes for a field it cannot read from git.
const UNKNOWN: &str = "unknown";

/// The text `buildinfo` writes for the hash of a build that is not a release
/// build. Only a release build names its commit.
const DEV: &str = "dev";

/// The words `buildinfo` writes for the state of the working tree.
const STATUS_WORDS: [&str; 3] = ["clean", "dirty", UNKNOWN];

/// The name of the command that folds a recorded file.
const REPLAY: &str = "replay";

/// The flag that asks for the long help.
const FLAG_HELP: &str = "--help";

/// The heading that `clap` writes above the forms of the command line.
const USAGE_HEADING: &str = "Usage:";

/// Every mark of a claim about `krt` at one moment of its build history.
///
/// A help page describes the tool. A sentence that describes the build of the
/// day instead goes stale as soon as the next slice lands, and a reader of the
/// help has no way to know that it went stale. Each entry names one way that
/// English carries a claim of that kind.
const PASSING_STATE_MARKERS: [&str; 7] = [
    "yet",
    "for now",
    "currently",
    "at present",
    "so far",
    "this build",
    "later slice",
];

/// The exit code of a run that stopped before it recorded anything.
const EXIT_FAILURE: i32 = 1;

/// The exit code of a run whose recorded file did not take a record.
#[cfg(target_os = "macos")]
const EXIT_WRITE_FAILED: i32 = 3;

/// The exit code of a run whose tracer stopped.
#[cfg(target_os = "macos")]
const EXIT_TRACER_FAILED: i32 = 4;

/// A literal address of ip version 4.
///
/// A literal address resolves inside the machine and asks no name server, so a
/// test that names one runs offline.
const AN_IPV4_ADDRESS: &str = "1.2.3.4";

/// The loopback address of ip version 4. Every machine holds a route to it.
#[cfg(target_os = "macos")]
const LOOPBACK: &str = "127.0.0.1";

/// The flag that names the address the probes leave from.
///
/// A run that names no source asks a public service for the address that the
/// internet sees, and that request reaches the internet. The search takes the
/// address of this flag at its first step, so it asks no service and opens no
/// socket. Every test that drives a whole trace therefore names this flag, and
/// a test that forgets it reaches the internet without saying so.
#[cfg(target_os = "macos")]
const FLAG_SOURCE: &str = "--source";

/// The flag that asks for ip version 6.
const FLAG_VERSION_6: &str = "-6";

/// The name of ip version 6, as the message of a refusal writes it.
const IPV6_IN_THE_MESSAGE: &str = "ipv6";

/// A last TTL that `krt` takes and the tracer refuses. The tracer stops at 254.
#[cfg(target_os = "macos")]
const TTL_ABOVE_THE_TRACER: &str = "255";

/// A recorded file that no test makes.
///
/// The parser rejects the command line that names it, and it does so before
/// anything opens a file, so no test needs the file to exist.
const A_RECORDED_FILE: &str = "old.jsonl";

/// The recorded file the repository holds, which carries two runs.
const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/two-runs.jsonl");

/// Invoke the freshly built `krt` binary.
fn krt() -> Command {
    childenv::fixture_command(env!("CARGO_BIN_EXE_krt"))
}

/// Assert that `flag` makes `krt` print one build string and exit with success.
fn assert_flag_prints_the_build_string(flag: &str) {
    let output = krt().arg(flag).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);

    assert!(
        output.status.success(),
        "`krt {flag}` must exit with success, but it exited with {}; stderr: {stderr}",
        output.status
    );

    let mut lines = stdout.lines();
    let line = lines.next().unwrap_or_default();
    assert!(
        lines.next().is_none(),
        "`krt {flag}` must print one line, but it printed {stdout:?}"
    );

    let fields = line
        .strip_prefix(BUILD_STRING_PREFIX)
        .and_then(|rest| rest.strip_suffix(')'));
    let Some(fields) = fields else {
        panic!("`krt {flag}` must print `krt 0.1.0 (<hash>, <status>)`, but it printed {line:?}");
    };

    let parts: Vec<&str> = fields.split(FIELD_SEPARATOR).collect();
    let [hash, status] = parts.as_slice() else {
        panic!(
            "`krt {flag}` must print one hash and one status, but the parentheses hold {fields:?}"
        );
    };

    let hash_is_valid = [DEV, UNKNOWN].contains(hash)
        || (hash.chars().count() == HASH_LENGTH
            && hash.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    assert!(
        hash_is_valid,
        "`krt {flag}` must print {HASH_LENGTH} lowercase hexadecimal characters, `{DEV}`, or `{UNKNOWN}` for the hash, but it printed {hash:?}"
    );

    assert!(
        STATUS_WORDS.contains(status),
        "`krt {flag}` must print one of {STATUS_WORDS:?} for the status, but it printed {status:?}"
    );
}

#[test]
fn version_flags_report_the_build_string() {
    assert_flag_prints_the_build_string("--version");
    assert_flag_prints_the_build_string("-V");
}

/// The help page names no part of `krt` that does not exist.
///
/// The sentence that this test removed said that no tracer exists yet, and it
/// said so in the long help, which is the first text a user reads. A test that
/// read for that one sentence would pass again as soon as somebody reworded
/// it, so this test reads for the class of the claim instead: a help page tells
/// a reader what the tool does, and it never tells a reader what the build of
/// one moment does not do.
///
/// The match is a substring match of the lowercased page, and it is generous on
/// purpose. A marker that catches an innocent sentence fails loudly, and the
/// correction takes one minute. A marker that misses a stale sentence reports
/// clean, and a clean report for the wrong reason is the one failure that
/// nobody sees.
///
/// The test reads the whole page and not the one paragraph, because a stale
/// claim costs the same wherever a user meets it. It reads the usage heading
/// first, so a binary that printed nothing fails here in the place of passing
/// every assertion below it.
#[test]
fn the_long_help_names_no_part_of_the_tool_that_does_not_exist() {
    let result = run(&[FLAG_HELP]);
    assert!(
        result.success,
        "`krt {FLAG_HELP}` must exit with success; stderr: {}",
        result.stderr
    );
    assert!(
        result.stdout.contains(USAGE_HEADING),
        "`krt {FLAG_HELP}` must print a help page, but it printed {:?}",
        result.stdout
    );

    let page = result.stdout.to_lowercase();
    for marker in PASSING_STATE_MARKERS {
        assert!(
            !page.contains(marker),
            "the help page must describe `krt` and never the build of one moment, but it holds `{marker}`: {}",
            result.stdout
        );
    }
}

/// The key of the live table that lists every key of that table, as the help
/// page writes it.
///
/// The backticks are part of the match. The help page writes the name of a
/// flag and the name of a command in backticks, so the three characters
/// together name a key and one bare question mark does not.
const KEY_THAT_LISTS_THE_KEYS: &str = "`?`";

/// The help page names the key that lists the keys of the live table.
///
/// The help page says that a run under a terminal takes the keys of that
/// terminal, and the list of those keys stands behind a key press. A reader
/// who learns that keys exist and reads the name of no key has no way to reach
/// that list. One key name in the help page opens it.
///
/// The help page names that one key and no other, because `live::KEYS` is the
/// one list that says what a key does. `live::tests` holds the name in this
/// test and that list together.
///
/// The test reads the usage heading first, so a binary that printed nothing
/// fails there in the place of the assertion below it.
#[test]
fn the_long_help_names_the_key_that_lists_the_keys() {
    let result = run(&[FLAG_HELP]);
    assert!(
        result.success,
        "`krt {FLAG_HELP}` must exit with success; stderr: {}",
        result.stderr
    );
    assert!(
        result.stdout.contains(USAGE_HEADING),
        "`krt {FLAG_HELP}` must print a help page, but it printed {:?}",
        result.stdout
    );

    assert!(
        result.stdout.contains(KEY_THAT_LISTS_THE_KEYS),
        "the help page must name {KEY_THAT_LISTS_THE_KEYS} as the key that lists the keys of the live table, but it printed {:?}",
        result.stdout
    );
}

/// The block that `krt 1.2.3.4 -6` prints before it stops.
///
/// A trace prints the block that names what it will do, and then it acts. This
/// destination names no address of ip version 6, so the run stops at the
/// resolution, and the block is the whole of standard output.
const IPV6_REFUSAL_BLOCK: &str = "\
resolved configuration:
  destination:    1.2.3.4
  output:         derived at run time
  interval:       1s
  first ttl:      1
  max ttl:        30
  protocol:       icmp
  multipath:      classic
  address family: ipv6
  reverse dns:    on
  source:         discovered at run time
  display:        table
  duration limit: none
  round limit:    none
";

/// What one run of the binary wrote, and whether it succeeded.
struct Run {
    /// True when the binary exited with success.
    success: bool,
    /// The code that the binary exited with. A binary that a signal stopped
    /// carries none.
    code: Option<i32>,
    /// The text the binary wrote to standard output.
    stdout: String,
    /// The text the binary wrote to standard error.
    stderr: String,
}

/// Runs `krt` with the arguments and reads what it wrote.
fn run(arguments: &[&str]) -> Run {
    let output = krt().args(arguments).output().unwrap();
    Run {
        success: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8(output.stdout).unwrap(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Asserts that the arguments make `krt` fail, and reads the message.
fn failure(arguments: &[&str]) -> String {
    let result = run(arguments);
    assert!(
        !result.success,
        "`krt {}` must fail, but it succeeded; stdout: {}",
        arguments.join(" "),
        result.stdout
    );
    result.stderr
}

#[test]
fn a_destination_that_names_no_address_of_the_family_prints_the_block_and_stops() {
    let result = run(&[AN_IPV4_ADDRESS, FLAG_VERSION_6]);
    assert_eq!(
        result.code,
        Some(EXIT_FAILURE),
        "the run stops at the resolution; stderr: {}",
        result.stderr
    );
    assert_eq!(result.stdout, IPV6_REFUSAL_BLOCK);
    assert!(
        result.stderr.contains(IPV6_IN_THE_MESSAGE),
        "the message names the version that the run asked for: {}",
        result.stderr
    );
    assert!(
        result.stderr.contains(AN_IPV4_ADDRESS),
        "the message names the destination: {}",
        result.stderr
    );
}

// macOS is the platform that sends probes without privileges, so it is the
// platform where a run reaches the faults below. Linux and Windows stop every
// run at the privilege gate first, with a different code, so the same test
// there would cover the gate and not the fault it names. The unit tests of
// `src/krt/src/trace.rs` cover that gate on every platform. The hunt at the
// foot of the file carries that gate too, and it carries this comment with it.

/// A path under the temporary directory of the machine.
///
/// The name keys on the process and on the moment, so two copies of one test
/// that run at the same time never share a file. `CLAUDE.md` demands it.
#[cfg(target_os = "macos")]
fn temp_path(name: &str) -> PathBuf {
    let moment = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("the clock must sit after the epoch")
        .as_nanos();
    env::temp_dir().join(format!("{name}-{}-{moment}", process::id()))
}

/// A recorded file that will not open stops the run, and the run makes no
/// directory of its own.
///
/// `FLAG_SOURCE` is not incidental to what this test covers. It is what keeps
/// the test offline: the destination is the loopback, so the probes of this
/// trace leave from the loopback, and the flag hands the search that address at
/// its first step. Without the flag the run asks a public service for the
/// address that the internet sees, and every `cargo test` then reaches the
/// internet.
#[cfg(target_os = "macos")]
#[test]
fn a_recorded_file_that_will_not_open_stops_the_run() {
    let missing = temp_path("krt-no-such-directory");
    let path = missing.join(A_RECORDED_FILE);
    let result = run(&[
        LOOPBACK,
        FLAG_SOURCE,
        LOOPBACK,
        "--output",
        path.to_str().expect("the temporary path must be text"),
    ]);
    assert_eq!(
        result.code,
        Some(EXIT_WRITE_FAILED),
        "a recorded file that will not open stops the run; stderr: {}",
        result.stderr
    );
    assert!(
        result.stderr.contains(A_RECORDED_FILE),
        "the message names the file: {}",
        result.stderr
    );
    assert!(
        !missing.exists(),
        "the run makes no directory of its own: {}",
        missing.display()
    );
}

/// A TTL that `krt` takes and the tracer refuses stops the run.
///
/// `FLAG_SOURCE` is not incidental to what this test covers. It is what keeps
/// the test offline: the destination is the loopback, so the probes of this
/// trace leave from the loopback, and the flag hands the search that address at
/// its first step. Without the flag the run asks a public service for the
/// address that the internet sees, and every `cargo test` then reaches the
/// internet.
#[cfg(target_os = "macos")]
#[test]
fn a_ttl_above_what_the_tracer_takes_stops_the_run() {
    let path = temp_path("krt-ttl-above-the-limit");
    let result = run(&[
        LOOPBACK,
        FLAG_SOURCE,
        LOOPBACK,
        "--max-ttl",
        TTL_ABOVE_THE_TRACER,
        "--output",
        path.to_str().expect("the temporary path must be text"),
    ]);
    let _ = fs::remove_file(&path);
    assert_eq!(
        result.code,
        Some(EXIT_TRACER_FAILED),
        "a tracer that refuses the configuration stops the run; stderr: {}",
        result.stderr
    );
    assert!(
        result.stderr.contains(TTL_ABOVE_THE_TRACER),
        "the message names the ttl: {}",
        result.stderr
    );
}

#[test]
fn an_interval_that_is_not_a_duration_fails_and_names_the_accepted_forms() {
    let stderr = failure(&["--interval", "bogus", "example.com"]);
    assert!(
        stderr.contains("as in `500ms`, `1s`, or `2m`"),
        "the message names the accepted forms: {stderr}"
    );
}

#[test]
fn a_first_ttl_above_the_max_ttl_fails_and_names_both_flags() {
    let stderr = failure(&["--first-ttl", "5", "--max-ttl", "3", "example.com"]);
    for flag in ["--first-ttl", "--max-ttl"] {
        assert!(
            stderr.contains(flag),
            "the message names `{flag}`: {stderr}"
        );
    }
}

#[test]
fn a_round_limit_of_zero_fails_and_names_the_flag() {
    let stderr = failure(&["--rounds", "0", "example.com"]);
    assert!(
        stderr.contains("--rounds"),
        "the message names `--rounds`: {stderr}"
    );
}

#[test]
fn both_address_family_flags_fail() {
    let stderr = failure(&["-4", "-6", "example.com"]);
    assert!(!stderr.is_empty(), "the failure carries a message");
}

#[test]
fn a_command_line_without_a_destination_fails() {
    let stderr = failure(&[]);
    assert!(!stderr.is_empty(), "the failure carries a message");
}

#[test]
fn a_destination_beside_a_replay_fails_and_names_both() {
    let stderr = failure(&["example.com", REPLAY, A_RECORDED_FILE]);
    for part in ["DESTINATION", REPLAY] {
        assert!(
            stderr.contains(part),
            "the message names `{part}`: {stderr}"
        );
    }
}

/// A replay takes no destination, and the parser asks for none.
///
/// The lines that the replay prints belong to `tests/replay.rs`, so this test
/// reads the exit status only.
#[test]
fn a_replay_needs_no_destination() {
    let result = run(&[REPLAY, FIXTURE]);
    assert!(
        result.success,
        "`krt {REPLAY} {FIXTURE}` must exit with success; stderr: {}",
        result.stderr
    );
}

/// The name of the command that hunts for the longest path.
///
/// A hunt draws a random address and probes it, so a test that ran a whole hunt
/// would send packets to a stranger. One test below starts a hunt and stops it
/// at the recorded file: `fn hunt` in `src/krt/src/main.rs` opens that file
/// before it registers the stop signal and before it builds its tracer, so a
/// file that will not open ends the run in front of the first probe. Every
/// other test below stops at the parser or at the help page.
const HUNT: &str = "hunt";

#[test]
fn the_help_of_the_hunt_names_the_flags_that_bound_it() {
    let result = run(&[HUNT, FLAG_HELP]);
    assert!(
        result.success,
        "`krt {HUNT} {FLAG_HELP}` must exit with success; stderr: {}",
        result.stderr
    );
    for flag in [
        "--rounds",
        "--max-targets",
        "--concurrency",
        "--probes-per-round",
        "--target-timeout",
        "--seed",
        "--mine",
        "--mine-depth",
        "--mine-prefix",
        "--mine-per-prefix",
        "--mine-delay",
    ] {
        assert!(
            result.stdout.contains(flag),
            "the help of `{HUNT}` names `{flag}`: {}",
            result.stdout
        );
    }
}

/// The word that the help of `--mine` names the risk of a mine with.
const A_SCAN: &str = "scan";

/// The help of `--mine` says why the caps of a mine stay low.
///
/// Probes that concentrate on one network read as a horizontal scan. A reader
/// who raises the caps without knowing that earns an abuse complaint, so the
/// help page is where the reason stands.
#[test]
fn the_help_of_the_mine_says_why_its_caps_stay_low() {
    let result = run(&[HUNT, FLAG_HELP]);
    assert!(
        result.stdout.contains(A_SCAN),
        "the help of `--mine` must name the scan that a mine reads as: {}",
        result.stdout
    );
}

/// The help of the whole tool names the command.
///
/// The `Commands:` list of `clap` names it, and the paragraph above the usage
/// line names it too. That paragraph is the first text a reader of the page
/// meets, and it says what `krt` does, so it covers all three of the modes and
/// not two of them.
#[test]
fn the_long_help_names_the_command_that_hunts() {
    let result = run(&[FLAG_HELP]);
    assert!(
        result.stdout.contains(HUNT),
        "the help page names the `{HUNT}` command: {}",
        result.stdout
    );
    let (about, _) = result
        .stdout
        .split_once(USAGE_HEADING)
        .unwrap_or_else(|| panic!("the help page holds a usage line: {}", result.stdout));
    assert!(
        about.contains(HUNT),
        "the paragraph above the usage line names the `{HUNT}` command: {about}"
    );
}

/// A hunt of no round records nothing, so the run stops at the parser.
#[test]
fn a_hunt_of_no_round_fails_and_names_the_flag() {
    let message = failure(&[HUNT, "--rounds", "0"]);
    assert!(
        message.contains("--rounds"),
        "the message names the flag: {message}"
    );
}

/// A flag of a probe in front of the command reads the command as a
/// destination, and the run says so.
#[test]
fn a_flag_of_a_probe_in_front_of_the_hunt_fails_and_names_the_command() {
    let message = failure(&["--no-dns", HUNT]);
    assert!(
        message.contains(HUNT),
        "the message names the command: {message}"
    );
}

/// A recorded file that will not open stops the hunt in front of its first
/// probe, and the hunt makes no directory of its own.
///
/// This is the one test of the file that goes past the parser of the hunt. It
/// walks the wiring that `fn hunt` in `src/krt/src/main.rs` holds: the
/// privilege gate, the start of the reverse resolver, the draw of the first
/// address, the search for the source address, and the derived path. Then it
/// stops at the open of the recorded file, which is the step that the wiring
/// puts in front of the first tracer.
///
/// The run sends no packet, and each step of the line above keeps it that way.
/// `FLAG_SOURCE` hands the search the address that it names, so the search
/// opens no socket and asks no public address service. The draw makes its
/// address out of a seeded sequence inside the machine. The parent directory of
/// the output path does not exist, so the open fails, and the hunt returns
/// there: it registers no stop signal, it starts no tracer, and it traces none
/// of the addresses that it drew.
///
/// The privilege gate is why this test runs on macOS alone, as the comment
/// above [`temp_path`] says.
#[cfg(target_os = "macos")]
#[test]
fn a_recorded_file_that_will_not_open_stops_the_hunt_before_the_first_probe() {
    let missing = temp_path("krt-hunt-no-such-directory");
    let path = missing.join(A_RECORDED_FILE);
    let named = path.to_str().expect("the temporary path must be text");
    let result = run(&[HUNT, FLAG_SOURCE, AN_IPV4_ADDRESS, "--output", named]);
    assert_eq!(
        result.code,
        Some(EXIT_WRITE_FAILED),
        "a recorded file that will not open stops the hunt; stderr: {}",
        result.stderr
    );
    assert!(
        result.stderr.contains(named),
        "the message names the path that the hunt did not open: {}",
        result.stderr
    );
    assert!(
        !missing.exists(),
        "the hunt makes no directory of its own: {}",
        missing.display()
    );
}
