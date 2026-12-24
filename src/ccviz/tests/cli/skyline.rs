//! End-to-end tests of `ccviz skyline` with a fake `sculta`.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use ccviz::skyline::engine::install_command;
use gitscratch::testing::executable::write_executable;

use super::{assert_no_file, message, run, stderr, stdout, Fixture, SECRET};

/// The directory of a project whose name a model must never hold.
const SECRET_PROJECT: &str = "SECRET-PROJECT";

/// A `sculta` that makes no model. It writes its arguments, its environment, and
/// the script that it gets into files beside it. When there is a file
/// `complaint` beside it, it writes that file to standard error and exits 3.
const FAKE_SCULTA: &str = r#"#!/bin/sh
dir="${0%/*}"
printf '%s\n' "$@" > "$dir/arguments"
env > "$dir/environment"
for script; do :; done
cat "$script" > "$dir/script"
if [ -e "$dir/complaint" ]; then
    cat "$dir/complaint" >&2
    exit 3
fi
"#;

/// A fake `sculta` in a directory of its own.
struct FakeSculta {
    dir: PathBuf,
}

impl FakeSculta {
    fn new(fixture: &Fixture) -> Self {
        let dir = fixture.dir.path().join("fake");
        fs::create_dir(&dir).expect("the directory of the fake");
        let fake = Self { dir };
        write_executable(fake.path(), FAKE_SCULTA).expect("the fake");
        fake
    }

    /// Makes each run write `text` to standard error and exit 3.
    fn fail_with(&self, text: &str) {
        fs::write(self.dir.join("complaint"), text).expect("the complaint");
    }

    fn path(&self) -> PathBuf {
        self.dir.join("sculta")
    }

    /// A file that the fake wrote.
    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.dir.join(name)).expect("a file of the fake")
    }

    fn arguments(&self) -> Vec<String> {
        self.read("arguments").lines().map(str::to_owned).collect()
    }

    fn assert_not_started(&self) {
        assert_no_file(&self.dir.join("arguments"));
    }
}

impl Fixture {
    /// `ccviz skyline` of 2026 with `--projects-dir` and `arguments`. The
    /// temporary directory of the run is [`Fixture::scratch`].
    pub(crate) fn skyline(&self, arguments: &[&str]) -> Command {
        fs::create_dir_all(self.scratch()).expect("the temporary directory");
        let mut command = self.command();
        command
            .env("TMPDIR", self.scratch())
            .args(["skyline", "--year", "2026", "--projects-dir"])
            .arg(self.store())
            .args(arguments);
        command
    }

    /// The temporary directory of a run of [`Fixture::skyline`].
    fn scratch(&self) -> PathBuf {
        self.dir.path().join("scratch")
    }

    /// Each file in the temporary directory.
    fn scratch_files(&self) -> Vec<PathBuf> {
        let files = fs::read_dir(self.scratch()).expect("the temporary directory");
        files.map(|file| file.expect("a file").path()).collect()
    }

    /// The script that `ccviz skyline --script-only` writes.
    pub(crate) fn script(&self, arguments: &[&str]) -> String {
        let path = self.dir.path().join("model.sculta");
        let output = run(self
            .skyline(&["--script-only", "-o"])
            .arg(&path)
            .args(arguments));
        assert!(output.status.success(), "{}", stderr(&output));
        fs::read_to_string(path).expect("the script")
    }
}

/// The lines of the days of a script.
fn days(script: &str) -> Vec<&str> {
    script
        .lines()
        .filter(|line| line.starts_with("  box("))
        .collect()
}

fn text(path: &Path) -> &str {
    path.to_str().expect("a path of UTF-8")
}

