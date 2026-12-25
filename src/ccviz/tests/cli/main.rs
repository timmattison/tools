//! End-to-end tests of the `ccviz` binary.
//!
//! Each run gets a home directory and a projects directory of its own, thus no
//! test reads `~/.claude`.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]
#![warn(clippy::indexing_slicing)]

mod replay;
mod sculta;
mod skyline;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::time::Duration;

use ccviz::table::{REST_NAME, REST_NAME_BESIDE_OTHER};

/// A text that a page must never hold.
const SECRET: &str = "SECRET-PROMPT-TEXT";

/// The transcript of the fixture. It has 2 usable entries of `tools`, 1 of
/// `gsw`, and 2 lines that the reader cannot use.
const TRANSCRIPT: &str = r#"{"type":"last-prompt","lastPrompt":"SECRET-PROMPT-TEXT"}
{"type":"user","timestamp":"2026-12-22T03:28:45.543Z","cwd":"/code/tools-worktrees/issue-8","message":{"role":"user","content":"SECRET-PROMPT-TEXT"}}
{"type":"assistant","timestamp":"2026-12-24T12:00:00Z","cwd":"/code/tools","message":{"id":"msg_1","model":"claude-opus-5-5","usage":{"input_tokens":3,"output_tokens":40},"content":[{"type":"text","text":"SECRET-PROMPT-TEXT"},{"type":"tool_use","name":"Read","input":{"file_path":"SECRET-PROMPT-TEXT"}}]}}
{"type":"user","timestamp":"2026-12-24T12:00:01Z","cwd":"/code/gsw","message":{"role":"user","content":[{"type":"tool_result","content":"SECRET-PROMPT-TEXT"}]}}
SECRET-PROMPT-TEXT
{"type":"user","timestamp":"SECRET-PROMPT-TEXT","cwd":"/code/tools"}
"#;

/// The directories of one run.
struct Fixture {
    dir: tempfile::TempDir,
}

impl Fixture {
    /// A fixture with [`TRANSCRIPT`] in its store.
    fn new() -> Self {
        let fixture = Self {
            dir: tempfile::tempdir().expect("a temporary directory"),
        };
        let folder = fixture.store().join("-code-tools");
        fs::create_dir_all(&folder).expect("the store");
        fs::create_dir(fixture.work()).expect("the working directory");
        fs::write(folder.join("session.jsonl"), TRANSCRIPT).expect("the transcript");
        fixture
    }

    fn home(&self) -> PathBuf {
        self.dir.path().join("home")
    }

    /// The default projects directory of the home directory.
    fn store(&self) -> PathBuf {
        self.home().join(".claude").join("projects")
    }

    /// The current directory of the run.
    fn work(&self) -> PathBuf {
        self.dir.path().join("work")
    }

    /// The path of the page that [`Fixture::stream`] asks for.
    fn output(&self) -> PathBuf {
        self.dir.path().join("graph.html")
    }

    fn command(&self) -> Command {
        let mut command = childenv::fixture_command(env!("CARGO_BIN_EXE_ccviz"));
        command
            .current_dir(self.work())
            .env("HOME", self.home())
            .env("TZ", "UTC")
            .env("COLUMNS", "120");
        command
    }

    /// `ccviz stream` with `--projects-dir`, `-o`, and `arguments`.
    fn stream(&self, arguments: &[&str]) -> Command {
        let mut command = self.command();
        command
            .arg("stream")
            .arg("--projects-dir")
            .arg(self.store())
            .arg("-o")
            .arg(self.output())
            .args(arguments);
        command
    }

    /// The page of a run of [`Fixture::stream`] that must pass.
    fn page(&self, arguments: &[&str]) -> String {
        let output = run(&mut self.stream(arguments));
        assert!(output.status.success(), "{}", stderr(&output));
        fs::read_to_string(self.output()).expect("the page")
    }
}

