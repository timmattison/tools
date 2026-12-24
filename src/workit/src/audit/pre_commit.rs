//! The findings about `.husky/pre-commit`.
//!
//! A pre-commit hook runs fast checks only. The audit reads the hook, and each
//! shell script and each script of a `package.json` that it starts, and it
//! reports each command of cargo with one of `SLOW_SUBCOMMANDS`.
//!
//! # Fail closed
//!
//! These get the finding `pre-commit-not-read`, and they are never "clean":
//!
//! - A script in a different language, or one that the shell parser refuses.
//! - A command that names a script that the audit cannot find.
//! - A shell or an interpreter whose script comes from a variable, for example
//!   `sh "$SCRIPT"`.
//! - A command whose name comes from a variable, for example `$RUNNER test`.
//! - A shell that reads its commands from a pipe or a file.
//! - The words of a call that are only a part of a command, for example `cargo`
//!   in `run cargo` with `run() { "$@" test; }`.
//! - A script of a `package.json` in a directory that the audit does not know,
//!   for example after `cd "$d"`.
//! - Code of a different language, in an argument or on the standard input.
//! - A command of a package manager that selects a different package, also with
//!   an option after the name of the script.
//!
//! # Shell text that a command runs
//!
//! The audit reads the text of `sh -c`, `eval` and `trap`. It also reads a
//! here-document or a here-string that a shell reads as its script. An
//! expansion in such a text stays as the script spells it, thus a command
//! name that comes from a variable is not read. This is also true with single
//! quotes around it, for example in `sh -c "'$RUNNER' test"`. A new shell has
//! arguments of its own, thus the audit does not know the arguments in its text.
//!
//! # A program that the audit does not know
//!
//! Such a program can run the words after it, for example `setsid`. The audit
//! goes on from the first of these words that starts commands, or that is a
//! script of the repository. A program of `TEXT_PROGRAMS` reads such a word as
//! data, and it stops the search. A program of `READERS` or `LINTERS` does so
//! too, but not when the word directly after it is `cargo`.
//!
//! For `cargo`, the search starts after `--`. A word before it can be the name of
//! a crate, for example `cargo clippy -p node`.
//!
//! # The script of a package manager
//!
//! It is the first word that the nearest `package.json` has as a script. With no
//! such word, the words are a program of a dependency with its arguments.
//!
//! # The syntax tree
//!
//! `walk` reads the syntax tree of each shell text, and gives each simple
//! command to this module. It does not ask if a branch runs, thus the audit
//! reads each branch from the directory before it.
//!
//! The audit reads a function as it reads a script: at each call, from the
//! directory of the call. It reads a function with no call from the directory of
//! its definition.
//!
//! For each other program, the body of a here-document is text. The audit
//! reads only its command substitutions, and only when the tag holds no quote
//! and no backslash.
//!
//! A `cargo` command can hold expansions. The first literal word that is not an
//! option is its subcommand. With no such word, the subcommand is not known.
//! After one of `CARGO_RUNNERS`, the subcommand is a later word.
//!
//! # The arguments of a source
//!
//! A source is a function, a script, or the text of `sh -c`. The audit reads the
//! words of a call only when the arguments end a command of the source, for
//! example in `nice "$@"` or `mytool "$@"`, and the source gives no input to that
//! command. It reads them in the directory of that command, without the words that
//! `shift` removed.
//!
//! In each other command that can run them, the words are only a part of the
//! command, for example in `"$@" test`, in `pnpm --dir "$@"`, or in `"$@"` with a
//! here-document. After `cargo`, this is true only when the call gives a `--`. The
//! call then gets `pre-commit-not-read`, also when the full command is fast. The
//! audit does not put the two parts together, because each form needs one more
//! rule of the shell.
//!
//! The arguments can be empty, thus the source reads its own words of such a
//! command. A source with no call has no arguments.
//!
//! # What the audit does not see
//!
//! - A slow command that a program starts from its own config, for example
//!   `make`, `just` or `lint-staged`.
//! - A script behind an unknown program that is not there. The audit sees such
//!   a script only when it is there, because the word can be an output file.
//! - A command behind an unknown program whose name comes from a variable, for
//!   example `setsid $RUNNER test`.
//! - The same two behind a call of a function or a script from its own text, or
//!   from a source that it starts. The audit reads the words of such a call in the
//!   directory of the call, also when the function runs them in a different one.
//! - A command that only such a call runs, because a `shift` comes before the call,
//!   for example `run test pnpm check` when `run` removes the `test`, calls itself,
//!   and then runs `"$@"`.
//! - Some commands that a function runs only through two others, when the three call
//!   each other. An example is `c cargo test` with `a() { "$@"; b "$@"; c "$@"; }`,
//!   `b() { a "$@"; }` and `c() { a echo; b "$@"; }`.
//! - A command or a script in the words of `cargo` before `--`, for example
//!   `cargo run ./checks.sh`.
//! - A `cd` that does not run, because the command before its `&&` failed. The
//!   audit takes each command before `&&` and `||` as successful.
//! - The second turn of a loop. The audit reads the body one time, from the
//!   directory before the loop.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use serde_json::Value;

use super::{Finding, Rule};
use walk::Function;

mod walk;

/// The hook, relative to the top directory of the repository.
const HOOK: &str = ".husky/pre-commit";

/// The file with the scripts of a JavaScript package.
const PACKAGE_JSON: &str = "package.json";

/// The directory of the dependencies of a JavaScript package.
const NODE_MODULES: &str = "node_modules";

const CARGO: &str = "cargo";

/// The builtin that says where a program is, with one of `LOOKUP_OPTIONS`.
const COMMAND: &str = "command";

/// The options with which `command` runs nothing.
const LOOKUP_OPTIONS: [&str; 2] = ["-v", "-V"];

/// The programs whose subcommand `run` runs the words after it. `run` is not a
/// wrapper on its own, because it is also a name of a script.
const SUBCOMMAND_RUNNERS: [&str; 2] = ["uv", "deno"];

/// The words after which `SUBCOMMAND_RUNNERS` get code or a module.
const RUNNER_CODE: [&str; 3] = ["-m", "--module", EVAL];

/// The subcommands of cargo that build or run the tests, the benchmarks or the
/// whole workspace, with their short names. `run` builds one binary, and it is
/// not one of them.
const SLOW_SUBCOMMANDS: [&str; 7] = ["test", "t", "build", "b", "bench", "nextest", "llvm-cov"];

/// The subcommands of cargo that run a different subcommand of cargo.
const CARGO_RUNNERS: [&str; 2] = ["hack", "miri"];

/// The options of cargo before its subcommand that take the next word.
const CARGO_OPTIONS_WITH_VALUE: [&str; 4] = ["--color", "--config", "-C", "-Z"];

/// The programs whose arguments are text and not a command.
const TEXT_PROGRAMS: [&str; 3] = ["echo", "printf", "grep"];

/// The options with which an interpreter of a different language gets code.
const CODE_OPTIONS: [&str; 3] = ["-p", "--eval", "--print"];

/// The last letter of a group of short options that gets code, for example the
/// `-c` of `python3`, its `-m`, which names a module, and the `-pe` of `perl`.
const CODE_LETTERS: [char; 3] = ['c', 'e', 'm'];

/// The builtin that runs its arguments as shell text.
const EVAL: &str = "eval";

/// The builtins that change the current directory to the word after them.
const CHANGE_DIRECTORY: [&str; 2] = ["cd", "pushd"];

/// The expansions whose value is the top directory of the repository, in the
/// form that `normalized` gives.
const TOP_DIRECTORY_WORDS: [&str; 1] = ["$(git rev-parse --show-toplevel)"];

