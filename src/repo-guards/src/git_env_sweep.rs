//! Guard: no source file in this workspace removes a `GIT_` variable by name.
//!
//! A tool that spawns git — or spawns something that runs git — hands the child
//! whatever `GIT_*` variables it inherited. Git obeys those before it obeys the
//! directory the command was pointed at, so a run started from a pre-commit
//! hook aims its children at the repository being committed to. That defect
//! arrived one call site at a time, and each arrival was repaired the same way:
//! a short list of the names somebody had thought of.
//!
//! The crate `childenv` holds the rule that replaces the list, in its two
//! constructors `childenv::command` and `childenv::fixture_command`. It
//! enumerates the process environment and removes every key with the `GIT_`
//! prefix, so a variable git invents next year leaves without anyone editing a
//! file.
//!
//! `clippy.toml` makes that entrance mandatory: it bans a raw `Command::new`, so
//! a spawn that sheds nothing fails the build. This guard refuses the other
//! shape that the ban does not see, a list of names written into `env_remove`.
//!
//! # The rule
//!
//! A call to `env_remove` whose argument holds a string literal starting with
//! `GIT_` is a violation, wherever it appears. That is the shape of a named
//! list, and it is the only shape [`audit`] judges.
//!
//! The shared sweep passes a key it read from the environment, never a literal,
//! so it never trips its own rule. Neither does a removal of a variable that is
//! not git's.
//!
//! # The limit: a name that reaches the call in a binding
//!
//! The matcher reads the argument of the call, so it finds a name only where
//! the call site writes one there. A list of names held in a `const` and
//! applied in a loop hands `env_remove` a binding, and this audit reports that
//! file clean:
//!
//! ```ignore
//! const LEAKED: [&str; 3] = ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE"];
//! for name in LEAKED {
//!     command.env_remove(name);
//! }
//! ```
//!
//! That is the named list in its other spelling, and it is what a person writes
//! who tidies three repeated `env_remove` lines into one loop. The test
//! `the_guard_does_not_see_a_named_list_held_in_a_constant` pins the gap, so a
//! later widening of the matcher is a decision somebody makes rather than a
//! silent change.
//!
//! **The obvious widening was measured, and refused.** The cheap rule is to
//! report an array that holds two or more `GIT_` literals. Measured against
//! this workspace, the audit read 392 files; 25 of them hold two or more `GIT_`
//! string literals, and 14 write those names into an array. All 14 are correct
//! code: the keep-list `childenv::USER_INTENT_GIT_ENVIRONMENT`, the identity
//! names a fixture pins on every command it builds, the probe lists that the
//! hostile-environment tests aim at a decoy repository, the [`EXEMPTIONS`]
//! table below, and the fixtures of this guard's own tests. So the widened rule
//! finds no defect, reports 14 offenders, and needs an allowlist entry for each
//! one. Issue #482 states what that is: "a rule that ships with a 24-file
//! allowlist is a census rather than a guard".
//!
//! To report the loop and stay quiet about the 14, the guard has to resolve a
//! constant to its value. That is dataflow, and #482 rules it out as well: "It
//! stops being a good trade the day it grows toward a dataflow engine."
//!
//! The limit therefore stands, stated rather than repaired. What this guard
//! decides is one thing: no call site passes a `GIT_`-prefixed name to
//! `env_remove` as a literal.
//!
//! # Why a list is the defect rather than a style
//!
//! `~/.claude/HERMETIC-TESTS.md` states it as a rule: strip by prefix, never by
//! a list. A list strips nothing new the day git adds a variable, and from then
//! on it returns the same clean-looking answer as a list that works. Two
//! variables walked through the three-name list this workspace kept copying.
//! `GIT_OBJECT_DIRECTORY` redirects a child's object writes into another
//! repository's store. `GIT_CONFIG_PARAMETERS`, which git exports into every
//! hook, injects arbitrary configuration — `user.email`, `core.bare`,
//! `core.hooksPath` — into the child. Neither names a location, so no amount of
//! adding location names would have caught either.
//!
//! # A keep-list is a different shape, and this guard does not report it
//!
//! `childenv::command` sweeps the same prefix and keeps six names a person
//! states on purpose, which `childenv::USER_INTENT_GIT_ENVIRONMENT` holds. That is not the shape
//! reported here: those names sit in a `const` array and never reach
//! `env_remove`.
//!
//! The difference is more than where the names are written. The staleness of a
//! keep-list runs in the safe direction. A stale strip-list *inherits* the
//! variable git added after it was written, and reports the same clean-looking
//! answer as a list that works. A stale keep-list *sheds* it, so the cost is
//! one setting a user states again rather than one repository a tool writes
//! into by mistake.
//!
//! # Why a lint cannot say this
//!
//! The ban names a constructor, so clippy can state it. A list of names is
//! different. `disallowed-methods` matches a method path and ignores its
//! arguments. The predicate here is about the argument, so clippy
//! can only ban `env_remove` outright, which fires on every legitimate removal
//! of a variable that is not git's.
//!
//! # Parse to fail closed, then match over tokens
//!
//! Each file is parsed with [`syn::parse_file`] first. That is the fail-closed
//! half: a file this guard cannot read as Rust is an error rather than a clean
//! verdict, because "no violation here" and "I never understood this file"
//! print identically. [`syn`] returns an error rather than recovering silently,
//! so nothing is judged on a partial read.
//!
//! The verdict itself is then taken over the file's [`proc_macro2`] token
//! stream. Tokens rather than the syntax tree, for one reason: [`syn`] leaves
//! the body of every macro invocation as an unparsed token stream, so a rule
//! walking the tree alone cannot see an `env_remove` written inside one. The
//! token stream has no such blind spot, and it keeps the property the tree
//! gives — **prose is data**. A `//` comment never becomes a token at all, a
//! doc comment becomes one string literal, and the text inside a string is one
//! token rather than the words it spells. So a file that merely *names*
//! `env_remove("GIT_DIR")` in a sentence is not a violation, which is the
//! failure mode a text search has and this does not.
//!
//! The matched shape is an identifier `env_remove` followed immediately by a
//! parenthesized group. An identifier followed by `!` is a macro invocation and
//! is not matched. The group is then searched, to any depth, for a string
//! literal starting with `GIT_`, so every spelling of the same call reduces to
//! the same answer: a bare literal, a reference to one, or one built by a
//! macro.
//!
//! # The exemptions
//!
//! [`EXEMPTIONS`] names the removals that are deliberate, one per (file,
//! variable) pair rather than per file, so a *new* named removal in an exempt
//! file is still a violation. Each pair states its reason here and at the site
//! it exempts.
//!
//! An exemption that matches nothing is itself reported, through
//! [`Report::unused_exemptions`]. An allowlist nobody prunes is how a guard
//! quietly stops covering the thing it was written for.
//!
//! # Scope is the sibling defect
//!
//! `~/.claude/REGEX-VS-AST.md` names it: a perfect matcher pointed at four of
//! seven directories reports clean for the same reason and with the same
//! silence. So the read set is derived from the workspace manifest, through
//! [`workspace_lints::members`], exactly as the sibling guards derive theirs,
//! and an empty set is an error rather than a clean verdict. A companion test
//! measures that set against the target roots `cargo metadata` reports, so a
//! directory the walk never reaches shows up as a set difference.
//!
//! Within a member, the read set is the Rust cargo compiles, which is not every
//! `.rs` file on disk. Everything under `src` is read, and so is a build
//! script. Under `tests`, `benches` and `examples`, the files at the top are
//! read and a subdirectory is read whole only when it holds a `mod.rs` or a
//! `main.rs` — cargo's own convention for a directory that is a module or a
//! target, rather than one that holds data. A file of a different subdirectory
//! is read when a `mod` declaration of a file already read names it. That
//! declaration can be in an inline module, and a `#[path]` or a `cfg_attr` path
//! can name the file. A declaration in a function body or in a macro body is not
//! followed.
//!
//! That distinction is load-bearing rather than tidy. `src/cdva/tests/fixtures`
//! holds Rust that `cdva` reads as *input*, two files of which are invalid on
//! purpose, so a walk that read every `.rs` file would refuse the whole
//! workspace over a file that cannot spawn anything. Reading them as source
//! would also be wrong in the other direction: a named removal written into a
//! parser fixture is a fixture, not a defect.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use syn::punctuated::Punctuated;
use thiserror::Error;
use walkdir::WalkDir;

