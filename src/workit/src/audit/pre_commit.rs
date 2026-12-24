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
//! - A command whose name comes from a variable, for example `$RUNNER test`.
//!
//! # Tokens, not the syntax tree
//!
//! The audit splits the tokens of the shell tokenizer into simple commands. It
//! does not ask if a branch runs or if a function is called, thus one rule
//! reads each part of a script. The walk of `wdid` answers a different
//! question. It counts a word only when it is sure, and it drops
//! `"$(dirname "$0")/checks.sh"`, which this module must follow.
//!
//! The body of a here-document is text. The audit reads only its command
//! substitutions, and only when the tag holds no quote and no backslash.
//!
//! A `cargo` command can hold expansions. The first literal word that is not an
//! option is its subcommand. With no such word, the subcommand is not known.
//!
//! # What the audit does not see
//!
//! - A slow command that a program starts from its own config, for example
//!   `make`, `just` or `lint-staged`.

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

/// The subcommands of cargo that link binaries, with their short names.
/// `nextest` runs the same tests as `test`.
const SLOW_SUBCOMMANDS: [&str; 5] = ["test", "t", "build", "b", "nextest"];

/// The options of cargo before its subcommand that take the next word.
const CARGO_OPTIONS_WITH_VALUE: [&str; 4] = ["--color", "--config", "-C", "-Z"];

/// The programs whose arguments are text and not a command.
const TEXT_PROGRAMS: [&str; 3] = ["echo", "printf", "grep"];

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

/// The programs that run the command in their arguments.
const WRAPPERS: [&str; 14] = [
    "env", "exec", "command", "builtin", "time", "timeout", "gtimeout", "nice", "nohup", "sudo",
    "xargs", "npx", "pnpx", "bunx",
];

const SHELLS: [&str; 7] = ["sh", "bash", "dash", "zsh", "ksh", ".", "source"];
const OTHER_INTERPRETERS: [&str; 9] = [
    "node", "tsx", "ts-node", "deno", "python", "python3", "uv", "ruby", "perl",
];
const PACKAGE_MANAGERS: [&str; 4] = ["pnpm", "npm", "yarn", "bun"];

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
    reader.shell_file(&hook, top);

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
    /// The current directory of the next command.
    current: PathBuf,
}

