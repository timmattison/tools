//! Black-box tests of the `subito` binary.
//!
//! Each test runs the binary that the workspace built, and reads back what it
//! printed and the status it left.
//!
//! No test of this file gives a topic. A run with a topic reads the AWS
//! configuration chain, which reaches the network and can reach an account. The
//! paths a test drives here are the ones that stop before the tool loads that
//! configuration: the version, the help, a bad quality of service, and a
//! command line that names no topic.

use crate::binary::subito;

/// The name of the tool, as the version line and the help start.
const TOOL_NAME: &str = "subito";

/// The message the tool prints when the command line names no topic.
///
/// This is the message of the Go tool that this one replaces, character for
/// character.
const NO_TOPIC_MESSAGE: &str = "You must provide at least one AWS IoT topic to subscribe to";

/// The count of hex digits of the short commit hash of a version line.
const SHORT_HASH_LENGTH: usize = 7;

/// The word a version line carries when the build holds no local change.
const CLEAN_STATE: &str = "clean";

/// The word a version line carries when the build holds a local change.
const DIRTY_STATE: &str = "dirty";

/// The build facts of a build that is not a release build. Only a release build
/// names its commit.
const DEV_BUILD: &str = "dev, unknown";

/// Runs the binary with `arguments` and gives back what it did.
///
/// The answer holds the exit status, the standard output and the standard
/// error, in that order. The status is `None` when a signal ended the process.
fn run(arguments: &[&str]) -> (Option<i32>, String, String) {
    let output = subito().args(arguments).output().unwrap();

    (
        output.status.code(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// Reads the shape of a version line, and says what is wrong with it.
///
/// The line is `subito <version> (<hash>, <state>)`. The hash of a release build
/// changes with every commit, so this function reads the shape and never a literal. A test
/// that held the literal would fail on the next commit, and a test that only
/// looked for the name of the tool would pass for a line that names no build
/// at all.
fn check_version_line(line: &str) -> Result<(), String> {
    let prefix = format!("{TOOL_NAME} ");
    let rest = line
        .strip_prefix(&prefix)
        .ok_or_else(|| format!("the line does not start with {prefix:?}"))?;
    let (version, build) = rest
        .split_once(' ')
        .ok_or_else(|| "the line names no build after the version".to_string())?;
    let inside = build
        .strip_prefix('(')
        .and_then(|text| text.strip_suffix(')'))
        .ok_or_else(|| format!("the build {build:?} is not inside parentheses"))?;
    let (hash, state) = inside
        .split_once(", ")
        .ok_or_else(|| format!("the build {inside:?} names no hash and no state"))?;

    let parts: Vec<&str> = version.split('.').collect();
    if parts.len() != 3
        || parts
            .iter()
            .any(|part| part.is_empty() || !part.chars().all(|digit| digit.is_ascii_digit()))
    {
        return Err(format!("the version {version:?} is not three numbers"));
    }

    if inside == DEV_BUILD {
        return Ok(());
    }

    if hash.len() != SHORT_HASH_LENGTH
        || !hash
            .chars()
            .all(|digit| digit.is_ascii_hexdigit() && !digit.is_ascii_uppercase())
    {
        return Err(format!(
            "the hash {hash:?} is not {SHORT_HASH_LENGTH} lowercase hex digits"
        ));
    }

    if state != CLEAN_STATE && state != DIRTY_STATE {
        return Err(format!(
            "the state {state:?} is not {CLEAN_STATE:?} and not {DIRTY_STATE:?}"
        ));
    }

    Ok(())
}

#[test]
fn the_version_flag_names_the_tool_the_version_and_the_build() {
    let (status, printed, complained) = run(&["--version"]);

    assert_eq!(
        status,
        Some(0),
        "--version stops with success: {complained}"
    );

    let line = printed.lines().next().unwrap_or_default();
    if let Err(reason) = check_version_line(line) {
        panic!("the version line {line:?} is wrong: {reason}");
    }
}

#[test]
fn the_help_names_every_option_of_the_tool() {
    let (status, printed, complained) = run(&["--help"]);

    assert_eq!(status, Some(0), "--help stops with success: {complained}");

    for option in ["--qos", "--endpoint", "--json"] {
        assert!(
            printed.contains(option),
            "the help names {option}: {printed}"
        );
    }
}

#[test]
fn a_quality_of_service_of_three_is_refused() {
    let (status, printed, complained) = run(&["--qos", "3", "sensors/#"]);

    assert_ne!(
        status,
        Some(0),
        "a quality of service of 3 stops the tool: {printed}"
    );
    assert!(
        complained.contains("--qos") && complained.contains('3'),
        "the tool names the flag and the value it refused: {complained}"
    );
}

#[test]
fn with_no_topic_the_tool_says_a_topic_is_missing_and_stops() {
    let (status, printed, complained) = run(&[]);

    assert_eq!(
        status,
        Some(1),
        "a command line with no topic stops the tool with a failure: {printed}"
    );
    assert_eq!(
        complained,
        format!("{NO_TOPIC_MESSAGE}\n"),
        "the tool prints the message of the Go tool and nothing else"
    );
}

#[test]
fn with_no_topic_the_tool_prints_nothing_on_standard_output() {
    let (_status, printed, _complained) = run(&[]);

    assert_eq!(
        printed, "",
        "a run that subscribes to nothing prints nothing a pipe can read"
    );
}
