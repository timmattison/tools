//! Guard: no test waits for an event with a time limit below [`MINIMUM`].
//!
//! # Why the limit is long
//!
//! A time limit of a wait only catches a hang. The wait ends when its event
//! occurs, thus a long limit costs nothing in a run that passes. A short limit
//! is a guess about the speed of the machine, and a loaded machine makes the
//! guess wrong. `testwait::EVENT_BOUND` is the one limit that the tests share.
//!
//! # What a limit of a wait is
//!
//! A time is a limit of a wait in three positions:
//!
//! - It is an argument of a call whose name has one of [`WAIT_WORDS`], or of a
//!   function of the test code that waits for that parameter. The guard finds
//!   those functions by their bodies, so a helper with a different name does not
//!   hide its limit.
//! - It is added to a read of the clock, which makes a deadline.
//! - A comparison sets it against an elapsed time.
//!
//! A time in any other position passes: sample data, virtual time, an option of
//! the code under test, and the argument of a `sleep`. Two forms look like a
//! limit and are not one. A deadline that goes directly into a function of a type
//! or a module of the code under test, such as `Load::start`, is an option of
//! that code. An `assert!` that an elapsed time is *longer* than a time gives the
//! least time of a run.
//!
//! One rule reads a name and not a position. A `Duration` constant with one of
//! [`LIMIT_WORDS`] in its name, which no test code uses, is judged by its name,
//! because it has no position.
//!
//! # Virtual time
//!
//! A test of a state machine reads the clock one time. It makes each later
//! instant from that variable, as in `start + Duration::from_secs(2)`, and it
//! gives the instant to the code under test. No time passes. The source of a
//! deadline can be the same, so the sum alone does not tell them apart. A time
//! that is added to an instant in a variable is thus a limit only when the test
//! uses the sum as a deadline: it compares the sum with a read of the clock, it
//! subtracts a read of the clock from the sum and waits for the result, or it
//! gives the sum to a call that waits. A `+=` on a variable that holds one read
//! of the clock is always a deadline.
//!
//! # The names that pass
//!
//! A quiet time, a settle time, and a poll interval are short on purpose. The
//! source of such a wait is the same as the source of a wait for an event, so
//! the name must tell them apart. A name passes when it has one of
//! [`SHORT_WORDS`] and none of [`LIMIT_WORDS`]. The rule applies to a constant,
//! to a local variable, and to a parameter. The name of one part does not excuse
//! a sum, and the name of a count says nothing about the time that it multiplies.
//!
//! # What a name means
//!
//! A bare name, and a path that starts from `Self` or `self`, means the item of
//! its file, or else the items of the other files. The files below `tests` are
//! one set, and the test code below `src` is a different one, because an
//! integration test cannot name an item of a `#[cfg(test)]` module.
//!
//! The guard does not resolve a different qualifier, thus such a path can mean
//! the item of each file. The shortest time of a constant wins. Two items with
//! one name can thus refuse a correct test, and a rename of one of them removes
//! the report. The initializer of a constant never means that constant.
//!
//! # What is read
//!
//! The guard reads two parts of each crate, out of the files that
//! [`git_env_sweep::source_files`] gives:
//!
//! - Each file below `src/<crate>/tests`.
//! - The test code below `src/<crate>/src`: each item that only a test build
//!   compiles, for example a `#[cfg(test)] mod tests { … }`, and each file that
//!   such an item declares. The other items of the same file are product code,
//!   and a short time is correct there.
//!
//! It parses the body of each macro call too, because most waits are in an
//! `assert!`. It refuses a file that does not parse, and it refuses a workspace
//! with no test code, because "no wait is too short" and "no file was read" look
//! the same in a log.
//!
//! # What this guard does not prove
//!
//! It reports a time that it can compute from the literals, the constants, and
//! the arithmetic of the test code of one crate. These limits stay out of its
//! view:
//!
//! - A time that comes out of a struct field, an `if`, a `match`, the fallback of
//!   `unwrap_or`, an environment variable, or a constant of the code under test.
//! - A limit with no `Duration`: the number of the turns of a loop, the integer
//!   argument of `libc::poll`, and the loop of a shell script.
//! - A limit in a file of a different language.
//! - A deadline from an instant in a variable that goes through a struct field or
//!   a closure before the test compares it with the clock.
//! - Test code below `src` that is smaller than an item: a method with a
//!   `#[cfg(test)]` in an `impl` of the product, and a statement with one. A
//!   module that a feature also compiles, as `any(test, feature = "testing")`
//!   does, is product code for this guard.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use proc_macro2::{TokenStream, TokenTree};
use syn::parse::Parser;
use syn::punctuated::Punctuated;
use syn::spanned::Spanned;
use syn::visit::{self, Visit};
use syn::{BinOp, Block, Expr, FnArg, Item, Lit, Member, Meta, Pat, Token, Type};
use thiserror::Error;

use crate::git_env_sweep::{self, GitEnvSweepError};
use crate::workspace_lints;

/// The shortest time limit that a wait for an event can have.
pub const MINIMUM: Duration = Duration::from_secs(60);

/// The words that make a call a wait, when the name of the call has one.
pub const WAIT_WORDS: [&str; 3] = ["wait", "timeout", "deadline"];

/// The words of a name that says that its time is short on purpose.
pub const SHORT_WORDS: [&str; 3] = ["quiet", "settle", "poll"];

/// The words of a name that says that its time is a limit. Such a name never
/// passes as a name of [`SHORT_WORDS`].
pub const LIMIT_WORDS: [&str; 7] = [
    "timeout", "deadline", "bound", "limit", "patience", "budget", "within",
];

/// The words of a name that holds an elapsed time, when the guard cannot see
/// where the value comes from.
const ELAPSED_WORDS: [&str; 3] = ["elapsed", "waited", "took"];