/// The expansions whose value is the directory of the script that runs.
const SCRIPT_DIRECTORY_WORDS: [&str; 5] = [
    "$(dirname $0)",
    "$(dirname ${0})",
    "$(dirname $BASH_SOURCE)",
    "$(dirname ${BASH_SOURCE[0]})",
    "${0%/*}",
];

/// The expansions whose value is the current directory.
const CURRENT_DIRECTORY_WORDS: [&str; 3] = ["$PWD", "${PWD}", "$(pwd)"];

/// The quotes that can be around a word.
const QUOTES: [char; 2] = ['"', '\''];

/// All of the arguments of a source, each one as a word.
const ALL_ARGUMENTS: &str = "\"$@\"";

/// The word after which each word is an argument of the program that `cargo` or a
/// package manager runs.
const SEPARATOR: &str = "--";

/// The start of each spelling of the arguments, or of a part of them, for
/// example `"${@:2}"`. The quote before it does not count.
const ARGUMENTS: [&str; 4] = ["$@", "$*", "${@", "${*"];

/// The wrappers that are builtins. Each other wrapper runs its command in a
/// child process, which cannot change the directory of the shell.
const BUILTIN_WRAPPERS: [&str; 2] = [COMMAND, "builtin"];

/// The programs that run the command in their arguments.
const WRAPPERS: [&str; 16] = [
    "env", "exec", "command", "builtin", "time", "timeout", "gtimeout", "nice", "nohup", "sudo",
    "xargs", "npx", "pnpx", "bunx", "uv", "deno",
];

/// The programs that read a file as data, and do not run it. A program that is
/// missing here gives a wrong finding, and never a wrong "clean".
const READERS: [&str; 26] = [
    "[", "test", "which", "type", "hash", "git", "cat", "head", "tail", "sed", "awk", "wc", "diff",
    "cmp", "ls", "rm", "cp", "mv", "ln", "chmod", "touch", "mkdir", "basename", "dirname",
    "realpath", "readlink",
];

/// The programs that check a file or change its format. They read a file as
/// `READERS` do.
const LINTERS: [&str; 5] = ["shellcheck", "shfmt", "eslint", "prettier", "biome"];

const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "ksh", ".", "source"];

/// The shells that are builtins of a shell. No other program can run them.
const SOURCE_BUILTINS: [&str; 2] = [".", "source"];
const OTHER_INTERPRETERS: [&str; 7] = [
    "node", "tsx", "ts-node", "python", "python3", "ruby", "perl",
];
const NPM: &str = "npm";
const PNPM: &str = "pnpm";
const YARN: &str = "yarn";
const PACKAGE_MANAGERS: [&str; 4] = [PNPM, NPM, YARN, "bun"];

/// The options of a package manager that name the directory of the package.
const DIRECTORY_OPTIONS: [&str; 4] = ["--dir", "-C", "--prefix", "--cwd"];

/// The options that select a different package, and take a value.
const SELECT_OPTIONS_WITH_VALUE: [&str; 3] = ["--filter", "-F", "--workspace"];

/// The options that select different packages, with no value.
const SELECT_OPTIONS: [&str; 4] = ["-r", "--recursive", "--workspaces", "-ws"];

/// The short option that selects a package for npm, and takes a value. For
/// pnpm, it selects the top directory of the repository.
const SHORT_WORKSPACE: &str = "-w";

/// The short options that only npm reads after the name of the script. For a
/// different manager, they are arguments of the script.
const NPM_OPTIONS_AFTER_SCRIPT: [&str; 3] = ["-r", "-F", SHORT_WORKSPACE];

/// The commands of a package manager that run no script of the hook.
const INSTALL_COMMANDS: [&str; 3] = ["install", "i", "ci"];

/// The commands of npm that run the script `TEST_SCRIPT`, some of them after an
/// installation. pnpm has a part of them.
const TEST_COMMANDS: [&str; 8] = [
    "t",
    "tst",
    "it",
    "install-test",
    "cit",
    "sit",
    "clean-install-test",
    "install-ci-test",
];
const TEST_SCRIPT: &str = "test";

const SHELL_EXTENSIONS: [&str; 4] = ["sh", "bash", "zsh", "ksh"];
const OTHER_EXTENSIONS: [&str; 10] = [
    "ts", "mts", "cts", "tsx", "js", "mjs", "cjs", "py", "rb", "pl",
];

/// Each finding about the hook of the repository at `top`. A repository with no
/// hook has none.
pub fn findings(top: &Path) -> Vec<Finding> {
    let hook = top.join(HOOK);
    // A link to no file is a hook, and so is one in a directory that the audit
    // cannot read.
    let is_absent =
        fs::symlink_metadata(&hook).is_err_and(|error| error.kind() == io::ErrorKind::NotFound);
    if is_absent {
        return Vec::new();
    }
    let mut reader = Reader {
        top,
        readings: BTreeMap::new(),
        functions: BTreeMap::new(),
        arguments: BTreeSet::new(),
        depth: 0,
        depends_on: None,
        not_read: BTreeMap::new(),
    };
    reader.script(&hook, Some(Interpreter::Shell), Some(top.to_path_buf()));
    // The audit does not ask if a command calls a function.
    while let Some(function) = reader.uncalled() {
        reader.function(&function, function.current.clone());
    }

    let finding = |package: String, rule: Rule, count: usize, details: BTreeSet<String>| Finding {
        manifest: None,
        package,
        rule,
        count,
        detail: details.into_iter().collect::<Vec<_>>().join(", "),
    };
    let mut slow: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (source, readings) in reader.readings {
        // Each start directory gives the same commands again.
        let commands = readings.into_values().map(|reading| reading.slow);
        let commands = commands.max_by_key(Vec::len).unwrap_or_default();
        if !commands.is_empty() {
            slow.entry(source.file).or_default().extend(commands);
        }
    }
    let slow = slow.into_iter().map(|(file, commands)| {
        let count = commands.len();
        let commands = commands.into_iter().collect();
        finding(file, Rule::SlowPreCommit, count, commands)
    });
    let not_read = reader
        .not_read
        .into_iter()
        .map(|(file, reasons)| finding(file, Rule::PreCommitNotRead, reasons.len(), reasons));
    slow.chain(not_read).collect()
}

/// One word of a command.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Word {
    /// The word as the script spells it.
    raw: String,
    /// The text after quote removal. When the word holds an expansion, only the
    /// text after the last one.
    text: String,
    /// True when the word holds an expansion. One in single quotes counts too: the
    /// first shell of `sh -c "'$RUNNER' test"` replaces it.
    has_expansion: bool,
    /// The text after quote removal, with each expansion as the script spells
    /// it. `eval` and `trap` read this text.
    code: String,
    /// `code` for a new shell, which has arguments of its own. It reads this
    /// text when the word is its script.
    child_code: String,
    /// True for `NAME=value` and `NAME+=value`.
    is_assignment: bool,
}

/// What a command gets on its standard input.
#[derive(PartialEq, Eq)]
enum Input {
    /// The input of the hook. A shell reads no command from it.
    Inherited,
    /// The text of a here-document or of a here-string.
    Text(String),
    /// A pipe or a file.
    Unknown,
}

impl Word {
    /// A word whose text is all of `raw`.
    fn plain(raw: &str) -> Self {
        Self {
            raw: raw.to_owned(),
            text: raw.to_owned(),
            has_expansion: false,
            code: raw.to_owned(),
            child_code: raw.to_owned(),
            is_assignment: false,
        }
    }

