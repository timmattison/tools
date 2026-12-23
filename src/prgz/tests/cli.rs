//! Black-box tests for the `prgz` binary.
//!
//! Each test drives the binary that cargo built. Each test that touches the
//! file system makes its own temporary directory, thus two copies of this test
//! binary can run at the same moment.
//!
//! Each test also sets the locale of the child process itself. It gives the
//! child the value of `LANG` that the test needs, and it removes `LC_ALL` and
//! `LC_NUMERIC` from the child. POSIX gives those two variables precedence
//! over `LANG`, thus a shell that exports either one would else override the
//! locale that a test sets. No test reads the environment of the test
//! process, and no test writes that environment, thus the result of a test
//! does not follow the shell that started it.

#![warn(clippy::print_stdout)]
#![warn(clippy::print_stderr)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "every unwrap and expect in this file is an assertion, not an unhandled error: on the temporary directories and fixture files that the test just made, on the spawn of the binary that cargo just built, and on the read back of a file that the test itself wrote. The error paths of the binary are never unwrapped. A test reads them through the exit status and the standard error stream"
)]

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use flate2::read::GzDecoder;
use tempfile::TempDir;

/// The value of `LANG` that every test gives the child, except the test that
/// states what the locale does. American English groups the digits with a
/// comma, thus a report of that locale reads the same on every machine.
const AMERICAN_ENGLISH: &str = "en_US.UTF-8";

/// The value of `LANG` of the second run of the test of the locale. German
/// groups the digits with a point, thus it is the opposite of
/// [`AMERICAN_ENGLISH`] in both separators.
const GERMAN: &str = "de_DE.UTF-8";

/// The name of the environment variable that carries the locale.
const LANG_VARIABLE: &str = "LANG";

/// The name of the environment variable that carries the locale of the
/// user's whole session. POSIX gives this variable precedence over both
/// [`LC_NUMERIC_VARIABLE`] and [`LANG_VARIABLE`].
const LC_ALL_VARIABLE: &str = "LC_ALL";

/// The name of the environment variable that carries the locale of numbers
/// alone. POSIX gives this variable precedence over [`LANG_VARIABLE`], but
/// [`LC_ALL_VARIABLE`] still wins over it.
const LC_NUMERIC_VARIABLE: &str = "LC_NUMERIC";

/// The status that the binary answers when a run fails. Every failure path of
/// the Go tool that this binary replaces exits with this status.
const FAILURE_STATUS: i32 = 1;

/// A fragment of the text that a run prints, to standard error, when it asks
/// whether it may replace an output file that is already there. A test that
/// must tell whether a run asked the question looks for this fragment,
/// without depending on the exact wording of the prompt.
const REPLACE_PROMPT_FRAGMENT: &str = "already exists";

/// The text of the fixture that compresses well. The same short line many
/// times over gives gzip a great deal to remove.
const COMPRESSIBLE_LINE: &[u8] = b"the quick brown fox\n";

/// The count of times that a fixture repeats [`COMPRESSIBLE_LINE`]. The
/// product is 8000 bytes, thus the report of the run carries a number with a
/// group separator in it.
const COMPRESSIBLE_REPEATS: usize = 400;

/// The size of the compressible fixture, as an American English reader of the
/// report reads it.
const SIZE_IN_AMERICAN_ENGLISH: &str = "8,000 bytes";

/// The same size, as a German reader of the report reads it.
const SIZE_IN_GERMAN: &str = "8.000 bytes";

/// The count of bytes of the fixture that gzip cannot make smaller.
const INCOMPRESSIBLE_BYTES: usize = 4_096;

/// The multiplier of the generator that makes bytes that gzip cannot compress.
const GENERATOR_MULTIPLIER: u64 = 6_364_136_223_846_793_005;

/// The increment of that generator.
const GENERATOR_INCREMENT: u64 = 1_442_695_040_888_963_407;

/// The first state of that generator.
const GENERATOR_SEED: u64 = 0x2545_f491_4f6c_dd1d;

/// The count of bits that the generator drops to reach its top byte.
const TOP_BYTE_SHIFT: u32 = 56;

/// What the run of a test answered: whether it was a success, the status code,
/// the standard output stream, and the standard error stream.
struct Run {
    /// Whether the process exited with a status of success.
    ok: bool,
    /// The status code of the process. A process that a signal stopped has
    /// none.
    code: Option<i32>,
    /// The text of the standard output stream.
    stdout: String,
    /// The text of the standard error stream.
    stderr: String,
}

