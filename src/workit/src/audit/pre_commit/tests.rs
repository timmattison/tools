//! A hook that reaches a slow command, or a command that the reader cannot
//! follow, gets a finding. A hook with only fast commands gets none. The tests
//! cross each form with each spelling, because a form that the reader does not
//! know gives a wrong result with no message.

use std::collections::BTreeMap;
use std::fs;

use tempfile::TempDir;

use super::super::Rule;

/// The place of the command in a start.
const PLACE: &str = "{}";

/// Each way to start a command.
const STARTS: [&str; 33] = [
    PLACE,
    "exec {}",
    "x=1 {}",
    "timeout 60 {}",
    "env -u BAR {}",
    "nice -n 5 {}",
    "setsid {}",
    "stdbuf -oL {}",
    "sh -c \"setsid {}\"",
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
const COMMANDS: [&str; 25] = [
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
    "'$ROOT/scripts/checks.sh'",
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
    "cargo run -- ./scripts/checks.sh",
    "cargo run -q -p xtask -- bash scripts/checks.sh",
];

/// Commands that run nothing slow.
const FAST_COMMANDS: [&str; 13] = [
    "cargo fmt --check",
    "cargo clippy --all-targets",
    "git diff --cached --name-only",
    "git add scripts/checks.sh",
    "shellcheck scripts/checks.sh",
    "./scripts/fast.sh",
    "'$HOME/bin/tool' x",
    "awk '{print $1}' scripts/checks.sh",
    "pnpm exec eslint scripts/checks.sh",
    "pnpm lint",
    "pnpm tsc --noEmit",
    "command -v bash",
    "test -x ./scripts/checks.sh",
];

/// The starts with a program that the audit does not know.
const UNKNOWN_PROGRAM_STARTS: [&str; 3] = ["setsid {}", "stdbuf -oL {}", "sh -c \"setsid {}\""];

/// The commands that the audit does not see behind such a program. It goes on
/// only from a word that starts commands, or that is a script that is there.
const UNSEEN_BEHIND_UNKNOWN_PROGRAM: [&str; 5] = [
    "$RUNNER test",
    "'$RUNNER' test",
    "./scripts/gone",
    "$SCRIPTS/gone",
    "./scripts/ci-$NAME.sh",
];

/// The command that the audit does not see after `cd $DIR`. It does not know the
/// directory, thus it cannot know if the script is there.
const UNSEEN_IN_UNKNOWN_DIRECTORY: &str = "sh -c \"cd $DIR && cargo run -- ./scripts/checks.sh\"\n";

/// The hooks with a fast command that correctly get a finding. The audit does
/// not know the directory after `cd $DIR`, thus it cannot read the script there.
const UNKNOWN_DIRECTORY_HOOKS: [&str; 3] = [
    "sh -c \"cd $DIR && ./scripts/fast.sh\"\n",
    "sh -c \"cd $DIR && pnpm lint\"\n",
    "sh -c \"cd $DIR && pnpm tsc --noEmit\"\n",
];

/// Each shell that names no script, or a script from the directory of the
/// source.
const SHELL_COMMANDS: [&str; 5] = [
    "bash",
    "nice bash",
    "sh -s",
    "bash \"${0%/*}/fast.sh\"",
    "bash \"${0%/*}/checks.sh\"",
];

/// Each way to give a command its standard input.
const INPUTS: [&str; 4] = [
    PLACE,
    "{} <<< 'cargo test'",
    "echo 'cargo test' | {}",
    "{} <<EOF\ncargo test\nEOF",
];

/// The words that a source can put before a command.
const PREFIXES: [&str; 3] = ["", "nice ", "setsid "];

/// The script that holds the lines of a function body.
const SPLIT_SCRIPT: &str = "scripts/run.sh";

/// The expansion whose value is the directory of the source that holds it.
const OWN_DIRECTORY: &str = "${0%/*}";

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

    /// The package, the rule and the count of each finding about the hook
    /// `hook`, in order.
    fn findings(&self, hook: &str) -> Vec<(String, Rule, usize)> {
        self.write(super::HOOK, hook);
        // The reader compares canonical paths.
        let top = self
            .0
            .path()
            .canonicalize()
            .expect("canonical fixture path");
        let mut findings: Vec<_> = super::findings(&top)
            .into_iter()
            .map(|finding| (finding.package, finding.rule, finding.count))
            .collect();
        findings.sort();
        findings
    }

    /// Whether the audit reports nothing for the hook `hook`.
    fn is_clean(&self, hook: &str) -> bool {
        self.findings(hook).is_empty()
    }

    /// The findings about the hook `hook`, which runs `SPLIT_SCRIPT` with the
    /// lines `lines`. The findings of the script count for the hook, because
    /// the call of the script can give a part of the command.
    fn script_findings(&self, lines: &str, hook: &str) -> Vec<(String, Rule, usize)> {
        self.write(SPLIT_SCRIPT, &format!("{lines}\n"));
        let mut counts = BTreeMap::new();
        for (package, rule, count) in self.findings(hook) {
            let package = if package == SPLIT_SCRIPT {
                super::HOOK.to_owned()
            } else {
                package
            };
            *counts.entry((package, rule)).or_insert(0) += count;
        }
        counts
            .into_iter()
            .map(|((package, rule), count)| (package, rule, count))
            .collect()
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
        .chain([UNSEEN_IN_UNKNOWN_DIRECTORY.to_owned()])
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
            // The body of the function, and the words of its call.
            let splits = [
                (format!("\"$@\" {tail}"), head),
                (format!("setsid \"$@\" {tail}"), head),
                (format!("{head} \"$@\""), tail),
                (format!("setsid {head} \"$@\""), tail),
            ];
            for (body, call) in splits {
                let hook = format!("run() {{ {body}; }}\nrun {call}\n");
                if fixture.is_clean(&hook) {
                    clean.push(hook);
                }
            }
        }
    }
    // The limit of `UNSEEN_BEHIND_UNKNOWN_PROGRAM`.
    let limit: Vec<_> = ["$RUNNER", "'$RUNNER'"]
        .iter()
        .flat_map(|name| {
            [
                format!("run() {{ setsid \"$@\" test; }}\nrun {name}\n"),
                format!("run() {{ setsid {name} \"$@\"; }}\nrun test\n"),
            ]
        })
        .collect();
    assert_eq!(clean, limit);
}

