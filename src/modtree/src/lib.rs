//! Reads the module tree of a Rust target, and says whether it holds a test.
//!
//! Cargo links a test harness for each binary, also for a binary with no test.
//! `test = false` in the manifest stops that. But when a module of the binary
//! holds a test, `test = false` stops that test too, and nothing reports it.
//! Thus the question is about the whole module tree, and not about `main.rs`.
//!
//! [`holds_test`] starts at the root file, and it follows each `mod` item to
//! the file that rustc reads for it, with `#[path]`. It does not evaluate a
//! `cfg`, thus a module for a different platform is part of the tree.
//!
//! # Tokens, not the syntax tree
//!
//! `syn` parses each file first, thus a file that is not Rust is an error. The
//! walk then reads tokens, because `syn` leaves the body of a macro call
//! unparsed. A test in `proptest! { … }` and a `mod` item in `cfg_if! { … }`
//! are thus seen, and a comment or a string stays data.
//!
//! # The error is on the safe side
//!
//! An attribute whose name holds the text `test`, for example `#[gtest]`, counts
//! as a test, also when nobody knows the attribute. A wrong "test" keeps one
//! harness that nobody needs. A wrong "no test" tells a person to turn a test
//! off. For the same reason, `mod $name;` and `#[path = $file]` in a macro count
//! as a test: the walk does not expand the macro, thus it does not know the file.
//!
//! # What this crate does not see
//!
//! - A test in a file that `include!` puts into a module.
//! - A test that a macro of a different crate writes, when no attribute in the
//!   call has the name of a test.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use thiserror::Error;

/// Everything that stops [`holds_test`] before it has an answer.
///
/// Each variant is a refusal. None of them means "no test".
#[derive(Debug, Error)]
pub enum Error {
    /// A file of the tree cannot be read.
    #[error("cannot read {}: {source}", path.display())]
    Read {
        /// The file.
        path: PathBuf,
        /// The error of the operating system.
        source: io::Error,
    },
    /// A file of the tree is not Rust.
    #[error("cannot parse {}:{line}: {message}", path.display())]
    Parse {
        /// The file.
        path: PathBuf,
        /// The line of the error, from 1.
        line: usize,
        /// What the parser says.
        message: String,
    },
    /// A `mod` item names a module that no file holds.
    #[error("{} declares `mod {module};`, but no file holds that module", path.display())]
    MissingModule {
        /// The file with the `mod` item.
        path: PathBuf,
        /// The name of the module.
        module: String,
    },
}

/// Whether the module tree of the target whose root file is `root` holds a
/// test.
///
/// # Errors
///
/// Returns an error when a file of the tree cannot be read or parsed, and when
/// a `mod` item names a module that no file holds. A `mod` item in a macro call
/// can have no file, because the tokens of a macro are text that the macro can
/// write anywhere.
pub fn holds_test(root: &Path) -> Result<bool, Error> {
    let mut tree = Tree {
        files: vec![SourceFile::owner_of_its_directory(root.to_path_buf())],
        seen: BTreeSet::new(),
    };
    while let Some(file) = tree.files.pop() {
        if tree.seen.insert(file.path.clone()) && tree.read(&file)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// One file of the tree.
struct SourceFile {
    path: PathBuf,
    /// The directory of the files of its child modules. For `main.rs`, for
    /// `mod.rs`, and for a file that `#[path]` names, that is the directory of
    /// the file. For another file `a.rs`, it is the directory `a` beside it.
    children: PathBuf,
}

impl SourceFile {
    /// A file whose child modules lie in its own directory.
    fn owner_of_its_directory(path: PathBuf) -> Self {
        let children = directory_of(&path);
        Self { path, children }
    }
}

/// The directory that holds the file `path`.
fn directory_of(path: &Path) -> PathBuf {
    path.parent().unwrap_or(Path::new("")).to_path_buf()
}

/// Each path of `paths` in each directory of `bases`.
fn joined(bases: &[PathBuf], paths: &[String]) -> Vec<PathBuf> {
    bases
        .iter()
        .flat_map(|base| paths.iter().map(|path| base.join(path)))
        .collect()
}

/// Where the walk is in one file.
struct Place<'a> {
    file: &'a Path,
    /// Each directory that can hold the file of `mod name;`. A condition of a
    /// `cfg_attr` can give an inline module more than one.
    children: Vec<PathBuf>,
    /// Each directory that the value of a `#[path]` attribute can start at.
    path_bases: Vec<PathBuf>,
    /// True in the tokens of a macro call.
    in_macro: bool,
}

impl Place<'_> {
    /// The same place, in the body of a macro call.
    fn in_macro(&self) -> Self {
        Self {
            file: self.file,
            children: self.children.clone(),
            path_bases: self.path_bases.clone(),
            in_macro: true,
        }
    }

    /// The place in the body of the inline module `name`. A `#[path]` on an
    /// inline module names its directory. It can have a condition, thus the
    /// directory with the name of the module counts too.
    fn inline(&self, name: &str, paths: &[String]) -> Self {
        let mut directories = joined(&self.path_bases, paths);
        directories.extend(self.children.iter().map(|children| children.join(name)));
        Self {
            file: self.file,
            children: directories.clone(),
            path_bases: directories,
            in_macro: self.in_macro,
        }
    }
}

