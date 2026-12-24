//! End-to-end tests of `ccviz replay`.
#![expect(
    clippy::indexing_slicing,
    reason = "an index that is not in the page fails the test"
)]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use gitscratch::testing::{not_a_repository, TestRepo};
use serde_json::{json, Value};

use super::{assert_no_file, message, run, stderr, stdout, Fixture, SECRET};

const SESSION: &str = "0a1b2c3d-1111-2222-3333-444455556666";

/// The project of the fixtures. No directory with this path exists, thus the
/// runs also show that a project can be gone.
const PROJECT: &str = "/ccviz-fixture/tools";

/// An entry of the model at `time` on 2026-12-24, with one call of `tool` on
/// `path`.
fn call(time: &str, cwd: &Path, tool: &str, path: &str) -> Value {
    json!({
        "type": "assistant",
        "timestamp": format!("2026-12-24T{time}Z"),
        "cwd": cwd,
        "sessionId": SESSION,
        "isSidechain": false,
        "message": {"content": [
            {"type": "text", "text": SECRET},
            {"type": "tool_use", "name": tool, "input": {"file_path": path, "content": SECRET}},
        ]},
    })
}

/// A fixture whose store holds one transcript with `entries`.
fn fixture(entries: &[Value]) -> Fixture {
    let fixture = Fixture::new();
    let lines: Vec<String> = entries.iter().map(Value::to_string).collect();
    fs::write(
        fixture.store().join("-code-tools").join("replay.jsonl"),
        lines.join("\n"),
    )
    .expect("the transcript");
    fixture
}

/// Four events of [`PROJECT`] with gaps of 10 s, 100 s, and 100 s.
fn project_fixture() -> Fixture {
    let project = Path::new(PROJECT);
    let worktree = Path::new("/ccviz-fixture/tools-worktrees/issue-8");
    let prompt = json!({
        "type": "user", "timestamp": "2026-12-24T11:59:00Z", "cwd": PROJECT, "sessionId": SESSION,
        "message": {"content": SECRET},
    });
    let elsewhere = Path::new("/ccviz-fixture/gsw");
    fixture(&[
        prompt,
        call(
            "12:00:00",
            project,
            "Read",
            "/ccviz-fixture/tools/src/日本語.rs",
        ),
        call(
            "12:00:05",
            elsewhere,
            "Read",
            "/ccviz-fixture/tools/src/not-here.rs",
        ),
        call(
            "12:00:10",
            worktree,
            "Write",
            "/ccviz-fixture/tools-worktrees/issue-8/README.md",
        ),
        call(
            "12:01:50",
            project,
            "Read",
            "/ccviz-fixture/SECRET-PROMPT-TEXT/notes.md",
        ),
        call(
            "12:03:30",
            project,
            "Read",
            "/ccviz-fixture/tools/README.md",
        ),
    ])
}

/// `ccviz replay` with the store of the fixture, `-o`, and `arguments`.
fn replay(fixture: &Fixture, arguments: &[&str]) -> Command {
    let mut command = fixture.command();
    command
        .arg("replay")
        .arg("--projects-dir")
        .arg(fixture.store())
        .arg("-o")
        .arg(fixture.output())
        .args(arguments);
    command
}

/// `ccviz replay` of [`PROJECT`].
fn replay_project(fixture: &Fixture, arguments: &[&str]) -> Command {
    let mut command = replay(fixture, &["--project", PROJECT]);
    command.args(arguments);
    command
}

/// The inline data of the page at `path`.
fn data_of(path: &Path) -> Value {
    let page = fs::read_to_string(path).expect("the page");
    let data = page
        .split_once("<script id=\"data\" type=\"application/json\">")
        .and_then(|(_, rest)| rest.split_once("</script>"))
        .map(|(data, _)| data)
        .expect("the inline data");
    serde_json::from_str(data).expect("JSON")
}

/// The inline data of the page of a run that must pass.
fn data(fixture: &Fixture, command: &mut Command) -> Value {
    let output = run(command);
    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    data_of(&fixture.output())
}

/// The name of the file of each event, in the order of time.
fn files(data: &Value) -> Vec<&str> {
    data["events"]
        .as_array()
        .expect("the events")
        .iter()
        .map(|event| {
            let node = event["node"]
                .as_u64()
                .and_then(|node| usize::try_from(node).ok());
            data["nodes"][node.expect("a node")]["name"]
                .as_str()
                .expect("a name")
        })
        .collect()
}

/// The next step of a run that failed with status 1 and wrote no page.
fn failure(fixture: &Fixture, output: &Output) -> String {
    assert_eq!(output.status.code(), Some(1), "{}", stderr(output));
    assert_eq!(stdout(output), "");
    assert_no_file(&fixture.output());
    message(output)
}