/// The types and the modules of the standard library whose functions only hold a
/// deadline or compare it. A call of one is not a call of the code under test.
const DEADLINE_HOLDERS: [&str; 11] = [
    "Arc", "Box", "Cell", "Mutex", "Option", "Rc", "RefCell", "RwLock", "cmp", "iter", "mem",
];

/// The constant of the crate `testwait`, which no test file defines.
const SHARED_LIMIT: &str = "EVENT_BOUND";

/// The directory of a member that holds its test files.
const TESTS: &str = "tests";

/// The directory of a member that holds its library and its binaries.
const SOURCE: &str = "src";

const NANOS_PER_MICRO: f64 = 1e3;
const NANOS_PER_MILLI: f64 = 1e6;
const NANOS_PER_SEC: f64 = 1e9;

/// Everything that can stop the audit from reaching a verdict.
///
/// Every variant is a refusal, because a guard that read nothing and a guard
/// that found nothing give the same clean report.
#[derive(Debug, Error)]
pub enum WaitBoundsError {
    /// The set of source files could not be read.
    #[error("cannot read the set of source files: {0}")]
    ReadSet(#[from] GitEnvSweepError),

    /// No workspace member holds test code.
    #[error(
        "found no test code in {members} workspace members, so this guard proves nothing; make \
         sure that the workspace manifest names the members, and that their tests are in files \
         below `{TESTS}` or in `#[cfg(test)]` modules below `{SOURCE}`"
    )]
    NoTestFiles {
        /// The number of the members that the audit looked in.
        members: usize,
    },

    /// A file could not be read from disk.
    #[error("cannot read {}: {source}", path.display())]
    ReadSource {
        /// The file that could not be read.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },

    /// A file was read but is not valid Rust.
    #[error(
        "cannot parse {} as Rust: {source}; a file this guard cannot read is a file it cannot \
         vouch for",
        path.display()
    )]
    ParseSource {
        /// The file that failed to parse.
        path: PathBuf,
        /// The underlying parse failure.
        source: syn::Error,
    },
}

/// What makes a time a limit of a wait.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Role {
    /// The time is an argument of this call.
    Argument(String),
    /// The time is added to an instant.
    Deadline,
    /// The time is compared with an elapsed time.
    Comparison,
    /// The name of the constant says that it is a limit, and no code uses it.
    Name,
}

impl fmt::Display for Role {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Argument(call) => write!(f, "`{call}` waits for it"),
            Self::Deadline => write!(f, "it makes a deadline"),
            Self::Comparison => write!(f, "a comparison sets it against an elapsed time"),
            Self::Name => write!(f, "its name says that it is a limit"),
        }
    }
}

/// One wait whose time limit is too short.
///
/// A constant is one offender, whatever the number of the waits that use it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offender {
    path: PathBuf,
    line: usize,
    constant: Option<String>,
    time: Duration,
    role: Role,
}

impl Offender {
    /// The file, relative to the repository root.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The line of the constant, or of the wait when no constant holds the time.
    #[must_use]
    pub fn line(&self) -> usize {
        self.line
    }

    /// The constant that holds the time, or `None` for a time that the wait
    /// writes out.
    #[must_use]
    pub fn constant(&self) -> Option<&str> {
        self.constant.as_deref()
    }

    /// The time limit.
    #[must_use]
    pub fn time(&self) -> Duration {
        self.time
    }
}

impl fmt::Display for Offender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: ", self.path.display(), self.line)?;
        match &self.constant {
            Some(constant) => write!(f, "`{constant}` gives {:?}", self.time)?,
            None => write!(f, "a time of {:?}", self.time)?,
        }
        write!(f, ", and {}", self.role)
    }
}

/// The verdict of one audit: what was read, and which waits are too short.
#[derive(Debug, Clone)]
pub struct Report {
    files: Vec<PathBuf>,
    offenders: Vec<Offender>,
}

impl Report {
    /// True when no wait has a time limit that is too short.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.offenders.is_empty()
    }

    /// The waits that are too short, in the order of their files and lines.
    #[must_use]
    pub fn offenders(&self) -> &[Offender] {
        &self.offenders
    }

    /// Each file in which the audit read test code, relative to the repository
    /// root and sorted.
    #[must_use]
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.offenders.is_empty() {
            return write!(
                f,
                "Read the test code of {} files; no wait has a time limit below {MINIMUM:?}.",
                self.files.len()
            );
        }

        writeln!(
            f,
            "Read the test code of {} files; {} time limits of waits are below {MINIMUM:?}.",
            self.files.len(),
            self.offenders.len()
        )?;
        writeln!(
            f,
            "A time limit only catches a hang. A short one is a guess about the speed of the \
             machine, and the test fails when the machine is loaded."
        )?;
        writeln!(
            f,
            "Take `testwait::EVENT_BOUND`, or a multiple of it. If a child must still run when \
             the limit ends, make the life of the child longer than the limit."
        )?;
        writeln!(
            f,
            "If nothing must occur in the time, put QUIET in the name of its constant. Put \
             SETTLE in the name of a settle time, and POLL in the name of a poll interval."
        )?;
        for offender in &self.offenders {
            write!(f, "\n{offender}")?;
        }
        Ok(())
    }
}

/// Read the test code of the workspace at `repo_root`, and report each wait
/// whose time limit is below [`MINIMUM`].
///
/// # Errors
///
/// Returns [`WaitBoundsError`] when the set of files cannot be read, when it
/// holds no test code, or when a file cannot be read or parsed.
pub fn audit(repo_root: &Path) -> Result<Report, WaitBoundsError> {
    let sources = git_env_sweep::source_files(repo_root)?;
    let members = workspace_lints::members(repo_root).map_err(GitEnvSweepError::from)?;

    let mut files = Vec::new();
    let mut offenders = Vec::new();
    for member in &members {
        let member = member.strip_prefix(repo_root).unwrap_or(member);
        let read = |tree: &str| {
            let tree = member.join(tree);
            sources
                .iter()
                .filter(|path| path.starts_with(&tree))
                .map(|path| Ok((path.clone(), parse(&repo_root.join(path))?)))
                .collect::<Result<Vec<_>, WaitBoundsError>>()
        };
        for tree in [read(TESTS)?, test_code(repo_root, read(SOURCE)?)?] {
            let (paths, trees): (Vec<_>, Vec<_>) = tree.into_iter().unzip();
            offenders.extend(short_waits(&paths, &trees));
            files.extend(paths);
        }
    }

    if files.is_empty() {
        return Err(WaitBoundsError::NoTestFiles {
            members: members.len(),
        });
    }
    files.sort();
    offenders.sort_by(|a, b| (&a.path, a.line).cmp(&(&b.path, b.line)));
    Ok(Report { files, offenders })
}