#[test]
fn sculta_gets_the_script_and_each_output() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);
    let files = ["a.glb", "b.stl", "c.PNG"].map(|name| fixture.dir.path().join(name));
    let [glb, stl, png] = files.each_ref().map(|path| text(path));

    let mut command = fixture.skyline(&["-o", glb, "-o", stl, "--output", png, "--sculta"]);
    let output = run(command.arg(fake.path()));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let arguments = fake.arguments();
    let (script, options) = arguments.split_last().expect("arguments");
    assert_eq!(
        options,
        ["eval", "--strict", "--out", glb, "--out", stl, "--render", png]
    );
    assert!(Path::new(script).starts_with(fixture.scratch()), "{script}");
    assert!(script.ends_with(".sculta"), "{script}");
    assert_eq!(fake.read("script"), fixture.script(&[]));
    assert_eq!(stdout(&output), format!("{glb}\n{stl}\n{png}\n"));
    // A run that passes does not keep the script.
    assert_eq!(fixture.scratch_files(), Vec::<PathBuf>::new());
}

#[test]
fn sculta_sees_no_variable_of_git() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);
    let decoy = fixture.dir.path().join("decoy");

    let mut command = fixture.skyline(&["--sculta"]);
    command.arg(fake.path());
    for name in [
        "GIT_DIR",
        "GIT_INDEX_FILE",
        "GIT_OBJECT_DIRECTORY",
        "GIT_CONFIG_PARAMETERS",
    ] {
        command.env(name, &decoy);
    }
    let output = run(&mut command);

    assert!(output.status.success(), "{}", stderr(&output));
    let environment = fake.read("environment");
    assert!(environment.lines().any(|line| line.starts_with("HOME=")));
    let git: Vec<&str> = environment
        .lines()
        .filter(|line| line.starts_with("GIT_"))
        .collect();
    assert_eq!(git, Vec::<&str>::new());
}

#[test]
fn the_defaults_are_sculta_on_path_and_two_files_in_the_current_directory() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);

    let path = format!("{}:/usr/bin:/bin", fake.dir.display());
    let output = run(fixture.skyline(&[]).env("PATH", path));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let arguments = fake.arguments();
    let (_, options) = arguments.split_last().expect("arguments");
    assert_eq!(
        options,
        [
            "eval",
            "--strict",
            "--out",
            "./ccviz-skyline.glb",
            "--render",
            "./ccviz-skyline.png"
        ]
    );
    assert_eq!(stdout(&output), "ccviz-skyline.glb\nccviz-skyline.png\n");
}

#[test]
fn a_second_image_goes_to_out_because_sculta_keeps_only_the_last_render() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);

    let mut command = fixture.skyline(&["-o", "one.png", "-o", "two.png", "--sculta"]);
    let output = run(command.arg(fake.path()));

    assert!(output.status.success(), "{}", stderr(&output));
    let arguments = fake.arguments();
    let (_, options) = arguments.split_last().expect("arguments");
    assert_eq!(
        options,
        [
            "eval",
            "--strict",
            "--render",
            "./one.png",
            "--out",
            "./two.png"
        ]
    );
}

#[test]
fn sculta_gets_no_output_that_it_reads_as_an_option() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);

    let mut command = fixture.skyline(&["--output=--m.glb", "--sculta"]);
    let output = run(command.arg(fake.path()));

    assert!(output.status.success(), "{}", stderr(&output));
    let arguments = fake.arguments();
    let (_, options) = arguments.split_last().expect("arguments");
    assert_eq!(options, ["eval", "--strict", "--out", "./--m.glb"]);
    // The command prints the path that the user gave.
    assert_eq!(stdout(&output), "--m.glb\n");
}

#[test]
fn script_only_writes_the_script_and_starts_no_child() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);

    let mut command = fixture.skyline(&["--script-only", "--sculta"]);
    let output = run(command.arg(fake.path()));

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    fake.assert_not_started();
    assert_eq!(stdout(&output), "ccviz-skyline.sculta\n");
    let written = fs::read_to_string(fixture.work().join("ccviz-skyline.sculta"));
    let written = written.expect("the script");
    assert_eq!(days(&written).len(), 2, "{written}");
    assert!(written.contains("Claude Code 2026"), "{written}");
    // -o names a different file.
    assert_eq!(written, fixture.script(&[]));
}