/// A function or a script can hold one part of a command, and its call the
/// other part. The audit must give the same findings as for the full command.
#[test]
fn a_split_command_gives_the_findings_of_the_full_command() {
    let fixture = Fixture::new();
    let mut differences = Vec::new();
    let commands = COMMANDS.iter().chain(&FAST_COMMANDS).chain(&SHELL_COMMANDS);
    for &command in commands {
        // The last split puts the full command in the call.
        let splits: Vec<_> = command
            .match_indices(' ')
            .map(|(space, _)| command.split_at(space))
            .map(|(head, tail)| (head, tail.trim_start()))
            .chain([(command, "")])
            .collect();
        for input in INPUTS {
            for prefix in PREFIXES {
                let lines = |words: &str| input.replace(PLACE, &format!("{prefix}{words}"));
                let full_lines = lines(command);
                let full_function = format!("run() {{\n{full_lines}\n}}\nrun\n");
                let full_function_findings = fixture.findings(&full_function);
                let full_script = format!("./{SPLIT_SCRIPT}\n");
                let full_script_findings = fixture.script_findings(&full_lines, &full_script);
                for &(head, tail) in &splits {
                    let split_lines = lines(format!("\"$@\" {tail}").trim_end());

                    let split_function = format!("run() {{\n{split_lines}\n}}\nrun {head}\n");
                    let split_findings = fixture.findings(&split_function);
                    if split_findings != full_function_findings {
                        differences.push(format!(
                            "function: full {full_function:?} gives \
                             {full_function_findings:?}, split {split_function:?} gives \
                             {split_findings:?}"
                        ));
                    }

                    // In a script, this word names the directory of the hook.
                    if head.contains(OWN_DIRECTORY) {
                        continue;
                    }
                    let split_script = format!("./{SPLIT_SCRIPT} {head}\n");
                    let split_findings = fixture.script_findings(&split_lines, &split_script);
                    if split_findings != full_script_findings {
                        differences.push(format!(
                            "script: full {full_lines:?} gives {full_script_findings:?}, \
                             split {split_lines:?} with {split_script:?} gives \
                             {split_findings:?}"
                        ));
                    }
                }
            }
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences:\n{}",
        differences.len(),
        differences.join("\n")
    );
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