/// The test code of `files`, which are the files below the `src` of one crate.
/// Each path is relative to `repo_root`.
///
/// A file of the result holds only its test code. A file that a test-only `mod`
/// declares is test code as a whole, and so is each file that such a file
/// declares.
fn test_code(
    repo_root: &Path,
    files: Vec<(PathBuf, syn::File)>,
) -> Result<Vec<(PathBuf, syn::File)>, WaitBoundsError> {
    let modules_of = |path: &Path, tree: &syn::File| {
        git_env_sweep::modules_of(&repo_root.join(path), &tree.items)
    };
    let sources: BTreeSet<PathBuf> = files.iter().map(|(path, _)| path.clone()).collect();
    let mut found = BTreeMap::new();
    let mut declared = Vec::new();
    for (path, mut tree) in files {
        tree.items.retain_mut(keep_test_code);
        if !tree.items.is_empty() {
            declared.extend(modules_of(&path, &tree)?);
            found.insert(path, tree);
        }
    }

    let mut whole = BTreeSet::new();
    while let Some(file) = declared.pop() {
        let path = file.strip_prefix(repo_root).unwrap_or(&file).to_path_buf();
        // A `#[path]` can name a file below `tests`, which the audit reads as a
        // part of the integration tests.
        if sources.contains(&path) && whole.insert(path.clone()) {
            let tree = parse(&file)?;
            declared.extend(modules_of(&path, &tree)?);
            found.insert(path, tree);
        }
    }
    Ok(found.into_iter().collect())
}

/// Removes the product code from `item`, and tells if test code stays.
fn keep_test_code(item: &mut Item) -> bool {
    let attributes = match item {
        Item::Const(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        // No other item holds a wait or a time.
        _ => return false,
    };
    let is_test_only = attributes.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args()
                .is_ok_and(|predicate| needs_test(&predicate))
    });
    if is_test_only {
        return true;
    }
    let Item::Mod(module) = item else {
        return false;
    };
    module.content.as_mut().is_some_and(|(_, items)| {
        items.retain_mut(keep_test_code);
        !items.is_empty()
    })
}

/// Tells if the `cfg` predicate is false in each build that is not a test build:
/// it is `test`, or an `all` with a part that needs `test`.
fn needs_test(predicate: &Meta) -> bool {
    match predicate {
        Meta::Path(path) => path.is_ident("test"),
        Meta::List(list) if list.path.is_ident("all") => list
            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
            .is_ok_and(|parts| parts.iter().any(needs_test)),
        _ => false,
    }
}

/// The syntax tree of the file at `path`.
fn parse(path: &Path) -> Result<syn::File, WaitBoundsError> {
    let source = fs::read_to_string(path).map_err(|source| WaitBoundsError::ReadSource {
        path: path.to_path_buf(),
        source,
    })?;
    syn::parse_file(&source).map_err(|source| WaitBoundsError::ParseSource {
        path: path.to_path_buf(),
        source,
    })
}

/// The waits of one member that are too short.
///
/// The walk runs again while it finds a new function that waits for one of its
/// parameters, because the calls of that function are then waits too.
fn short_waits(paths: &[PathBuf], files: &[syn::File]) -> Vec<Offender> {
    let definitions = Definitions::of(files);
    let mut limits = ByName::default();
    loop {
        let mut walk = Walk::new(&definitions, limits);
        for (file, tree) in files.iter().enumerate() {
            walk.file = file;
            walk.visit_file(tree);
        }
        if walk.grew {
            limits = walk.limits;
            continue;
        }
        walk.judge_unused_constants();
        return walk
            .found
            .into_iter()
            .map(|((file, line, constant), (time, role))| Offender {
                path: paths[file].clone(),
                line,
                constant,
                time,
                role,
            })
            .collect();
    }
}

/// True when `name` has one of `words` between its underscores.
fn has_word(name: &str, words: &[&str]) -> bool {
    name.to_lowercase()
        .split('_')
        .any(|word| words.contains(&word))
}

/// True for the name of a quiet time, a settle time, or a poll interval.
fn is_short_on_purpose(name: &str) -> bool {
    has_word(name, &SHORT_WORDS) && !has_word(name, &LIMIT_WORDS)
}

/// The items of one member by name, and then by the file that defines them.
#[derive(Clone)]
struct ByName<T>(BTreeMap<String, BTreeMap<usize, T>>);

impl<T> Default for ByName<T> {
    fn default() -> Self {
        Self(BTreeMap::new())
    }
}

impl<T: Default> ByName<T> {
    /// The item that `file` defines, made when it is absent.
    fn entry(&mut self, file: usize, name: String) -> &mut T {
        self.0.entry(name).or_default().entry(file).or_default()
    }

    /// The items that `name` can mean in `file`: its own item, or else the items
    /// of the other files, because a test file takes its helpers from a module.
    /// A `qualified` name can mean the item of each file.
    fn find(&self, file: usize, name: &str, qualified: bool) -> Vec<&T> {
        let Some(items) = self.0.get(name) else {
            return Vec::new();
        };
        match items.get(&file).filter(|_| !qualified) {
            Some(item) => vec![item],
            None => items.values().collect(),
        }
    }
}

/// The place that defines a constant.
#[derive(Debug, Clone, PartialEq)]
struct Origin {
    file: usize,
    line: usize,
    constant: String,
}

