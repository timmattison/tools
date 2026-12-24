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
//! name that comes from a variable is not read.
//!
//! # A program that the audit does not know
//!
//! Such a program can run the words after it, for example `setsid`. The audit
//! goes on from the first of these words that starts commands, or that is a
//! script of the repository. A program of `READERS`, `LINTERS` or `TEXT_PROGRAMS`
//! reads such a word as data, and it stops the search.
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
//! its definition. A function runs its arguments when a command of its body gives
//! them to a program that can run them. The audit then reads the arguments of
//! each call.
//!
//! For each other program, the body of a here-document is text. The audit
//! reads only its command substitutions, and only when the tag holds no quote
//! and no backslash.
//!
//! A `cargo` command can hold expansions. The first literal word that is not an
//! option is its subcommand. With no such word, the subcommand is not known.
//! After one of `CARGO_RUNNERS`, the subcommand is a later word.
//!
//! # What the audit does not see
//!
//! - A slow command that a program starts from its own config, for example
//!   `make`, `just` or `lint-staged`.
//! - A script behind an unknown program that is not there. The audit sees such
//!   a script only when it is there, because the word can be an output file.
//! - A command behind an unknown program whose name comes from a variable, for
//!   example `setsid $RUNNER test`.
//! - A `cd` that does not run, because the command before its `&&` failed. The
//!   audit takes each command before `&&` and `||` as successful.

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

/// The programs whose subcommand `RUN_SUBCOMMAND` runs the words after it.
const SUBCOMMAND_RUNNERS: [&str; 2] = ["uv", "deno"];

/// It is not a wrapper on its own, because `run` is also a name of a script.
const RUN_SUBCOMMAND: &str = "run";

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

/// The builtin that runs its first argument as shell text at a signal.
const TRAP: &str = "trap";

/// The builtins that change the current directory to the word after them.
const CHANGE_DIRECTORY: [&str; 2] = ["cd", "pushd"];

/// The builtin that goes to a directory of a stack. The audit does not hold
/// that stack.
const POP_DIRECTORY: &str = "popd";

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

/// The arguments of a function. The reader reads them where the hook calls the
/// function.
const ALL_ARGUMENTS: &str = "\"$@\"";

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

/// The long spelling of `SHORT_WORKSPACE` for pnpm.
const WORKSPACE_ROOT: &str = "--workspace-root";

/// The short options that only npm reads after the name of the script. For a
/// different manager, they are arguments of the script.
const NPM_OPTIONS_AFTER_SCRIPT: [&str; 3] = ["-r", "-F", SHORT_WORKSPACE];

/// The word after which each word is an argument of the script.
const END_OF_OPTIONS: &str = "--";

/// The commands of a package manager that run no script of the hook.
const INSTALL_COMMANDS: [&str; 3] = ["install", "i", "ci"];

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
        runs_arguments: false,
        not_read: BTreeMap::new(),
    };
    reader.shell_file(&hook, Some(top));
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
        finding(
            file,
            Rule::SlowPreCommit,
            count,
            commands.into_iter().collect(),
        )
    });
    let not_read = reader
        .not_read
        .into_iter()
        .map(|(file, reasons)| finding(file, Rule::PreCommitNotRead, reasons.len(), reasons));
    slow.chain(not_read).collect()
}

/// One word of a command.
struct Word {
    /// The word as the script spells it.
    raw: String,
    /// The text after quote removal. When the word holds an expansion, only the
    /// text after the last one.
    text: String,
    /// True when the word holds an expansion.
    has_expansion: bool,
    /// The text after quote removal, with each expansion as the script spells
    /// it. A shell reads this text when the word is its script.
    code: String,
    /// True for `NAME=value` and `NAME+=value`.
    is_assignment: bool,
}