use crate::workspace_lints::{self, WorkspaceLintsError};

/// The prefix that makes a variable git's.
///
/// The whole rule, spelled once. A guard that carried a list of names here
/// would be the defect it exists to report.
pub const GIT_ENVIRONMENT_PREFIX: &str = "GIT_";

/// The method whose argument this guard reads.
const ENV_REMOVE: &str = "env_remove";

/// Rust source extension.
const RS: &str = "rs";

/// The member directory cargo compiles the library and the binaries from.
///
/// Read whole. A module under it can sit anywhere, because the 2018 edition
/// spells a module directory without a `mod.rs`, so nothing narrower than the
/// whole tree reaches every file.
const LIBRARY_TREE: &str = "src";

/// The member directories whose top-level Rust files are each a target root.
///
/// A subdirectory of one of these is read whole only when it looks like a module
/// or a target; see [`MODULE_ROOTS`]. In a different subdirectory, only the
/// files that a `mod` declaration names are read.
const TARGET_TREES: [&str; 3] = ["tests", "benches", "examples"];

/// The conventional build script, at the member root.
const BUILD_RS: &str = "build.rs";

/// What a subdirectory of a target tree holds when it is Rust rather than data.
///
/// `mod.rs` makes it a module of a sibling target, and `main.rs` makes it a
/// target of its own. A directory holding neither is data the tests read, unless
/// a `mod` declaration names a file of it.
const MODULE_ROOTS: [&str; 2] = ["mod.rs", "main.rs"];