/// A known quantity: a number, or a time in nanoseconds.
#[derive(Debug, Clone, PartialEq)]
struct Known {
    amount: f64,
    /// A name says that this time is short on purpose.
    short_on_purpose: bool,
    origin: Option<Origin>,
}

impl Known {
    fn literal(amount: f64) -> Self {
        Self {
            amount,
            short_on_purpose: false,
            origin: None,
        }
    }

    /// The result of `operation` on `self` and `other`. A part with a short name
    /// is not the origin of a result that is not `short_on_purpose`.
    fn combine(self, other: Self, operation: Operation, short_on_purpose: bool) -> Self {
        let amount = operation.amount(self.amount, other.amount);
        let origin = |part: Self| {
            let blamed = short_on_purpose || !part.short_on_purpose;
            part.origin.filter(|_| blamed)
        };
        Self {
            amount,
            short_on_purpose,
            origin: origin(self).or_else(|| origin(other)),
        }
    }
}

/// What the guard knows about the value of an expression.
#[derive(Debug, Clone, PartialEq)]
enum Value {
    /// A `Duration`, or the longest value that it can have.
    Time(Known),
    /// A plain number.
    Number(Known),
    /// An elapsed time: a `Duration`, or a number of units of so many
    /// nanoseconds.
    Elapsed { unit: Option<f64> },
    /// A read of the clock, at the place of the expression.
    Now,
    /// An instant in a variable: the start of a wait, or the start of virtual
    /// time.
    Instant,
    /// An instant that is this time after an instant in a variable. A parameter
    /// that is an instant is such a value too, because its argument can be one.
    Later(Box<Value>),
    /// A parameter of the function. One unit of its argument gives so many
    /// nanoseconds, and `None` means that the parameter is not a time yet.
    Parameter { index: usize, unit: Option<f64> },
    /// Everything else.
    Unknown,
}

impl Value {
    /// `self` units of `unit` nanoseconds, as a time.
    fn times_unit(self, unit: f64) -> Self {
        match self {
            Self::Number(known) | Self::Time(known) => Self::Time(Known {
                amount: known.amount * unit,
                ..known
            }),
            Self::Parameter { index, unit: own } => Self::Parameter {
                index,
                unit: Some(own.unwrap_or(1.0) * unit),
            },
            Self::Later(time) => time.times_unit(unit),
            _ => Self::Unknown,
        }
    }

    /// The number that `as_secs` and its siblings give.
    fn in_unit(self, unit: f64) -> Self {
        match self {
            Self::Elapsed { .. } => Self::Elapsed { unit: Some(unit) },
            Self::Time(known) => Self::Number(Known {
                amount: known.amount / unit,
                ..known
            }),
            _ => Self::Unknown,
        }
    }

    /// The value under a name. The name can say that the time is short on
    /// purpose, or that the value is an elapsed time.
    fn named(self, name: &str) -> Self {
        match self {
            Self::Time(mut known) if is_short_on_purpose(name) => {
                known.short_on_purpose = true;
                Self::Time(known)
            }
            Self::Unknown if has_word(name, &ELAPSED_WORDS) => Self::Elapsed { unit: None },
            Self::Now => Self::Instant,
            value => value,
        }
    }
}

/// An operation on two values.
#[derive(Clone, Copy)]
enum Operation {
    Add,
    Subtract,
    Multiply,
    Divide,
    Shorter,
}

impl Operation {
    /// The operation of a method of `Duration`, of `Instant`, or of a number.
    fn of_method(name: &str) -> Option<Self> {
        match name {
            "checked_add" | "saturating_add" => Some(Self::Add),
            "checked_sub" | "saturating_sub" => Some(Self::Subtract),
            "checked_mul" | "saturating_mul" | "mul_f64" | "mul_f32" => Some(Self::Multiply),
            "checked_div" | "div_f64" | "div_f32" => Some(Self::Divide),
            "min" => Some(Self::Shorter),
            _ => None,
        }
    }

    fn of_operator(operator: &BinOp) -> Option<Self> {
        match operator {
            BinOp::Add(_) => Some(Self::Add),
            BinOp::Sub(_) => Some(Self::Subtract),
            BinOp::Mul(_) => Some(Self::Multiply),
            BinOp::Div(_) => Some(Self::Divide),
            _ => None,
        }
    }

    /// The result for two known quantities.
    fn amount(self, left: f64, right: f64) -> f64 {
        match self {
            Self::Add => left + right,
            Self::Subtract => (left - right).max(0.0),
            Self::Multiply => left * right,
            Self::Divide => left / right,
            Self::Shorter => left.min(right),
        }
    }

    /// True when the result for `left` and `right` is short on purpose. For a
    /// product and a quotient, `left` is the time, because the name of a count,
    /// such as `POLL_ATTEMPTS`, says nothing about the time.
    fn is_short_on_purpose(self, left: &Known, right: &Known) -> bool {
        match self {
            Self::Add => [left, right]
                .iter()
                .all(|part| part.short_on_purpose || part.amount <= 0.0),
            Self::Shorter => left.short_on_purpose || right.short_on_purpose,
            Self::Subtract | Self::Multiply | Self::Divide => left.short_on_purpose,
        }
    }