/// What a command gets on its standard input.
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
            is_assignment: false,
        }
    }

    /// The text of the word, when the script states all of it.
    fn literal(&self) -> Option<&str> {
        (!self.has_expansion).then_some(self.text.as_str())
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
        let raw = self.raw.trim_start_matches('"');
        ["~", "$HOME", "${HOME}"]
            .iter()
            .any(|home| raw.starts_with(home))
    }

    fn is_option(&self) -> bool {
        self.text.starts_with('-') && !self.has_expansion
    }

    /// Whether the word is the arguments of the function or of the script that
    /// holds it, or a part of them.
    fn is_arguments(&self) -> bool {
        let raw = self.raw.trim_start_matches('"');
        ARGUMENTS.iter().any(|arguments| raw.starts_with(arguments))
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
    outcome: Outcome,
}

/// What a source means for the command that starts it.
#[derive(Clone)]
struct Outcome {
    /// The current directory after the last command. `None` when the audit does
    /// not know it.
    end: Option<PathBuf>,
    /// True when a command of the source can run the arguments of the source.
    runs_arguments: bool,
}

impl Default for Outcome {
    /// The outcome of a source that the walk did not read to its end. It fails
    /// closed for a source that starts itself.
    fn default() -> Self {
        Self {
            end: None,
            runs_arguments: true,
        }
    }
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
}

impl Context {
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
    /// in. The scripts that a source starts depend on that directory.
    readings: BTreeMap<Source, BTreeMap<Option<PathBuf>, Reading>>,
    /// Each definition of a shell function, by the name of the function. The
    /// audit does not ask which definition runs, thus it keeps all of them.
    functions: BTreeMap<String, Vec<Rc<Function>>>,
    /// The `runs_arguments` of the source that the walk reads.
    runs_arguments: bool,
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

    /// Reads the shell script `path`, which starts in the directory `current`.
    fn shell_file(&mut self, path: &Path, current: Option<&Path>) -> Outcome {
        let file = self.relative(path);
        match fs::read_to_string(path) {
            Ok(text) => {
                let directory = path.parent().unwrap_or(self.top);
                let part = String::new();
                let start = current.map(Path::to_path_buf);
                self.source(
                    Source { file, part },
                    directory,
                    start,
                    |reader, context| {
                        reader.text(&text, context);
                    },
                )
            }
            Err(error) => {
                self.refuse(&file, error.to_string());
                Outcome::default()
            }
        }
    }