    /// Adds literal text.
    fn push_text(&mut self, text: &str) {
        self.text.push_str(text);
        self.code.push_str(text);
        self.child_code.push_str(text);
    }

    /// Adds an expansion, which is `code` here and `child_code` in a new shell.
    fn push_expansion(&mut self, code: &str, child_code: &str) {
        self.text.clear();
        self.has_expansion = true;
        self.code.push_str(code);
        self.child_code.push_str(child_code);
    }

    /// The text of the word, when the script states all of it.
    fn literal(&self) -> Option<&str> {
        (!self.has_expansion).then_some(self.text.as_str())
    }

    /// Whether quotes are around the start of the word. The shell then does not
    /// split the expansion there.
    fn is_quoted(&self) -> bool {
        self.raw.starts_with(QUOTES)
    }

    /// The name of the program that the word starts in command position. After
    /// an expansion, only a `/` shows where the name starts.
    fn program(&self) -> Option<&str> {
        match self.text.rsplit_once('/') {
            Some((_, name)) => Some(name),
            None => self.literal(),
        }
    }

    /// Whether the program of the word is one of `names`.
    fn is_one_of(&self, names: &[&str]) -> bool {
        self.program()
            .is_some_and(|program| names.contains(&program))
    }

    /// Whether the word starts at the home directory of the user.
    fn starts_at_home(&self) -> bool {
        let raw = self.raw.trim_start_matches(QUOTES);
        let homes = ["~", "$HOME", "${HOME}"];
        homes.iter().any(|home| raw.starts_with(home))
    }

    fn is_option(&self) -> bool {
        self.text.starts_with('-') && !self.has_expansion
    }

    /// Whether the word is the arguments of the function or of the script that
    /// holds it, or a part of them.
    fn is_arguments(&self) -> bool {
        is_arguments(self.raw.trim_start_matches('"'))
    }

    /// The number of the arguments of the source before the first one that the
    /// word gives. `None` when the word is not exactly the arguments from a
    /// known one on.
    fn arguments_from(&self) -> Option<usize> {
        let quoted = self.raw.strip_prefix('"');
        let quoted = quoted.and_then(|raw| raw.strip_suffix('"'));
        let raw = quoted.unwrap_or(&self.raw);
        if matches!(raw, "$@" | "$*" | "${@}" | "${*}") {
            return Some(0);
        }
        let part = raw.strip_prefix("${")?.strip_suffix('}')?;
        let first = part.strip_prefix(['@', '*'])?.strip_prefix(':')?.trim();
        // `parse` accepts `+1`, but `:+` is a different operator.
        if first.starts_with('+') {
            return None;
        }
        first.parse::<usize>().ok()?.checked_sub(1)
    }

    /// Whether the word is a `--`, or holds one when the shell splits it.
    fn holds_separator(&self) -> bool {
        self.code.split_whitespace().any(|part| part == SEPARATOR)
    }

    /// Whether a shell that reads the word again can find more than one word, or
    /// an operator.
    fn holds_syntax(&self) -> bool {
        self.code
            .contains(|c: char| c.is_whitespace() || ";&|()<>`".contains(c))
    }

    /// Whether the word can be a number of arguments other than one, for example
    /// `$CMD`, `"$@"` or `"${CMD[@]}"`. `"$*"` is exactly one.
    fn can_be_many(&self) -> bool {
        let is_split = self.has_expansion && !self.is_quoted();
        is_split
            || ["$@", "${@", "[@]"]
                .iter()
                .any(|many| self.raw.contains(many))
    }

    /// Whether the word is a number or a duration, for example the `5m` of
    /// `timeout`.
    fn is_number(&self) -> bool {
        self.text.starts_with(|first: char| first.is_ascii_digit()) && !self.text.contains('/')
    }

    /// Whether the word ends with the extension of a script.
    fn names_a_script(&self) -> bool {
        extension(Path::new(&self.text)).is_some_and(|extension| {
            SHELL_EXTENSIONS.contains(&extension) || OTHER_EXTENSIONS.contains(&extension)
        })
    }
}

/// The lowest of the depths that are there.
fn lowest(first: Option<usize>, second: Option<usize>) -> Option<usize> {
    first.into_iter().chain(second).min()
}

/// Whether `text` starts as a spelling of the arguments.
fn is_arguments(text: &str) -> bool {
    ARGUMENTS
        .iter()
        .any(|arguments| text.starts_with(arguments))
}

/// The extension of a file, when it is UTF-8.
fn extension(path: &Path) -> Option<&str> {
    path.extension().and_then(|extension| extension.to_str())
}

/// What reads the file that a command names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Interpreter {
    Shell,
    Other,
}

/// A `package.json` that the audit read.
struct Manifest {
    directory: PathBuf,
    package: Value,
}

impl Manifest {
    /// The text of the script `name`.
    fn script(&self, name: &str) -> Option<&str> {
        self.package
            .get("scripts")
            .and_then(|scripts| scripts.get(name))
            .and_then(Value::as_str)
    }
}

/// Where a word points.
enum Place {
    /// A file of the repository.
    File(PathBuf),
    /// A program of a dependency or of the machine.
    Outside,
    /// No file that the audit can find.
    Missing,
}

/// One text that the walk reads: a file, one script of a `package.json`, or the
/// body of a shell function.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Source {
    /// The path of the file, relative to the repository. A finding names it.
    file: String,
    /// The name of the script of a `package.json`, or the definition of the
    /// function. Empty for all of a file.
    part: String,
}

/// What the walk found in one source, from one start directory.
#[derive(Default)]
struct Reading {
    /// The slow commands.
    slow: Vec<String>,
    /// `None` when the next call reads the source, because it is new or stale.
    outcome: Option<Outcome>,
    /// The lowest depth of an open read that `outcome` depends on. `None` when
    /// it depends on none.
    depends_on: Option<usize>,
}

/// What a command does with the arguments of its source.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Way {
    /// It runs them, for example `exec "$@"`. The words are the wrappers before
    /// them, for example `nice`, with no options and no values.
    Run(Vec<Word>),
    /// It gives them to a program that the audit does not know, for example
    /// `mytool "$@"`.
    Behind,
    /// It can run them, but they are only a part of the command, for example
    /// `"$@" test`. The audit does not read such a command.
    Part,
    /// The same, but only when they hold a `--`, for example `cargo run "$@"`.
    Separator,
    /// The audit does not know it, because it is in the middle of the read of the
    /// source. A call in its own text gets this way, and so does a call in the
    /// text of a different source that is read in the middle of that read.
    NotKnown,
}

/// How a command uses the arguments of its source.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Use {
    way: Way,
    /// The number of the arguments that `shift` removed before the command.
    /// `None` when the audit does not know it.
    first: Option<usize>,
    /// True when no quotes are around the arguments, thus the shell splits each
    /// one at its spaces.
    is_split: bool,
    /// `Context::is_wrapped` of the command.
    is_wrapped: bool,
    /// The current directory of the command.
    current: Option<PathBuf>,
}

/// Each use of the arguments of a source. With no use, the arguments are data.
type Uses = BTreeSet<Use>;

/// What a source means for the command that starts it.
#[derive(Clone, Default)]
struct Outcome {
    /// The current directory after the last command. `None` when the audit does
    /// not know it.
    end: Option<PathBuf>,
    arguments: Uses,
    /// `Context::shifted` after the last command.
    shifted: Option<usize>,
}