    /// The result for two values. When one side is unknown, the result is the
    /// longest time that the other side permits.
    fn apply(self, left: Value, right: Value) -> Value {
        use Value::{Elapsed, Instant, Later, Now, Number, Parameter, Time, Unknown};
        match (self, left, right) {
            (Self::Subtract, Later(time), Now) => *time,
            (Self::Subtract, Now | Instant, Now | Instant | Later(_)) => Elapsed { unit: None },
            (Self::Add, Instant | Later(_), time @ (Time(_) | Parameter { .. })) => {
                Later(Box::new(time))
            }
            (_, Now | Instant | Later(_), _) => Unknown,
            // No side of a product of two numbers is the time.
            (Self::Multiply | Self::Divide, Number(a), Number(b)) => {
                Number(a.combine(b, self, false))
            }
            (_, Number(a), Number(b)) => {
                let short = self.is_short_on_purpose(&a, &b);
                Number(a.combine(b, self, short))
            }
            (Self::Add | Self::Subtract | Self::Shorter, Time(a), Time(b))
            | (Self::Multiply | Self::Divide, Time(a), Number(b))
            | (Self::Multiply, Number(b), Time(a)) => {
                let short = self.is_short_on_purpose(&a, &b);
                Time(a.combine(b, self, short))
            }
            // An elapsed time gives no allowance, so the other side is all of it.
            (Self::Add, Elapsed { .. }, time @ Time(_))
            | (Self::Add, time @ Time(_), Elapsed { .. })
            | (Self::Shorter, _, time @ Time(_))
            | (Self::Shorter | Self::Subtract, time @ Time(_), _) => time,
            (Self::Multiply | Self::Divide, Parameter { index, unit }, Number(b)) => Parameter {
                index,
                unit: unit.map(|unit| self.amount(unit, b.amount)),
            },
            (Self::Subtract, value @ (Elapsed { .. } | Parameter { .. }), _)
            | (Self::Add, value @ Parameter { .. }, _)
            | (Self::Add, _, value @ Parameter { .. }) => value,
            _ => Unknown,
        }
    }
}

/// One constant of the test files.
#[derive(Clone)]
struct Constant<'f> {
    line: usize,
    is_duration: bool,
    initializer: &'f Expr,
    value: Value,
}

/// The constants and the functions that the test files of one member define.
#[derive(Default)]
struct Definitions<'f> {
    constants: ByName<Vec<Constant<'f>>>,
    functions: BTreeSet<String>,
    /// The file that the walk of [`Definitions::of`] is in.
    file: usize,
}

impl<'f> Definitions<'f> {
    fn of(files: &'f [syn::File]) -> Self {
        let mut definitions = Self::default();
        for (file, tree) in files.iter().enumerate() {
            definitions.file = file;
            definitions.visit_file(tree);
        }
        // A constant can use a different constant, so this runs until no value
        // changes. A chain of constants needs at most one run for each constant.
        // Constants with one name can use each other, and their values then
        // change in each run, thus the number of the runs has a limit.
        let constants: usize = definitions
            .constants
            .0
            .values()
            .flat_map(BTreeMap::values)
            .map(Vec::len)
            .sum();
        for _ in 0..=constants {
            if !definitions.evaluate_constants() {
                break;
            }
        }
        definitions
    }

    /// Evaluates each constant one time. Returns true when a value changed.
    fn evaluate_constants(&mut self) -> bool {
        let before = self.constants.clone();
        let mut changed = false;
        for (name, files) in &mut self.constants.0 {
            for (file, constants) in files {
                for constant in constants {
                    let scope = Scope {
                        initializer: Some(constant.initializer),
                        ..Scope::new(&before, *file)
                    };
                    let mut value = scope.evaluate(constant.initializer);
                    if let Value::Time(known) | Value::Number(known) = &mut value {
                        known.short_on_purpose = is_short_on_purpose(name);
                        known.origin = Some(Origin {
                            file: *file,
                            line: constant.line,
                            constant: name.clone(),
                        });
                    }
                    changed |= value != constant.value;
                    constant.value = value;
                }
            }
        }
        changed
    }

    fn add_constant(&mut self, name: &syn::Ident, ty: &Type, initializer: &'f Expr) {
        let constant = Constant {
            line: name.span().start().line,
            is_duration: mentions(ty, "Duration"),
            initializer,
            value: Value::Unknown,
        };
        self.constants
            .entry(self.file, name.to_string())
            .push(constant);
    }
}

impl<'f> Visit<'f> for Definitions<'f> {
    fn visit_item_const(&mut self, node: &'f syn::ItemConst) {
        self.add_constant(&node.ident, &node.ty, &node.expr);
    }

    fn visit_impl_item_const(&mut self, node: &'f syn::ImplItemConst) {
        self.add_constant(&node.ident, &node.ty, &node.expr);
    }

    fn visit_item_static(&mut self, node: &'f syn::ItemStatic) {
        self.add_constant(&node.ident, &node.ty, &node.expr);
    }

    fn visit_signature(&mut self, node: &'f syn::Signature) {
        self.functions.insert(node.ident.to_string());
    }
}

/// True when the type `ty` names `name`, also inside an `Option`.
fn mentions(ty: &Type, name: &str) -> bool {
    struct Finder<'a>(&'a str, bool);
    impl<'ast> Visit<'ast> for Finder<'_> {
        fn visit_path_segment(&mut self, node: &'ast syn::PathSegment) {
            self.1 |= node.ident == self.0;
            visit::visit_path_segment(self, node);
        }
    }
    let mut finder = Finder(name, false);
    finder.visit_type(ty);
    finder.1
}

/// The names that an expression can use, and the values that they have.
struct Scope<'a> {
    constants: &'a ByName<Vec<Constant<'a>>>,
    file: usize,
    locals: BTreeMap<String, Value>,
    /// The initializer of the constant that the scope evaluates.
    initializer: Option<&'a Expr>,
}

impl<'a> Scope<'a> {
    fn new(constants: &'a ByName<Vec<Constant<'a>>>, file: usize) -> Self {
        Self {
            constants,
            file,
            locals: BTreeMap::new(),
            initializer: None,
        }
    }