    /// Reads `source`, whose file is in `directory`, with `read`. It starts in
    /// the directory `start`. The walk reads a source one time for each start
    /// directory, thus a source that starts itself ends the walk.
    fn source(
        &mut self,
        source: Source,
        directory: &Path,
        start: Option<PathBuf>,
        read: impl FnOnce(&mut Self, &mut Context),
    ) -> Outcome {
        let readings = self.readings.entry(source.clone()).or_default();
        if let Some(reading) = readings.get(&start) {
            return reading.outcome.clone();
        }
        let mut context = Context {
            source,
            directory: directory.to_path_buf(),
            current: start.clone(),
            start,
        };
        let outer = std::mem::take(&mut self.runs_arguments);
        self.reading(&context).outcome = Outcome::default();
        read(self, &mut context);
        let outcome = Outcome {
            end: context.current.clone(),
            runs_arguments: std::mem::replace(&mut self.runs_arguments, outer),
        };
        self.reading(&context).outcome = outcome.clone();
        outcome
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

    /// Reads the body of each of `functions`, which a command of `context` calls,
    /// and gives whether one of them runs its arguments.
    fn call(&mut self, functions: &[Rc<Function>], context: &mut Context) -> bool {
        let start = context.current.clone();
        let outcomes: Vec<_> = functions
            .iter()
            .map(|function| self.function(function, start.clone()))
            .collect();
        let mut ends: BTreeSet<_> = outcomes.iter().map(|outcome| &outcome.end).collect();
        let end = ends.pop_first().cloned().flatten();
        context.current = end.filter(|_| ends.is_empty());
        outcomes.iter().any(|outcome| outcome.runs_arguments)
    }

    /// Reads one simple command.
    fn command(&mut self, words: &[Word], input: &Input, context: &mut Context) {
        let is_text = |first| self.is_program(first, &TEXT_PROGRAMS, context);
        if words.first().is_none_or(is_text) {
            return;
        }
        let count_before = self.reading(context).slow.len();
        self.start(words, None, input, context);
        // `eval cargo test` is one command: the read of its text counted it.
        let is_counted = self.reading(context).slow.len() > count_before;
        match slow_command(words) {
            Ok(Some(command)) if !is_counted => self.reading(context).slow.push(command),
            Ok(_) => {}
            Err(command) => self.refuse(
                &context.source.file,
                format!("the subcommand of `{command}` comes from a variable"),
            ),
        }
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
        // No wrapper can run a shell function.
        let mut is_wrapped = false;
        let mut interpreter = interpreter;
        // The name of the interpreter, when a word of `words` is its name.
        let mut name = "";
        // The word after an option can be the value of the option.
        let mut is_after_option = false;
        // A missing word after an option, which can be the value of the option.
        let mut missing = None;
        let mut is_after_runner = false;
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
                // `sh -c 'text'`, and also `sh -euc 'text'`.
                if interpreter == Some(Interpreter::Shell)
                    && !word.text.starts_with("--")
                    && word.text.ends_with('c')
                {
                    if let Some(script) = rest.first() {
                        self.text(&script.code, &mut context.clone());
                    }
                    return;
                }
                // With `-s`, each argument is a parameter of the script.
                if interpreter == Some(Interpreter::Shell)
                    && !word.text.starts_with("--")
                    && word.text.contains('s')
                {
                    break;
                }
                let option = word
                    .text
                    .split_once('=')
                    .map_or(&*word.text, |(name, _)| name);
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
                    let outcome = self.script(&path, interpreter, context);
                    if SOURCE_BUILTINS.contains(&name) {
                        context.current = outcome.end;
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
                if !self.call(&functions, context) {
                    return;
                }
                is_after_option = false;
                continue;
            }
            if builtin.is_some_and(|name| CHANGE_DIRECTORY.contains(&name)) {
                // `cd -` and `cd` with no target go to a directory of a variable.
                let target = rest.iter().find(|word| !word.is_option());
                context.current = target.and_then(|target| self.directory(target, context));
                return;
            }
            if builtin == Some(POP_DIRECTORY) {
                context.current = None;
                return;
            }
            if interpreter.is_none() && word.is_arguments() {
                self.runs_arguments = true;
            }
            // A program with an unknown name can run the words after it.
            let is_unknown = word.program().is_none();
            let is_command = interpreter.is_none() && !is_after_option;
            if is_unknown && is_command && word.raw != ALL_ARGUMENTS {
                let command = spelled(words);
                self.refuse(
                    &context.source.file,
                    format!("the name of the program in `{command}` comes from a variable"),
                );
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
            // A path to cargo is the program, and `slow_command` reads it.
            if interpreter.is_none() && word.text.contains('/') && word.is_one_of(&[CARGO]) {
                return;
            }
            if builtin == Some(EVAL) {
                let code: Vec<_> = rest.iter().map(|word| word.code.as_str()).collect();
                return self.text(&code.join(" "), context);
            }
            if builtin == Some(TRAP) {
                if let Some(handler) = rest.iter().find(|word| !word.is_option()) {
                    self.text(&handler.code, &mut context.clone());
                }
                return;
            }
            is_after_runner |= word.is_one_of(&SUBCOMMAND_RUNNERS);
            let is_run = is_after_runner && word.literal() == Some(RUN_SUBCOMMAND);
            let is_wrapper = word.is_one_of(&WRAPPERS);
            is_wrapped |= is_wrapper;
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

            if interpreter.is_none() && self.only_reads(word, context) {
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
        // No word gave a script or a program, thus a shell reads its input.
        if let (Some(Interpreter::Shell), Input::Text(text)) = (interpreter, input) {
            return self.text(text, &mut context.clone());
        }
        if let Some(word) = missing {
            return self.refuse(&context.source.file, no_file(word));
        }
        match (interpreter, input) {
            // The shell with a text returned before this point.
            (None, _) | (_, Input::Inherited) | (Some(Interpreter::Shell), Input::Text(_)) => {}
            (Some(Interpreter::Shell), Input::Unknown) => {
                let reason = format!("`{name}` reads its commands from a pipe or a file");
                self.refuse(&context.source.file, reason);
            }
            (Some(Interpreter::Other), _) => {
                let reason = format!("`{name}` reads code that is not shell");
                self.refuse(&context.source.file, reason);
            }
        }
    }

    /// Reads `words`, which come after a program that the audit does not know.
    /// Such a program can run them.
    fn behind(&mut self, words: &[Word], input: &Input, context: &Context) {
        for (index, word) in words.iter().enumerate() {
            if self.only_reads(word, context) {
                return;
            }
            if word.is_arguments() {
                self.runs_arguments = true;
            }
            let is_launcher = word.is_one_of(&WRAPPERS)
                || (word.is_one_of(&SHELLS) && !word.is_one_of(&SOURCE_BUILTINS))
                || word.is_one_of(&OTHER_INTERPRETERS)
                || word.is_one_of(&PACKAGE_MANAGERS);
            if is_launcher || self.is_program_file(word, context) {
                let words = words.get(index..).unwrap_or_default();
                return self.start(words, None, input, &mut context.clone());
            }
        }
    }

    /// Whether the program of `word` reads a file as data.
    fn only_reads(&self, word: &Word, context: &Context) -> bool {
        [&READERS[..], &LINTERS, &TEXT_PROGRAMS]
            .iter()
            .any(|names| self.is_program(word, names, context))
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

    /// Reads the script `path`, when it is a shell script.
    fn script(
        &mut self,
        path: &Path,
        interpreter: Option<Interpreter>,
        context: &Context,
    ) -> Outcome {
        let is_shell = match interpreter {
            Some(interpreter) => Ok(interpreter == Interpreter::Shell),
            None => is_shell_script(path),
        };
        let file = self.relative(path);
        let reason = match is_shell {
            Ok(true) => return self.shell_file(path, context.current.as_deref()),
            Ok(false) => "it is not a shell script".to_owned(),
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
        let mut words = words;
        let (from_script, script, after) = loop {
            let from_script = words;
            let [word, rest @ ..] = words else { return };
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
                SHORT_WORKSPACE | WORKSPACE_ROOT if manager.is_one_of(&[PNPM]) => {
                    directory = Some(self.top.to_path_buf());
                }
                "workspaces" if manager.is_one_of(&[YARN]) => selects_packages = true,
                _ if SELECT_OPTIONS.contains(&option) => selects_packages = true,
                "run" | "run-script" => {}
                "exec" | "dlx" | "x" => {
                    let mut context = context.in_directory(directory);
                    return self.start(words, None, input, &mut context);
                }
                _ if word.is_option() => {}
                _ => break (from_script, word, rest),
            }
        };

        let command = format!("{} {}", manager.raw, script.raw);
        let Some(name) = script.literal() else {
            return self.refuse(
                &context.source.file,
                format!("`{command}` has no fixed script name"),
            );
        };
        if INSTALL_COMMANDS.contains(&name) {
            return;
        }
        let after = after.iter().take_while(|word| word.code != END_OF_OPTIONS);
        if selects_packages
            || after
                .clone()
                .any(|word| selects_after_script(manager, word))
        {
            return self.refuse(
                &context.source.file,
                format!("`{command}` runs a script of a different package"),
            );
        }
        if script.names_a_script() {
            // `bun checks.ts` runs the file.
            let words = std::slice::from_ref(script);
            let mut context = context.in_directory(directory);
            return self.start(words, Some(Interpreter::Other), input, &mut context);
        }
        let Some(directory) = directory else {
            return self.refuse(
                &context.source.file,
                format!("`{command}` runs in a directory that the audit does not know"),
            );
        };
        let manifest = match self.manifest(&directory) {
            Ok(manifest) => manifest,
            Err((file, error)) => return self.refuse(&file, error),
        };
        // The first word can be the value of an option. Then a later word
        // names the script.
        let later = after.filter(|word| !word.is_option());
        let found = manifest.as_ref().and_then(|manifest| {
            std::iter::once(name)
                .chain(later.filter_map(Word::literal))
                .find(|name| manifest.script(name).is_some())
                .map(|name| (manifest, name))
        });
        match found {
            Some((manifest, name)) => self.package_script(manifest, name),
            // The words are a program of a dependency, with its arguments.
            // They are fewer than the words of this call, thus the walk ends.
            None => {
                let mut context = context.in_directory(Some(directory));
                self.start(from_script, None, input, &mut context);
            }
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

    /// Reads the script `name` of `manifest`.
    fn package_script(&mut self, manifest: &Manifest, name: &str) {
        let path = manifest.directory.join(PACKAGE_JSON);
        let file = self.relative(&path);
        // A package manager runs `prename` before `name`, and `postname` after it.
        for name in [format!("pre{name}"), name.to_owned(), format!("post{name}")] {
            let Some(script) = manifest.script(&name) else {
                continue;
            };
            let source = Source {
                file: file.clone(),
                part: name,
            };
            let directory = &manifest.directory;
            self.source(
                source,
                directory,
                Some(directory.clone()),
                |reader, context| {
                    reader.text(script, context);
                },
            );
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

/// Whether `word`, which comes after the name of the script, can select a
/// different package. It can also be an argument of the script, and the audit
/// does not know which.
fn selects_after_script(manager: &Word, word: &Word) -> bool {
    // `code` keeps the name of an option whose value is an expansion.
    let option = word
        .code
        .split_once('=')
        .map_or(word.code.as_str(), |(option, _)| option);
    if NPM_OPTIONS_AFTER_SCRIPT.contains(&option) {
        return manager.is_one_of(&[NPM]);
    }
    [
        &DIRECTORY_OPTIONS[..],
        &SELECT_OPTIONS_WITH_VALUE,
        &SELECT_OPTIONS,
    ]
    .iter()
    .any(|options| options.contains(&option))
}

/// The raw word with no quotes, no `--` and no `2>/dev/null`, and with one
/// space between its parts. None of these changes the value of an expansion.
fn normalized(raw: &str) -> String {
    raw.replace('"', "")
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

/// The command of cargo with a slow subcommand in the words of one command. The
/// word `cargo` can be in each position, because an unknown program can run it.
///
/// `Err` holds a `cargo` command whose subcommand is not known: no literal
/// subcommand follows, and one of its words holds an expansion.
fn slow_command(words: &[Word]) -> Result<Option<String>, String> {
    let mut words = words;
    while let [word, rest @ ..] = words {
        let command = words;
        words = rest;
        if !word.is_one_of(&[CARGO]) {
            continue;
        }
        let mut arguments = rest.iter();
        let mut literals = Vec::new();
        while let Some(argument) = arguments.next() {
            // The value of the expansion can be an option, thus read on.
            if argument.has_expansion {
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
                return Ok(Some(format!("cargo {}", subcommand.text)));
            }
            None if rest.iter().any(|argument| argument.has_expansion) => {
                return Err(spelled(command));
            }
            _ => {}
        }
    }
    Ok(None)
}

/// Whether the file at `path` is a shell script, from its extension and its
/// first line. The shell runs a file that has neither.
fn is_shell_script(path: &Path) -> io::Result<bool> {
    let extension = extension(path);
    if extension.is_some_and(|extension| SHELL_EXTENSIONS.contains(&extension)) {
        return Ok(true);
    }
    let text = fs::read_to_string(path)?;
    let first_line = text.lines().next().unwrap_or_default();
    Ok(match first_line.strip_prefix("#!") {
        Some(program) => program
            .split_whitespace()
            .filter_map(|word| word.rsplit('/').next())
            .any(|name| SHELLS.contains(&name)),
        None => extension.is_none(),
    })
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