/// The files that the walk must read, and the files that it knows already.
struct Tree {
    files: Vec<SourceFile>,
    seen: BTreeSet<PathBuf>,
}

impl Tree {
    /// Whether `file` itself holds a test. Adds the file of each `mod` item.
    fn read(&mut self, file: &SourceFile) -> Result<bool, Error> {
        let source = fs::read_to_string(&file.path).map_err(|source| Error::Read {
            path: file.path.clone(),
            source,
        })?;
        let refused = |error: &syn::Error| Error::Parse {
            path: file.path.clone(),
            line: error.span().start().line,
            message: error.to_string(),
        };
        // The parser removes a byte order mark and a shebang line. The items
        // that it gives back have neither.
        let parsed = syn::parse_file(&source).map_err(|error| refused(&error))?;
        let shebang = parsed.shebang.as_deref().unwrap_or_default();
        let source = source.trim_start_matches('\u{feff}');
        let tokens: TokenStream = source
            .strip_prefix(shebang)
            .unwrap_or(source)
            .parse()
            .map_err(|error: proc_macro2::LexError| refused(&error.into()))?;
        self.scan(
            tokens,
            &Place {
                file: &file.path,
                children: vec![file.children.clone()],
                path_bases: vec![directory_of(&file.path)],
                in_macro: false,
            },
        )
    }

    /// Whether `tokens` hold a test. Adds the file of each `mod` item.
    fn scan(&mut self, tokens: TokenStream, place: &Place<'_>) -> Result<bool, Error> {
        let tokens: Vec<TokenTree> = tokens.into_iter().collect();
        // The values of the `#[path]` attributes since the last item.
        let mut paths = Vec::new();
        let mut rest = tokens.as_slice();
        loop {
            rest = match rest {
                [] => return Ok(false),
                [TokenTree::Punct(hash), TokenTree::Group(attribute), after @ ..]
                    if hash.as_char() == '#' && attribute.delimiter() == Delimiter::Bracket =>
                {
                    if names_a_test(attribute.stream())
                        || takes_its_path_from_a_macro(attribute.stream())
                    {
                        return Ok(true);
                    }
                    paths.extend(path_values(attribute.stream()));
                    after
                }
                // `mod $name;`: only an expansion of the macro gives the file.
                [TokenTree::Ident(keyword), TokenTree::Punct(dollar), TokenTree::Ident(_), TokenTree::Punct(end), ..]
                    if keyword == "mod" && dollar.as_char() == '$' && end.as_char() == ';' =>
                {
                    return Ok(true);
                }
                [TokenTree::Ident(keyword), TokenTree::Ident(name), TokenTree::Punct(end), after @ ..]
                    if keyword == "mod" && end.as_char() == ';' =>
                {
                    self.add_module(&module_name(name), &paths, place)?;
                    paths.clear();
                    after
                }
                [TokenTree::Ident(keyword), TokenTree::Ident(name), TokenTree::Group(body), after @ ..]
                    if keyword == "mod" && body.delimiter() == Delimiter::Brace =>
                {
                    if self.scan(body.stream(), &place.inline(&module_name(name), &paths))? {
                        return Ok(true);
                    }
                    paths.clear();
                    after
                }
                [TokenTree::Punct(bang), TokenTree::Ident(_), TokenTree::Group(body), after @ ..]
                | [TokenTree::Punct(bang), TokenTree::Group(body), after @ ..]
                    if bang.as_char() == '!' =>
                {
                    if self.scan(body.stream(), &place.in_macro())? {
                        return Ok(true);
                    }
                    after
                }
                [TokenTree::Group(body), after @ ..] => {
                    if self.scan(body.stream(), place)? {
                        return Ok(true);
                    }
                    after
                }
                [_, after @ ..] => after,
            };
        }
    }