/// Start the binary that cargo built, with the locale of the test.
///
/// The command gets the value of [`AMERICAN_ENGLISH`] in `LANG`, and it loses
/// `LC_ALL` and `LC_NUMERIC` if the shell that started the test carried
/// either one. POSIX gives those two variables precedence over `LANG`, thus a
/// leaked value would silently override the locale that a test sets.
fn prgz() -> Command {
    let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_prgz"));
    command.env(LANG_VARIABLE, AMERICAN_ENGLISH);
    command.env_remove(LC_ALL_VARIABLE);
    command.env_remove(LC_NUMERIC_VARIABLE);
    command
}

/// Run a command and read the three answers of the process.
fn run(command: &mut Command) -> Run {
    let output = command.output().unwrap();
    Run {
        ok: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// Start `command` with a piped standard input, write `input` to it, close
/// that pipe, then wait for the process to end and read the three answers of
/// the process.
///
/// [`run`] goes through [`Command::output`], which gives the caller no
/// writable handle to the standard input of the child, thus a test that must
/// answer a prompt on that stream needs this helper instead. The function
/// takes the standard input handle out of the child and drops it once the
/// write is done, which closes the write end of the pipe and gives the
/// child the end of its input, the way a person who types an answer and
/// presses enter would.
fn run_with_stdin(command: &mut Command, input: &[u8]) -> Run {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    Run {
        ok: output.status.success(),
        code: output.status.code(),
        stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
    }
}

/// A standard stream that refuses each write: the write end of a pipe that has
/// no reader. A closed terminal refuses each write too.
fn unread_pipe() -> Stdio {
    let (reader, writer) = std::io::pipe().unwrap();
    drop(reader);
    Stdio::from(writer)
}

/// Make a temporary directory that holds one input file, and answer both the
/// directory and the path of that file.
fn fixture(name: &str, bytes: &[u8]) -> (TempDir, PathBuf) {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join(name);
    std::fs::write(&input, bytes).unwrap();
    (directory, input)
}

/// The bytes of a fixture that compresses well.
fn compressible() -> Vec<u8> {
    COMPRESSIBLE_LINE.repeat(COMPRESSIBLE_REPEATS)
}

/// Make bytes that gzip cannot make smaller.
///
/// The generator is a linear congruential one, thus every run of the test gets
/// the same bytes and a failure of the test repeats.
fn incompressible(count: usize) -> Vec<u8> {
    let mut state = GENERATOR_SEED;
    (0..count)
        .map(|_| {
            state = state
                .wrapping_mul(GENERATOR_MULTIPLIER)
                .wrapping_add(GENERATOR_INCREMENT);
            u8::try_from(state >> TOP_BYTE_SHIFT).unwrap_or_default()
        })
        .collect()
}

/// Read a gzip file and answer the bytes that it holds.
fn gunzip(path: &Path) -> Vec<u8> {
    let file = File::open(path).unwrap();
    let mut decoder = GzDecoder::new(file);
    let mut bytes = Vec::new();
    decoder.read_to_end(&mut bytes).unwrap();
    bytes
}

/// Answer the line of a report that starts with a label.
fn line_with<'a>(report: &'a str, label: &str) -> &'a str {
    report
        .lines()
        .find(|line| line.contains(label))
        .unwrap_or_default()
}

#[test]
fn a_run_writes_a_gzip_file_that_holds_the_bytes_of_the_input() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");

    let answer = run(prgz().arg("--input").arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(output.exists(), "the run wrote no file at {output:?}");
    assert_eq!(gunzip(&output), bytes);
}

#[test]
fn a_run_writes_the_file_that_the_output_flag_names() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("named.gz");

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(output.exists(), "the run wrote no file at {output:?}");
    assert!(
        !directory.path().join("data.txt.gz").exists(),
        "the run also wrote the default output file"
    );
    assert_eq!(gunzip(&output), bytes);
}

