//! The findings about `.husky/pre-commit`.
//!
//! A pre-commit hook runs fast checks only. The audit reads the hook, and each
//! shell script and each script of a `package.json` that it starts, and it
//! reports a `cargo test` and a `cargo build`.
//!
//! # Fail closed
//!
//! These get the finding `pre-commit-not-read`, and they are never "clean":
//!
//! - A script in a different language.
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
//! script of the repository. A program of `READERS` or of `TEXT_PROGRAMS`
//! reads such a word as data, and it stops the search.
//!
//! # The script of a package manager
//!
//! It is the first word that the nearest `package.json` has as a script. With no
//! such word, the words are a program of a dependency with its arguments.
//!
//! # Tokens, not the syntax tree
//!
//! The audit splits the tokens of the shell tokenizer into simple commands. It
//! does not ask if a branch runs or if a function is called, thus one rule
//! reads each part of a script. The walk of `wdid` answers a different
//! question. It counts a word only when it is sure, and it drops
//! `"$(dirname "$0")/checks.sh"`, which this module must follow.
//!
//! For each other program, the body of a here-document is text. The audit
//! reads only its command substitutions, and only when the tag holds no quote
//! and no backslash.
//!
//! A `cargo` command can hold expansions. The first literal word that is not an
//! option is its subcommand. With no such word, the subcommand is not known.
//!
//! # What the audit does not see
//!
//! - A slow command that a program starts from its own config, for example
//!   `make`, `just` or `lint-staged`.
//! - A script behind an unknown program that is not there. The audit sees such
//!   a script only when it is there, because the word can be an output file.
//! - A command behind an unknown program whose name comes from a variable, for
//!   example `setsid $RUNNER test`.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use brush_parser::word::{self, TildeExpr, WordPiece, WordPieceWithSource};
use brush_parser::{tokenize_str, ParserOptions, Token};
use serde_json::Value;

use super::{Finding, Rule};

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

/// The subcommands of cargo that link binaries, with their short names.
/// `nextest` runs the same tests as `test`.
const SLOW_SUBCOMMANDS: [&str; 5] = ["test", "t", "build", "b", "nextest"];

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

/// The text that stands in `Word::code` for a command substitution. It is an
/// expansion with an unknown value.
const SUBSTITUTION_CODE: &str = "$_";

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

/// The word that starts a `case` command.
const CASE: &str = "case";

/// The operator of a here-string.
const HERE_STRING: &str = "<<<";

/// The operator that reads the standard input from a file.
const INPUT_REDIRECT: &str = "<";

/// The operators that give the next command the output of this one.
const PIPES: [&str; 2] = ["|", "|&"];

/// The separators that can follow a pipe before its command starts.
const PIPE_CONTINUATIONS: [&str; 2] = ["\n", "("];

/// The operators that end a branch of `case`. A pattern comes after them.
const CASE_BRANCH_ENDS: [&str; 3] = [";;", ";&", ";;&"];

/// The words that can come before a command in the grammar of the shell.
const RESERVED_WORDS: [&str; 13] = [
    "if", "then", "elif", "else", "fi", "do", "done", "while", "until", "esac", "!", "{", "}",
];

/// The operators that end a simple command. Each other operator is a redirect,
/// and the word after it is a file.
const SEPARATORS: [&str; 12] = [
    "\n", ";", "&", "&&", "|", "||", "|&", "(", ")", ";;", ";&", ";;&",
];

/// The operators that start a here-document. The tokenizer gives the tag, the
/// body, and the end tag as the next three words.
const HERE_DOCUMENTS: [&str; 2] = ["<<", "<<-"];

/// A tag with one of these characters stops each expansion in the body.
const TAG_QUOTES: [char; 3] = ['\'', '"', '\\'];

/// The arguments of a function. The reader reads them where the hook calls the
/// function.
const ALL_ARGUMENTS: &str = "\"$@\"";

/// The other spellings of all the arguments of a function.
const OTHER_ARGUMENT_WORDS: [&str; 3] = ["$@", "\"$*\"", "$*"];

/// The start of a part of the arguments, for example `"${@:2}"`.
const ARGUMENT_SLICE: &str = "\"${@";

/// The word that can start the definition of a function.
const FUNCTION: &str = "function";