#[test]
fn the_options_select_the_year_the_measure_and_the_scale() {
    let fixture = Fixture::new();
    let heights = |arguments: &[&str]| -> Vec<String> {
        let script = fixture.script(arguments);
        let days = days(&script);
        let height = |line: &&str| line.split([',', '+']).nth(2).map(|text| text.trim().into());
        days.iter().filter_map(height).collect()
    };

    // The fixture has 1 message on 22 December, and 2 messages on 24 December.
    assert_eq!(heights(&[]), ["21.213", "30.000"]);
    assert_eq!(heights(&["--scale", "linear"]), ["15.000", "30.000"]);
    // Only the answer on 24 December has tokens.
    assert_eq!(heights(&["--measure", "tokens"]), ["30.000"]);
}

#[test]
fn a_day_is_a_day_of_the_local_time_zone() {
    let fixture = Fixture::new();

    let path = fixture.work().join("ccviz-skyline.sculta");
    let mut places = Vec::new();
    for zone in ["UTC", "EST5"] {
        let output = run(fixture.skyline(&["--script-only"]).env("TZ", zone));
        assert!(output.status.success(), "{}", stderr(&output));
        let script = fs::read_to_string(&path).expect("the script");
        let first = days(&script).first().copied().unwrap_or_default();
        places.push(first.split(", ").nth(4).map(str::to_owned));
    }

    // The first entry is at 03:28 UTC on Tuesday, 22 December 2026.
    assert_eq!(places, [Some("5.600".into()), Some("8.400".into())]);
}

#[test]
fn a_model_never_holds_the_text_of_a_session_or_the_name_of_a_project() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);
    let folder = fixture.store().join(SECRET_PROJECT);
    fs::create_dir(&folder).expect("the folder");
    let entry = format!(
        r#"{{"type":"user","timestamp":"2026-06-01T12:00:00Z","cwd":"/code/{SECRET_PROJECT}","message":{{"content":"{SECRET}"}}}}"#
    );
    fs::write(folder.join("session.jsonl"), entry).expect("the transcript");

    let mut command = fixture.skyline(&["--sculta"]);
    let output = run(command.arg(fake.path()));

    assert!(output.status.success(), "{}", stderr(&output));
    let script = fake.read("script");
    // The entry of the project is in the model.
    assert_eq!(days(&script).len(), 3, "{script}");
    for text in [
        script,
        fake.read("arguments"),
        stdout(&output),
        stderr(&output),
    ] {
        assert!(!text.contains(SECRET), "{text}");
        assert!(!text.contains(SECRET_PROJECT), "{text}");
    }
}

#[test]
fn a_sculta_that_does_not_exist_names_the_install_command_and_script_only() {
    let fixture = Fixture::new();
    let missing = fixture.dir.path().join("missing").join("sculta");
    let empty = fixture.dir.path().join("empty");
    fs::create_dir(&empty).expect("the directory");
    let mut by_path = fixture.skyline(&["--sculta"]);
    by_path.arg(&missing);
    let mut by_name = fixture.skyline(&[]);
    by_name.env("PATH", &empty);

    for (command, name) in [(&mut by_path, text(&missing)), (&mut by_name, "sculta")] {
        let output = run(command);

        assert_eq!(output.status.code(), Some(1));
        let message = message(&output);
        for text in [name, &install_command(), "--sculta <PATH>", "--script-only"] {
            assert!(message.contains(text), "no {text} in {message}");
        }
        assert_eq!(stdout(&output), "");
        assert_eq!(fixture.scratch_files(), Vec::<PathBuf>::new());
    }
}