/// One deliberate removal of a `GIT_` variable by name.
///
/// Keyed on the variable as well as the file, so exempting one removal does not
/// exempt the file that holds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Exemption {
    /// The file, relative to the repository root, spelled with `/` separators.
    pub file: &'static str,
    /// The variable that file removes by name.
    pub variable: &'static str,
    /// Why the removal is deliberate. Stated here and at the site.
    pub reason: &'static str,
}

/// Every removal of a `GIT_` variable by name that is deliberate.
///
/// Both entries are the same decision, made twice: `gitscratch` sweeps the
/// whole prefix and then restates the removal of the two date variables *after*
/// the sweep, so the second guard holds on its own if the sweep is ever edited
/// away. A pinned date would stamp every commit of one run with one identical
/// time, so these two leave rather than get pinned like the four names beside
/// them.
///
/// Public so a test can measure the list against what the repository actually
/// holds. An entry matching nothing is reported by
/// [`Report::unused_exemptions`].
pub const EXEMPTIONS: [Exemption; 2] = [
    Exemption {
        file: "src/gitscratch/src/git.rs",
        variable: "GIT_AUTHOR_DATE",
        reason: "a restated removal after the blanket sweep, so the second guard holds alone",
    },
    Exemption {
        file: "src/gitscratch/src/git.rs",
        variable: "GIT_COMMITTER_DATE",
        reason: "a restated removal after the blanket sweep, so the second guard holds alone",
    },
];

/// Everything that can stop the audit from reaching a verdict.
///
/// Every variant is a *refusal*. A guard that cannot read the workspace must
/// say so loudly, because "nothing removes a git variable by name" and "I
/// looked at nothing" are the same sentence to a CI log, and only one of them
/// is good news.
#[derive(Debug, Error)]
pub enum GitEnvSweepError {
    /// The workspace members could not be enumerated.
    #[error("cannot enumerate the workspace members: {0}")]
    Members(#[from] WorkspaceLintsError),

    /// A member directory could not be walked.
    #[error("cannot walk {} while collecting source files: {source}", dir.display())]
    Walk {
        /// The directory the walk gave up in.
        dir: PathBuf,
        /// The underlying failure.
        source: walkdir::Error,
    },

    /// A target tree could not be listed.
    #[error("cannot list {} while collecting source files: {source}", dir.display())]
    ReadTargetTree {
        /// The directory that could not be listed.
        dir: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },

    /// A workspace member holds no `src` directory.
    #[error(
        "workspace member {} holds no `{LIBRARY_TREE}` directory; this guard models cargo's \
         default layout, so it would read the wrong tree and report clean for the wrong reason",
        dir.display()
    )]
    NoLibraryTree {
        /// The member directory.
        dir: PathBuf,
    },

    /// A source file could not be read from disk.
    #[error("cannot read the source file {}: {source}", path.display())]
    ReadSource {
        /// The file that could not be read.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },

    /// A source file was read but is not valid Rust.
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

    /// The walk found no Rust source at all.
    #[error(
        "found no Rust source under the {members} workspace members; refusing to report a \
         workspace clean when nothing in it was read"
    )]
    NoSourceFiles {
        /// How many member directories were walked.
        members: usize,
    },
}