#[test]
fn a_run_with_no_output_flag_adds_the_suffix_to_the_whole_input_name() {
    let bytes = compressible();
    let (directory, input) = fixture("notes.tar", &bytes);
    let output = directory.path().join("notes.tar.gz");

    let answer = run(prgz().arg("--input").arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(output.exists(), "the run wrote no file at {output:?}");
    assert_eq!(gunzip(&output), bytes);
}

#[test]
fn a_run_with_no_input_flag_prints_the_help_and_fails() {
    let answer = run(&mut prgz());

    assert_eq!(
        answer.code,
        Some(FAILURE_STATUS),
        "the run answered a status of {:?} with {}",
        answer.code,
        answer.stderr
    );
    assert!(
        answer.stderr.contains("--input"),
        "the help text does not name the input flag: {}",
        answer.stderr
    );
}

#[test]
fn a_run_over_a_file_that_is_not_there_names_that_file_and_fails() {
    let directory = tempfile::tempdir().unwrap();
    let input = directory.path().join("not-there.txt");

    let answer = run(prgz().arg("--input").arg(&input));

    assert!(!answer.ok, "the run answered a success");
    assert!(
        answer.stderr.contains(&input.display().to_string()),
        "the message does not name the input file: {}",
        answer.stderr
    );
}

#[test]
fn a_run_that_writes_into_a_directory_that_is_not_there_names_that_file_and_fails() {
    let (directory, input) = fixture("data.txt", &compressible());
    let output = directory.path().join("no-such-directory").join("data.gz");

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output));

    assert!(!answer.ok, "the run answered a success");
    assert!(
        answer.stderr.contains(&output.display().to_string()),
        "the message does not name the output file: {}",
        answer.stderr
    );
}

#[test]
fn a_run_over_a_name_of_many_bytes_per_character_holds_the_bytes_of_the_input() {
    for name in [
        "\u{65e5}\u{672c}\u{8a9e}.txt",
        "caf\u{e9}.txt",
        "\u{1f389}.txt",
    ] {
        let bytes = compressible();
        let (directory, input) = fixture(name, &bytes);
        let output = directory.path().join(format!("{name}.gz"));

        let answer = run(prgz().arg("--input").arg(&input));

        assert!(
            answer.ok,
            "the run over {name} failed with {}",
            answer.stderr
        );
        assert!(output.exists(), "the run over {name} wrote no file");
        assert_eq!(gunzip(&output), bytes, "the run over {name} lost bytes");
    }
}

#[test]
fn the_version_flag_names_the_tool_and_the_build() {
    let answer = run(prgz().arg("--version"));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    let line = answer.stdout.lines().next().unwrap_or_default();
    assert!(line.starts_with("prgz "), "the line is {line:?}");
    assert!(line.contains('('), "the line is {line:?}");
    assert!(line.contains(')'), "the line is {line:?}");
}

#[test]
fn a_run_over_bytes_that_gzip_cannot_compress_warns_and_shows_a_negative_change() {
    let (_directory, input) = fixture("noise.bin", &incompressible(INCOMPRESSIBLE_BYTES));

    let answer = run(prgz().arg("--input").arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(
        answer.stdout.contains("Warning"),
        "the report holds no warning: {}",
        answer.stdout
    );
    let change = line_with(&answer.stdout, "Size change:");
    assert!(change.contains('-'), "the line is {change:?}");
    assert!(change.contains('%'), "the line is {change:?}");
}

#[test]
fn a_run_where_the_output_names_the_input_leaves_the_file_untouched_and_fails() {
    let bytes = compressible();
    let (_directory, input) = fixture("notes.txt", &bytes);

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&input));

    assert!(!answer.ok, "the run answered a success");
    assert!(
        answer.stderr.contains(&input.display().to_string()),
        "the message does not name the file: {}",
        answer.stderr
    );
    assert_eq!(
        std::fs::read(&input).unwrap(),
        bytes,
        "the run changed the bytes of the input file"
    );
}

#[test]
fn a_run_where_a_different_spelling_of_the_output_path_still_names_the_input_leaves_it_untouched() {
    let bytes = compressible();
    let (directory, input) = fixture("notes.txt", &bytes);
    let output = directory.path().join(".").join("notes.txt");

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output));

    assert!(!answer.ok, "the run answered a success");
    assert_eq!(
        std::fs::read(&input).unwrap(),
        bytes,
        "the run changed the bytes of the input file"
    );
}

#[cfg(unix)]
#[test]
fn a_run_where_the_output_is_a_hard_link_to_the_input_leaves_it_untouched() {
    let bytes = compressible();
    let (directory, input) = fixture("a.txt", &bytes);
    let output = directory.path().join("b.txt");
    std::fs::hard_link(&input, &output).unwrap();

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output));

    assert!(!answer.ok, "the run answered a success");
    assert_eq!(
        std::fs::read(&input).unwrap(),
        bytes,
        "the run changed the bytes of the input file"
    );
}

#[test]
fn a_run_over_an_output_that_is_already_there_with_no_answer_available_leaves_it_untouched() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");
    let kept = b"the bytes that the user already had".to_vec();
    std::fs::write(&output, &kept).unwrap();

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .stdin(Stdio::null()));

    assert!(
        !answer.ok,
        "the run replaced the output file though it got no answer"
    );
    assert_eq!(
        std::fs::read(&output).unwrap(),
        kept,
        "the run changed the bytes of the output file though it got no answer"
    );
}

