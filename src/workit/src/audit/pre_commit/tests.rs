//! A hook that reaches a slow command, or a command that the reader cannot
//! follow, gets a finding. The test crosses each form with each spelling,
//! because a form that the reader does not know is reported clean with no
//! message.

use std::fs;

use tempfile::TempDir;

/// The place of the command in a start.
const PLACE: &str = "{}";

/// Each way to start a command.
const STARTS: [&str; 19] = [
    PLACE,
    "exec {}",
    "x=1 {}",
    "timeout 60 {}",
    "env -u BAR {}",
    "nice -n 5 {}",
    "setsid {}",
    "stdbuf -oL {}",
    "if true; then {}; fi",
    "(cd web && {})",
    "run() { \"$@\"; }\nrun {}",
    "function run { \"$@\"; }\nrun {}",
    "output=\"$({})\"",
    "sh -c '{}'",
    "sh -c \"cd $DIR && {}\"",
    "eval \"{}\"",
    "trap '{}' EXIT",
    "bash <<EOF\n{}\nEOF",
    "pnpm exec {}",
];

/// Each spelling of a command that is slow, or that the reader cannot follow.
const COMMANDS: [&str; 20] = [
    "cargo test",
    "$HOME/.cargo/bin/cargo test",
    "cargo $FLAGS test",
    "cargo +$TOOLCHAIN test",
    "cargo --color=$COLOR test",
    "cargo $SUBCOMMAND",
    "$RUNNER test",
    "./scripts/checks.sh",
    "bash scripts/checks.sh",
    "$ROOT/scripts/checks.sh",
    "./scripts/gone",
    "bash scripts/gone",
    "$SCRIPTS/gone",
    "./scripts/ci-$NAME.sh",
    "sh $SCRIPT",
    "pnpm check",
    "pnpm --dir $DIR check",
    "yarn workspace web test",
    "npm test -w web",
    "pnpm --reporter silent check",
];

/// The starts that the reader does not follow today. A later change removes
/// each entry. Do not add an entry.
const GAP_STARTS: &[&str] = &[
    "setsid {}",
    "stdbuf -oL {}",
    "function run { \"$@\"; }\nrun {}",
    "sh -c \"cd $DIR && {}\"",
    "eval \"{}\"",
    "trap '{}' EXIT",
    "bash <<EOF\n{}\nEOF",
];

/// The commands that the reader does not follow today. A later change removes
/// each entry. Do not add an entry.
const GAP_COMMANDS: &[&str] = &[
    "$HOME/.cargo/bin/cargo test",
    "cargo $FLAGS test",
    "cargo +$TOOLCHAIN test",
    "cargo --color=$COLOR test",
    "cargo $SUBCOMMAND",
    "$RUNNER test",
    "./scripts/gone",
    "bash scripts/gone",
    "$SCRIPTS/gone",
    "./scripts/ci-$NAME.sh",
    "sh $SCRIPT",
    "yarn workspace web test",
    "pnpm --reporter silent check",
];

/// The script and the packages that the commands name.
const FILES: [(&str, &str); 3] = [
    ("scripts/checks.sh", "cargo test\n"),
    ("package.json", PACKAGE),
    ("web/package.json", PACKAGE),
];

const PACKAGE: &str = r#"{"scripts": {"check": "cargo test", "test": "cargo test"}}"#;

/// A repository with the files that the commands name.
struct Fixture(TempDir);

impl Fixture {
    fn new() -> Self {
        let fixture = Self(TempDir::new().expect("make a temporary directory"));
        for (path, text) in FILES {
            fixture.write(path, text);
        }
        fixture
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.0.path().join(path);
        let parent = path.parent().expect("the file has a directory");
        fs::create_dir_all(parent).expect("make the directory of the file");
        fs::write(path, text).expect("write the file");
    }

    /// Whether the audit reports nothing for the hook `hook`.
    fn is_clean(&self, hook: &str) -> bool {
        self.write(super::HOOK, hook);
        // The reader compares canonical paths.
        let top = self
            .0
            .path()
            .canonicalize()
            .expect("canonical fixture path");
        super::findings(&top).is_empty()
    }
}

/// The hook that starts `command` in the way of `start`.
fn hook(start: &str, command: &str) -> String {
    format!("{}\n", start.replace(PLACE, command))
}

#[test]
fn no_form_of_a_slow_command_is_clean() {
    let fixture = Fixture::new();
    let mut clean = Vec::new();
    for start in STARTS.iter().filter(|start| !GAP_STARTS.contains(start)) {
        for command in COMMANDS.iter().filter(|one| !GAP_COMMANDS.contains(one)) {
            let hook = hook(start, command);
            if fixture.is_clean(&hook) {
                clean.push(format!("{hook:?}"));
            }
        }
    }
    assert!(
        clean.is_empty(),
        "{} hooks are clean:\n{}",
        clean.len(),
        clean.join("\n")
    );
}

#[test]
fn each_known_gap_is_a_gap() {
    let fixture = Fixture::new();
    let followed_starts = GAP_STARTS.iter().filter(|start| {
        !COMMANDS
            .iter()
            .filter(|one| !GAP_COMMANDS.contains(one))
            .any(|command| fixture.is_clean(&hook(start, command)))
    });
    let followed_commands = GAP_COMMANDS
        .iter()
        .filter(|command| !fixture.is_clean(&hook(PLACE, command)));
    let followed: Vec<_> = followed_starts.chain(followed_commands).collect();
    assert!(
        followed.is_empty(),
        "remove these entries from the gap lists: {followed:?}"
    );
}