/// Runs `command`, and fails when it does not end.
fn run(command: &mut Command) -> Output {
    run_within(command, testwait::EVENT_BOUND)
}

/// Runs `command`, and fails when it does not end in `limit`.
fn run_within(command: &mut Command, limit: Duration) -> Output {
    let output = runlimit::run_with_limit(command, limit);
    output.unwrap_or_else(|failure| panic!("{command:?}: {failure:?}"))
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).expect("text")
}

/// The standard error of a run, with no color codes. A test run can force the
/// colors of clap on.
fn stderr(output: &Output) -> String {
    testcolor::strip_ansi(&String::from_utf8_lossy(&output.stderr))
}

/// The text of an error on one line, because clap breaks a long text.
fn message(output: &Output) -> String {
    stderr(output)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Whether the page has a layer of this name.
fn has_layer(page: &str, name: &str) -> bool {
    page.contains(&format!("data-name=\"{name}\""))
}

fn assert_no_file(path: &Path) {
    assert!(!path.exists(), "{} exists", path.display());
}

#[test]
fn a_run_writes_the_page_and_prints_its_path() {
    let fixture = Fixture::new();

    let output = run(&mut fixture.stream(&[]));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), format!("{}\n", fixture.output().display()));
    let page = fs::read_to_string(fixture.output()).expect("the page");
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(page.contains("<title>Claude Code messages by project</title>"));
    assert!(page.contains("one bucket for each day, 2026-12-22 to 2026-12-24"));
    assert!(has_layer(&page, "tools") && has_layer(&page, "gsw"));
}

#[test]
fn the_closing_line_gives_the_counts() {
    let output = run(&mut Fixture::new().stream(&[]));

    assert_eq!(
        stderr(&output),
        "files read: 1, files not readable: 0, entries used: 3, lines skipped: 2\n"
    );
}

#[test]
fn the_defaults_are_the_store_of_the_home_directory_and_a_file_in_the_current_directory() {
    let fixture = Fixture::new();

    let output = run(fixture.command().arg("stream"));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "ccviz-stream.html\n");
    let page = fs::read_to_string(fixture.work().join("ccviz-stream.html")).expect("the page");
    assert!(has_layer(&page, "tools"));
}

#[test]
fn a_page_never_holds_the_text_of_a_session() {
    let fixture = Fixture::new();

    for layers in ["project", "tool", "model"] {
        let mut command = fixture.stream(&["--by", layers]);
        let output = run(&mut command);
        let page = fs::read_to_string(fixture.output()).expect("the page");

        assert!(output.status.success(), "{}", stderr(&output));
        for text in [page, stdout(&output), stderr(&output)] {
            assert!(!text.contains(SECRET), "--by {layers}: {text}");
        }
    }
}

#[test]
fn the_options_select_the_layers_the_measure_and_the_buckets() {
    let fixture = Fixture::new();

    let tools = fixture.page(&["--by", "tool"]);
    assert!(tools.contains("tool calls by tool") && has_layer(&tools, "Read"));

    let models = fixture.page(&["--by", "model", "--measure", "tokens"]);
    assert!(models.contains("tokens by model"));
    assert!(has_layer(&models, "claude-opus-5-5"));
    assert!(models.contains("data-values=\"43\""), "{models}");

    let weeks = fixture.page(&["--bucket", "week"]);
    assert!(weeks.contains("one bucket for each week, 2026-12-22 to 2026-12-24"));

    // The Monday of the week is before the range, thus the page does not give it.
    let days = fixture.page(&[
        "--bucket",
        "week",
        "--since",
        "2026-12-23",
        "--until",
        "2026-12-24",
    ]);
    assert!(days.contains("one bucket for each week, 2026-12-23 to 2026-12-24"));

    let top = fixture.page(&["--top", "1"]);
    assert!(has_layer(&top, "tools") && has_layer(&top, "other"));
    assert!(!has_layer(&top, "gsw"));

    let range = fixture.page(&["--since", "2026-12-24", "--until", "2026-12-24"]);
    assert!(range.contains("2026-12-24 to 2026-12-24"));
}