#[test]
fn a_sculta_that_fails_gives_its_first_lines_and_the_script() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);
    let lines: Vec<String> = (1..=30).map(|line| format!("complaint {line};")).collect();
    fake.fail_with(&lines.join("\n"));

    let mut command = fixture.skyline(&["-o", "a model.glb", "--sculta"]);
    let output = run(command.arg(fake.path()));

    assert_eq!(output.status.code(), Some(1));
    let message = message(&output);
    assert!(message.contains("exit status: 3"), "{message}");
    assert!(
        message.contains("complaint 1; complaint 2; complaint 3;"),
        "{message}"
    );
    // The README gives the limit of 10 lines.
    assert!(message.contains("complaint 10;"), "{message}");
    assert!(!message.contains("complaint 11;"), "{message}");
    let files = fixture.scratch_files();
    let [script] = &files[..] else {
        panic!("one script: {files:?}");
    };
    assert_eq!(
        fs::read_to_string(script).expect("the kept script"),
        fake.read("script")
    );
    // The command to run again is ready for a shell.
    let again = format!(
        "'{}' 'eval' '--strict' '--out' './a model.glb' '{}'",
        fake.path().display(),
        script.display()
    );
    assert!(message.contains(&again), "no {again} in {message}");
    assert_eq!(stdout(&output), "");
}

#[test]
fn a_year_with_no_entry_names_the_next_step() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);

    for (year, measure) in [("2025", "messages"), ("2027", "tokens")] {
        let mut command = fixture.command();
        command
            .args(["skyline", "--year", year, "--measure", measure])
            .arg("--projects-dir")
            .arg(fixture.store())
            .arg("--sculta")
            .arg(fake.path());
        let output = run(&mut command);

        assert_eq!(output.status.code(), Some(1));
        let message = message(&output);
        let fact = format!("hold no {measure} in {year}");
        for text in [&*fact, "--year <YYYY>", "--projects-dir <DIR>"] {
            assert!(message.contains(text), "no {text} in {message}");
        }
        fake.assert_not_started();
    }
}

#[test]
fn a_projects_directory_that_does_not_exist_is_an_error() {
    let fixture = Fixture::new();
    let missing = fixture.dir.path().join("missing");

    let output = run(fixture
        .command()
        .args(["skyline", "--script-only", "--projects-dir"])
        .arg(&missing));

    assert_eq!(output.status.code(), Some(1));
    assert!(message(&output).contains(text(&missing)));
    assert_no_file(&fixture.work().join("ccviz-skyline.sculta"));
}

#[test]
fn a_script_that_cannot_be_written_names_the_next_step() {
    let fixture = Fixture::new();
    let path = fixture.dir.path().join("missing").join("model.sculta");

    let output = run(fixture.skyline(&["--script-only", "-o"]).arg(&path));

    assert_eq!(output.status.code(), Some(1));
    let message = message(&output);
    assert!(message.contains(text(&path)), "{message}");
    assert!(message.contains("--output <FILE>"), "{message}");
}

#[test]
fn options_with_no_meaning_are_a_usage_error() {
    let fixture = Fixture::new();
    let fake = FakeSculta::new(&fixture);

    for (arguments, texts) in [
        (
            &["--script-only", "-o", "a.sculta", "-o", "b.sculta"][..],
            ["--script-only", "one --output"],
        ),
        // sculta divides the value of --out at each comma.
        (&["-o", "a,b.glb"], ["a,b.glb", "comma"]),
        // sculta removes white space at the end of a value of --out.
        (&["-o", "a.glb "], ["'a.glb '", "white space"]),
        (&["--year", "26"], ["26", "YYYY"]),
    ] {
        let mut command = fixture.command();
        command
            .args(["skyline", "--projects-dir"])
            .arg(fixture.store())
            .arg("--sculta")
            .arg(fake.path())
            .args(arguments);
        let output = run(&mut command);

        assert_eq!(output.status.code(), Some(2), "{arguments:?}");
        let message = message(&output);
        for text in texts {
            assert!(message.contains(text), "no {text} in {message}");
        }
        let usage = "Usage: ccviz skyline [OPTIONS]";
        assert!(message.contains(usage), "{message}");
        fake.assert_not_started();
        let files = fs::read_dir(fixture.work()).expect("the working directory");
        assert_eq!(files.count(), 0, "{arguments:?}");
    }
}