/// Where the audit is.
#[derive(Clone)]
struct Context {
    source: Source,
    /// The directory of the file.
    directory: PathBuf,
    /// The current directory at the start of the source.
    start: Option<PathBuf>,
    /// The current directory of the next command. `None` when the audit does
    /// not know it.
    current: Option<PathBuf>,
    /// The number of the arguments of the source that `shift` removed before the
    /// next command. `None` when the audit does not know it.
    shifted: Option<usize>,
    /// True when the shell already split the arguments of the source.
    is_split: bool,
    /// True when a program runs the next command, thus the command cannot be a
    /// shell function.
    is_wrapped: bool,
}

impl Context {
    /// The start of `source`, whose file is in `directory`, in the directory
    /// `start`.
    fn new(source: Source, directory: &Path, start: Option<PathBuf>) -> Self {
        Self {
            source,
            directory: directory.to_path_buf(),
            current: start.clone(),
            start,
            shifted: Some(0),
            is_split: false,
            is_wrapped: false,
        }
    }

    /// The same place, with the current directory `current`.
    fn in_directory(&self, current: Option<PathBuf>) -> Self {
        Self {
            current,
            ..self.clone()
        }
    }
}

/// The state of the walk from the hook to each script that it starts.
struct Reader<'a> {
    top: &'a Path,
    /// What the walk found in each source, for each directory that it started
    /// in. The scripts that a source starts depend on that directory. A source
    /// that is read again replaces its reading.
    readings: BTreeMap<Source, BTreeMap<Option<PathBuf>, Reading>>,
    /// Each definition of a shell function, by the name of the function. The
    /// audit does not ask which definition runs, thus it keeps all of them.
    functions: BTreeMap<String, Vec<Rc<Function>>>,
    /// The uses of the arguments that the walk found in the source that it reads.
    arguments: Uses,
    /// The number of the sources whose read is not complete.
    depth: usize,
    /// `Reading::depends_on` of the read that goes on now.
    depends_on: Option<usize>,
    /// Why the audit did not read a file, or a command of it.
    not_read: BTreeMap<String, BTreeSet<String>>,
}