    /// The value of `expr`, as far as the guard can compute it.
    fn evaluate(&self, expr: &Expr) -> Value {
        match expr {
            Expr::Paren(inner) => self.evaluate(&inner.expr),
            Expr::Group(inner) => self.evaluate(&inner.expr),
            Expr::Reference(inner) => self.evaluate(&inner.expr),
            Expr::Unary(inner) => self.evaluate(&inner.expr),
            Expr::Cast(inner) => self.evaluate(&inner.expr),
            Expr::Try(inner) => self.evaluate(&inner.expr),
            Expr::Lit(literal) => {
                number(&literal.lit).map_or(Value::Unknown, |n| Value::Number(Known::literal(n)))
            }
            Expr::Path(path) => self.evaluate_path(&path.path),
            Expr::Field(field) => match &field.member {
                Member::Named(name) => Value::Unknown.named(&name.to_string()),
                Member::Unnamed(_) => Value::Unknown,
            },
            Expr::Binary(binary) => match Operation::of_operator(&binary.op) {
                Some(operation) => {
                    operation.apply(self.evaluate(&binary.left), self.evaluate(&binary.right))
                }
                None => Value::Unknown,
            },
            Expr::Call(call) => self.evaluate_call(call),
            Expr::MethodCall(call) => self.evaluate_method(call),
            _ => Value::Unknown,
        }
    }

    fn evaluate_path(&self, path: &syn::Path) -> Value {
        let Some(name) = path.segments.last().map(|last| last.ident.to_string()) else {
            return Value::Unknown;
        };
        if path.segments.len() == 1 {
            if let Some(value) = self.locals.get(&name) {
                return value.clone();
            }
        }
        let qualifier = path.segments.iter().rev().nth(1);
        let qualified = is_qualified(
            qualifier
                .map(|segment| segment.ident.to_string())
                .as_deref(),
        );
        let shortest = self
            .constants
            .find(self.file, &name, qualified)
            .into_iter()
            .flatten()
            .filter(|constant| {
                !self
                    .initializer
                    .is_some_and(|own| std::ptr::eq(own, constant.initializer))
            })
            .filter_map(|constant| match &constant.value {
                Value::Time(known) | Value::Number(known) => Some((known.amount, &constant.value)),
                _ => None,
            })
            .min_by(|(a, _), (b, _)| a.total_cmp(b));
        match shortest {
            Some((_, value)) => value.clone(),
            None if name == SHARED_LIMIT => {
                let limit = testwait::EVENT_BOUND.as_secs_f64() * NANOS_PER_SEC;
                Value::Time(Known::literal(limit))
            }
            None => Value::Unknown.named(&name),
        }
    }

    fn evaluate_call(&self, call: &syn::ExprCall) -> Value {
        let Some(name) = callee(&call.func) else {
            return Value::Unknown;
        };
        let argument = || {
            call.args
                .first()
                .map_or(Value::Unknown, |argument| self.evaluate(argument))
        };
        match name.as_str() {
            "now" => Value::Now,
            "Some" | "from" => argument(),
            "new" if qualifier(&call.func).is_some_and(|name| name == "Duration") => {
                let nanos = call
                    .args
                    .last()
                    .map_or(Value::Unknown, |n| self.evaluate(n));
                Operation::Add.apply(argument().times_unit(NANOS_PER_SEC), nanos.times_unit(1.0))
            }
            "from_nanos" => argument().times_unit(1.0),
            "from_micros" => argument().times_unit(NANOS_PER_MICRO),
            "from_millis" => argument().times_unit(NANOS_PER_MILLI),
            "from_secs" | "from_secs_f64" | "from_secs_f32" | "try_from_secs_f64"
            | "try_from_secs_f32" => argument().times_unit(NANOS_PER_SEC),
            "from_mins" => argument().times_unit(60.0 * NANOS_PER_SEC),
            "from_hours" => argument().times_unit(3_600.0 * NANOS_PER_SEC),
            _ => Value::Unknown,
        }
    }

    fn evaluate_method(&self, call: &syn::ExprMethodCall) -> Value {
        let name = call.method.to_string();
        let receiver = self.evaluate(&call.receiver);
        if let (Some(operation), Some(argument)) = (Operation::of_method(&name), call.args.first())
        {
            return operation.apply(receiver, self.evaluate(argument));
        }
        match name.as_str() {
            "elapsed" => Value::Elapsed { unit: None },
            "duration_since" | "saturating_duration_since" | "checked_duration_since" => {
                let from = call
                    .args
                    .first()
                    .map_or(Value::Unknown, |from| self.evaluate(from));
                match Operation::Subtract.apply(receiver, from) {
                    Value::Unknown => Value::Elapsed { unit: None },
                    value => value,
                }
            }
            "as_secs" | "as_secs_f64" | "as_secs_f32" => receiver.in_unit(NANOS_PER_SEC),
            "as_millis" => receiver.in_unit(NANOS_PER_MILLI),
            "as_micros" => receiver.in_unit(NANOS_PER_MICRO),
            "as_nanos" => receiver.in_unit(1.0),
            "clone" | "expect" | "into" | "unwrap" | "unwrap_or" | "unwrap_or_default"
            | "unwrap_or_else" => receiver,
            _ => Value::Unknown,
        }
    }
}

/// The value of a number literal.
fn number(literal: &Lit) -> Option<f64> {
    match literal {
        Lit::Int(int) => int.base10_parse().ok(),
        Lit::Float(float) => float.base10_parse().ok(),
        _ => None,
    }
}

/// The last name of the path that a call names.
fn callee(function: &Expr) -> Option<String> {
    match function {
        Expr::Path(path) => path.path.segments.last().map(|last| last.ident.to_string()),
        _ => None,
    }
}

/// The name before the last name of the path that a call names: `Duration` for
/// `std::time::Duration::new`.
fn qualifier(function: &Expr) -> Option<String> {
    match function {
        Expr::Path(path) => {
            let mut names = path.path.segments.iter().rev();
            names.nth(1).map(|segment| segment.ident.to_string())
        }
        _ => None,
    }
}

/// True for a qualifier that can name a different file.
fn is_qualified(qualifier: Option<&str>) -> bool {
    qualifier.is_some_and(|name| !matches!(name, "Self" | "self"))
}