#[test]
fn a_run_writes_the_page_and_prints_its_path() {
    let fixture = project_fixture();

    let output = run(&mut replay_project(&fixture, &[]));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), format!("{}\n", fixture.output().display()));
    assert_eq!(
        stderr(&output),
        "files read: 2, files not readable: 0, entries used: 9, lines skipped: 2\n"
    );
    let page = fs::read_to_string(fixture.output()).expect("the page");
    assert!(page.starts_with("<!DOCTYPE html>"));
    assert!(
        page.contains("<title>Claude Code in tools</title>"),
        "{page}"
    );
    assert_eq!(
        files(&data_of(&fixture.output())),
        ["日本語.rs", "README.md", "notes.md", "README.md"]
    );
}

#[test]
fn the_default_page_is_a_file_in_the_current_directory() {
    let fixture = project_fixture();

    let output = run(fixture.command().args(["replay", "--project", PROJECT]));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert_eq!(stdout(&output), "ccviz-replay.html\n");
    assert_eq!(
        files(&data_of(&fixture.work().join("ccviz-replay.html"))).len(),
        4
    );
}

#[test]
fn a_page_never_holds_the_text_of_a_session_or_a_directory_outside_the_project() {
    let fixture = project_fixture();

    let output = run(&mut replay_project(&fixture, &[]));

    let page = fs::read_to_string(fixture.output()).expect("the page");
    assert!(
        page.contains("(outside)") && page.contains("notes.md"),
        "{page}"
    );
    for text in [&page, &stdout(&output), &stderr(&output)] {
        assert!(!text.contains(SECRET), "{text}");
        assert!(!text.contains("ccviz-fixture"), "{text}");
        assert!(!text.contains(SESSION), "{text}");
    }
}

#[test]
fn the_help_says_which_names_the_page_holds() {
    let output = run(Fixture::new().command().args(["replay", "--help"]));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let help = testcolor::strip_ansi(&stdout(&output));
    let help = help.split_whitespace().collect::<Vec<_>>().join(" ");
    for names in [
        "the name of the project",
        "the names of the files outside the project",
    ] {
        assert!(help.contains(names), "no {names} in {help}");
    }
}

#[test]
fn a_gap_is_cut_to_its_limit_and_then_the_replay_fits_in_its_duration() {
    let fixture = project_fixture();

    // The page has 1 s before the first event and 2 s after the last one.
    for (arguments, length) in [
        // The gaps of 10 s, 60 s, and 60 s are longer than the default of 120 s.
        (&[][..], 120_000),
        (&["--duration", "300"], 133_000),
        (&["--duration", "300", "--max-gap", "30"], 73_000),
        (&["--duration", "300", "--max-gap", "500"], 213_000),
        (&["--duration", "10"], 10_000),
    ] {
        let data = data(&fixture, &mut replay_project(&fixture, arguments));

        assert_eq!(data["length"], length, "{arguments:?}");
    }
}

#[test]
fn a_run_above_the_most_events_keeps_the_changes_and_says_what_it_left_out() {
    let fixture = project_fixture();

    let output = run(&mut replay_project(&fixture, &["--max-events", "2"]));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let data = data_of(&fixture.output());
    let kinds: Vec<_> = data["events"]
        .as_array()
        .expect("the events")
        .iter()
        .map(|event| &event["kind"])
        .collect();
    assert_eq!(kinds, ["change", "read"]);
    let message = message(&output);
    assert!(message.contains("events left out: 2 of 4"), "{message}");
    assert!(message.contains("--max-events"), "{message}");
}

#[test]
fn the_range_is_in_days_of_the_local_time_zone() {
    let project = Path::new(PROJECT);
    let fixture = fixture(&[
        call("03:00:00", project, "Read", "/ccviz-fixture/tools/first.rs"),
        call(
            "12:00:00",
            project,
            "Read",
            "/ccviz-fixture/tools/second.rs",
        ),
    ]);
    let in_range = |zone: &str, arguments: &[&str]| {
        let data = data(
            &fixture,
            replay_project(&fixture, arguments).env("TZ", zone),
        );
        files(&data).join(" ")
    };

    assert_eq!(
        in_range("UTC", &["--since", "2026-12-24"]),
        "first.rs second.rs"
    );
    // The first event is at 22:00 on 2026-12-23 in this zone.
    assert_eq!(in_range("EST5", &["--since", "2026-12-24"]), "second.rs");
    assert_eq!(in_range("EST5", &["--until", "2026-12-23"]), "first.rs");
}

/// A repository of a test, and its root as git gives it.
fn repository() -> (TestRepo, PathBuf) {
    let repository = TestRepo::init();
    fs::create_dir(repository.path().join("src")).expect("the directory");
    repository.commit_file("src/main.rs", "", "a commit");
    let root = PathBuf::from(repository.git(&["rev-parse", "--show-toplevel"]).trim());
    let expected = repository.path().canonicalize().expect("the repository");
    assert_eq!(root, expected, "git found a different repository");
    (repository, root)
}