#[test]
fn the_prompt_to_replace_an_output_that_is_already_there_reaches_standard_error() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");
    std::fs::write(&output, b"already there").unwrap();

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .stdin(Stdio::null()));

    assert!(
        answer.stderr.contains(REPLACE_PROMPT_FRAGMENT),
        "the standard error stream does not hold the prompt: {}",
        answer.stderr
    );
    assert!(
        answer.stderr.contains(&output.display().to_string()),
        "the standard error stream does not name the output file: {}",
        answer.stderr
    );
}

#[test]
fn a_y_answer_to_the_prompt_replaces_the_output_that_is_already_there() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");
    std::fs::write(&output, b"stale content that the run must lose").unwrap();

    let answer = run_with_stdin(
        prgz()
            .arg("--input")
            .arg(&input)
            .arg("--output")
            .arg(&output),
        b"y\n",
    );

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert_eq!(gunzip(&output), bytes);
}

#[test]
fn the_yes_flag_replaces_an_output_that_is_already_there_with_no_prompt() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");
    std::fs::write(&output, b"stale content that the run must lose").unwrap();

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .arg("--yes")
        .stdin(Stdio::null()));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert_eq!(gunzip(&output), bytes);
    assert!(
        !answer.stderr.contains(REPLACE_PROMPT_FRAGMENT),
        "the run printed the prompt though --yes answered the question: {}",
        answer.stderr
    );
}

#[test]
fn a_run_over_an_output_that_is_not_there_asks_nothing() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .stdin(Stdio::null()));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(
        !answer.stderr.contains(REPLACE_PROMPT_FRAGMENT),
        "the run printed the prompt though the output was not there: {}",
        answer.stderr
    );
}

/// The output file is complete at the time of the report, thus a report that
/// nobody can read does not change the status.
#[test]
fn a_run_whose_report_cannot_be_written_succeeds_and_keeps_the_whole_output() {
    let bytes = compressible();
    let (directory, input) = fixture("data.txt", &bytes);
    let output = directory.path().join("data.txt.gz");

    let answer = run(prgz().arg("--input").arg(&input).stdout(unread_pipe()));

    assert_eq!(
        answer.code,
        Some(0),
        "the run answered a status of {:?} with {}",
        answer.code,
        answer.stderr
    );
    assert_eq!(gunzip(&output), bytes);
}

/// Nobody saw the question, thus the `y` that waits on standard input does not
/// answer it.
#[test]
fn a_prompt_that_cannot_be_written_means_no_and_leaves_the_output_untouched() {
    let (directory, input) = fixture("data.txt", &compressible());
    let output = directory.path().join("data.txt.gz");
    let kept = b"the bytes that the user already had".to_vec();
    std::fs::write(&output, &kept).unwrap();
    let answer_file = directory.path().join("answer.txt");
    std::fs::write(&answer_file, b"y\n").unwrap();

    let answer = run(prgz()
        .arg("--input")
        .arg(&input)
        .arg("--output")
        .arg(&output)
        .stdin(Stdio::from(File::open(&answer_file).unwrap()))
        .stderr(unread_pipe()));

    assert_eq!(
        answer.code,
        Some(FAILURE_STATUS),
        "the run answered a status of {:?}",
        answer.code
    );
    assert_eq!(
        std::fs::read(&output).unwrap(),
        kept,
        "the run changed the output file though nobody saw the question"
    );
}

#[test]
fn a_run_with_no_input_flag_whose_help_cannot_be_written_still_fails() {
    let answer = run(prgz().stderr(unread_pipe()));

    assert_eq!(
        answer.code,
        Some(FAILURE_STATUS),
        "the run answered a status of {:?}",
        answer.code
    );
}

#[test]
fn a_report_follows_the_locale_of_the_environment() {
    let (_directory, input) = fixture("data.txt", &compressible());

    let american = run(prgz()
        .env(LANG_VARIABLE, AMERICAN_ENGLISH)
        .arg("--input")
        .arg(&input));
    // The German run writes to the same default output path as the American
    // run above, thus that output file is already there by the time this
    // run starts. --yes answers the replace question so this test, which
    // states the locale rule and not the replace rule, stays free of it.
    let german = run(prgz()
        .env(LANG_VARIABLE, GERMAN)
        .arg("--input")
        .arg(&input)
        .arg("--yes"));

    assert!(
        american.ok,
        "the American run failed with {}",
        american.stderr
    );
    assert!(german.ok, "the German run failed with {}", german.stderr);
    assert!(
        american.stdout.contains(SIZE_IN_AMERICAN_ENGLISH),
        "the American report is {}",
        american.stdout
    );
    assert!(
        german.stdout.contains(SIZE_IN_GERMAN),
        "the German report is {}",
        german.stdout
    );
    assert_ne!(american.stdout, german.stdout);
}