/// One file that removes at least one `GIT_` variable by name.
#[derive(Debug, Clone)]
pub struct Offender {
    /// The file, relative to the repository root.
    path: PathBuf,
    /// The variables it removes by name, sorted and deduplicated.
    variables: Vec<String>,
}

impl Offender {
    /// The offending file, relative to the repository root.
    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The `GIT_` variables this file removes by name, sorted.
    #[must_use]
    pub fn variables(&self) -> &[String] {
        &self.variables
    }
}

/// The verdict of one audit: what was read, and which files name a `GIT_`
/// variable in a removal.
///
/// The remediation text lives here rather than at the call site, so every
/// caller — test, CI job, or command — reports the same thing.
#[derive(Debug, Clone)]
pub struct Report {
    /// Every file read, relative to the repository root and sorted.
    files: Vec<PathBuf>,
    /// Offending files, sorted by path.
    offenders: Vec<Offender>,
    /// The exemptions that matched a removal actually present in the source.
    applied: BTreeSet<(String, String)>,
}

impl Report {
    /// True when no file removes a `GIT_` variable by name.
    ///
    /// An unused exemption is *not* a compliance failure. It is a fact about
    /// the allowlist rather than about the source, so
    /// [`unused_exemptions`](Self::unused_exemptions) reports it separately and
    /// a caller decides how loudly to say so.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.offenders.is_empty()
    }

    /// The files that remove a `GIT_` variable by name, sorted by path.
    #[must_use]
    pub fn offenders(&self) -> &[Offender] {
        &self.offenders
    }

    /// Every file the audit read, relative to the repository root and sorted.
    ///
    /// A caller compares this against another enumeration of the same
    /// workspace — `cargo metadata`, which needs no model because it is the
    /// build — to prove the walk reaches every file cargo compiles.
    #[must_use]
    pub fn files(&self) -> &[PathBuf] {
        &self.files
    }

    /// How many files the audit read.
    ///
    /// A caller should assert this is non-zero: a guard that reads nothing
    /// reports clean for the wrong reason.
    #[must_use]
    pub fn files_examined(&self) -> usize {
        self.files.len()
    }

    /// The entries of [`EXEMPTIONS`] that matched no removal in the source.
    ///
    /// An exemption that matches nothing has outlived the code it excused. Left
    /// in place it silently widens the guard the day somebody writes that
    /// removal again.
    #[must_use]
    pub fn unused_exemptions(&self) -> Vec<&'static Exemption> {
        EXEMPTIONS
            .iter()
            .filter(|exemption| {
                !self
                    .applied
                    .contains(&(exemption.file.to_owned(), exemption.variable.to_owned()))
            })
            .collect()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.offenders.is_empty() {
            return write!(
                f,
                "Read {} Rust source files; none removes a {GIT_ENVIRONMENT_PREFIX} variable by name.",
                self.files.len()
            );
        }

        writeln!(
            f,
            "{} of {} Rust source files remove a {GIT_ENVIRONMENT_PREFIX} variable by name.",
            self.offenders.len(),
            self.files.len()
        )?;
        writeln!(
            f,
            "A named list strips nothing new the day git adds a variable, and from then on it \
             returns the same clean-looking answer as a list that works."
        )?;
        writeln!(
            f,
            "Build the command with `childenv::command` or `childenv::fixture_command` instead, \
             which remove every key carrying the {GIT_ENVIRONMENT_PREFIX} prefix."
        )?;

        for offender in &self.offenders {
            writeln!(f)?;
            writeln!(
                f,
                "{} removes by name: {}",
                offender.path.display(),
                offender.variables.join(", ")
            )?;
        }

        Ok(())
    }
}