/// The walk of the test files of one member.
struct Walk<'a> {
    scope: Scope<'a>,
    definitions: &'a Definitions<'a>,
    /// For each function that waits for a parameter: the index of the parameter,
    /// and the nanoseconds of one unit of its argument.
    limits: ByName<BTreeMap<usize, f64>>,
    /// True when this walk added to `limits`.
    grew: bool,
    /// The waits that are too short, by file, line, and constant.
    found: BTreeMap<(usize, usize, Option<String>), (Duration, Role)>,
    /// The last name of each path that the test files use.
    used: BTreeSet<String>,
    file: usize,
    function: String,
    /// True in the condition of an `assert!`.
    asserted: bool,
}

impl<'a> Walk<'a> {
    fn new(definitions: &'a Definitions<'a>, limits: ByName<BTreeMap<usize, f64>>) -> Self {
        Self {
            scope: Scope::new(&definitions.constants, 0),
            definitions,
            limits,
            grew: false,
            found: BTreeMap::new(),
            used: BTreeSet::new(),
            file: 0,
            function: String::new(),
            asserted: false,
        }
    }

    fn evaluate(&self, expr: &Expr) -> Value {
        self.scope.evaluate(expr)
    }

    /// Takes the value of `expr`, which is in a position of a limit.
    fn limit(&mut self, value: Value, expr: &Expr, role: Role) {
        match value {
            Value::Time(known) => self.judge(known, expr.span().start().line, role),
            Value::Parameter {
                index,
                unit: Some(unit),
            } => {
                let parameters = self.limits.entry(self.file, self.function.clone());
                if let std::collections::btree_map::Entry::Vacant(entry) = parameters.entry(index) {
                    entry.insert(unit);
                    self.grew = true;
                }
            }
            Value::Later(time) => self.limit(*time, expr, role),
            _ => {}
        }
    }

    /// Records `known` when it is too short. A time of zero is a look at the
    /// state, not a wait.
    fn judge(&mut self, known: Known, line: usize, role: Role) {
        let minimum = MINIMUM.as_secs_f64() * NANOS_PER_SEC;
        if known.short_on_purpose || known.amount <= 0.0 || known.amount >= minimum {
            return;
        }
        let time = Duration::from_secs_f64(known.amount / NANOS_PER_SEC);
        let key = match known.origin {
            Some(origin) => (origin.file, origin.line, Some(origin.constant)),
            None => (self.file, line, None),
        };
        self.found.entry(key).or_insert((time, role));
    }

    /// Judges by its name each `Duration` constant that no test file uses.
    fn judge_unused_constants(&mut self) {
        let definitions = self.definitions;
        for (name, files) in &definitions.constants.0 {
            if self.used.contains(name) || !has_word(name, &LIMIT_WORDS) {
                continue;
            }
            for constant in files.values().flatten().filter(|c| c.is_duration) {
                if let Value::Time(known) = &constant.value {
                    self.judge(known.clone(), constant.line, Role::Name);
                }
            }
        }
    }

    /// Walks the arguments of a call of `name`, a function of the type or the
    /// module `owner`.
    fn arguments(
        &mut self,
        owner: Option<&str>,
        name: &str,
        arguments: &Punctuated<Expr, Token![,]>,
    ) {
        let waits = has_word(name, &WAIT_WORDS);
        let mut limits = BTreeMap::new();
        for found in self.limits.find(self.file, name, is_qualified(owner)) {
            limits.extend(found);
        }
        let is_product = owner.is_some_and(|owner| !DEADLINE_HOLDERS.contains(&owner))
            && !waits
            && !self.definitions.functions.contains(name);
        for (index, argument) in arguments.iter().enumerate() {
            let role = Role::Argument(name.to_string());
            if let Some(unit) = limits.get(&index) {
                let value = self.evaluate(argument).times_unit(*unit);
                self.limit(value, argument, role);
            } else if waits {
                self.limit(self.evaluate(argument), argument, role);
            }
            if is_product && self.deadline(argument).is_some() {
                // The code under test takes this deadline as an option. Only the
                // sum passes, and the walk still goes into its two parts.
                visit::visit_expr(self, argument);
            } else {
                self.visit_expr(argument);
            }
        }
    }

    /// The time that `expr` adds to a read of the clock, or with `+=` to a
    /// variable that holds one.
    fn deadline<'e>(&self, expr: &'e Expr) -> Option<&'e Expr> {
        let (instant, time) = match expr {
            Expr::Binary(binary) if matches!(binary.op, BinOp::Add(_)) => {
                (&*binary.left, &*binary.right)
            }
            Expr::Binary(binary) if matches!(binary.op, BinOp::AddAssign(_)) => {
                let is_instant = self.evaluate(&binary.left) == Value::Instant;
                return is_instant.then_some(&*binary.right);
            }
            Expr::MethodCall(call) if call.method == "checked_add" => {
                (&*call.receiver, call.args.first()?)
            }
            _ => return None,
        };
        (self.evaluate(instant) == Value::Now).then_some(time)
    }

    /// Walks a function with `block` as its body.
    fn function(&mut self, signature: &syn::Signature, block: &Block) {
        let mut locals = BTreeMap::new();
        let typed = signature.inputs.iter().filter_map(|input| match input {
            FnArg::Typed(typed) => Some(typed),
            FnArg::Receiver(_) => None,
        });
        for (index, input) in typed.enumerate() {
            if let Pat::Ident(pattern) = &*input.pat {
                let name = pattern.ident.to_string();
                locals.insert(name.clone(), parameter(&name, &input.ty, index));
            }
        }
        let locals = std::mem::replace(&mut self.scope.locals, locals);
        let function = std::mem::replace(&mut self.function, signature.ident.to_string());
        self.visit_block(block);
        self.scope.locals = locals;
        self.function = function;
    }
}

/// What the guard knows about the parameter `name` of a function.
fn parameter(name: &str, ty: &Type, index: usize) -> Value {
    if is_short_on_purpose(name) {
        return Value::Unknown;
    }
    if has_word(name, &ELAPSED_WORDS) {
        return Value::Elapsed { unit: None };
    }
    if mentions(ty, "Instant") {
        return Value::Later(Box::new(Value::Parameter {
            index,
            unit: Some(1.0),
        }));
    }
    Value::Parameter {
        index,
        unit: mentions(ty, "Duration").then_some(1.0),
    }
}