#[test]
fn a_report_follows_lc_all_over_lang() {
    let (_directory, input) = fixture("data.txt", &compressible());

    let answer = run(prgz()
        .env(LC_ALL_VARIABLE, GERMAN)
        .env(LANG_VARIABLE, AMERICAN_ENGLISH)
        .arg("--input")
        .arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(
        answer.stdout.contains(SIZE_IN_GERMAN),
        "the report is {}",
        answer.stdout
    );
}

#[test]
fn a_report_follows_lc_numeric_over_lang() {
    let (_directory, input) = fixture("data.txt", &compressible());

    let answer = run(prgz()
        .env(LC_NUMERIC_VARIABLE, GERMAN)
        .env(LANG_VARIABLE, AMERICAN_ENGLISH)
        .arg("--input")
        .arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(
        answer.stdout.contains(SIZE_IN_GERMAN),
        "the report is {}",
        answer.stdout
    );
}

#[test]
fn a_report_follows_lc_all_over_lc_numeric() {
    let (_directory, input) = fixture("data.txt", &compressible());

    let answer = run(prgz()
        .env(LC_ALL_VARIABLE, AMERICAN_ENGLISH)
        .env(LC_NUMERIC_VARIABLE, GERMAN)
        .arg("--input")
        .arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(
        answer.stdout.contains(SIZE_IN_AMERICAN_ENGLISH),
        "the report is {}",
        answer.stdout
    );
}

#[test]
fn a_report_follows_lang_when_lc_all_is_empty() {
    let (_directory, input) = fixture("data.txt", &compressible());

    let answer = run(prgz()
        .env(LC_ALL_VARIABLE, "")
        .env(LANG_VARIABLE, GERMAN)
        .arg("--input")
        .arg(&input));

    assert!(answer.ok, "the run failed with {}", answer.stderr);
    assert!(
        answer.stdout.contains(SIZE_IN_GERMAN),
        "the report is {}",
        answer.stdout
    );
}

/// The exit status that a shell reports for a process that SIGHUP ends
/// outright. POSIX gives SIGHUP the number 1, and the shell convention adds
/// 128 to a signal number to report a process that the signal ended.
const SECOND_SIGHUP_EXIT_STATUS: i32 = 129;

/// The exit status that a shell reports for a process that SIGINT ends
/// outright. POSIX gives SIGINT the number 2.
const SECOND_SIGINT_EXIT_STATUS: i32 = 130;

/// The name of the input of the section of the file below. The input is a
/// named pipe, thus a read of it blocks until a writer gives it bytes.
const STALLED_INPUT_NAME: &str = "stalled.fifo";

/// The name of the output of the section of the file below. The run never
/// reads a byte off the stalled input, thus this file gains no bytes that a
/// test must check, only its own presence on the disk.
const STALLED_OUTPUT_NAME: &str = "stalled.fifo.gz";

/// The time between polls of the exit state of a child process. A short
/// interval keeps a passing test quick.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(50);

/// The time between two lines of [`StalledRun::feed_until_exit`]. The lines of
/// a whole [`ENDS_DEADLINE`] have 12,000 bytes together, and the buffer of a
/// pipe holds 16,384 bytes or more.
#[cfg(unix)]
const FEED_POLL: std::time::Duration = std::time::Duration::from_millis(100);

/// The time in which a run must stay alive after one signal that a blocked read
/// keeps the run from answering. Nothing must occur in this time.
const QUIET_AFTER_SIGNAL: std::time::Duration = std::time::Duration::from_secs(3);

/// The time that the test gives a run to end after the signal that must end
/// it.
const ENDS_DEADLINE: std::time::Duration = testwait::EVENT_BOUND;

/// The time that the test gives the write end of the FIFO to open. The open
/// call blocks until the run opens the read end of the same path, thus a run
/// that never reaches that open call would else block the open call, and the
/// test, forever.
const WRITER_OPEN_DEADLINE: std::time::Duration = testwait::EVENT_BOUND;

/// The time that the test gives the run to make its output file. The run
/// makes that file right before it starts the read loop, thus the file
/// answers whether the run passed every step before that loop: the open of
/// the stalled input, the check that the output does not name the input, and
/// the make of the output file itself.
const OUTPUT_APPEARS_DEADLINE: std::time::Duration = testwait::EVENT_BOUND;

/// The time that the test waits, once the output file answers that the run
/// passed every step before the read loop, before it sends the first signal.
///
/// The steps of the loop still ahead of the run at that point touch no file
/// and ask the system for nothing: it makes the gzip encoder, it makes the
/// buffer of the read, and it reads the stop flag once before the read that
/// never returns. A run gets a CPU slice to cross that little ground long
/// before a wait of this length passes, thus the wait settles the run into
/// the read before the first signal, without a guess at the whole distance
/// from the start of the run to that read.
const SETTLE_BEFORE_FIRST_SIGNAL: std::time::Duration = std::time::Duration::from_millis(500);

/// Ends a child process, and reaps it, when the guard drops.
///
/// A test of this section spawns a run that a read keeps alive on purpose. A
/// panic that unwinds through such a test must still leave no process behind,
/// thus every path through the test owns one of these before it sends a
/// single signal.
#[cfg(unix)]
struct KillOnDrop(std::process::Child);

#[cfg(unix)]
impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Make a named pipe at `path` with the `mkfifo` command of the platform.
#[cfg(unix)]
fn mkfifo(path: &Path) {
    let status = childenv::fixture_command("mkfifo")
        .arg(path)
        .status()
        .expect("the platform has no mkfifo command");
    assert!(status.success(), "mkfifo failed for {path:?}");
}

/// Open the write end of the FIFO at `path` and answer the handle.
///
/// The open call blocks until a reader opens the same path, thus the
/// function runs it on its own thread and gives the caller a bounded wait
/// through [`WRITER_OPEN_DEADLINE`]. A run that never opens the read end
/// would else block the open call, and the caller, forever.
#[cfg(unix)]
fn open_fifo_writer(path: &Path) -> File {
    let path = path.to_path_buf();
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let file = std::fs::OpenOptions::new().write(true).open(&path);
        let _ = sender.send(file);
    });
    receiver
        .recv_timeout(WRITER_OPEN_DEADLINE)
        .expect("the write end of the FIFO did not open within the deadline")
        .expect("the write end of the FIFO did not open")
}

/// Poll for an empty file at `path`, up to [`OUTPUT_APPEARS_DEADLINE`], and
/// answer whether it appeared within that time.
///
/// The run makes its output file empty, also when a file was already there,
/// and it writes nothing to that file before its first read returns.
#[cfg(unix)]
fn wait_for_empty_file(path: &Path) -> bool {
    let deadline = std::time::Instant::now() + OUTPUT_APPEARS_DEADLINE;
    while std::time::Instant::now() < deadline {
        if std::fs::metadata(path).is_ok_and(|data| data.len() == 0) {
            return true;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    false
}

/// Poll `child` for [`QUIET_AFTER_SIGNAL`] and answer whether it was still
/// running at the end of that time.
#[cfg(unix)]
fn stays_alive(child: &mut std::process::Child) -> bool {
    let deadline = std::time::Instant::now() + QUIET_AFTER_SIGNAL;
    while std::time::Instant::now() < deadline {
        if matches!(child.try_wait(), Ok(Some(_))) {
            return false;
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    true
}

/// Poll `child` for [`ENDS_DEADLINE`] and answer its exit status once it
/// ends, or `None` when the deadline passes first.
#[cfg(unix)]
fn wait_for_exit(child: &mut std::process::Child) -> Option<std::process::ExitStatus> {
    let deadline = std::time::Instant::now() + ENDS_DEADLINE;
    while std::time::Instant::now() < deadline {
        if let Ok(Some(status)) = child.try_wait() {
            return Some(status);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
    None
}

/// The content of an output file that is already there before a run starts.
#[cfg(unix)]
const EARLIER_CONTENT: &[u8] = b"the bytes that the user already had";

/// The count of columns of the pseudo-terminal of a test. No test reads the
/// layout of the progress bar, thus each usual width is correct.
#[cfg(unix)]
const TERMINAL_COLUMNS: u16 = 80;

/// The shell that puts the output streams of a run on its controlling
/// terminal, and then replaces itself with the run. The process ID of the
/// shell is thus the process ID of the run.
#[cfg(unix)]
const SHELL: &str = "/bin/sh";

/// The script that [`SHELL`] runs. The first argument after the script is the
/// program, and the other arguments go to that program.
#[cfg(unix)]
const OUTPUT_ON_TERMINAL: &str = "exec \"$0\" \"$@\" >/dev/tty 2>&1";

/// One run whose input is a named pipe that the test holds open.
///
/// The run reads each byte that the test gives it, and then its next read
/// blocks. Thus the run cannot end before the test sends its signal.
#[cfg(unix)]
struct StalledRun {
    /// The process of the run.
    process: KillOnDrop,
    /// The write end of the input. A drop of it is the end of the input.
    writer: Option<File>,
    /// The path of the output file.
    output: PathBuf,
    /// The directory that holds the input and the output.
    _directory: TempDir,
}

#[cfg(unix)]
impl StalledRun {
    /// Start a run that inherits each signal of `ignored` as ignored.
    fn start(ignored: &[std::ffi::c_int]) -> Self {
        Self::start_command(prgz(), ignored, None)
    }

    /// Start a run that replaces an output file that is already there.
    fn start_over_an_output() -> Self {
        let mut command = prgz();
        command.arg("--yes");
        Self::start_command(command, &[], Some(EARLIER_CONTENT))
    }

    /// Start `command` over a new named pipe, and wait until the run is at its
    /// read of that pipe.
    ///
    /// The run inherits each signal of `ignored` as ignored, and each other
    /// stop signal at its default action. `earlier` is the content of an output
    /// file that is there before the run starts.
    fn start_command(
        mut command: Command,
        ignored: &[std::ffi::c_int],
        earlier: Option<&[u8]>,
    ) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let input = directory.path().join(STALLED_INPUT_NAME);
        let output = directory.path().join(STALLED_OUTPUT_NAME);
        mkfifo(&input);
        if let Some(earlier) = earlier {
            std::fs::write(&output, earlier).unwrap();
        }
        command
            .arg("--input")
            .arg(&input)
            .arg("--output")
            .arg(&output)
            .stdout(Stdio::null());
        stopsignals::testing::start_with_dispositions(&mut command, ignored);
        let process = KillOnDrop(command.spawn().expect("the run did not start"));
        // The command can hold a copy of the terminal of the test. A closed
        // terminal needs each copy closed.
        drop(command);

        // The open call of the write end blocks until the run opens the read
        // end of the same path, thus its return also tells the test that the
        // run passed its own open and moved on toward the read that never
        // returns.
        let writer = open_fifo_writer(&input);
        assert!(
            wait_for_empty_file(&output),
            "the run never made its output file, thus the test could not tell \
             that the run passed every step before the read that never returns"
        );
        std::thread::sleep(SETTLE_BEFORE_FIRST_SIGNAL);
        Self {
            process,
            writer: Some(writer),
            output,
            _directory: directory,
        }
    }

    /// Send `signal` to the run with the `kill` command of the platform.
    fn send(&self, signal: std::ffi::c_int) {
        let pid = self.process.0.id();
        let status = childenv::fixture_command("kill")
            .arg(format!("-{signal}"))
            .arg(pid.to_string())
            .status()
            .expect("the platform has no kill command");
        assert!(status.success(), "kill -{signal} {pid} failed");
    }

    /// Give the run one more line of input at each look at its state, until it
    /// ends. Answer its exit status, or `None` when the deadline passes first.
    ///
    /// A run that a signal stops reads the stop flag before its next read, thus
    /// one line is sufficient after the signal arrives. The lines together are
    /// smaller than the buffer of a pipe, thus no write here blocks. A run that
    /// already ended gives a write error, which says nothing about the run.
    fn feed_until_exit(&mut self) -> Option<std::process::ExitStatus> {
        let deadline = std::time::Instant::now() + ENDS_DEADLINE;
        while std::time::Instant::now() < deadline {
            if let Some(writer) = &mut self.writer {
                let _ = writer.write_all(COMPRESSIBLE_LINE);
            }
            if let Ok(Some(status)) = self.process.0.try_wait() {
                return Some(status);
            }
            std::thread::sleep(FEED_POLL);
        }
        None
    }
}

#[cfg(unix)]
#[test]
fn a_first_stop_signal_removes_the_part_file_and_fails_the_run() {
    for signal in [libc::SIGHUP, libc::SIGINT, libc::SIGTERM] {
        let mut run = StalledRun::start(&[]);

        run.send(signal);
        let status = run
            .feed_until_exit()
            .unwrap_or_else(|| panic!("the run did not end after signal {signal}"));

        assert_eq!(
            status.code(),
            Some(FAILURE_STATUS),
            "signal {signal} ended the run with {status:?}"
        );
        assert!(
            !run.output.exists(),
            "signal {signal} left a part of a gzip stream on the disk"
        );
    }
}

/// `nohup` starts its child with SIGHUP set to ignore.
#[cfg(unix)]
#[test]
fn a_hangup_that_the_parent_ignores_does_not_stop_the_run() {
    let bytes = compressible();
    let mut run = StalledRun::start(&[libc::SIGHUP]);

    run.send(libc::SIGHUP);
    let mut writer = run.writer.take().unwrap();
    writer.write_all(&bytes).unwrap();
    drop(writer);
    let status = wait_for_exit(&mut run.process.0).expect("the run did not end with its input");

    assert!(status.success(), "the run ended with {status:?}");
    assert_eq!(gunzip(&run.output), bytes);
}

#[cfg(unix)]
#[test]
fn a_first_stop_signal_that_cannot_land_leaves_the_process_alive_and_a_second_one_ends_it() {
    let mut run = StalledRun::start(&[]);

    run.send(libc::SIGINT);
    assert!(
        stays_alive(&mut run.process.0),
        "the run ended after one SIGINT, though its read of the stalled \
         input never returns and never gives the run a second look at the \
         stop flag; a wrong order of registration answers the first signal \
         instead of the second"
    );

    run.send(libc::SIGINT);
    let status = wait_for_exit(&mut run.process.0)
        .expect("the run did not end within the deadline after the second SIGINT");

    assert_eq!(
        status.code(),
        Some(SECOND_SIGINT_EXIT_STATUS),
        "the run ended with a status of {status:?}, not the status that a \
         process ended by SIGINT reports"
    );
    assert!(
        run.output.exists(),
        "the second SIGINT left no output file on the disk, though no \
         cleanup runs on that path"
    );
}

/// A closed terminal can send two hangups to a run in the foreground. No person
/// is there to remove the part file after them.
#[cfg(unix)]
#[test]
fn a_second_hangup_removes_the_part_file_and_ends_a_run_that_a_read_blocks() {
    let mut run = StalledRun::start(&[]);

    run.send(libc::SIGHUP);
    assert!(
        stays_alive(&mut run.process.0),
        "the run ended after one SIGHUP, though its read never returns"
    );

    run.send(libc::SIGHUP);
    let status = wait_for_exit(&mut run.process.0)
        .expect("the run did not end within the deadline after the second SIGHUP");

    assert_eq!(
        status.code(),
        Some(SECOND_SIGHUP_EXIT_STATUS),
        "the run ended with a status of {status:?}"
    );
    assert!(
        !run.output.exists(),
        "the second SIGHUP left a part of a gzip stream on the disk"
    );
}

/// The run did not make this output file, thus no signal removes it.
#[cfg(unix)]
#[test]
fn a_second_hangup_leaves_an_output_file_that_was_already_there() {
    let mut run = StalledRun::start_over_an_output();

    run.send(libc::SIGHUP);
    assert!(
        stays_alive(&mut run.process.0),
        "the run ended after one SIGHUP, though its read never returns"
    );

    run.send(libc::SIGHUP);
    let status = wait_for_exit(&mut run.process.0)
        .expect("the run did not end within the deadline after the second SIGHUP");

    assert_eq!(
        status.code(),
        Some(SECOND_SIGHUP_EXIT_STATUS),
        "the run ended with a status of {status:?}"
    );
    assert!(
        run.output.exists(),
        "the second SIGHUP removed an output file that the run did not make"
    );
}

/// The kernel sends the hangup here, and each write to the terminal fails after
/// it. A run that panics on such a write ends with a different status.
#[cfg(unix)]
#[test]
fn a_closed_terminal_removes_the_part_file() {
    let terminal = gitscratch::testing::pty::Pty::open(TERMINAL_COLUMNS);
    let binary = prgz();
    let mut command = childenv::fixture_command(SHELL);
    command
        .args(["-c", OUTPUT_ON_TERMINAL])
        .arg(binary.get_program());
    terminal.give_as_controlling_terminal(&mut command);
    let mut run = StalledRun::start_command(command, &[], None);

    drop(terminal);
    let status = run
        .feed_until_exit()
        .expect("the run did not end after its terminal closed");

    // The count of the hangups is the choice of the kernel. One hangup stops
    // the run between two blocks, and a second one ends it at once.
    assert!(
        matches!(
            status.code(),
            Some(FAILURE_STATUS | SECOND_SIGHUP_EXIT_STATUS)
        ),
        "the run ended with a status of {status:?}"
    );
    assert!(
        !run.output.exists(),
        "the closed terminal left a part of a gzip stream on the disk"
    );
}