/// One answer with 2 tool calls. The call `Bash` has an ID, and the call
/// `Grep` has none.
fn answer_with_two_calls(timestamp: &str) -> String {
    format!(
        r#"{{"type":"assistant","timestamp":"{timestamp}","cwd":"/code/tools","message":{{"content":[{{"type":"tool_use","id":"toolu_1","name":"Bash","input":{{}}}},{{"type":"tool_use","name":"Grep","input":{{}}}}]}}}}"#
    )
}

#[test]
fn a_copy_of_a_session_does_not_count_its_tool_calls_again() {
    let fixture = Fixture::new();
    // The copy is before the original in the order of the paths.
    for (folder, timestamp) in [
        ("-code-a-copy", "2026-12-24T12:00:00Z"),
        ("-code-b-original", "2026-12-23T12:00:00Z"),
    ] {
        let folder = fixture.store().join(folder);
        fs::create_dir(&folder).expect("the folder");
        fs::write(
            folder.join("session.jsonl"),
            answer_with_two_calls(timestamp),
        )
        .expect("the transcript");
    }

    let page = fixture.page(&["--by", "tool", "--since", "2026-12-23"]);

    // A call with an ID counts one time, on the earliest day.
    assert!(
        page.contains("data-name=\"Bash\" data-values=\"1 0\""),
        "{page}"
    );
    // A call with no ID always counts.
    assert!(
        page.contains("data-name=\"Grep\" data-values=\"1 1\""),
        "{page}"
    );
}

#[test]
fn a_bucket_is_a_day_of_the_local_time_zone() {
    let fixture = Fixture::new();

    let output = run(fixture.stream(&[]).env("TZ", "EST5"));

    // The first entry is at 03:28 UTC on 2026-12-22.
    assert!(output.status.success(), "{}", stderr(&output));
    let page = fs::read_to_string(fixture.output()).expect("the page");
    assert!(page.contains("2026-12-21 to 2026-12-24"), "{page}");
}

#[test]
fn an_impossible_combination_is_a_usage_error() {
    let fixture = Fixture::new();

    for (arguments, texts) in [
        (
            ["--measure", "tokens", "--by", "tool"],
            ["--measure tokens", "--by project"],
        ),
        (
            ["--since", "2026-12-24", "--until", "2026-12-23"],
            ["--since", "--until"],
        ),
    ] {
        let output = run(&mut fixture.stream(&arguments));

        assert_eq!(output.status.code(), Some(2), "{}", stderr(&output));
        for text in texts {
            assert!(message(&output).contains(text), "{}", message(&output));
        }
        // The options belong to the subcommand, thus its usage is the correct one.
        let usage = "Usage: ccviz stream [OPTIONS]";
        assert!(message(&output).contains(usage), "{}", message(&output));
        assert_no_file(&fixture.output());
    }
}

#[test]
fn a_value_that_an_option_does_not_take_is_a_usage_error() {
    let fixture = Fixture::new();

    for arguments in [
        ["--top", "0"],
        ["--since", "24.12.2026"],
        ["--until", "2026-02-30"],
        // chrono reads this date as a day of the year 26.
        ["--since", "26-12-01"],
        ["--until", "26-12-24"],
        ["--by", "session"],
    ] {
        let output = run(&mut fixture.stream(&arguments));

        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_no_file(&fixture.output());
    }
}

#[test]
fn a_projects_directory_that_does_not_exist_names_the_next_step() {
    let fixture = Fixture::new();
    let missing = fixture.dir.path().join("missing");

    let output = run(fixture
        .command()
        .arg("stream")
        .arg("--projects-dir")
        .arg(&missing)
        .arg("-o")
        .arg(fixture.output()));

    assert_eq!(output.status.code(), Some(1));
    let message = message(&output);
    assert!(
        message.contains(&missing.display().to_string()),
        "{message}"
    );
    assert!(message.contains("Give the directory"), "{message}");
    assert!(message.contains("--projects-dir"), "{message}");
    assert_no_file(&fixture.output());
}