/// Read every Rust source file of the workspace at `repo_root` and report the
/// ones that remove a `GIT_` variable by name.
///
/// # Errors
///
/// Returns [`GitEnvSweepError`] — never a short list — when the workspace
/// cannot be read with confidence: an unenumerable workspace, an unwalkable
/// member directory, an unreadable or unparsable source file, or a walk that
/// finds no Rust at all.
pub fn audit(repo_root: &Path) -> Result<Report, GitEnvSweepError> {
    let files = source_files(repo_root)?;

    let mut offenders = Vec::new();
    let mut applied = BTreeSet::new();

    for relative in &files {
        let named = named_removals(&repo_root.join(relative))?;
        if named.is_empty() {
            continue;
        }

        let key = relative.to_string_lossy().replace('\\', "/");
        let mut variables = Vec::new();
        for variable in named {
            if EXEMPTIONS
                .iter()
                .any(|exemption| exemption.file == key && exemption.variable == variable)
            {
                applied.insert((key.clone(), variable));
                continue;
            }
            variables.push(variable);
        }

        if !variables.is_empty() {
            offenders.push(Offender {
                path: relative.clone(),
                variables,
            });
        }
    }

    Ok(Report {
        files,
        offenders,
        applied,
    })
}

/// Every Rust source file cargo compiles for the workspace members of
/// `repo_root`, relative to `repo_root` and sorted.
///
/// Lifted out of [`audit`] so a test can measure the read set against
/// `cargo metadata` without re-deriving it, which is the only way to tell a
/// guard that found nothing from a guard that looked nowhere.
///
/// # Errors
///
/// Returns [`GitEnvSweepError`] when the members cannot be enumerated, a member
/// holds no `src` directory, a directory cannot be walked or listed, or the
/// walk finds no Rust source.
pub fn source_files(repo_root: &Path) -> Result<Vec<PathBuf>, GitEnvSweepError> {
    let members = workspace_lints::members(repo_root)?;

    let mut files = Vec::new();
    for dir in &members {
        let library = dir.join(LIBRARY_TREE);
        if !library.is_dir() {
            return Err(GitEnvSweepError::NoLibraryTree { dir: dir.clone() });
        }
        read_tree(&library, &mut files)?;

        let build = dir.join(BUILD_RS);
        if build.is_file() {
            files.push(build);
        }

        let mut targets = Vec::new();
        for tree in TARGET_TREES {
            read_target_tree(&dir.join(tree), &mut targets)?;
        }
        follow_modules(&mut targets)?;
        files.append(&mut targets);
    }

    let mut relative: Vec<PathBuf> = files
        .into_iter()
        .map(|path| {
            path.strip_prefix(repo_root)
                .unwrap_or(path.as_path())
                .to_path_buf()
        })
        .collect();
    relative.sort();
    relative.dedup();

    if relative.is_empty() {
        return Err(GitEnvSweepError::NoSourceFiles {
            members: members.len(),
        });
    }

    Ok(relative)
}

/// Append every `.rs` file under `dir`, to any depth.
fn read_tree(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), GitEnvSweepError> {
    for entry in WalkDir::new(dir) {
        let entry = entry.map_err(|source| GitEnvSweepError::Walk {
            dir: dir.to_path_buf(),
            source,
        })?;
        if entry.file_type().is_file() && is_rust(entry.path()) {
            files.push(entry.into_path());
        }
    }
    Ok(())
}

/// Append the Rust of one target tree: the files at the top, and the whole of
/// each subdirectory that holds a [`MODULE_ROOTS`] entry.
///
/// A missing tree is not an error. A crate with no tests has no `tests`
/// directory, and every crate lacks two of the three.
fn read_target_tree(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), GitEnvSweepError> {
    if !dir.is_dir() {
        return Ok(());
    }

    let entries = fs::read_dir(dir).map_err(|source| GitEnvSweepError::ReadTargetTree {
        dir: dir.to_path_buf(),
        source,
    })?;

    for entry in entries {
        let entry = entry.map_err(|source| GitEnvSweepError::ReadTargetTree {
            dir: dir.to_path_buf(),
            source,
        })?;
        let path = entry.path();

        if path.is_dir() {
            if MODULE_ROOTS.iter().any(|root| path.join(root).is_file()) {
                read_tree(&path, files)?;
            }
        } else if is_rust(&path) {
            files.push(path);
        }
    }

    Ok(())
}