impl Reader<'_> {
    /// The path of `path` relative to the repository.
    fn relative(&self, path: &Path) -> String {
        path.strip_prefix(self.top)
            .unwrap_or(path)
            .to_string_lossy()
            .into_owned()
    }

    fn refuse(&mut self, file: &str, reason: impl Into<String>) {
        // A parser error can hold lines of the script, and a table row cannot.
        let reason = reason.into();
        let words: Vec<_> = reason.split_whitespace().collect();
        self.not_read
            .entry(file.to_owned())
            .or_default()
            .insert(format!("not read: {}", words.join(" ")));
    }

    /// Reads `source`, whose file is in `directory`, with `read`. It starts in
    /// the directory `start`. A call in the middle of that read gets a temporary
    /// outcome, thus a source that starts itself ends the walk.
    ///
    /// An outcome that depends on such a temporary one stays only until the
    /// outermost of the open sources that it depends on is complete. The next
    /// call then reads the source again. An inner source does not make it stale,
    /// because the time is then exponential for functions that all call each
    /// other.
    fn source(
        &mut self,
        source: Source,
        directory: &Path,
        start: Option<PathBuf>,
        read: impl FnOnce(&mut Self, &mut Context),
    ) -> Outcome {
        let context = Context::new(source, directory, start);
        let reading = self.reading(&context);
        if let Some(outcome) = &reading.outcome {
            let outcome = outcome.clone();
            let depends_on = reading.depends_on;
            self.depends_on = lowest(self.depends_on, depends_on);
            return outcome;
        }
        let depth = self.depth;
        // A call in the middle of this read gets this outcome.
        let temporary = Outcome {
            end: context.current.clone(),
            arguments: Uses::from([Use {
                way: Way::NotKnown,
                first: Some(0),
                is_split: false,
                is_wrapped: false,
                current: context.current.clone(),
            }]),
            shifted: Some(0),
        };
        *self.reading(&context) = Reading {
            slow: Vec::new(),
            outcome: Some(temporary),
            depends_on: Some(depth),
        };
        self.depth = depth.saturating_add(1);
        let outer = self.depends_on.take();
        let outcome = self.outcome(context.clone(), read);
        self.depth = depth;
        let depends_on = self.depends_on.filter(|lowest| *lowest < depth);
        // An outcome that depends on this source also depends on each source
        // below it. With no such source, this one is the outermost.
        let readings = self.readings.values_mut().flat_map(BTreeMap::values_mut);
        for reading in readings.filter(|reading| reading.depends_on >= Some(depth)) {
            reading.depends_on = depends_on;
            if depends_on.is_none() {
                reading.outcome = None;
            }
        }
        let reading = self.reading(&context);
        reading.outcome = Some(outcome.clone());
        reading.depends_on = depends_on;
        self.depends_on = lowest(outer, depends_on);
        outcome
    }

    /// The outcome of a text with arguments of its own, which `read` reads.
    fn outcome(
        &mut self,
        mut context: Context,
        read: impl FnOnce(&mut Self, &mut Context),
    ) -> Outcome {
        let outer = std::mem::take(&mut self.arguments);
        context.shifted = Some(0);
        context.is_split = false;
        context.is_wrapped = false;
        read(self, &mut context);
        Outcome {
            end: context.current,
            arguments: std::mem::replace(&mut self.arguments, outer),
            shifted: context.shifted,
        }
    }

    /// Reads `words`, the arguments of a source with the outcome `outcome`, at
    /// each place where the source runs them. Gives the current directory after
    /// the source. `context` is that of the command with the words. The words can
    /// hold a call of the same source, but that call has fewer words.
    fn arguments(
        &mut self,
        outcome: Outcome,
        words: &[Word],
        input: &Input,
        context: &Context,
    ) -> Option<PathBuf> {
        let mut end = outcome.end;
        for Use {
            way,
            first,
            is_split,
            is_wrapped,
            current,
        } in outcome.arguments
        {
            let mut context = context.in_directory(current.clone());
            let after = after_shift(words, first);
            let kept = after.map_or(words, |(words, _)| words);
            let can_hold_separator = |word: &Word| word.is_arguments() || word.holds_separator();
            if way == Way::Separator && !kept.iter().any(can_hold_separator) {
                continue;
            }
            let Some((words, left)) = after else {
                let command = spelled(words);
                let reason =
                    format!("the audit does not know which words of `{command}` a `shift` removes");
                self.refuse(&context.source.file, reason);
                continue;
            };
            context.shifted = sum(context.shifted, left);
            context.is_split |= is_split;
            context.is_wrapped = is_wrapped;
            if is_split && words.iter().any(Word::holds_syntax) {
                let command = spelled(words);
                let reason = format!("the shell reads the words of `{command}` again");
                self.refuse(&context.source.file, reason);
                continue;
            }
            match way {
                Way::Run(wrappers) => {
                    let words: Vec<_> = wrappers.iter().chain(words).cloned().collect();
                    self.start(&words, None, input, &mut context);
                }
                Way::Behind => self.behind(words, input, &context),
                Way::Part | Way::Separator => self.part(words, &way, &context),
                Way::NotKnown => self.own_call(words, input, &context),
            }
            // One of the words is a `cd`.
            if context.current != current {
                end = None;
            }
        }
        end
    }

    /// Refuses `words`, which a source uses in the way `way`, `Way::Part` or
    /// `Way::Separator`. When the caller gives only its own arguments, the call of
    /// the caller gets the refusal.
    fn part(&mut self, words: &[Word], way: &Way, context: &Context) {
        let is_part =
            |word: &Word| !word.is_arguments() && (*way == Way::Part || word.holds_separator());
        if words.iter().any(is_part) {
            let reason = format!(
                "`{}` is only a part of a command, and a function or a script gives the other part",
                spelled(words)
            );
            return self.refuse(&context.source.file, reason);
        }
        for word in words.iter().filter(|word| word.is_arguments()) {
            self.use_arguments(word, way.clone(), context);
        }
    }

    /// Reads `words`, the arguments of a call of a source whose read is not
    /// complete. The call is in the text of that source, or of a different source
    /// that is read in the middle of that read. The first source keeps each use
    /// of its own that runs its arguments, and the audit reads the different
    /// source again at its next call. Thus the arguments in `words` give no such
    /// use here, and only a part of a command counts.
    fn own_call(&mut self, words: &[Word], input: &Input, context: &Context) {
        let known = self.arguments.clone();
        self.behind(words, input, context);
        self.arguments
            .retain(|used| known.contains(used) || matches!(used.way, Way::Part | Way::Separator));
    }

    /// Reads `text`, which a shell reads as its script with the arguments `words`.
    fn shell_text(&mut self, text: &str, words: &[Word], input: &Input, context: &Context) {
        let outcome = self.outcome(context.clone(), |reader, context| {
            reader.text(text, context);
        });
        self.arguments(outcome, words, input, context);
    }

    /// What the walk found from the start of the source of `context`.
    fn reading(&mut self, context: &Context) -> &mut Reading {
        let readings = self.readings.entry(context.source.clone()).or_default();
        readings.entry(context.start.clone()).or_default()
    }

    /// A function that the walk did not read.
    fn uncalled(&self) -> Option<Rc<Function>> {
        let mut functions = self.functions.values().flatten();
        let is_uncalled = |function: &&Rc<Function>| !self.readings.contains_key(&function.source);
        functions.find(is_uncalled).cloned()
    }

    /// Each definition of the function `name` that a command of `context` can
    /// call. A script can have its own function with a name that a different
    /// script also uses, thus the definitions of its file come first.
    fn definitions(&self, name: &str, context: &Context) -> Vec<Rc<Function>> {
        let all = self.functions.get(name).cloned().unwrap_or_default();
        let is_own = |function: &&Rc<Function>| function.source.file == context.source.file;
        let own: Vec<_> = all.iter().filter(is_own).cloned().collect();
        if own.is_empty() {
            all
        } else {
            own
        }
    }

    /// Reads the body of each of `functions`, which a command of `context` calls
    /// with the arguments `words`.
    fn call(
        &mut self,
        functions: &[Rc<Function>],
        words: &[Word],
        input: &Input,
        context: &mut Context,
    ) {
        let mut ends = BTreeSet::new();
        let mut arguments = Uses::new();
        for function in functions {
            let outcome = self.function(function, context.current.clone());
            ends.insert(outcome.end);
            arguments.extend(outcome.arguments);
        }
        let end = ends.pop_first().flatten().filter(|_| ends.is_empty());
        let outcome = Outcome {
            end,
            arguments,
            ..Outcome::default()
        };
        context.current = self.arguments(outcome, words, input, context);
    }

    /// Keeps the use of the arguments by `word`, a word of them.
    fn use_arguments(&mut self, word: &Word, way: Way, context: &Context) {
        self.arguments.insert(Use {
            way,
            first: sum(context.shifted, word.arguments_from()),
            is_split: context.is_split || !word.is_quoted(),
            is_wrapped: context.is_wrapped,
            current: context.current.clone(),
        });
    }

    /// Finds the script that a command starts, and reads it. `interpreter` is
    /// the program that reads the script, when a word before `words` names it.
    /// `input` is what that program can read its script from.
    fn start(
        &mut self,
        words: &[Word],
        interpreter: Option<Interpreter>,
        input: &Input,
        context: &mut Context,
    ) {
        let mut context = context;
        // The place of the child process that a wrapper starts.
        let mut child;
        // No program can run a shell function.
        let mut is_wrapped = context.is_wrapped;
        let mut interpreter = interpreter;
        // The name of the interpreter, when a word of `words` is its name.
        let mut name = "";
        // The word after an option can be the value of the option.
        let mut is_after_option = false;
        // A missing word after an option, which can be the value of the option.
        let mut missing = None;
        let mut is_after_runner = false;
        // The wrappers, which a call puts before the arguments.
        let mut wrappers = Vec::new();
        // The arguments of a script on the standard input.
        let mut parameters: &[Word] = &[];
        for (index, word) in words.iter().enumerate() {
            let rest = words.get(index + 1..).unwrap_or_default();
            if word.is_assignment || (index > 0 && word.is_number()) {
                is_after_option = false;
                continue;
            }
            if is_after_runner && RUNNER_CODE.contains(&word.text.as_str()) {
                let reason = format!("the code after `{}` is not shell", word.raw);
                return self.refuse(&context.source.file, reason);
            }
            if word.is_option() {
                if interpreter == Some(Interpreter::Shell) && !word.text.starts_with("--") {
                    // `sh -c 'text'`, and also `sh -euc 'text'`. The word after the
                    // text is the name of the script.
                    if word.text.ends_with('c') {
                        if let Some(script) = rest.first() {
                            let words = rest.get(2..).unwrap_or_default();
                            self.shell_text(&script.child_code, words, input, context);
                        }
                        return;
                    }
                    if word.text.contains('s') {
                        parameters = rest;
                        break;
                    }
                }
                let option = word.text.split('=').next().unwrap_or_default();
                let is_code = CODE_OPTIONS.contains(&option)
                    || (!option.starts_with("--") && option.ends_with(CODE_LETTERS));
                if interpreter == Some(Interpreter::Other) && is_code {
                    let reason = format!("the code of `{name} {option}` is not shell");
                    return self.refuse(&context.source.file, reason);
                }
                is_after_option = true;
                continue;
            }
            let is_path = word.text.contains('/') || interpreter.is_some() || word.names_a_script();
            // A file of the repository is a script, whatever its name is.
            if is_path {
                if let Place::File(path) = self.place(word, context) {
                    let outcome = self.script(&path, interpreter, context.current.clone());
                    let is_sourced = SOURCE_BUILTINS.contains(&name);
                    // With no words, a sourced file has the arguments of its caller.
                    if is_sourced && rest.is_empty() {
                        let shifted = sum(context.shifted, outcome.shifted);
                        let words = [self.word(ALL_ARGUMENTS, context)];
                        context.current = self.arguments(outcome, &words, input, context);
                        context.shifted = shifted;
                        return;
                    }
                    let end = self.arguments(outcome, rest, input, context);
                    if is_sourced {
                        context.current = end;
                    }
                    return;
                }
            }
            // A builtin and a function have no path.
            let builtin = word.literal().filter(|_| interpreter.is_none());
            let functions = match builtin {
                Some(name) if !is_wrapped => self.definitions(name, context),
                _ => Vec::new(),
            };
            if !functions.is_empty() {
                return self.call(&functions, rest, input, context);
            }
            if builtin.is_some_and(|name| CHANGE_DIRECTORY.contains(&name)) {
                // `cd -` and `cd` with no target go to a directory of a variable.
                let target = rest.iter().find(|word| !word.is_option());
                context.current = target.and_then(|target| self.directory(target, context));
                return;
            }
            // It goes to a directory of a stack, which the audit does not hold.
            if builtin == Some("popd") {
                context.current = None;
                return;
            }
            if builtin == Some("shift") {
                let count = rest.first().map_or(Some(1), |word| {
                    word.literal().and_then(|count| count.parse().ok())
                });
                context.shifted = sum(context.shifted, count);
                return;
            }
            // A program with an unknown name can run the words after it.
            let is_unknown = word.program().is_none();
            let is_command = interpreter.is_none() && !is_after_option;
            if is_unknown && is_command && word.arguments_from().is_none() {
                let command = spelled(words);
                self.refuse(
                    &context.source.file,
                    format!("the name of the program in `{command}` comes from a variable"),
                );
            } else if interpreter.is_none() && word.is_arguments() {
                let is_end = rest.is_empty() && *input == Input::Inherited;
                let way = if is_end {
                    Way::Run(wrappers.clone())
                } else {
                    Way::Part
                };
                self.use_arguments(word, way, context);
            }
            if interpreter.is_some() && is_unknown {
                if !std::mem::take(&mut is_after_option) {
                    let reason =
                        format!("the script of `{name} {}` comes from a variable", word.raw);
                    return self.refuse(&context.source.file, reason);
                }
                missing.get_or_insert(word);
                continue;
            }
            let is_lookup = rest
                .first()
                .is_some_and(|option| LOOKUP_OPTIONS.contains(&option.text.as_str()));
            if builtin == Some(COMMAND) && is_lookup {
                return;
            }
            // It can also run a word after `--`, for example a script after
            // `run --`. A word before it can be a crate, for example `-p node`.
            if interpreter.is_none() && word.is_one_of(&[CARGO]) {
                self.cargo(words.get(index..).unwrap_or_default(), context);
                let mut parts = rest.splitn(2, |word| word.code == SEPARATOR);
                let mut own = parts.next().unwrap_or_default().iter();
                // The arguments before the `--` can hold an earlier one.
                if let Some(word) = own.find(|word| word.is_arguments()) {
                    self.use_arguments(word, Way::Separator, context);
                }
                return self.behind(parts.next().unwrap_or_default(), input, context);
            }
            if builtin == Some(EVAL) {
                let code: Vec<_> = rest.iter().map(|word| word.code.as_str()).collect();
                return self.text(&code.join(" "), context);
            }
            // It runs its first argument as shell text at a signal.
            if builtin == Some("trap") {
                if let Some(handler) = rest.iter().find(|word| !word.is_option()) {
                    self.text(&handler.code, &mut context.clone());
                }
                return;
            }
            is_after_runner |= word.is_one_of(&SUBCOMMAND_RUNNERS);
            let is_run = is_after_runner && word.literal() == Some("run");
            let is_wrapper = word.is_one_of(&WRAPPERS);
            // With no quotes, an unknown name can be empty, and so can the
            // arguments. Then the next word is the command.
            is_wrapped |= is_wrapper || (is_unknown && word.is_quoted() && !word.is_arguments());
            if is_wrapper || is_run {
                wrappers.push(word.clone());
            }
            if is_wrapper && !word.is_one_of(&BUILTIN_WRAPPERS) {
                child = context.clone();
                context = &mut child;
            }
            if is_wrapper || is_unknown || is_run {
                is_after_option = false;
                continue;
            }
            if word.is_one_of(&SHELLS) {
                interpreter = Some(Interpreter::Shell);
                name = word.program().unwrap_or_default();
                continue;
            }
            if word.is_one_of(&OTHER_INTERPRETERS) {
                interpreter = Some(Interpreter::Other);
                name = word.program().unwrap_or_default();
                continue;
            }
            if word.is_one_of(&PACKAGE_MANAGERS) {
                return self.package_manager(word, rest, input, context);
            }

            let from_word = words.get(index..).unwrap_or_default();
            if interpreter.is_none() && self.only_reads(from_word, context) {
                return;
            }

            if is_path {
                match self.place(word, context) {
                    Place::Outside if interpreter.is_none() => {
                        return self.behind(rest, input, context);
                    }
                    Place::Outside | Place::File(_) => return,
                    Place::Missing if !is_after_option || word.names_a_script() => {
                        return self.refuse(&context.source.file, no_file(word));
                    }
                    Place::Missing => {
                        missing.get_or_insert(word);
                        is_after_option = false;
                        continue;
                    }
                }
            }
            if !std::mem::take(&mut is_after_option) {
                return self.behind(rest, input, context);
            }
        }
        let reason = match (interpreter, input, missing) {
            // No word gave a script or a program, thus a shell reads its input.
            (Some(Interpreter::Shell), Input::Text(text), _) => {
                return self.shell_text(text, parameters, input, context);
            }
            (_, _, Some(word)) => no_file(word),
            (None, _, _) | (_, Input::Inherited, _) => return,
            (Some(Interpreter::Shell), Input::Unknown, _) => {
                format!("`{name}` reads its commands from a pipe or a file")
            }
            (Some(Interpreter::Other), _, _) => format!("`{name}` reads code that is not shell"),
        };
        self.refuse(&context.source.file, reason);
    }

    /// Reads `command`, which starts with the word of cargo. It keeps a command
    /// with a slow subcommand, and it refuses one whose subcommand is not known:
    /// no literal subcommand follows, and a word holds an expansion.
    fn cargo(&mut self, command: &[Word], context: &Context) {
        let rest = command.get(1..).unwrap_or_default();
        let mut arguments = rest.iter();
        let mut literals = Vec::new();
        while let Some(argument) = arguments.next() {
            // The value of the expansion can be an option, thus read on.
            if argument.literal().is_none() {
                continue;
            }
            if literals.is_empty() && CARGO_OPTIONS_WITH_VALUE.contains(&argument.text.as_str()) {
                arguments.next();
            } else if !argument.is_option() && !argument.text.starts_with('+') {
                literals.push(argument);
            }
        }
        let is_slow = |argument: &&&Word| argument.is_one_of(&SLOW_SUBCOMMANDS);
        let subcommand = match literals.as_slice() {
            // A word before the subcommand can be the value of an option.
            [runner, later @ ..] if runner.is_one_of(&CARGO_RUNNERS) => {
                later.iter().find(is_slow).or(later.first())
            }
            literals => literals.first(),
        };
        match subcommand {
            Some(subcommand) if is_slow(&subcommand) => {
                let command = format!("cargo {}", subcommand.text);
                self.reading(context).slow.push(command);
            }
            None if rest.iter().any(|argument| argument.literal().is_none()) => {
                let command = spelled(command);
                let reason = format!("the subcommand of `{command}` comes from a variable");
                self.refuse(&context.source.file, reason);
            }
            _ => {}
        }
    }

    /// Reads `words`, which come after a program that the audit does not know.
    /// Such a program can run them.
    fn behind(&mut self, words: &[Word], input: &Input, context: &Context) {
        for (index, word) in words.iter().enumerate() {
            let from_word = words.get(index..).unwrap_or_default();
            if self.only_reads(from_word, context) {
                return;
            }
            if word.is_arguments() {
                let is_end = from_word.len() == 1 && *input == Input::Inherited;
                let way = if is_end { Way::Behind } else { Way::Part };
                self.use_arguments(word, way, context);
            }
            let is_launcher = word.is_one_of(&[CARGO])
                || word.is_one_of(&WRAPPERS)
                || (word.is_one_of(&SHELLS) && !word.is_one_of(&SOURCE_BUILTINS))
                || word.is_one_of(&OTHER_INTERPRETERS)
                || word.is_one_of(&PACKAGE_MANAGERS);
            if is_launcher || self.is_program_file(word, context) {
                return self.start(from_word, None, input, &mut context.clone());
            }
        }
    }

    /// Whether the program of the first of `words` reads the words after it as
    /// data. Before the word of cargo, a name of `READERS` or `LINTERS` can be a
    /// name and not the program, for example the user in `sudo -u git cargo`.
    fn only_reads(&self, words: &[Word], context: &Context) -> bool {
        let Some(word) = words.first() else {
            return false;
        };
        let is_before_cargo = words.get(1).is_some_and(|next| next.is_one_of(&[CARGO]));
        self.is_program(word, &TEXT_PROGRAMS, context)
            || (!is_before_cargo
                && (self.is_program(word, &READERS, context)
                    || self.is_program(word, &LINTERS, context)))
    }

    /// Whether `word` is one of the programs `names`. A script of the repository
    /// can have the same name, thus a path must point outside.
    fn is_program(&self, word: &Word, names: &[&str], context: &Context) -> bool {
        word.is_one_of(names)
            && (!word.text.contains('/') || matches!(self.place(word, context), Place::Outside))
    }

    /// Whether `word` is the path of a program of the repository.
    fn is_program_file(&self, word: &Word, context: &Context) -> bool {
        if !word.text.contains('/') {
            return false;
        }
        let Place::File(path) = self.place(word, context) else {
            return false;
        };
        extension(&path).is_some_and(|extension| SHELL_EXTENSIONS.contains(&extension))
            || has_interpreter_line(&path)
    }

    /// Reads the script `path`, when it is a shell script. It starts in the
    /// directory `start`.
    fn script(
        &mut self,
        path: &Path,
        interpreter: Option<Interpreter>,
        start: Option<PathBuf>,
    ) -> Outcome {
        let file = self.relative(path);
        let part = String::new();
        let reason = match fs::read_to_string(path) {
            Ok(text)
                if interpreter == Some(Interpreter::Shell)
                    || (interpreter.is_none() && is_shell_script(path, &text)) =>
            {
                let directory = path.parent().unwrap_or(self.top);
                let read = |reader: &mut Self, context: &mut Context| reader.text(&text, context);
                return self.source(Source { file, part }, directory, start, read);
            }
            Ok(_) => "it is not a shell script".to_owned(),
            Err(error) => error.to_string(),
        };
        self.refuse(&file, reason);
        Outcome::default()
    }

    /// Reads the script of a `package.json` that a package manager runs, or the
    /// program of a dependency when no word names a script. `words` are the
    /// words after the name of the manager.
    fn package_manager(
        &mut self,
        manager: &Word,
        words: &[Word],
        input: &Input,
        context: &Context,
    ) {
        let mut directory = context.current.clone();
        let mut selects_packages = false;
        // Only npm and pnpm have `TEST_COMMANDS`, and only without `run`.
        let mut has_test_commands = manager.is_one_of(&[NPM, PNPM]);
        let all = words;
        let mut words = words;
        let (from_script, script) = loop {
            let from_script = words;
            let [word, rest @ ..] = words else {
                return self.name_in_arguments(all, &[], context);
            };
            words = rest;
            let (option, value) = match word.text.split_once('=') {
                Some((option, value)) if word.is_option() => (option, Some(value)),
                _ => (word.text.as_str(), None),
            };
            match option {
                _ if DIRECTORY_OPTIONS.contains(&option) => {
                    let value = value.map(Word::plain);
                    let named = value.as_ref().or_else(|| {
                        let named = words.first();
                        words = words.get(1..).unwrap_or_default();
                        named
                    });
                    if let Some(named) = named {
                        directory = self.directory(named, context);
                    }
                }
                _ if SELECT_OPTIONS_WITH_VALUE.contains(&option)
                    || (option == SHORT_WORKSPACE && manager.is_one_of(&[NPM]))
                    || (option == "workspace" && manager.is_one_of(&[YARN])) =>
                {
                    selects_packages = true;
                    if value.is_none() {
                        words = words.get(1..).unwrap_or_default();
                    }
                }
                SHORT_WORKSPACE | "--workspace-root" if manager.is_one_of(&[PNPM]) => {
                    directory = Some(self.top.to_path_buf());
                }
                "workspaces" if manager.is_one_of(&[YARN]) => selects_packages = true,
                _ if SELECT_OPTIONS.contains(&option) => selects_packages = true,
                "run" | "run-script" => has_test_commands = false,
                "exec" | "dlx" | "x" => {
                    self.name_in_arguments(all, words, context);
                    let mut context = context.in_directory(directory);
                    context.is_wrapped = true;
                    return self.start(words, None, input, &mut context);
                }
                _ if word.is_option() || word.is_arguments() => {}
                _ => break (from_script, word),
            }
        };
        self.name_in_arguments(all, from_script, context);

        let command = format!("{} {}", manager.raw, script.raw);
        let Some(name) = script.literal() else {
            let reason = format!("`{command}` has no fixed script name");
            return self.refuse(&context.source.file, reason);
        };
        if INSTALL_COMMANDS.contains(&name) {
            return;
        }
        // After `--`, each word is an argument of the script.
        let is_own = |word: &&Word| word.code != SEPARATOR;
        let own = from_script.iter().take_while(is_own);
        if selects_packages || own.clone().any(|word| selects_after_script(manager, word)) {
            let reason = format!("`{command}` runs a script of a different package");
            return self.refuse(&context.source.file, reason);
        }
        if script.names_a_script() {
            // `bun checks.ts` runs the file.
            let words = std::slice::from_ref(script);
            let mut context = context.in_directory(directory);
            return self.start(words, Some(Interpreter::Other), input, &mut context);
        }
        let Some(directory) = directory else {
            let reason = format!("`{command}` runs in a directory that the audit does not know");
            return self.refuse(&context.source.file, reason);
        };
        let manifest = match self.manifest(&directory) {
            Ok(manifest) => manifest,
            Err((file, error)) => return self.refuse(&file, error),
        };
        // The first word can be the value of an option. Then a later word
        // names the script.
        let found = manifest.as_ref().and_then(|manifest| {
            let (index, name) = own.enumerate().find_map(|(index, word)| {
                let name = match word.literal()? {
                    name if has_test_commands && TEST_COMMANDS.contains(&name) => TEST_SCRIPT,
                    name => name,
                };
                manifest.script(name).map(|_| (index, name))
            })?;
            Some((manifest, name, from_script.get(index + 1..)?))
        });
        match found {
            Some((manifest, name, words)) => {
                self.package_script(manifest, name, words, input, context);
            }
            None => {
                // The first word can be the value of the option before it.
                let previous = all.iter().rev().nth(from_script.len());
                if previous.is_some_and(Word::is_option) {
                    self.name_in_arguments(all, &[], context);
                }
                // The words are a program of a dependency, with its arguments.
                let mut context = context.in_directory(Some(directory));
                context.is_wrapped = true;
                self.start(from_script, None, input, &mut context);
            }
        }
    }

    /// Keeps a use of the arguments when one of `words`, the words of a package
    /// manager, is the arguments. The last ones of `words`, `rest`, do not count.
    /// The arguments can then name the directory, the package or the script.
    fn name_in_arguments(&mut self, words: &[Word], rest: &[Word], context: &Context) {
        let mut before = words.iter().rev().skip(rest.len());
        if let Some(word) = before.find(|word| word.is_arguments()) {
            self.use_arguments(word, Way::Part, context);
        }
    }

    /// The nearest `package.json` at or above `directory`. `Err` holds its path
    /// and why the audit did not read it.
    fn manifest(&self, directory: &Path) -> Result<Option<Manifest>, (String, String)> {
        let Some(directory) = directory
            .ancestors()
            .take_while(|directory| directory.starts_with(self.top))
            .find(|directory| directory.join(PACKAGE_JSON).is_file())
        else {
            return Ok(None);
        };
        let path = directory.join(PACKAGE_JSON);
        fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                serde_json::from_str::<Value>(&text).map_err(|error| error.to_string())
            })
            .map(|package| {
                Some(Manifest {
                    directory: directory.to_path_buf(),
                    package,
                })
            })
            .map_err(|error| (self.relative(&path), error))
    }

    /// Reads the script `name` of `manifest`, and `words`, which come after it.
    fn package_script(
        &mut self,
        manifest: &Manifest,
        name: &str,
        words: &[Word],
        input: &Input,
        context: &Context,
    ) {
        let file = self.relative(&manifest.directory.join(PACKAGE_JSON));
        // A package manager runs `prename` before `name`, and `postname` after it.
        for part in [format!("pre{name}"), name.to_owned(), format!("post{name}")] {
            let Some(script) = manifest.script(&part) else {
                continue;
            };
            // The manager puts the words at the end of the script. An option
            // starts no command.
            let has_command = part == name && words.iter().any(|word| !word.is_option());
            let end = if has_command { ALL_ARGUMENTS } else { "" };
            let text = format!("{script} {end}");
            let (file, part) = (file.clone(), format!("{part} {end}"));
            let start = Some(manifest.directory.clone());
            let read = |reader: &mut Self, context: &mut Context| reader.text(&text, context);
            let outcome = self.source(Source { file, part }, &manifest.directory, start, read);
            let words = if has_command { words } else { &[] };
            self.arguments(outcome, words, input, context);
        }
    }

    /// The directory that `word` names, or `None` when the audit does not know
    /// it. An expansion is known only when all of it is the top directory, the
    /// directory of the script, or the current directory. The text after a
    /// different expansion must name more than `/` and `.`, and such a
    /// directory must exist.
    fn directory(&self, word: &Word, context: &Context) -> Option<PathBuf> {
        if word.has_expansion {
            let normalized = normalized(&word.raw);
            if let Some(expansion) = normalized.strip_suffix(&word.text) {
                let base = if TOP_DIRECTORY_WORDS.contains(&expansion) {
                    Some(Some(self.top))
                } else if SCRIPT_DIRECTORY_WORDS.contains(&expansion) {
                    Some(Some(context.directory.as_path()))
                } else if CURRENT_DIRECTORY_WORDS.contains(&expansion) {
                    Some(context.current.as_deref())
                } else {
                    None
                };
                if let Some(base) = base {
                    let below = word.text.trim_start_matches('/');
                    let path = base?.join(below).canonicalize().ok()?;
                    return path.is_dir().then_some(path);
                }
            }
            // Such a text is in each directory, thus a search proves nothing.
            if word.text.chars().all(|c| matches!(c, '/' | '.')) {
                return None;
            }
        }
        self.candidates(word, context)
            .into_iter()
            .find(|path| path.is_dir())
    }

    /// Where the word `word` points.
    fn place(&self, word: &Word, context: &Context) -> Place {
        // `husky` writes this file at its installation. It starts the hook.
        const HUSKY_HELPER: &str = "/_/husky.sh";
        // A dependency is outside, also when the packages are not installed.
        let is_dependency = Path::new(&word.text)
            .iter()
            .any(|part| part == NODE_MODULES);
        if word.starts_at_home() || word.text.ends_with(HUSKY_HELPER) || is_dependency {
            return Place::Outside;
        }
        let found = self
            .candidates(word, context)
            .into_iter()
            .find(|path| path.is_file());
        match found {
            Some(path) => match path.strip_prefix(self.top) {
                Ok(below) if below.iter().all(|part| part != NODE_MODULES) => Place::File(path),
                _ => Place::Outside,
            },
            None if word.literal().is_some_and(|text| text.starts_with('/')) => Place::Outside,
            None => Place::Missing,
        }
    }

    /// Each path that `word` can mean and that exists, the most probable one
    /// first. The value of an expansion is not known, thus the text after it
    /// starts at the directory of the script, at the current directory, or at
    /// the top directory. A literal relative path means nothing when the
    /// current directory is not known.
    fn candidates(&self, word: &Word, context: &Context) -> Vec<PathBuf> {
        let current = context.current.as_deref();
        let text = if word.has_expansion {
            word.text.trim_start_matches('/')
        } else {
            word.text.as_str()
        };
        let bases = if word.has_expansion {
            [Some(context.directory.as_path()), current, Some(self.top)]
        } else if current.is_some() || Path::new(text).is_absolute() {
            [current, Some(self.top), None]
        } else {
            [None; 3]
        };
        bases
            .into_iter()
            .flatten()
            .filter_map(|base| base.join(text).canonicalize().ok())
            .collect()
    }
}