/// A fixture with one event on `src/main.rs` below `root`.
fn repository_fixture(root: &Path) -> Fixture {
    let file = root.join("src/main.rs");
    fixture(&[call("12:00:00", root, "Edit", &file.to_string_lossy())])
}

#[test]
fn the_default_project_is_the_repository_of_the_current_directory() {
    let (repository, root) = repository();
    repository.git(&["branch", "topic"]);
    let worktree = repository.add_worktree("topic");
    let fixture = repository_fixture(&root);

    for directory in [root.clone(), root.join("src"), worktree] {
        let data = data(&fixture, replay(&fixture, &[]).current_dir(&directory));

        assert_eq!(files(&data), ["main.rs"], "{}", directory.display());
        let names: Vec<_> = data["nodes"]
            .as_array()
            .expect("the nodes")
            .iter()
            .map(|node| &node["name"])
            .collect();
        assert_eq!(names, ["", "src", "main.rs"], "{}", directory.display());
    }
}

#[cfg(unix)]
#[test]
fn a_project_and_a_file_behind_a_symbolic_link_are_the_same_project() {
    let (_repository, root) = repository();
    let links = tempfile::tempdir().expect("a temporary directory");
    let link = links.path().join("link");
    std::os::unix::fs::symlink(&root, &link).expect("the link");
    let file = link.join("src/main.rs");
    let fixture = fixture(&[call("12:00:00", &root, "Edit", &file.to_string_lossy())]);

    for project in [&root, &link] {
        let data = data(&fixture, replay(&fixture, &["--project"]).arg(project));

        assert_eq!(data["nodes"].as_array().map(Vec::len), Some(3), "{data}");
        assert_eq!(files(&data), ["main.rs"]);
    }
}

#[cfg(unix)]
#[test]
fn the_parent_of_a_symbolic_link_is_the_parent_of_its_target() {
    let directory = tempfile::tempdir().expect("a temporary directory");
    let root = directory.path().canonicalize().expect("the directory");
    let [home, project] = [root.join("home"), root.join("data/project")];
    fs::create_dir_all(project.join("sub")).expect("the project");
    fs::create_dir(&home).expect("the home");
    std::os::unix::fs::symlink(project.join("sub"), home.join("link")).expect("the link");
    let fixture = fixture(&[
        call("12:00:00", &home, "Read", "private.md"),
        call("12:00:01", &project, "Read", "a.rs"),
    ]);

    let data = data(
        &fixture,
        replay(&fixture, &["--project"]).arg(home.join("link/..")),
    );

    assert_eq!(files(&data), ["a.rs"]);
}

#[test]
fn a_directory_in_no_repository_names_the_option_for_the_project() {
    let fixture = project_fixture();
    let directory = not_a_repository();

    let output = run(replay(&fixture, &[]).current_dir(directory.path()));

    let message = failure(&fixture, &output);
    assert!(message.contains("no git repository"), "{message}");
    assert!(message.contains("--project <DIR>"), "{message}");
}

#[test]
fn a_project_with_no_file_event_names_the_next_step() {
    let fixture = project_fixture();

    let output = run(&mut replay(
        &fixture,
        &["--project", "/ccviz-fixture/unknown"],
    ));
    let unknown = failure(&fixture, &output);
    assert!(unknown.contains("/ccviz-fixture/unknown"), "{unknown}");
    assert!(unknown.contains("--project <DIR>"), "{unknown}");
    assert!(!unknown.contains("--since"), "{unknown}");

    let output = run(&mut replay_project(&fixture, &["--since", "2027-01-01"]));
    let empty = failure(&fixture, &output);
    assert!(empty.contains("from 2027-01-01"), "{empty}");
    assert!(empty.contains("larger range"), "{empty}");
}

#[test]
fn a_store_that_does_not_exist_and_a_page_that_cannot_be_written_name_the_next_step() {
    let fixture = project_fixture();
    let missing = fixture.work().join("missing");

    let output = run(fixture
        .command()
        .args(["replay", "--project", PROJECT, "--projects-dir"])
        .arg(&missing));
    let store = failure(&fixture, &output);
    assert!(store.contains("--projects-dir"), "{store}");

    let output = run(fixture
        .command()
        .args(["replay", "--project", PROJECT, "-o"])
        .arg(missing.join("page.html")));
    let page = failure(&fixture, &output);
    assert!(page.contains("--output"), "{page}");
}

#[test]
fn a_wrong_value_is_a_usage_error_of_the_subcommand() {
    let fixture = project_fixture();

    for arguments in [
        &["--duration", "0"][..],
        &["--max-gap", "0"],
        &["--max-events", "0"],
        &["--since", "26-12-01"],
        &["--since", "2026-12-24", "--until", "2026-12-23"],
    ] {
        let output = run(&mut replay_project(&fixture, arguments));

        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        assert_no_file(&fixture.output());
        if arguments.len() > 2 {
            let message = message(&output);
            assert!(
                message.contains("Usage: ccviz replay [OPTIONS]"),
                "{message}"
            );
        }
    }
}