    /// Adds each file that can hold the module `name`, which `place` declares
    /// with the `#[path]` values `paths`.
    fn add_module(&mut self, name: &str, paths: &[String], place: &Place<'_>) -> Result<(), Error> {
        let named = joined(&place.path_bases, paths)
            .into_iter()
            .map(SourceFile::owner_of_its_directory);
        let unnamed = place.children.iter().flat_map(|children| {
            let beside = SourceFile {
                path: children.join(format!("{name}.rs")),
                children: children.join(name),
            };
            let within = SourceFile::owner_of_its_directory(children.join(name).join("mod.rs"));
            [beside, within]
        });

        let known = self.files.len();
        self.files
            .extend(named.chain(unnamed).filter(|file| file.path.is_file()));
        if self.files.len() == known && !place.in_macro {
            return Err(Error::MissingModule {
                path: place.file.to_path_buf(),
                module: name.to_owned(),
            });
        }
        Ok(())
    }
}

/// The name of a module, without the `r#` of a raw identifier. rustc looks for
/// the file `type.rs` for `mod r#type;`.
fn module_name(name: &proc_macro2::Ident) -> String {
    let name = name.to_string();
    name.strip_prefix("r#").unwrap_or(&name).to_owned()
}

/// Whether the content of an attribute, `path` or `path(…)`, marks a test.
fn names_a_test(attribute: TokenStream) -> bool {
    let (name, arguments) = split_attribute(attribute);
    if name == CFG_ATTR {
        return conditional_attributes(arguments)
            .into_iter()
            .any(names_a_test);
    }
    name.contains("test") || name == QUICKCHECK
}

/// The attribute that adds other attributes under a condition.
const CFG_ATTR: &str = "cfg_attr";

/// The attribute that makes a test, and whose name does not hold `test`.
const QUICKCHECK: &str = "quickcheck";

/// The attribute that names the file of a module.
const PATH: &str = "path";

/// Whether the content of an attribute is `path = $argument` of a macro, also
/// in a `cfg_attr`.
fn takes_its_path_from_a_macro(attribute: TokenStream) -> bool {
    let (name, arguments) = split_attribute(attribute);
    if name == CFG_ATTR {
        return conditional_attributes(arguments)
            .into_iter()
            .any(takes_its_path_from_a_macro);
    }
    name == PATH
        && matches!(arguments.as_slice(), [_, TokenTree::Punct(dollar), ..] if dollar.as_char() == '$')
}

/// The values of `path = "…"` in the content of one attribute. A `cfg_attr` can
/// hold some of them.
fn path_values(attribute: TokenStream) -> Vec<String> {
    let (name, arguments) = split_attribute(attribute);
    match name.as_str() {
        CFG_ATTR => conditional_attributes(arguments)
            .into_iter()
            .flat_map(path_values)
            .collect(),
        PATH => match arguments.as_slice() {
            [TokenTree::Punct(_), TokenTree::Literal(value)] => {
                syn::parse_str::<syn::LitStr>(&value.to_string())
                    .map(|value| value.value())
                    .into_iter()
                    .collect()
            }
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// The last segment of the path of an attribute, and the tokens after the path.
fn split_attribute(attribute: TokenStream) -> (String, Vec<TokenTree>) {
    let mut name = String::new();
    let mut tokens = attribute.into_iter().peekable();
    while let Some(token) = tokens.next_if(|token| match token {
        TokenTree::Ident(_) => true,
        TokenTree::Punct(punct) => punct.as_char() == ':',
        _ => false,
    }) {
        if let TokenTree::Ident(segment) = token {
            name = segment.to_string();
        }
    }
    (name, tokens.collect())
}

/// The attributes in the arguments of a `cfg_attr`, without its condition.
fn conditional_attributes(arguments: Vec<TokenTree>) -> Vec<TokenStream> {
    let Some(TokenTree::Group(arguments)) = arguments.into_iter().next() else {
        return Vec::new();
    };
    let arguments: Vec<TokenTree> = arguments.stream().into_iter().collect();
    arguments
        .split(|token| matches!(token, TokenTree::Punct(punct) if punct.as_char() == ','))
        .skip(1)
        .map(|attribute| attribute.iter().cloned().collect())
        .collect()
}
