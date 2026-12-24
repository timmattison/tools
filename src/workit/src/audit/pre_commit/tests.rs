//! A hook that reaches a slow command, or a command that the reader cannot
//! follow, gets a finding. A hook with only fast commands gets none. The tests
//! cross each form with each spelling, because a form that the reader does not
//! know gives a wrong result with no message.

use std::fs;

use tempfile::TempDir;

/// The place of the command in a start.
const PLACE: &str = "{}";

/// Each way to start a command.
const STARTS: [&str; 32] = [
    PLACE,
    "exec {}",
    "x=1 {}",
    "timeout 60 {}",
    "env -u BAR {}",
    "nice -n 5 {}",
    "setsid {}",
    "stdbuf -oL {}",
    "if true; then {}; fi",
    "[[ \"$a\" == x && \"$b\" == y ]] && {}",
    "(( $n > 0 )) && {}",
    "names+=(\"$a\" scripts/*.sh)\n{}",
    "while read -r name; do {}; done < names",
    "case \"$a\" in x | \"$b\") {} ;; esac",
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
    "step() { echo \"== $1\"; shift; \"$@\"; }\nstep test {}",
    "step() { echo \"== $1\"; shift; \"$@\"; }\nstep eslint {}",
    "step() { local label=$1; shift; \"$@\"; }\nstep fmt/clippy {}",
    "run() { $@; }\nrun {}",
    "run() { \"${@}\" || exit 1; }\nrun {}",
    "run() { \"${@:2}\"; }\nrun test {}",
    "run() { exec $*; }\nrun {}",
    "step() { echo \"== $1\"; shift; \"$@\"; }\nrun() { step \"$*\" \"$@\"; }\nrun {}",
];

/// Each spelling of a command that is slow, or that the reader cannot follow.
const COMMANDS: [&str; 22] = [
    "cargo test",
    "$HOME/.cargo/bin/cargo test",
    "cargo $FLAGS test",
    "cargo +$TOOLCHAIN test",
    "cargo --color=$COLOR test",
    "cargo $SUBCOMMAND",
    "$RUNNER test",
    "'$RUNNER' test",
    "cargo '$SUBCOMMAND'",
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

/// Commands that run nothing slow.
const FAST_COMMANDS: [&str; 11] = [
    "cargo fmt --check",
    "cargo clippy --all-targets",
    "git diff --cached --name-only",
    "git add scripts/checks.sh",
    "shellcheck scripts/checks.sh",
    "./scripts/fast.sh",
    "pnpm exec eslint scripts/checks.sh",
    "pnpm lint",
    "pnpm tsc --noEmit",
    "command -v bash",
    "test -x ./scripts/checks.sh",
];

/// The starts with a program that the audit does not know.
const UNKNOWN_PROGRAM_STARTS: [&str; 2] = ["setsid {}", "stdbuf -oL {}"];

/// The commands that the audit does not see behind such a program. It goes on
/// only from a word that starts commands, or that is a script that is there.
const UNSEEN_BEHIND_UNKNOWN_PROGRAM: [&str; 5] = [
    "$RUNNER test",
    "'$RUNNER' test",
    "./scripts/gone",
    "$SCRIPTS/gone",
    "./scripts/ci-$NAME.sh",
];

/// The hooks with a fast command that correctly get a finding. The audit does
/// not know the directory after `cd $DIR`, thus it cannot read the script there.
const UNKNOWN_DIRECTORY_HOOKS: [&str; 3] = [
    "sh -c \"cd $DIR && ./scripts/fast.sh\"\n",
    "sh -c \"cd $DIR && pnpm lint\"\n",
    "sh -c \"cd $DIR && pnpm tsc --noEmit\"\n",
];

/// The scripts and the packages that the commands name.
const FILES: [(&str, &str); 4] = [
    ("scripts/checks.sh", "cargo test\n"),
    ("scripts/fast.sh", "cargo fmt --check\n"),
    ("package.json", PACKAGE),
    ("web/package.json", PACKAGE),
];

const PACKAGE: &str =
    r#"{"scripts": {"check": "cargo test", "test": "cargo test", "lint": "eslint ."}}"#;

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
    for start in STARTS {
        for command in COMMANDS {
            let hook = hook(start, command);
            if fixture.is_clean(&hook) {
                clean.push(hook);
            }
        }
    }
    let limit: Vec<_> = UNKNOWN_PROGRAM_STARTS
        .iter()
        .flat_map(|start| UNSEEN_BEHIND_UNKNOWN_PROGRAM.map(|command| hook(start, command)))
        .collect();
    assert_eq!(clean, limit);
}

/// The function can give the last words of a command, and its call the first
/// ones.
#[test]
fn no_split_of_a_slow_command_is_clean() {
    let fixture = Fixture::new();
    let mut clean = Vec::new();
    for command in COMMANDS {
        for (space, _) in command.match_indices(' ') {
            let (head, tail) = command.split_at(space);
            let tail = tail.trim_start();
            for body in [format!("\"$@\" {tail}"), format!("setsid \"$@\" {tail}")] {
                let hook = format!("run() {{ {body}; }}\nrun {head}\n");
                if fixture.is_clean(&hook) {
                    clean.push(hook);
                }
            }
        }
    }
    // The limit of `UNSEEN_BEHIND_UNKNOWN_PROGRAM`.
    let limit = ["$RUNNER", "'$RUNNER'"];
    let limit = limit.map(|head| format!("run() {{ setsid \"$@\" test; }}\nrun {head}\n"));
    assert_eq!(clean, limit);
}

#[test]
fn no_form_of_a_fast_command_is_a_finding() {
    let fixture = Fixture::new();
    let mut findings = Vec::new();
    for start in STARTS {
        for command in FAST_COMMANDS {
            let hook = hook(start, command);
            if !fixture.is_clean(&hook) {
                findings.push(hook);
            }
        }
    }
    assert_eq!(findings, UNKNOWN_DIRECTORY_HOOKS);
}