/// The sum of two numbers of arguments. `None` when one of them is not known.
fn sum(first: Option<usize>, second: Option<usize>) -> Option<usize> {
    first?.checked_add(second?)
}

/// The words of a call that a use gets after `shift` removed `first` arguments,
/// and the number that is left. `"$@"` stays, and the number that is left removes
/// arguments of the caller. `None` when the audit does not know which words go.
fn after_shift(mut words: &[Word], mut first: Option<usize>) -> Option<(&[Word], Option<usize>)> {
    while let [word, rest @ ..] = words {
        if first == Some(0) {
            break;
        }
        if word.can_be_many() {
            word.arguments_from()?;
            break;
        }
        first = Some(first?.checked_sub(1)?);
        words = rest;
    }
    Some((words, first))
}

/// Whether `word`, which comes after the name of the script, can select a
/// different package. It can also be an argument of the script, and the audit
/// does not know which.
fn selects_after_script(manager: &Word, word: &Word) -> bool {
    // `code` keeps the name of an option whose value is an expansion.
    let option = word.code.split('=').next().unwrap_or_default();
    if NPM_OPTIONS_AFTER_SCRIPT.contains(&option) {
        return manager.is_one_of(&[NPM]);
    }
    DIRECTORY_OPTIONS.contains(&option)
        || SELECT_OPTIONS_WITH_VALUE.contains(&option)
        || SELECT_OPTIONS.contains(&option)
}