/// Append each module file that a file of `files` declares and that the walk of
/// the target trees did not reach.
///
/// Cargo compiles a module file wherever its declaration points, so a file in a
/// subdirectory with no [`MODULE_ROOTS`] entry is Rust when a `#[path]` or a
/// `cfg_attr` path names it, or when it sits in the directory that the 2018
/// edition names after its parent module.
fn follow_modules(files: &mut Vec<PathBuf>) -> Result<(), GitEnvSweepError> {
    let mut seen: BTreeSet<PathBuf> = files.iter().cloned().collect();
    let mut next = 0;
    while let Some(file) = files.get(next).cloned() {
        next += 1;
        for module in declared_modules(&file)? {
            if seen.insert(module.clone()) {
                files.push(module);
            }
        }
    }
    Ok(())
}

/// The module files that `file` declares, as [`modules_of`] finds them.
fn declared_modules(file: &Path) -> Result<Vec<PathBuf>, GitEnvSweepError> {
    let source = fs::read_to_string(file).map_err(|source| GitEnvSweepError::ReadSource {
        path: file.to_path_buf(),
        source,
    })?;
    let parse_error = |source| GitEnvSweepError::ParseSource {
        path: file.to_path_buf(),
        source,
    };
    let parsed = syn::parse_file(&source).map_err(parse_error)?;

    modules_of(file, &parsed.items)
}

/// The module files that the `mod name;` declarations of `items` name, also
/// those in inline modules, to any depth. `items` are items of `file`.
///
/// The walk does not read a function body or a macro body. rustc permits a file
/// module there only with a `#[path]`.
pub(crate) fn modules_of(
    file: &Path,
    items: &[syn::Item],
) -> Result<Vec<PathBuf>, GitEnvSweepError> {
    // One file does not tell if it is a target root, whose modules are beside
    // it, or a module, whose modules are in the directory of its name.
    let beside = file.with_file_name("");
    let below = file.with_extension("");
    let mut modules = Vec::new();
    module_files(
        items,
        std::slice::from_ref(&beside),
        &[beside.clone(), below],
        &mut modules,
    )
    .map_err(|source| GitEnvSweepError::ParseSource {
        path: file.to_path_buf(),
        source,
    })?;
    Ok(modules)
}

/// Append the files that the `mod` declarations of `items` name to `modules`.
///
/// `path_dirs` holds the directories that a `path` attribute starts from, and
/// `dirs` holds the directories of a module with no such attribute.
///
/// A plain `#[path]` replaces the default file of a module. A `cfg_attr` path
/// does not, because a different platform can use the default file. A path
/// names its file, so the first candidate is returned even when no candidate
/// exists, and the read of it then refuses. A default file is returned only
/// when it exists.
fn module_files(
    items: &[syn::Item],
    path_dirs: &[PathBuf],
    dirs: &[PathBuf],
    modules: &mut Vec<PathBuf>,
) -> syn::Result<()> {
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        let plain = module
            .attrs
            .iter()
            .find_map(|attribute| path_attribute(&attribute.meta));
        let mut named: Vec<String> = plain.iter().cloned().collect();
        for attribute in &module.attrs {
            conditional_paths(&attribute.meta, &mut named)?;
        }
        let candidates = |path: &String| -> Vec<PathBuf> {
            path_dirs.iter().map(|dir| dir.join(path)).collect()
        };
        let name = module.ident.to_string();
        let defaults = dirs
            .iter()
            .filter(|_| plain.is_none())
            .map(|dir| dir.join(&name));

        if let Some((_, content)) = &module.content {
            // The path of an inline module is the directory of its modules.
            let inner: Vec<PathBuf> = named.iter().flat_map(candidates).chain(defaults).collect();
            module_files(content, &inner, &inner, modules)?;
            continue;
        }
        for path in &named {
            let found = modules.len();
            modules.extend(candidates(path).into_iter().filter(|file| file.is_file()));
            if modules.len() == found {
                modules.extend(candidates(path).into_iter().next());
            }
        }
        modules.extend(
            defaults
                .flat_map(|dir| [dir.with_extension(RS), dir.join(MODULE_ROOTS[0])])
                .filter(|file| file.is_file()),
        );
    }
    Ok(())
}

