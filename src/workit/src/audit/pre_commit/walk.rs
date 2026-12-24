//! The walk of the syntax tree of a shell text.
//!
//! The walk gives each simple command to [`Reader::start`], with its input and
//! its current directory. It also reads each command substitution, wherever the
//! shell permits one. The rules about programs are in the parent module.
//!
//! Each `match` on a node names every variant, thus a new kind of node in the
//! parser fails the build. The parser refuses `select`, and the audit then
//! refuses the script.
//!
//! The walk of `wdid` answers a different question. It counts a word only when
//! it is sure, and it drops `"$(dirname "$0")/checks.sh"`, which the audit must
//! follow.

use std::iter;
use std::path::PathBuf;
use std::rc::Rc;

use brush_parser::word::{self, TildeExpr, WordPiece, WordPieceWithSource};
use brush_parser::{ast, parse_tokens, tokenize_str, ParserOptions, Token, WordParseError};

use super::{is_arguments, Context, Input, Outcome, Reader, Source, Word};

/// The text that stands in `Word::code` for a command substitution, and in
/// `Word::child_code` also for the arguments. It is an expansion with an unknown
/// value.
pub(super) const SUBSTITUTION_CODE: &str = "$_";

/// One definition of a shell function.
pub(super) struct Function {
    pub(super) source: Source,
    body: ast::FunctionBody,
    /// The directory of the file with the definition.
    pub(super) directory: PathBuf,
    /// The current directory at the definition.
    pub(super) current: Option<PathBuf>,
}