/// The raw word with no quotes, no `--` and no `2>/dev/null`, and with one
/// space between its parts. None of these changes the value of an expansion.
fn normalized(raw: &str) -> String {
    raw.replace(QUOTES, "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .replace(" 2>/dev/null", "")
        .replace(" -- ", " ")
}

/// The command `words` as the script spells it.
fn spelled(words: &[Word]) -> String {
    let words: Vec<_> = words.iter().map(|word| word.raw.as_str()).collect();
    words.join(" ")
}

/// The reason for a script that is not there.
fn no_file(word: &Word) -> String {
    format!("no file {}", word.raw)
}

/// Whether the file at `path` with the text `text` is a shell script, from its
/// extension and its first line. The shell runs a file that has neither.
fn is_shell_script(path: &Path, text: &str) -> bool {
    let extension = extension(path);
    if extension.is_some_and(|extension| SHELL_EXTENSIONS.contains(&extension)) {
        return true;
    }
    match text.lines().next().and_then(|line| line.strip_prefix("#!")) {
        Some(program) => program
            .split_whitespace()
            .filter_map(|word| word.rsplit('/').next())
            .any(|name| SHELLS.contains(&name)),
        None => extension.is_none(),
    }
}

/// Whether the first line of the file at `path` names an interpreter. The
/// `#![` of a Rust file does not. A file that the audit cannot open counts,
/// thus it gets a refusal.
fn has_interpreter_line(path: &Path) -> bool {
    fs::read(path).map_or(true, |text| {
        text.strip_prefix(b"#!")
            .is_some_and(|program| program.trim_ascii_start().starts_with(b"/"))
    })
}

#[cfg(test)]
mod tests;