/// The file that a `path = "…"` attribute names.
fn path_attribute(meta: &syn::Meta) -> Option<String> {
    let syn::Meta::NameValue(pair) = meta else {
        return None;
    };
    match &pair.value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(path),
            ..
        }) if pair.path.is_ident("path") => Some(path.value()),
        _ => None,
    }
}

/// Append each path that a `cfg_attr` can give, also through a nested
/// `cfg_attr`. The guard does not read the predicate, thus it takes the path of
/// each platform.
fn conditional_paths(meta: &syn::Meta, paths: &mut Vec<String>) -> syn::Result<()> {
    let syn::Meta::List(list) = meta else {
        return Ok(());
    };
    if !list.path.is_ident("cfg_attr") {
        return Ok(());
    }
    let arguments =
        list.parse_args_with(Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)?;
    // The first argument is the predicate.
    for argument in arguments.iter().skip(1) {
        paths.extend(path_attribute(argument));
        conditional_paths(argument, paths)?;
    }
    Ok(())
}

/// True for a Rust source file.
fn is_rust(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == RS)
}

/// The `GIT_` variables `path` removes by name, sorted and deduplicated.
fn named_removals(path: &Path) -> Result<Vec<String>, GitEnvSweepError> {
    let source = fs::read_to_string(path).map_err(|source| GitEnvSweepError::ReadSource {
        path: path.to_path_buf(),
        source,
    })?;

    // The fail-closed half. A file that is not valid Rust is refused rather
    // than read as clean, and `syn` errors rather than recovering silently, so
    // no verdict is taken from a partial read.
    syn::parse_file(&source).map_err(|source| GitEnvSweepError::ParseSource {
        path: path.to_path_buf(),
        source,
    })?;

    let tokens = TokenStream::from_str(&source).map_err(|error| GitEnvSweepError::ParseSource {
        path: path.to_path_buf(),
        source: syn::Error::new(proc_macro2::Span::call_site(), error),
    })?;

    let mut found = BTreeSet::new();
    collect_named_removals(tokens, &mut found);
    Ok(found.into_iter().collect())
}

/// Walk `tokens`, recording every `GIT_` variable removed by name.
///
/// Recursion follows every group, so a call nested in a block, a closure, or
/// the body of a macro invocation is reached the same way a top-level one is.
fn collect_named_removals(tokens: TokenStream, found: &mut BTreeSet<String>) {
    let trees: Vec<TokenTree> = tokens.into_iter().collect();

    for (index, tree) in trees.iter().enumerate() {
        if let TokenTree::Ident(ident) = tree {
            if ident == ENV_REMOVE {
                // An identifier followed immediately by a parenthesized group
                // is a call. `env_remove!(...)` puts a `!` between the two, so
                // a macro of that name is not read as one.
                if let Some(TokenTree::Group(group)) = trees.get(index + 1) {
                    if group.delimiter() == Delimiter::Parenthesis {
                        collect_git_literals(group.stream(), found);
                    }
                }
            }
        }

        if let TokenTree::Group(group) = tree {
            collect_named_removals(group.stream(), found);
        }
    }
}

/// Record every `GIT_`-prefixed string literal in `tokens`, to any depth.
///
/// The whole argument is searched rather than only its first token, so a
/// literal behind a reference, a literal inside a block, or a macro that builds
/// the name is found. That over-matches a call that merely mentions such a
/// literal while removing something else, and that is the safe direction: an
/// over-matching guard fails loudly and gets repaired, while one that under-
/// matches reports clean and stays that way.
///
/// The argument is also the whole of what is read. A name the call site reaches
/// through a `const` or a variable writes no literal here, and the module doc
/// states why that limit stands.
fn collect_git_literals(tokens: TokenStream, found: &mut BTreeSet<String>) {
    for tree in tokens {
        match tree {
            TokenTree::Literal(literal) => {
                if let syn::Lit::Str(text) = syn::Lit::new(literal) {
                    let value = text.value();
                    if value.starts_with(GIT_ENVIRONMENT_PREFIX) {
                        found.insert(value);
                    }
                }
            }
            TokenTree::Group(group) => collect_git_literals(group.stream(), found),
            TokenTree::Ident(_) | TokenTree::Punct(_) => {}
        }
    }
}