#[test]
fn a_range_with_no_entry_names_the_next_step() {
    let fixture = Fixture::new();

    let output = run(&mut fixture.stream(&["--since", "2027-01-01"]));

    assert_eq!(output.status.code(), Some(1));
    let message = message(&output);
    assert!(message.contains("no messages from 2027-01-01"), "{message}");
    assert!(message.contains("larger range"), "{message}");
    assert_no_file(&fixture.output());
}

#[test]
fn a_store_with_no_entry_names_the_next_step() {
    let fixture = Fixture::new();
    let empty = fixture.dir.path().join("empty");
    fs::create_dir(&empty).expect("the directory");

    let output = run(fixture
        .command()
        .arg("stream")
        .arg("--projects-dir")
        .arg(&empty));

    assert_eq!(output.status.code(), Some(1));
    let message = message(&output);
    assert!(message.contains("hold no messages."), "{message}");
    assert!(message.contains("--projects-dir"), "{message}");
}

#[test]
fn a_range_that_is_too_large_names_the_next_step() {
    for (bucket, can_use_weeks) in [("day", true), ("week", false)] {
        let arguments = ["--since", "0001-01-01", "--bucket", bucket];
        let output = run(&mut Fixture::new().stream(&arguments));

        assert_eq!(output.status.code(), Some(1));
        let message = message(&output);
        assert!(message.contains("Make the range smaller"), "{message}");
        let has_advice = message.contains("--bucket week");
        assert_eq!(has_advice, can_use_weeks, "{message}");
    }
}

#[test]
fn a_page_that_cannot_be_written_names_the_next_step() {
    let fixture = Fixture::new();
    let output_file = fixture.dir.path().join("missing").join("graph.html");

    let output = run(fixture.command().args(["stream", "-o"]).arg(&output_file));

    assert_eq!(output.status.code(), Some(1));
    let message = message(&output);
    assert!(
        message.contains(&output_file.display().to_string()),
        "{message}"
    );
    assert!(message.contains("--output"), "{message}");
    assert_eq!(stdout(&output), "");
}

#[test]
fn the_help_gives_each_name_of_the_layer_of_the_rest() {
    let output = run(Fixture::new().command().args(["stream", "--help"]));

    assert!(output.status.success(), "{}", stderr(&output));
    let help = testcolor::strip_ansi(&stdout(&output));
    for name in [REST_NAME, REST_NAME_BESIDE_OTHER] {
        assert!(help.contains(&format!("`{name}`")), "no {name} in {help}");
    }
}

#[test]
fn the_version_has_the_form_of_the_repository() {
    let output = run(Fixture::new().command().arg("--version"));

    let version = stdout(&output);
    let expected = concat!("ccviz ", env!("CARGO_PKG_VERSION"), " (");
    assert!(version.starts_with(expected), "{version}");
    assert!(version.trim_end().ends_with(')'), "{version}");
}

/// The start of the progress bar.
#[cfg(unix)]
const BAR: &str = "Files [";

#[cfg(unix)]
#[test]
fn a_terminal_shows_a_progress_bar_and_a_pipe_does_not() {
    let fixture = Fixture::new();

    let pipe = run(&mut fixture.stream(&[]));
    let terminal =
        gitscratch::testing::pty::Pty::open(120).run_with_output_on_terminal(fixture.stream(&[]));

    assert!(terminal.status.success());
    let shown = testcolor::strip_ansi(&stdout(&terminal));
    assert!(shown.contains(BAR), "{shown}");
    assert!(shown.contains("(0/1)"), "{shown}");
    assert!(!stderr(&pipe).contains(BAR), "{}", stderr(&pipe));
}