impl<'ast> Visit<'ast> for Walk<'_> {
    fn visit_file(&mut self, node: &'ast syn::File) {
        self.scope.file = self.file;
        visit::visit_file(self, node);
    }

    fn visit_item_fn(&mut self, node: &'ast syn::ItemFn) {
        self.function(&node.sig, &node.block);
    }

    fn visit_impl_item_fn(&mut self, node: &'ast syn::ImplItemFn) {
        self.function(&node.sig, &node.block);
    }

    fn visit_trait_item_fn(&mut self, node: &'ast syn::TraitItemFn) {
        if let Some(block) = &node.default {
            self.function(&node.sig, block);
        }
    }

    fn visit_block(&mut self, node: &'ast Block) {
        let locals = self.scope.locals.clone();
        let asserted = std::mem::take(&mut self.asserted);
        visit::visit_block(self, node);
        self.scope.locals = locals;
        self.asserted = asserted;
    }

    fn visit_local(&mut self, node: &'ast syn::Local) {
        let value = node
            .init
            .as_ref()
            .map_or(Value::Unknown, |init| self.evaluate(&init.expr));
        if let Some(init) = &node.init {
            self.visit_local_init(init);
        }
        self.visit_pat(&node.pat);
        let pattern = match &node.pat {
            Pat::Type(typed) => &*typed.pat,
            pattern => pattern,
        };
        if let Pat::Ident(pattern) = pattern {
            let name = pattern.ident.to_string();
            self.scope.locals.insert(name.clone(), value.named(&name));
        }
    }

    fn visit_pat_ident(&mut self, node: &'ast syn::PatIdent) {
        let name = node.ident.to_string();
        let value = Value::Unknown.named(&name);
        self.scope.locals.insert(name, value);
    }

    fn visit_expr(&mut self, node: &'ast Expr) {
        if let Some(time) = self.deadline(node) {
            self.limit(self.evaluate(time), time, Role::Deadline);
        }
        visit::visit_expr(self, node);
    }

    fn visit_expr_path(&mut self, node: &'ast syn::ExprPath) {
        if let Some(last) = node.path.segments.last() {
            self.used.insert(last.ident.to_string());
        }
    }

    fn visit_expr_call(&mut self, node: &'ast syn::ExprCall) {
        self.visit_expr(&node.func);
        self.arguments(
            qualifier(&node.func).as_deref(),
            &callee(&node.func).unwrap_or_default(),
            &node.args,
        );
    }

    fn visit_expr_method_call(&mut self, node: &'ast syn::ExprMethodCall) {
        self.visit_expr(&node.receiver);
        self.arguments(None, &node.method.to_string(), &node.args);
    }

    fn visit_expr_binary(&mut self, node: &'ast syn::ExprBinary) {
        let (smaller, larger) = match node.op {
            BinOp::Lt(_) | BinOp::Le(_) => (&*node.left, &*node.right),
            BinOp::Gt(_) | BinOp::Ge(_) => (&*node.right, &*node.left),
            _ => return visit::visit_expr_binary(self, node),
        };
        if self.asserted
            && matches!(
                self.evaluate(larger),
                Value::Elapsed { .. } | Value::Now | Value::Instant
            )
        {
            // The least time of a run, or a deadline that is in the past.
            return self.visit_expr(larger);
        }
        for (measured, limit) in [(smaller, larger), (larger, smaller)] {
            let value = self.evaluate(limit);
            match self.evaluate(measured) {
                Value::Elapsed { unit: Some(unit) } => {
                    self.limit(value.times_unit(unit), limit, Role::Comparison);
                }
                Value::Elapsed { unit: None } => self.limit(value, limit, Role::Comparison),
                Value::Now => self.limit(value, limit, Role::Deadline),
                _ => {}
            }
        }
        visit::visit_expr_binary(self, node);
    }

    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        let asserts = node
            .path
            .segments
            .last()
            .is_some_and(|last| last.ident == "assert" || last.ident == "debug_assert");
        for (index, expr) in expressions(node.tokens.clone()).iter().enumerate() {
            let asserted = std::mem::replace(&mut self.asserted, asserts && index == 0);
            self.visit_expr(expr);
            self.asserted = asserted;
        }
    }
}

/// The expressions in the body of a macro call.
///
/// A body is a list of expressions, or the statements of a block, or a grammar
/// of its own, such as the arms of `select!`. For the last kind, each part
/// between two separators that is an expression counts, and the guard looks into
/// the groups of each other part.
fn expressions(tokens: TokenStream) -> Vec<Expr> {
    let list = Punctuated::<Expr, Token![,]>::parse_terminated;
    if let Ok(list) = list.parse2(tokens.clone()) {
        return list.into_iter().collect();
    }
    if let Ok(stmts) = Block::parse_within.parse2(tokens.clone()) {
        return vec![Expr::Block(syn::ExprBlock {
            attrs: Vec::new(),
            label: None,
            block: Block {
                brace_token: syn::token::Brace::default(),
                stmts,
            },
        })];
    }

    let mut parts = vec![TokenStream::new()];
    for tree in tokens {
        match &tree {
            TokenTree::Punct(punct) if matches!(punct.as_char(), ',' | ';' | '=' | '>') => {
                parts.push(TokenStream::new());
            }
            _ => {
                if let Some(part) = parts.last_mut() {
                    part.extend([tree]);
                }
            }
        }
    }
    parts
        .into_iter()
        .flat_map(|part| match syn::parse2::<Expr>(part.clone()) {
            Ok(expr) => vec![expr],
            Err(_) => part
                .into_iter()
                .filter_map(|tree| match tree {
                    TokenTree::Group(group) => Some(expressions(group.stream())),
                    _ => None,
                })
                .flatten()
                .collect(),
        })
        .collect()
}