impl Reader<'_> {
    /// Reads each command of the shell text `text`.
    pub(super) fn text(&mut self, text: &str, context: &mut Context) {
        match parse(text) {
            Ok(program) => {
                for list in &program.complete_commands {
                    self.list(list, &Input::Inherited, context);
                }
            }
            Err(error) => self.refuse(&context.source.file, format!("shell syntax: {error}")),
        }
    }

    /// Reads each pipeline of `list`. One before `&` runs in a subshell.
    fn list(&mut self, list: &ast::CompoundList, input: &Input, context: &mut Context) {
        for ast::CompoundListItem(and_or, separator) in &list.0 {
            let mut subshell = context.clone();
            let context = match separator {
                ast::SeparatorOperator::Sequence => &mut *context,
                ast::SeparatorOperator::Async => &mut subshell,
            };
            self.pipeline(&and_or.first, input, context);
            let shifted = context.shifted;
            for next in &and_or.additional {
                let (ast::AndOr::And(pipeline) | ast::AndOr::Or(pipeline)) = next;
                self.pipeline(pipeline, input, context);
            }
            // Nobody knows if a `shift` after `&&` or `||` runs.
            if context.shifted != shifted {
                context.shifted = None;
            }
        }
    }

    /// Reads each command of `pipeline`. With more than one command, each of them
    /// runs in a subshell.
    fn pipeline(&mut self, pipeline: &ast::Pipeline, input: &Input, context: &mut Context) {
        if let [command] = pipeline.seq.as_slice() {
            return self.node(command, input, context);
        }
        let inputs = iter::once(input).chain(iter::repeat(&Input::Unknown));
        for (command, input) in pipeline.seq.iter().zip(inputs) {
            self.node(command, input, &mut context.clone());
        }
    }

    fn node(&mut self, command: &ast::Command, input: &Input, context: &mut Context) {
        match command {
            ast::Command::Simple(command) => self.simple(command, input, context),
            ast::Command::Compound(command, redirects) => {
                self.compound(command, redirects.as_ref(), input, context);
            }
            ast::Command::Function(function) => self.define(function, context),
            ast::Command::ExtendedTest(test, redirects) => {
                self.test(&test.expr, context);
                self.redirects(redirects.as_ref(), context);
            }
        }
    }

    /// Reads each operand of the `[[ ]]` test `test`.
    fn test(&mut self, test: &ast::ExtendedTestExpr, context: &Context) {
        use ast::ExtendedTestExpr as Test;
        match test {
            Test::And(left, right) | Test::Or(left, right) => {
                self.test(left, context);
                self.test(right, context);
            }
            Test::Not(inner) | Test::Parenthesized(inner) => self.test(inner, context),
            Test::UnaryTest(_, operand) => self.words([operand], context),
            Test::BinaryTest(_, left, right) => self.words([left, right], context),
        }
    }

    /// Keeps `function` for its calls. The audit reads its body at a call.
    fn define(&mut self, function: &ast::FunctionDefinition, context: &Context) {
        let source = Source {
            file: context.source.file.clone(),
            part: function.to_string(),
        };
        let name = function.fname.value.clone();
        let definitions = self.functions.entry(name).or_default();
        if definitions.iter().all(|known| known.source != source) {
            definitions.push(Rc::new(Function {
                source,
                body: function.body.clone(),
                directory: context.directory.clone(),
                current: context.current.clone(),
            }));
        }
    }

    /// Reads the body of `function`, which starts in the directory `start`.
    pub(super) fn function(&mut self, function: &Function, start: Option<PathBuf>) -> Outcome {
        let ast::FunctionBody(body, redirects) = &function.body;
        let source = function.source.clone();
        self.source(source, &function.directory, start, |reader, context| {
            reader.compound(body, redirects.as_ref(), &Input::Inherited, context);
        })
    }

    /// Reads each list of `command`. The commands in it read its input.
    fn compound(
        &mut self,
        command: &ast::CompoundCommand,
        redirects: Option<&ast::RedirectList>,
        input: &Input,
        context: &mut Context,
    ) {
        use ast::CompoundCommand as Compound;
        let redirected = self.redirects(redirects, context);
        let input = redirected.as_ref().unwrap_or(input);
        // The lists that can run or not. The first one of a pair is a condition.
        let branches: Vec<[Option<&ast::CompoundList>; 2]> = match command {
            Compound::Arithmetic(command) => {
                self.substitutions(&command.expr.value, context);
                vec![]
            }
            Compound::ArithmeticForClause(clause) => {
                let expressions = [&clause.initializer, &clause.condition, &clause.updater];
                for expression in expressions.into_iter().flatten() {
                    self.substitutions(&expression.value, context);
                }
                vec![[None, Some(&clause.body.list)]]
            }
            Compound::BraceGroup(group) => return self.list(&group.list, input, context),
            Compound::Subshell(subshell) => {
                return self.list(&subshell.list, input, &mut context.clone());
            }
            Compound::ForClause(clause) => {
                self.words(clause.values.iter().flatten(), context);
                vec![[None, Some(&clause.body.list)]]
            }
            Compound::CaseClause(clause) => {
                let patterns = clause.cases.iter().flat_map(|case| &case.patterns);
                self.words(iter::once(&clause.value).chain(patterns), context);
                let lists = clause.cases.iter().map(|case| [None, case.cmd.as_ref()]);
                lists.collect()
            }
            Compound::IfClause(clause) => {
                self.list(&clause.condition, input, context);
                let others = clause.elses.iter().flatten();
                let others = others.map(|other| [other.condition.as_ref(), Some(&other.body)]);
                iter::once([None, Some(&clause.then)])
                    .chain(others)
                    .collect()
            }
            Compound::WhileClause(clause) | Compound::UntilClause(clause) => {
                self.list(&clause.0, input, context);
                vec![[None, Some(&clause.1.list)]]
            }
            Compound::Coprocess(process) => {
                return self.node(&process.body, &Input::Unknown, &mut context.clone());
            }
        };
        let before = context.current.clone();
        let shifted = context.shifted;
        for lists in branches {
            let mut branch = context.in_directory(before.clone());
            branch.shifted = shifted;
            for list in lists.into_iter().flatten() {
                self.list(list, input, &mut branch);
            }
            // Nobody knows if the branch runs.
            if branch.current != before {
                context.current = None;
            }
            if branch.shifted != shifted {
                context.shifted = None;
            }
        }
    }

    /// Reads each of `redirects`, and gives the input that they make.
    fn redirects(
        &mut self,
        redirects: Option<&ast::RedirectList>,
        context: &Context,
    ) -> Option<Input> {
        let redirects = redirects.iter().flat_map(|redirects| &redirects.0);
        let inputs = redirects.filter_map(|redirect| self.redirect(redirect, context));
        inputs.last()
    }

    /// Reads `redirect`, and gives the input that it makes. `None` for a redirect
    /// of an output.
    fn redirect(&mut self, redirect: &ast::IoRedirect, context: &Context) -> Option<Input> {
        use ast::{IoFileRedirectKind as Kind, IoFileRedirectTarget as Target};
        match redirect {
            ast::IoRedirect::File(_, kind, target) => {
                match target {
                    Target::Filename(word) | Target::Duplicate(word) => self.words([word], context),
                    Target::Fd(_) => {}
                    Target::ProcessSubstitution(_, shell) => self.subprocess(shell, context),
                }
                match kind {
                    Kind::Read | Kind::ReadAndWrite | Kind::DuplicateInput => Some(Input::Unknown),
                    Kind::Write | Kind::Append | Kind::Clobber | Kind::DuplicateOutput => None,
                }
            }
            ast::IoRedirect::HereDocument(_, document) => {
                let body = &document.doc.value;
                Some(Input::Text(if document.requires_expansion {
                    self.substitutions(body, context).child_code
                } else {
                    body.clone()
                }))
            }
            ast::IoRedirect::HereString(_, word) => {
                Some(Input::Text(self.word(&word.value, context).child_code))
            }
            ast::IoRedirect::OutputAndError(word, _) => {
                self.words([word], context);
                None
            }
        }
    }

    /// Reads the commands of a process substitution.
    fn subprocess(&mut self, shell: &ast::SubshellCommand, context: &Context) {
        self.list(&shell.list, &Input::Inherited, &mut context.clone());
    }

    /// Reads a simple command.
    fn simple(&mut self, command: &ast::SimpleCommand, input: &Input, context: &mut Context) {
        // The words before the name are assignments, and no part of the command.
        let prefix = command.prefix.iter().flat_map(|prefix| &prefix.0);
        let (_, before) = self.items(prefix, context);
        let name = command.word_or_name.as_ref();
        let name = name.map(|name| self.word(&name.value, context));
        let suffix = command.suffix.iter().flat_map(|suffix| &suffix.0);
        let (arguments, after) = self.items(suffix, context);

        let words: Vec<_> = name.into_iter().chain(arguments).collect();
        let input = after.as_ref().or(before.as_ref()).unwrap_or(input);
        self.start(&words, None, input, context);
    }

    /// Reads the parts of a simple command, and gives its words and the input
    /// that its redirects make.
    fn items<'i>(
        &mut self,
        items: impl Iterator<Item = &'i ast::CommandPrefixOrSuffixItem>,
        context: &Context,
    ) -> (Vec<Word>, Option<Input>) {
        use ast::CommandPrefixOrSuffixItem as Item;
        let mut words = Vec::new();
        let mut input = None;
        for item in items {
            match item {
                Item::IoRedirect(redirect) => {
                    input = self.redirect(redirect, context).or(input);
                }
                Item::Word(word) => words.push(self.word(&word.value, context)),
                Item::AssignmentWord(assignment, word) => {
                    let read = match &assignment.value {
                        ast::AssignmentValue::Scalar(_) => self.word(&word.value, context),
                        ast::AssignmentValue::Array(elements) => {
                            for (index, element) in elements {
                                self.words(index.iter().chain([element]), context);
                            }
                            Word::plain(&word.value)
                        }
                    };
                    words.push(Word {
                        is_assignment: true,
                        ..read
                    });
                }
                Item::ProcessSubstitution(kind, subshell) => {
                    self.subprocess(subshell, context);
                    // The value is the path of a pipe, which nobody knows.
                    words.push(Word {
                        text: String::new(),
                        has_expansion: true,
                        ..Word::plain(&format!("{kind}(…)"))
                    });
                }
            }
        }
        (words, input)
    }

    /// Reads each command substitution of `words`.
    fn words<'w>(&mut self, words: impl IntoIterator<Item = &'w ast::Word>, context: &Context) {
        for word in words {
            self.word(&word.value, context);
        }
    }

    /// Reads each command substitution of `text`, which is not a word, and gives
    /// the text as a word.
    fn substitutions(&mut self, text: &str, context: &Context) -> Word {
        let pieces = word::parse_heredoc(text, &ParserOptions::default());
        self.expanded(text, pieces, context)
    }

    /// Reads one word, and each command substitution in it.
    fn word(&mut self, raw: &str, context: &Context) -> Word {
        let pieces = word::parse(raw, &ParserOptions::default());
        self.expanded(raw, pieces, context)
    }

    /// The word of `pieces`, which the parser gave for `raw`.
    fn expanded(
        &mut self,
        raw: &str,
        pieces: Result<Vec<WordPieceWithSource>, WordParseError>,
        context: &Context,
    ) -> Word {
        let mut word = Word {
            text: String::new(),
            code: String::new(),
            child_code: String::new(),
            directory: context.directory.clone(),
            ..Word::plain(raw)
        };
        match pieces {
            Ok(pieces) => self.pieces(&pieces, raw, &mut word, context),
            Err(error) => {
                word.has_expansion = true;
                self.refuse(&context.source.file, format!("shell syntax: {error}"));
            }
        }
        if let Some(text) = after_expansion(&word.text) {
            word.text = text.to_owned();
            word.has_expansion = true;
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
                | WordPiece::AnsiCQuotedText(text) => word.push_text(text),
                WordPiece::EscapeSequence(escape) => {
                    word.push_text(escape.strip_prefix('\\').unwrap_or(escape));
                }
                WordPiece::DoubleQuotedSequence(inner)
                | WordPiece::GettextDoubleQuotedSequence(inner) => {
                    self.pieces(inner, raw, word, context);
                }
                WordPiece::TildeExpansion(TildeExpr::Home) => word.push_text("~"),
                WordPiece::CommandSubstitution(text)
                | WordPiece::BackquotedCommandSubstitution(text) => {
                    self.text(text, &mut context.clone());
                    word.push_expansion(SUBSTITUTION_CODE, SUBSTITUTION_CODE);
                }
                WordPiece::TildeExpansion(_)
                | WordPiece::ParameterExpansion(_)
                | WordPiece::ArithmeticExpression(_) => {
                    let Some(source) = raw.get(*start_index..*end_index) else {
                        word.push_expansion(SUBSTITUTION_CODE, SUBSTITUTION_CODE);
                        self.refuse(&context.source.file, "shell syntax: a lost expansion");
                        continue;
                    };
                    let inner = match piece {
                        WordPiece::ArithmeticExpression(expression) => &expression.value,
                        _ => source.strip_prefix("${").unwrap_or_default(),
                    };
                    // This reads each command in the expansion, thus a shell that
                    // reads `code` must not get it again.
                    let is_command = self
                        .substitutions(inner, context)
                        .code
                        .contains(SUBSTITUTION_CODE);
                    let code = if is_command {
                        SUBSTITUTION_CODE
                    } else {
                        source
                    };
                    let child_code = if is_arguments(source) {
                        SUBSTITUTION_CODE
                    } else {
                        code
                    };
                    word.push_expansion(code, child_code);
                }
            }
        }
    }
}