/// The state of the walk from the hook to each script that it starts.
struct Reader<'a> {
    top: &'a Path,
    /// Each file that the walk read, with the name of the script for a
    /// `package.json`.
    seen: BTreeSet<(PathBuf, String)>,
    /// Each shell function. A function can run the command in its arguments.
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
    fn shell_file(&mut self, path: &Path, current: &Path) {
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
                        current: current.to_path_buf(),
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
        for window in tokens.windows(3) {
            if let [Token::Word(name, _), Token::Operator(open, _), Token::Operator(close, _)] =
                window
            {
                if open == "(" && close == ")" {
                    self.functions.insert(name.clone());
                }
            }
        }

        let mut words = Vec::new();
        let mut is_redirect = false;
        // Where the last word ends, when it is a number.
        let mut number_end = None;
        let mut tokens = tokens.iter();
        while let Some(token) = tokens.next() {
            match token {
                Token::Operator(operator, _) if HERE_DOCUMENTS.contains(&operator.as_str()) => {
                    self.here_document(&mut tokens, context);
                }
                Token::Operator(operator, _) if SEPARATORS.contains(&operator.as_str()) => {
                    self.command(&words, context);
                    words.clear();
                    is_redirect = false;
                }
                Token::Operator(_, span) => {
                    // The number of `2>` is a part of the redirect.
                    if number_end.take() == Some(span.start.index) {
                        words.pop();
                    }
                    is_redirect = true;
                }
                Token::Word(raw, span) => {
                    let word = self.word(raw, context);
                    if !std::mem::take(&mut is_redirect) {
                        let is_number = raw.bytes().all(|byte| byte.is_ascii_digit());
                        number_end = is_number.then_some(span.end.index);
                        words.push(word);
                    }
                }
            }
        }
        self.command(&words, context);
    }

    /// Reads the command substitutions of a here-document. `tokens` starts at
    /// its tag. The rest of the body is text, and no word of it is a command.
    fn here_document<'t>(
        &mut self,
        tokens: &mut impl Iterator<Item = &'t Token>,
        context: &Context,
    ) {
        let (Some(Token::Word(tag, _)), Some(Token::Word(body, _)), Some(_end_tag)) =
            (tokens.next(), tokens.next(), tokens.next())
        else {
            return self.refuse(&context.file, "shell syntax: a here-document with no body");
        };
        if tag.contains(TAG_QUOTES) {
            return;
        }
        match word::parse_heredoc(body, &ParserOptions::default()) {
            Ok(pieces) => {
                // Only the substitutions count, thus nothing reads this word.
                let mut unused = Word {
                    raw: String::new(),
                    text: String::new(),
                    has_expansion: false,
                };
                self.pieces(&pieces, &mut unused, context);
            }
            Err(error) => self.refuse(&context.file, format!("shell syntax: {error}")),
        }
    }

    /// Reads one word, and each command substitution in it.
    fn word(&mut self, raw: &str, context: &Context) -> Word {
        let mut word = Word {
            raw: raw.to_owned(),
            text: String::new(),
            has_expansion: false,
        };
        match word::parse(raw, &ParserOptions::default()) {
            Ok(pieces) => self.pieces(&pieces, &mut word, context),
            Err(error) => {
                word.has_expansion = true;
                self.refuse(&context.file, format!("shell syntax: {error}"));
            }
        }
        word
    }

    /// Adds the pieces of a word to `word`.
    fn pieces(&mut self, pieces: &[WordPieceWithSource], word: &mut Word, context: &Context) {
        for WordPieceWithSource { piece, .. } in pieces {
            match piece {
                WordPiece::Text(text)
                | WordPiece::SingleQuotedText(text)
                | WordPiece::AnsiCQuotedText(text) => word.text.push_str(text),
                WordPiece::EscapeSequence(escape) => {
                    word.text
                        .push_str(escape.strip_prefix('\\').unwrap_or(escape));
                }
                WordPiece::DoubleQuotedSequence(inner)
                | WordPiece::GettextDoubleQuotedSequence(inner) => {
                    self.pieces(inner, word, context);
                }
                WordPiece::TildeExpansion(TildeExpr::Home) => word.text.push('~'),
                WordPiece::CommandSubstitution(text)
                | WordPiece::BackquotedCommandSubstitution(text) => {
                    self.text(text, &mut context.clone());
                    word.text.clear();
                    word.has_expansion = true;
                }
                WordPiece::TildeExpansion(_)
                | WordPiece::ParameterExpansion(_)
                | WordPiece::ArithmeticExpression(_) => {
                    word.text.clear();
                    word.has_expansion = true;
                }
            }
        }
    }

    /// Reads one simple command.
    fn command(&mut self, words: &[Word], context: &mut Context) {
        let start = words
            .iter()
            .position(|word| !RESERVED_WORDS.contains(&word.raw.as_str()))
            .unwrap_or(words.len());
        let words = words.get(start..).unwrap_or_default();
        let Some(first) = words.first() else { return };

        if first.is_one_of(&["cd"]) {
            if let Some(directory) = words.get(1).and_then(|to| self.directory(to, context)) {
                context.current = directory;
            }
            return;
        }
        if !first.is_one_of(&TEXT_PROGRAMS) {
            match slow_command(words) {
                Ok(Some(command)) => self
                    .slow
                    .entry(context.file.clone())
                    .or_default()
                    .push(command),
                Ok(None) => {}
                Err(command) => self.refuse(
                    &context.file,
                    format!("the subcommand of `{command}` comes from a variable"),
                ),
            }
            self.start(words, None, context);
        }
    }

    /// Finds the script that a command starts, and reads it. `interpreter` is
    /// the program that reads the script, when a word before `words` names it.
    fn start(&mut self, words: &[Word], interpreter: Option<Interpreter>, context: &Context) {
        let mut interpreter = interpreter;
        // The word after an option can be the value of the option.
        let mut is_after_option = false;
        for (index, word) in words.iter().enumerate() {
            let rest = words.get(index + 1..).unwrap_or_default();
            if word.is_assignment() || (index > 0 && word.is_number()) {
                is_after_option = false;
                continue;
            }
            if word.is_option() {
                // `sh -c 'text'`, and also `sh -euc 'text'`.
                if interpreter == Some(Interpreter::Shell)
                    && !word.text.starts_with("--")
                    && word.text.ends_with('c')
                {
                    if let Some(text) = rest.first().and_then(Word::literal) {
                        self.text(text, &mut context.clone());
                    }
                    return;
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
            if is_function || is_unknown || word.is_one_of(&WRAPPERS) {
                is_after_option = false;
                continue;
            }
            if word.is_one_of(&SHELLS) {
                interpreter = Some(Interpreter::Shell);
                continue;
            }
            if word.is_one_of(&OTHER_INTERPRETERS) {
                interpreter = Some(Interpreter::Other);
                continue;
            }
            if word.is_one_of(&PACKAGE_MANAGERS) {
                return self.package_manager(word, rest, context);
            }

            if word.text.contains('/') || interpreter.is_some() {
                match self.place(word, context) {
                    Place::File(path) => return self.script(&path, interpreter, context),
                    Place::Outside => return,
                    Place::Missing if word.names_a_script() => {
                        return self.refuse(&context.file, format!("no file {}", word.raw));
                    }
                    Place::Missing => {}
                }
            }
            if !std::mem::take(&mut is_after_option) {
                return;
            }
        }
    }

    /// Reads the script `path`, when it is a shell script.
    fn script(&mut self, path: &Path, interpreter: Option<Interpreter>, context: &Context) {
        let is_shell = match interpreter {
            Some(interpreter) => Ok(interpreter == Interpreter::Shell),
            None => is_shell_script(path),
        };
        let file = self.relative(path);
        match is_shell {
            Ok(true) => self.shell_file(path, &context.current),
            Ok(false) => self.refuse(&file, "it is not a shell script"),
            Err(error) => self.refuse(&file, error.to_string()),
        }
    }

    /// Reads the script of a `package.json` that a package manager runs.
    /// `words` are the words after the name of the manager.
    fn package_manager(&mut self, manager: &Word, words: &[Word], context: &Context) {
        let mut directory = context.current.clone();
        let mut selects_packages = false;
        let mut words = words;
        let script = loop {
            let [word, rest @ ..] = words else { return };
            words = rest;
            let (option, value) = match word.text.split_once('=') {
                Some((option, value)) if word.is_option() => (option, Some(value)),
                _ => (word.text.as_str(), None),
            };
            match option {
                "--dir" | "-C" | "--prefix" | "--cwd" => {
                    let value = value.map(|value| Word {
                        raw: value.to_owned(),
                        text: value.to_owned(),
                        has_expansion: false,
                    });
                    let named = value.as_ref().or_else(|| {
                        let named = words.first();
                        words = words.get(1..).unwrap_or_default();
                        named
                    });
                    if let Some(named) = named.and_then(|named| self.directory(named, context)) {
                        directory = named;
                    }
                }
                "--filter" | "-F" | "--workspace" => {
                    selects_packages = true;
                    if value.is_none() {
                        words = words.get(1..).unwrap_or_default();
                    }
                }
                "-r" | "--recursive" | "--workspaces" => selects_packages = true,
                "run" | "run-script" => {}
                "exec" | "dlx" | "x" => return self.start(words, None, context),
                _ if word.is_option() => {}
                _ => break word,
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
        if selects_packages {
            return self.refuse(
                &context.file,
                format!("`{command}` runs a script of a different package"),
            );
        }
        if script.names_a_script() {
            // `bun checks.ts` runs the file.
            let words = std::slice::from_ref(script);
            return self.start(words, Some(Interpreter::Other), context);
        }
        self.package_script(&directory, name);
    }

    /// Reads the script `name` of the nearest `package.json` at or above
    /// `directory`. A name that is not a script is a program of a dependency.
    fn package_script(&mut self, directory: &Path, name: &str) {
        let Some(directory) = directory
            .ancestors()
            .take_while(|directory| directory.starts_with(self.top))
            .find(|directory| directory.join(PACKAGE_JSON).is_file())
        else {
            return;
        };
        let path = directory.join(PACKAGE_JSON);
        let file = self.relative(&path);
        let package = fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| {
                serde_json::from_str::<Value>(&text).map_err(|error| error.to_string())
            });
        let package = match package {
            Ok(package) => package,
            Err(error) => return self.refuse(&file, error),
        };
        // A package manager runs `prename` before `name`, and `postname` after it.
        for name in [format!("pre{name}"), name.to_owned(), format!("post{name}")] {
            let script = package
                .get("scripts")
                .and_then(|scripts| scripts.get(&name))
                .and_then(Value::as_str);
            let Some(script) = script else { continue };
            if self.seen.insert((path.clone(), name)) {
                self.text(
                    script,
                    &mut Context {
                        file: file.clone(),
                        directory: directory.to_path_buf(),
                        current: directory.to_path_buf(),
                    },
                );
            }
        }
    }

    /// The directory that `word` names. A word that is only an expansion is
    /// almost always the top directory, for example `$(git rev-parse
    /// --show-toplevel)`. `None` when no such directory exists.
    fn directory(&self, word: &Word, context: &Context) -> Option<PathBuf> {
        if word.has_expansion && word.text.is_empty() {
            return Some(self.top.to_path_buf());
        }
        self.candidates(word, context)
            .into_iter()
            .find(|path| path.is_dir())
    }

    /// Where the word `word` points.
    fn place(&self, word: &Word, context: &Context) -> Place {
        // `husky` writes this file at its installation. It starts the hook.
        const HUSKY_HELPER: &str = "/_/husky.sh";
        if word.starts_at_home() || word.text.ends_with(HUSKY_HELPER) {
            return Place::Outside;
        }
        let found = self
            .candidates(word, context)
            .into_iter()
            .find(|path| path.is_file());
        match found {
            Some(path) => match path.strip_prefix(self.top) {
                Ok(below) if below.iter().all(|part| part != "node_modules") => Place::File(path),
                _ => Place::Outside,
            },
            None if word.literal().is_some_and(|text| text.starts_with('/')) => Place::Outside,
            None => Place::Missing,
        }
    }

    /// Each path that `word` can mean and that exists, the most probable one
    /// first. The value of an expansion is not known, thus the text after it
    /// starts at the directory of the script, at the current directory, or at
    /// the top directory.
    fn candidates(&self, word: &Word, context: &Context) -> Vec<PathBuf> {
        let bases: &[&Path] = if word.has_expansion {
            &[&context.directory, &context.current, self.top]
        } else {
            &[&context.current, self.top]
        };
        let text = if word.has_expansion {
            word.text.trim_start_matches('/')
        } else {
            word.text.as_str()
        };
        bases
            .iter()
            .filter_map(|base| base.join(text).canonicalize().ok())
            .collect()
    }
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
        if !word.is_one_of(&["cargo"]) {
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

#[cfg(test)]
mod tests;