/// The programs that run the command in their arguments.
const WRAPPERS: [&str; 16] = [
    "env", "exec", "command", "builtin", "time", "timeout", "gtimeout", "nice", "nohup", "sudo",
    "xargs", "npx", "pnpx", "bunx", "uv", "deno",
];

/// The programs that read a file as data, and do not run it. A program that is
/// missing here gives a wrong finding, and never a wrong "clean".
const READERS: [&str; 35] = [
    "[",
    "[[",
    "test",
    "case",
    "for",
    "select",
    "which",
    "type",
    "hash",
    "git",
    "shellcheck",
    "shfmt",
    "eslint",
    "prettier",
    "biome",
    "cat",
    "head",
    "tail",
    "sed",
    "awk",
    "wc",
    "diff",
    "cmp",
    "ls",
    "rm",
    "cp",
    "mv",
    "ln",
    "chmod",
    "touch",
    "mkdir",
    "basename",
    "dirname",
    "realpath",
    "readlink",
];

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
        seen: BTreeSet::new(),
        functions: BTreeSet::new(),
        slow: BTreeMap::new(),
        not_read: BTreeMap::new(),
    };
    reader.shell_file(&hook, Some(top));

    let finding = |package: String, rule: Rule, count: usize, details: BTreeSet<String>| Finding {
        manifest: None,
        package,
        rule,
        count,
        detail: details.into_iter().collect::<Vec<_>>().join(", "),
    };
    let slow = reader.slow.into_iter().map(|(file, commands)| {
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

    /// Whether the word is `NAME=value`.
    fn is_assignment(&self) -> bool {
        self.raw.split_once('=').is_some_and(|(name, _)| {
            !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        })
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

/// Where the audit is: the text of a file, or of one script of a
/// `package.json`.
#[derive(Clone)]
struct Context {
    /// The path of the file, relative to the repository. A finding names it.
    file: String,
    /// The directory of the file.
    directory: PathBuf,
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
    /// Each file that the walk read, with the name of the script for a
    /// `package.json`.
    seen: BTreeSet<(PathBuf, String)>,
    /// Each shell function that runs its arguments.
    functions: BTreeSet<String>,
    /// The slow commands of each file.
    slow: BTreeMap<String, Vec<String>>,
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
    fn shell_file(&mut self, path: &Path, current: Option<&Path>) {
        if !self.seen.insert((path.to_path_buf(), String::new())) {
            return;
        }
        let file = self.relative(path);
        match fs::read_to_string(path) {
            Ok(text) => {
                let directory = path.parent().unwrap_or(self.top).to_path_buf();
                self.text(
                    &text,
                    &mut Context {
                        file,
                        directory,
                        current: current.map(Path::to_path_buf),
                    },
                );
            }
            Err(error) => self.refuse(&file, error.to_string()),
        }
    }

    /// Reads each command of the shell text `text`.
    fn text(&mut self, text: &str, context: &mut Context) {
        let tokens = match tokenize_str(text) {
            Ok(tokens) => tokens,
            Err(error) => return self.refuse(&context.file, format!("shell syntax: {error}")),
        };
        // A script can call a function above its definition.
        self.functions.extend(wrapper_functions(&tokens));

        let mut words: Vec<Word> = Vec::new();
        let mut input = Input::Inherited;
        let mut is_piped = false;
        // In a `case` pattern, `|` is not a pipe.
        let mut is_pattern = false;
        let mut is_redirect = false;
        let mut is_here_string = false;
        // Where the last word ends, when it is a number.
        let mut number_end = None;
        // The current directory outside each open `(`.
        let mut outer_directories = Vec::new();
        let mut tokens = tokens.iter();
        while let Some(token) = tokens.next() {
            match token {
                Token::Operator(operator, _) if HERE_DOCUMENTS.contains(&operator.as_str()) => {
                    if let Some(body) = self.here_document(&mut tokens, context) {
                        input = Input::Text(body);
                    }
                }
                Token::Operator(operator, _) if SEPARATORS.contains(&operator.as_str()) => {
                    let operator = operator.as_str();
                    // The words of a `case` pattern are not a command.
                    if !is_pattern {
                        self.command(&words, &input, context);
                    }
                    // A pattern can have parentheses, and they are no subshell.
                    match operator {
                        "(" if !is_pattern => outer_directories.push(context.current.clone()),
                        ")" if !is_pattern => {
                            if let Some(directory) = outer_directories.pop() {
                                context.current = directory;
                            }
                        }
                        _ => {}
                    }
                    let continues_pipe =
                        is_piped && words.is_empty() && PIPE_CONTINUATIONS.contains(&operator);
                    if !continues_pipe {
                        is_piped = !is_pattern && PIPES.contains(&operator);
                        input = if is_piped {
                            Input::Unknown
                        } else {
                            Input::Inherited
                        };
                    }
                    is_pattern =
                        CASE_BRANCH_ENDS.contains(&operator) || (is_pattern && operator != ")");
                    words.clear();
                    is_redirect = false;
                    is_here_string = false;
                }
                Token::Operator(operator, span) => {
                    // The number of `2>` is a part of the redirect.
                    if number_end.take() == Some(span.start.index) {
                        words.pop();
                    }
                    is_redirect = true;
                    is_here_string = operator == HERE_STRING;
                    if operator == INPUT_REDIRECT {
                        input = Input::Unknown;
                    }
                }
                Token::Word(raw, span) => {
                    let word = self.word(raw, context);
                    if std::mem::take(&mut is_redirect) {
                        if std::mem::take(&mut is_here_string) {
                            input = Input::Text(word.code);
                        }
                    } else {
                        let is_number = raw.bytes().all(|byte| byte.is_ascii_digit());
                        number_end = is_number.then_some(span.end.index);
                        match raw.as_str() {
                            // `case` as an argument of a program starts no pattern.
                            "in" => {
                                is_pattern |= command_words(&words)
                                    .first()
                                    .is_some_and(|word| word.raw == CASE);
                            }
                            "esac" => is_pattern = false,
                            _ => {}
                        }
                        words.push(word);
                    }
                }
            }
        }
        self.command(&words, &input, context);
    }

    /// Reads the command substitutions of a here-document, and gives the text
    /// that its command reads. `tokens` starts at its tag. `None` when the
    /// body does not parse.
    fn here_document<'t>(
        &mut self,
        tokens: &mut impl Iterator<Item = &'t Token>,
        context: &Context,
    ) -> Option<String> {
        let (Some(Token::Word(tag, _)), Some(Token::Word(body, _)), Some(_end_tag)) =
            (tokens.next(), tokens.next(), tokens.next())
        else {
            self.refuse(&context.file, "shell syntax: a here-document with no body");
            return None;
        };
        if tag.contains(TAG_QUOTES) {
            return Some(body.clone());
        }
        match word::parse_heredoc(body, &ParserOptions::default()) {
            Ok(pieces) => {
                let mut word = Word {
                    raw: body.clone(),
                    text: String::new(),
                    has_expansion: false,
                    code: String::new(),
                };
                self.pieces(&pieces, body, &mut word, context);
                Some(word.code)
            }
            Err(error) => {
                self.refuse(&context.file, format!("shell syntax: {error}"));
                None
            }
        }
    }

    /// Reads one word, and each command substitution in it.
    fn word(&mut self, raw: &str, context: &Context) -> Word {
        let mut word = Word {
            raw: raw.to_owned(),
            text: String::new(),
            has_expansion: false,
            code: String::new(),
        };
        match word::parse(raw, &ParserOptions::default()) {
            Ok(pieces) => self.pieces(&pieces, raw, &mut word, context),
            Err(error) => {
                word.has_expansion = true;
                self.refuse(&context.file, format!("shell syntax: {error}"));
            }
        }
        word
    }

    /// Adds the pieces of a word to `word`. `raw` is the source that the
    /// offsets of the pieces point into.
    fn pieces(
        &mut self,
        pieces: &[WordPieceWithSource],
        raw: &str,
        word: &mut Word,
        context: &Context,
    ) {
        for WordPieceWithSource {
            piece,
            start_index,
            end_index,
        } in pieces
        {
            match piece {
                WordPiece::Text(text)
                | WordPiece::SingleQuotedText(text)
                | WordPiece::AnsiCQuotedText(text) => {
                    word.text.push_str(text);
                    word.code.push_str(text);
                }
                WordPiece::EscapeSequence(escape) => {
                    let text = escape.strip_prefix('\\').unwrap_or(escape);
                    word.text.push_str(text);
                    word.code.push_str(text);
                }
                WordPiece::DoubleQuotedSequence(inner)
                | WordPiece::GettextDoubleQuotedSequence(inner) => {
                    self.pieces(inner, raw, word, context);
                }
                WordPiece::TildeExpansion(TildeExpr::Home) => {
                    word.text.push('~');
                    word.code.push('~');
                }
                WordPiece::CommandSubstitution(text)
                | WordPiece::BackquotedCommandSubstitution(text) => {
                    self.text(text, &mut context.clone());
                    word.text.clear();
                    word.has_expansion = true;
                    word.code.push_str(SUBSTITUTION_CODE);
                }
                WordPiece::TildeExpansion(_)
                | WordPiece::ParameterExpansion(_)
                | WordPiece::ArithmeticExpression(_) => {
                    word.text.clear();
                    word.has_expansion = true;
                    match raw.get(*start_index..*end_index) {
                        Some(source) => word.code.push_str(source),
                        None => self.refuse(&context.file, "shell syntax: a lost expansion"),
                    }
                }
            }
        }
    }

    /// Reads one simple command.
    fn command(&mut self, words: &[Word], input: &Input, context: &mut Context) {
        let words = command_words(words);
        let Some((first, arguments)) = words.split_first() else {
            return;
        };

        if first.is_one_of(&CHANGE_DIRECTORY) {
            // `cd -` and `cd` with no target go to a directory of a variable.
            context.current = arguments
                .iter()
                .find(|word| !word.is_option())
                .and_then(|target| self.directory(target, context));
            return;
        }
        if first.is_one_of(&[POP_DIRECTORY]) {
            context.current = None;
            return;
        }
        if !first.is_one_of(&TEXT_PROGRAMS) {
            let slow_count = |reader: &Self| reader.slow.get(&context.file).map_or(0, Vec::len);
            let count_before = slow_count(self);
            self.start(words, None, input, context);
            // `eval cargo test` is one command: the read of its text counted it.
            let is_counted = slow_count(self) > count_before;
            match slow_command(words) {
                Ok(Some(command)) if !is_counted => self
                    .slow
                    .entry(context.file.clone())
                    .or_default()
                    .push(command),
                Ok(_) => {}
                Err(command) => self.refuse(
                    &context.file,
                    format!("the subcommand of `{command}` comes from a variable"),
                ),
            }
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
        context: &Context,
    ) {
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
            if word.is_assignment() || (index > 0 && word.is_number()) {
                is_after_option = false;
                continue;
            }
            if is_after_runner && RUNNER_CODE.contains(&word.text.as_str()) {
                let reason = format!("the code after `{}` is not shell", word.raw);
                return self.refuse(&context.file, reason);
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
                    return self.refuse(&context.file, reason);
                }
                is_after_option = true;
                continue;
            }
            let is_function = word
                .literal()
                .is_some_and(|name| self.functions.contains(name));
            // A program with an unknown name can run the words after it.
            let is_unknown = word.program().is_none();
            let is_command = interpreter.is_none() && !is_after_option;
            if is_unknown && is_command && word.raw != ALL_ARGUMENTS {
                let command: Vec<_> = words.iter().map(|word| word.raw.as_str()).collect();
                let command = command.join(" ");
                self.refuse(
                    &context.file,
                    format!("the name of the program in `{command}` comes from a variable"),
                );
            }
            if interpreter.is_some() && is_unknown {
                if !std::mem::take(&mut is_after_option) {
                    let reason =
                        format!("the script of `{name} {}` comes from a variable", word.raw);
                    return self.refuse(&context.file, reason);
                }
                missing.get_or_insert(word);
                continue;
            }
            let is_lookup = rest
                .first()
                .is_some_and(|option| LOOKUP_OPTIONS.contains(&option.text.as_str()));
            if interpreter.is_none() && word.literal() == Some(COMMAND) && is_lookup {
                return;
            }
            // A path to cargo is the program, and `slow_command` reads it.
            if interpreter.is_none() && word.text.contains('/') && word.is_one_of(&[CARGO]) {
                return;
            }
            // A path with the same last part is a script, not the builtin.
            if interpreter.is_none() && word.literal() == Some(EVAL) {
                let code: Vec<_> = rest.iter().map(|word| word.code.as_str()).collect();
                return self.text(&code.join(" "), &mut context.clone());
            }
            if interpreter.is_none() && word.literal() == Some(TRAP) {
                if let Some(handler) = rest.iter().find(|word| !word.is_option()) {
                    self.text(&handler.code, &mut context.clone());
                }
                return;
            }
            is_after_runner |= word.is_one_of(&SUBCOMMAND_RUNNERS);
            let is_run = is_after_runner && word.literal() == Some(RUN_SUBCOMMAND);
            if is_function || is_unknown || is_run || word.is_one_of(&WRAPPERS) {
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

            if word.text.contains('/') || interpreter.is_some() || word.names_a_script() {
                match self.place(word, context) {
                    Place::File(path) => return self.script(&path, interpreter, context),
                    Place::Outside if interpreter.is_none() => {
                        return self.behind(rest, input, context);
                    }
                    Place::Outside => return,
                    Place::Missing if !is_after_option || word.names_a_script() => {
                        return self.refuse(&context.file, no_file(word));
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
            return self.refuse(&context.file, no_file(word));
        }
        match (interpreter, input) {
            // The shell with a text returned before this point.
            (None, _) | (_, Input::Inherited) | (Some(Interpreter::Shell), Input::Text(_)) => {}
            (Some(Interpreter::Shell), Input::Unknown) => {
                let reason = format!("`{name}` reads its commands from a pipe or a file");
                self.refuse(&context.file, reason);
            }
            (Some(Interpreter::Other), _) => {
                let reason = format!("`{name}` reads code that is not shell");
                self.refuse(&context.file, reason);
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
            let is_launcher = word.is_one_of(&WRAPPERS)
                || (word.is_one_of(&SHELLS) && !word.is_one_of(&SOURCE_BUILTINS))
                || word.is_one_of(&OTHER_INTERPRETERS)
                || word.is_one_of(&PACKAGE_MANAGERS);
            if is_launcher || self.is_program_file(word, context) {
                let words = words.get(index..).unwrap_or_default();
                return self.start(words, None, input, context);
            }
        }
    }

    /// Whether the program of `word` reads a file as data. A script of the
    /// repository can have the same name, thus a path must point outside.
    fn only_reads(&self, word: &Word, context: &Context) -> bool {
        (word.is_one_of(&READERS) || word.is_one_of(&TEXT_PROGRAMS))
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
    fn script(&mut self, path: &Path, interpreter: Option<Interpreter>, context: &Context) {
        let is_shell = match interpreter {
            Some(interpreter) => Ok(interpreter == Interpreter::Shell),
            None => is_shell_script(path),
        };
        let file = self.relative(path);
        match is_shell {
            Ok(true) => self.shell_file(path, context.current.as_deref()),
            Ok(false) => self.refuse(&file, "it is not a shell script"),
            Err(error) => self.refuse(&file, error.to_string()),
        }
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
                    let value = value.map(|value| Word {
                        raw: value.to_owned(),
                        text: value.to_owned(),
                        has_expansion: false,
                        code: value.to_owned(),
                    });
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
                    let context = context.in_directory(directory);
                    return self.start(words, None, input, &context);
                }
                _ if word.is_option() => {}
                _ => break (from_script, word, rest),
            }
        };

        let command = format!("{} {}", manager.raw, script.raw);
        let Some(name) = script.literal() else {
            return self.refuse(
                &context.file,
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
                &context.file,
                format!("`{command}` runs a script of a different package"),
            );
        }
        if script.names_a_script() {
            // `bun checks.ts` runs the file.
            let words = std::slice::from_ref(script);
            let context = context.in_directory(directory);
            return self.start(words, Some(Interpreter::Other), input, &context);
        }
        let Some(directory) = directory else {
            return self.refuse(
                &context.file,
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
                let context = context.in_directory(Some(directory));
                self.start(from_script, None, input, &context);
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
            if self.seen.insert((path.clone(), name)) {
                self.text(
                    script,
                    &mut Context {
                        file: file.clone(),
                        directory: manifest.directory.clone(),
                        current: Some(manifest.directory.clone()),
                    },
                );
            }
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

/// The words of a command, from its first word that is not a reserved word.
/// `function name {` is not a part of the command that follows it.
fn command_words(words: &[Word]) -> &[Word] {
    let start = words
        .iter()
        .position(|word| !RESERVED_WORDS.contains(&word.raw.as_str()))
        .unwrap_or(words.len());
    let words = words.get(start..).unwrap_or_default();
    match words {
        [keyword, _name, body @ ..] if keyword.raw == FUNCTION => command_words(body),
        _ => words,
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

/// The names of the shell functions in `tokens` that run their arguments.
fn wrapper_functions(tokens: &[Token]) -> impl Iterator<Item = String> + '_ {
    (0..tokens.len()).filter_map(|start| {
        let (name, body) = match tokens.get(start..)? {
            [Token::Word(keyword, _), Token::Word(name, _), rest @ ..] if keyword == FUNCTION => {
                (name, after_parentheses(rest).unwrap_or(rest))
            }
            [Token::Word(name, _), rest @ ..] => (name, after_parentheses(rest)?),
            _ => return None,
        };
        runs_its_arguments(body).then(|| name.clone())
    })
}

/// The tokens after the `()` at the start of `tokens`.
fn after_parentheses(tokens: &[Token]) -> Option<&[Token]> {
    match tokens {
        [Token::Operator(open, _), Token::Operator(close, _), rest @ ..]
            if open == "(" && close == ")" =>
        {
            Some(rest)
        }
        _ => None,
    }
}

/// Whether a command of the function body at the start of `tokens` runs the
/// arguments of the function.
fn runs_its_arguments(tokens: &[Token]) -> bool {
    let mut tokens = tokens
        .iter()
        .skip_while(|token| matches!(token, Token::Operator(operator, _) if operator == "\n"))
        .peekable();
    let is_brace = match tokens.peek() {
        Some(Token::Word(word, _)) if word == "{" => true,
        Some(Token::Operator(operator, _)) if operator == "(" => false,
        _ => return false,
    };
    let mut depth = 0_usize;
    let mut command: Vec<&str> = Vec::new();
    for token in tokens {
        match token {
            Token::Word(raw, _) => {
                // `}` as an argument of a program closes no body.
                if is_brace && command.iter().all(|word| RESERVED_WORDS.contains(word)) {
                    match raw.as_str() {
                        "{" => depth += 1,
                        "}" => depth = depth.saturating_sub(1),
                        _ => {}
                    }
                }
                command.push(raw);
            }
            Token::Operator(operator, _) => {
                if SEPARATORS.contains(&operator.as_str()) {
                    if passes_arguments(&command) {
                        return true;
                    }
                    command.clear();
                }
                match operator.as_str() {
                    "(" if !is_brace => depth += 1,
                    ")" if !is_brace => depth = depth.saturating_sub(1),
                    _ => {}
                }
            }
        }
        if depth == 0 {
            break;
        }
    }
    passes_arguments(&command)
}

/// Whether the simple command of the raw words `command` gives the arguments of
/// its function to a program that can run them.
fn passes_arguments(command: &[&str]) -> bool {
    let mut words = command
        .iter()
        .skip_while(|word| RESERVED_WORDS.contains(word))
        .peekable();
    let is_text = words
        .peek()
        .is_some_and(|program| TEXT_PROGRAMS.contains(program));
    !is_text
        && words.any(|word| {
            *word == ALL_ARGUMENTS
                || OTHER_ARGUMENT_WORDS.contains(word)
                || word.starts_with(ARGUMENT_SLICE)
        })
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

/// The reason for a script that is not there.
fn no_file(word: &Word) -> String {
    format!("no file {}", word.raw)
}

/// The `cargo test` or the `cargo build` in the words of one command. The word
/// `cargo` can be in each position, because an unknown program can run it.
///
/// `Err` holds a `cargo` command whose subcommand is not known: no literal
/// subcommand follows, and one of its words holds an expansion.
fn slow_command(words: &[Word]) -> Result<Option<String>, String> {
    let mut words = words;
    while let [word, rest @ ..] = words {
        words = rest;
        if !word.is_one_of(&[CARGO]) {
            continue;
        }
        let mut arguments = rest.iter();
        let mut subcommand = None;
        while let Some(argument) = arguments.next() {
            // The value of the expansion can be an option, thus read on.
            if argument.has_expansion {
                continue;
            }
            if CARGO_OPTIONS_WITH_VALUE.contains(&argument.text.as_str()) {
                arguments.next();
            } else if !argument.is_option() && !argument.text.starts_with('+') {
                subcommand = Some(argument);
                break;
            }
        }
        match subcommand {
            Some(subcommand) if subcommand.is_one_of(&SLOW_SUBCOMMANDS) => {
                return Ok(Some(format!("cargo {}", subcommand.text)));
            }
            None if rest.iter().any(|argument| argument.has_expansion) => {
                let command = std::iter::once(word).chain(rest);
                let command: Vec<_> = command.map(|word| word.raw.as_str()).collect();
                return Err(command.join(" "));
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