/// The text after the last expansion that the literal text `text` spells, or
/// `None` when it spells none. No command in it runs here.
fn after_expansion(text: &str) -> Option<&str> {
    let Ok(pieces) = word::parse_heredoc(text, &ParserOptions::default()) else {
        return text.contains('$').then_some("");
    };
    let is_expansion = |piece: &&WordPieceWithSource| {
        !matches!(
            piece.piece,
            WordPiece::Text(_) | WordPiece::EscapeSequence(_)
        )
    };
    let last = pieces.iter().rev().find(is_expansion)?;
    text.get(last.end_index..)
}

/// The syntax tree of `text`.
///
/// The parser takes the `esac` of `(case … esac)` for one more pattern. A line
/// break before the `)` prevents that, and it changes no command.
fn parse(text: &str) -> Result<ast::Program, String> {
    let mut tokens: Vec<Token> = Vec::new();
    for token in tokenize_str(text).map_err(|error| error.to_string())? {
        if token.to_str() == ")" && tokens.last().is_some_and(|last| last.to_str() == "esac") {
            tokens.push(Token::Operator("\n".to_owned(), token.location().clone()));
        }
        tokens.push(token);
    }
    parse_tokens(&tokens, &ParserOptions::default()).map_err(|error| error.to_string())
}
