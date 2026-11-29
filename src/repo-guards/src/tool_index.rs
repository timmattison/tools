//! Guard: each binary the workspace builds has one line in the tool index.
//!
//! The long entry of a tool — what the tool is for, how to run it, how to
//! install it — is in `src/<crate>/README.md`. `README.md` gives each tool one
//! line under `## The tools`, with a link to that file, and that line is the
//! one summary of the tool. A tool missing from the index is a tool nobody
//! finds, and a long entry back in `README.md` is a second copy that drifts.
//!
//! Nothing enforced this before. The omission is spelled as an *absence*, which
//! is why it spread: a crate that nobody remembers to document is born
//! undocumented, and no build step ever says so. Entries also outlived their
//! tools: `tsm` and `claude-usage` kept theirs after they left the workspace.
//!
//! [`audit`] closes that hole. Three design rules make it a real guard rather
//! than a comfortable one:
//!
//! 1. **Enumerate, never allowlist.** The tools come from the binary targets
//!    cargo builds, resolved from [`workspace_lints::members`] and each member's
//!    manifest. A hardcoded list of tool names would make the next new tool
//!    invisible to the guard, which is the exact failure this exists to prevent.
//! 2. **Parse, never text-match.** "`README.md` has an entry for this tool"
//!    names a syntactic category of Markdown, so it is answered with a
//!    Markdown parser. Searching the file for the tool's name instead would
//!    pass on a *mention*, and the index is full of mentions: the line of
//!    `nle` names `beta`, and the line of `prgz` names `prcp`. Delete
//!    either of those tools' own lines and a text search still reports clean —
//!    which is indistinguishable from a guard doing real work.
//! 3. **Refuse rather than shrink.** Everything that could quietly reduce the
//!    audited set — an unreadable index, a `README.md` with no tools section, a
//!    workspace with no binaries, a manifest that moves cargo's target
//!    discovery — is an error rather than a clean verdict. See
//!    [`ToolIndexError`].
//!
//! # The rule
//!
//! [`audit`] reports a [`Violation`] unless each of these holds:
//!
//! 1. Each binary that cargo builds has exactly one entry: a top-level item of
//!    the list under `## The tools`.
//! 2. The entry starts with a link. The text of the link is the name of the
//!    binary, and its target is `src/<crate>/README.md` of the crate that
//!    builds the binary. That file exists.
//! 3. The entry is one paragraph on one source line, with no nested list and
//!    no second block. The line holds at most [`MAX_ENTRY_CHARS`] characters.
//! 4. No entry names a binary that cargo does not build.
//! 5. `## The tools` holds only that list: no heading, no paragraph, no second
//!    list. No other level-2 heading starts with the name of a tool.
//!
//! # One line is a property of the source
//!
//! Rule 3 reads the source range of each item from the offset iterator of
//! `pulldown-cmark`, not only its events. An item whose range, without its
//! trailing blank lines, holds a line break runs past one line. One check thus
//! covers each way that an entry can reach a second line: a lazy continuation
//! line, a soft or a hard line break, and a nested block.
//!
//! # What is not an entry
//!
//! A nested list item is not an entry: the `- To install: …` line under an old
//! entry would otherwise document a tool named `To`. An item of a second list
//! in the section is not an entry either. A tool named in prose, in a code
//! block, or in the line of another tool documents nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs;
use std::io;
use std::ops::Range;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use thiserror::Error;
use toml::Value;

use crate::workspace_lints::{self, parse_manifest, WorkspaceLintsError, CARGO_TOML};

/// The tool index, at the repository root. Each crate keeps its long entry in
/// a file of the same name in its member directory.
const README: &str = "README.md";

/// The `README.md` heading that opens the list of tools. Matched on its prefix,
/// so the heading may carry trailing words without breaking the guard.
const TOOLS_SECTION: &str = "The tools";

/// The manifest table that holds package metadata.
const PACKAGE_KEY: &str = "package";

/// The manifest key naming a package.
const NAME_KEY: &str = "name";

/// The manifest array-of-tables declaring binaries explicitly.
const BIN_KEY: &str = "bin";

/// The `[package]` key that turns cargo's binary auto-discovery on or off.
///
/// This guard models the default discovery rules only. A manifest that changes
/// them is refused rather than guessed at.
const AUTOBINS_KEY: &str = "autobins";

/// The conventional root of a package's one binary.
const SRC_MAIN_RS: &str = "src/main.rs";

/// The directory whose Rust files are each their own binary.
const SRC_BIN: &str = "src/bin";

/// The conventional entry point of a directory-shaped binary
/// (`src/bin/foo/main.rs`).
const MAIN_RS: &str = "main.rs";

/// Rust source extension, used when auto-discovering binary roots.
const RS: &str = "rs";

/// Everything that can stop the audit from reaching a verdict.
///
/// Every variant is a *refusal*. A guard that cannot enumerate the tools must
/// say so loudly, because "every tool is documented" and "I found no tools" are
/// the same sentence to a CI log and only one of them is good news.
#[derive(Debug, Error)]
pub enum ToolIndexError {
    /// The workspace members could not be enumerated, or a member manifest
    /// could not be read or parsed.
    #[error("cannot enumerate the workspace: {0}")]
    Members(#[from] WorkspaceLintsError),

    /// An index file could not be read from disk.
    #[error("cannot read the index {}: {source}", path.display())]
    ReadIndex {
        /// The index that could not be read.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },

    /// The workspace builds no binaries at all.
    #[error(
        "the workspace builds no binaries; refusing to report every tool documented when there are no tools"
    )]
    NoBinaries,

    /// `README.md` has no `## The tools` heading, so the tool index cannot be found.
    #[error(
        "{} has no `## {TOOLS_SECTION}` heading; refusing to audit a README whose tool list cannot be found",
        path.display()
    )]
    NoToolsSection {
        /// The index that lost its tools section.
        path: PathBuf,
    },

    /// A member manifest declares no `package.name`, so its binary cannot be
    /// named.
    #[error("{} declares no `package.name`", path.display())]
    MissingPackageName {
        /// The member manifest.
        path: PathBuf,
    },

    /// A `[[bin]]` entry has no string `name`.
    #[error("`[[bin]]` entry #{index} in {} has no string `name`", path.display())]
    NonStringBinName {
        /// The member manifest.
        path: PathBuf,
        /// Zero-based position of the bad entry.
        index: usize,
    },

    /// A member manifest moves cargo's binary auto-discovery, which this guard
    /// does not model.
    #[error(
        "{} sets `package.{AUTOBINS_KEY}`; this guard models cargo's default binary discovery only, and refuses to guess",
        path.display()
    )]
    AutoDiscoveryOverride {
        /// The member manifest.
        path: PathBuf,
    },

    /// A `src/bin` directory could not be walked.
    #[error("cannot read {}: {source}", path.display())]
    UnreadableBinDir {
        /// The directory that could not be walked.
        path: PathBuf,
        /// The underlying I/O failure.
        source: io::Error,
    },

    /// A member directory is not below the repository root, or its path is not
    /// valid UTF-8, so the guard cannot write the link target of its README.
    #[error(
        "the member directory {} is not a UTF-8 path below the repository root",
        dir.display()
    )]
    UnnamableMember {
        /// The member directory.
        dir: PathBuf,
    },

    /// A discovered binary root has a name that is not valid UTF-8, so it
    /// cannot be compared against an index entry.
    #[error("the binary root {} has a name that is not valid UTF-8", path.display())]
    NonUtf8BinName {
        /// The offending path.
        path: PathBuf,
    },
}

/// The most characters that the one line of an entry can hold, the marker
/// included.
///
/// The guard counts characters, not bytes, so an em dash or an accented letter
/// counts as one.
pub const MAX_ENTRY_CHARS: usize = 200;

/// A kind of Markdown block, as a [`Violation`] names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Block {
    /// A paragraph.
    Paragraph,
    /// A list, ordered or not.
    List,
    /// A heading of any level.
    Heading,
    /// A fenced or an indented code block.
    CodeBlock,
    /// A block quote.
    BlockQuote,
    /// A block of raw HTML.
    HtmlBlock,
    /// A thematic break (`---`).
    ThematicBreak,
    /// A block of a kind that this list does not name.
    Other,
}

impl fmt::Display for Block {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Paragraph => "a paragraph",
            Self::List => "a list",
            Self::Heading => "a heading",
            Self::CodeBlock => "a code block",
            Self::BlockQuote => "a block quote",
            Self::HtmlBlock => "an HTML block",
            Self::ThematicBreak => "a thematic break",
            Self::Other => "a block",
        })
    }
}

/// One way that `README.md` breaks the rule of the tool index.
///
/// Each `line` is the 1-based line of `README.md` where the fault starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Violation {
    /// A binary that cargo builds has no entry under `## The tools`.
    Missing {
        /// The binary with no entry.
        binary: String,
    },
    /// A binary has more than one entry.
    Duplicate {
        /// The binary with more than one entry.
        binary: String,
        /// The line of each entry, in source order.
        lines: Vec<usize>,
    },
    /// An entry does not start with a link.
    NoLink {
        /// The line of the entry.
        line: usize,
    },
    /// The text of the link is not the name of a binary, and the link points to
    /// the README of a crate that builds binaries.
    LinkTextNotTool {
        /// The line of the entry.
        line: usize,
        /// The text of the link.
        text: String,
        /// The binaries that the crate of the target builds, sorted.
        binaries: Vec<String>,
    },
    /// The link names a binary, and it points to a file that is not the README
    /// of the crate that builds that binary.
    WrongTarget {
        /// The line of the entry.
        line: usize,
        /// The binary that the link names.
        binary: String,
        /// The target of the link.
        target: String,
        /// The target that the rule asks for.
        expected: String,
    },
    /// The link points to the README of the crate, and that file does not exist.
    MissingReadme {
        /// The line of the entry.
        line: usize,
        /// The binary that the link names.
        binary: String,
        /// The missing file, relative to the repository root.
        path: String,
    },
    /// The entry names a binary that cargo does not build.
    UnknownTool {
        /// The line of the entry.
        line: usize,
        /// The text of the link.
        name: String,
    },
    /// The entry continues on a second source line: a lazy continuation line,
    /// a hard line break, or a nested block.
    MultiLine {
        /// The line of the entry.
        line: usize,
    },
    /// The line of the entry holds more than [`MAX_ENTRY_CHARS`] characters.
    TooLong {
        /// The line of the entry.
        line: usize,
        /// The number of characters on that line.
        chars: usize,
    },
    /// The entry holds a block other than its one paragraph, for example a
    /// nested list.
    ExtraBlock {
        /// The line of the entry.
        line: usize,
        /// The kind of the first such block.
        block: Block,
    },
    /// `## The tools` holds a block other than its one list of entries.
    StrayBlock {
        /// The line of the block.
        line: usize,
        /// The kind of the block.
        block: Block,
    },
    /// A level-2 heading other than `## The tools` starts with the name of a
    /// tool, as an old long entry did.
    ToolHeading {
        /// The line of the heading.
        line: usize,
        /// The binary that the heading names.
        binary: String,
    },
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing { binary } => {
                write!(f, "`{binary}` has no entry under `## {TOOLS_SECTION}`.")
            }
            Self::Duplicate { binary, lines } => {
                let lines: Vec<String> = lines.iter().map(ToString::to_string).collect();
                write!(
                    f,
                    "`{binary}` has an entry on each of the lines {}. Keep one.",
                    lines.join(", ")
                )
            }
            Self::NoLink { line } => write!(
                f,
                "line {line}: the entry does not start with a link `[<tool>](src/<crate>/README.md)`."
            ),
            Self::LinkTextNotTool {
                line,
                text,
                binaries,
            } => write!(
                f,
                "line {line}: the link text `{text}` is not the name of a binary. Its target is the README of the crate that builds {}.",
                binaries.join(", ")
            ),
            Self::WrongTarget {
                line,
                binary,
                target,
                expected,
            } => write!(
                f,
                "line {line}: the link of `{binary}` points to `{target}`. It must point to `{expected}`."
            ),
            Self::MissingReadme { line, binary, path } => write!(
                f,
                "line {line}: the link of `{binary}` points to `{path}`, and that file does not exist."
            ),
            Self::UnknownTool { line, name } => write!(
                f,
                "line {line}: the entry names `{name}`, and cargo builds no binary of that name."
            ),
            Self::MultiLine { line } => write!(
                f,
                "line {line}: the entry continues on the next line. An entry is one line."
            ),
            Self::TooLong { line, chars } => write!(
                f,
                "line {line}: the entry has {chars} characters. The limit is {MAX_ENTRY_CHARS}."
            ),
            Self::ExtraBlock { line, block } => write!(
                f,
                "line {line}: the entry holds more than one block ({block}). An entry is one paragraph on one line."
            ),
            Self::StrayBlock { line, block } => write!(
                f,
                "line {line}: `## {TOOLS_SECTION}` holds {block} that is not the list of entries. The section holds only that list."
            ),
            Self::ToolHeading { line, binary } => write!(
                f,
                "line {line}: a level-2 heading starts with the tool name `{binary}`. Move the long entry into the README of its crate."
            ),
        }
    }
}

/// The verdict of one audit: how many binaries were examined, and each way
/// that `README.md` breaks the rule of the tool index.
///
/// The remediation text lives here rather than at the call site, so every
/// caller — test, CI job, or CLI — reports the same thing.
#[derive(Debug, Clone)]
pub struct Report {
    /// Number of binary targets the audit enumerated.
    binaries_examined: usize,
    /// Each fault, in the order that [`Report::violations`] gives.
    violations: Vec<Violation>,
}

impl Report {
    /// True when `README.md` obeys the rule of the tool index.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.violations.is_empty()
    }

    /// Each fault that the audit found.
    ///
    /// The faults that have a line come first, in source order. The binaries
    /// with no entry, or with more than one, come after them, in name order.
    #[must_use]
    pub fn violations(&self) -> &[Violation] {
        &self.violations
    }

    /// How many binary targets the audit enumerated.
    ///
    /// A caller should assert this is non-zero: a guard that scans nothing
    /// reports clean for the wrong reason.
    #[must_use]
    pub fn binaries_examined(&self) -> usize {
        self.binaries_examined
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_compliant() {
            return write!(
                f,
                "Checked {} binaries; each has one entry in {README}.",
                self.binaries_examined
            );
        }

        writeln!(
            f,
            "Of {} binaries the workspace builds, {README} breaks the rule of the tool index in {} places:",
            self.binaries_examined,
            self.violations.len()
        )?;
        writeln!(f)?;
        for violation in &self.violations {
            writeln!(f, "- {violation}")?;
        }
        writeln!(f)?;
        write!(
            f,
            "Give each tool one line under `## {TOOLS_SECTION}`: `- [<tool>](src/<crate>/README.md) — <one sentence>`, with at most {MAX_ENTRY_CHARS} characters."
        )
    }
}

/// Audit the tool index of the workspace rooted at `repo_root`.
///
/// Binaries come from [`binaries`]. The index is parsed as Markdown, and a
/// binary is documented when its name is an entry as the module header defines
/// one.
///
/// # Errors
///
/// Returns [`ToolIndexError`] — never a clean [`Report`] — when the workspace
/// or its index cannot be read with confidence: the members cannot be
/// enumerated ([`Members`](ToolIndexError::Members)), the index is unreadable
/// ([`ReadIndex`](ToolIndexError::ReadIndex)), `README.md` has no tools
/// section ([`NoToolsSection`](ToolIndexError::NoToolsSection)), or the
/// workspace builds no binaries ([`NoBinaries`](ToolIndexError::NoBinaries)).
pub fn audit(repo_root: &Path) -> Result<Report, ToolIndexError> {
    let tools = tools(repo_root)?;

    let readme_path = repo_root.join(README);
    let markdown = read_index(&readme_path)?;
    let index =
        Index::parse(&markdown).ok_or(ToolIndexError::NoToolsSection { path: readme_path })?;

    Ok(Report {
        binaries_examined: tools.len(),
        violations: index.violations(&tools, repo_root),
    })
}

/// Every binary name the workspace rooted at `repo_root` builds, sorted and
/// deduplicated.
///
/// Public so a companion test can compare this set against `cargo metadata` —
/// the guard's model of cargo's discovery rules is worth exactly as much as its
/// agreement with cargo, and a binary the guard never enumerates is one it can
/// never report as undocumented.
///
/// # Errors
///
/// Returns [`ToolIndexError`] when the members cannot be enumerated, a member
/// manifest cannot be read or parsed, a manifest moves cargo's binary discovery
/// or omits a name the guard needs, or the workspace builds no binaries at all.
pub fn binaries(repo_root: &Path) -> Result<BTreeSet<String>, ToolIndexError> {
    Ok(tools(repo_root)?.into_keys().collect())
}

/// Each binary name, with the link targets that the rule accepts for it.
type Tools = BTreeMap<String, BTreeSet<String>>;

/// Each binary that the workspace rooted at `repo_root` builds, with the link
/// target of the README of each crate that builds it.
///
/// Two crates can build binaries of the same name, so a binary can have more
/// than one acceptable target.
fn tools(repo_root: &Path) -> Result<Tools, ToolIndexError> {
    let mut tools = Tools::new();
    for dir in workspace_lints::members(repo_root)? {
        let manifest_path = dir.join(CARGO_TOML);
        let manifest = parse_manifest(&manifest_path)?;
        let names = binary_names(&dir, &manifest, &manifest_path)?;
        if names.is_empty() {
            continue;
        }
        let target = readme_target(repo_root, &dir)?;
        for name in names {
            tools.entry(name).or_default().insert(target.clone());
        }
    }

    if tools.is_empty() {
        return Err(ToolIndexError::NoBinaries);
    }
    Ok(tools)
}

/// The link target that rule 2 asks for: the README in the member directory
/// `dir`, relative to `repo_root`, with `/` between the components.
fn readme_target(repo_root: &Path, dir: &Path) -> Result<String, ToolIndexError> {
    let unnamable = || ToolIndexError::UnnamableMember {
        dir: dir.to_path_buf(),
    };
    let relative = dir.strip_prefix(repo_root).map_err(|_| unnamable())?;
    let mut parts = Vec::new();
    for component in relative.components() {
        parts.push(component.as_os_str().to_str().ok_or_else(unnamable)?);
    }
    parts.push(README);
    Ok(parts.join("/"))
}

/// Read one index file, attributing the failure to its path.
fn read_index(path: &Path) -> Result<String, ToolIndexError> {
    fs::read_to_string(path).map_err(|source| ToolIndexError::ReadIndex {
        path: path.to_path_buf(),
        source,
    })
}

/// The binary names one member builds, following cargo's default discovery:
/// every explicit `[[bin]]`, plus `src/main.rs` named for the package, plus
/// each `src/bin/*.rs` and `src/bin/*/main.rs`.
///
/// A path an explicit `[[bin]]` already claims is not discovered a second time,
/// which is what keeps a package that renames its binary from being counted
/// under both names.
fn binary_names(
    dir: &Path,
    manifest: &Value,
    manifest_path: &Path,
) -> Result<Vec<String>, ToolIndexError> {
    let package = manifest.get(PACKAGE_KEY);
    if package.and_then(|table| table.get(AUTOBINS_KEY)).is_some() {
        return Err(ToolIndexError::AutoDiscoveryOverride {
            path: manifest_path.to_path_buf(),
        });
    }

    let mut names = Vec::new();
    let mut claimed = BTreeSet::new();
    if let Some(bins) = manifest.get(BIN_KEY).and_then(Value::as_array) {
        for (index, bin) in bins.iter().enumerate() {
            let name = bin.get(NAME_KEY).and_then(Value::as_str).ok_or(
                ToolIndexError::NonStringBinName {
                    path: manifest_path.to_path_buf(),
                    index,
                },
            )?;
            names.push(name.to_owned());
            if let Some(path) = bin.get("path").and_then(Value::as_str) {
                claimed.insert(path.replace('\\', "/"));
            }
        }
    }

    if dir.join(SRC_MAIN_RS).is_file() && !claimed.contains(SRC_MAIN_RS) {
        names.push(
            package
                .and_then(|table| table.get(NAME_KEY))
                .and_then(Value::as_str)
                .ok_or(ToolIndexError::MissingPackageName {
                    path: manifest_path.to_path_buf(),
                })?
                .to_owned(),
        );
    }

    names.extend(discovered_bin_dir(dir, &claimed)?);
    Ok(names)
}

/// Every binary `src/bin` contributes: one per `*.rs` file, and one per
/// subdirectory holding a `main.rs`.
fn discovered_bin_dir(
    dir: &Path,
    claimed: &BTreeSet<String>,
) -> Result<Vec<String>, ToolIndexError> {
    let bin_dir = dir.join(SRC_BIN);
    if !bin_dir.is_dir() {
        return Ok(Vec::new());
    }

    let entries = fs::read_dir(&bin_dir).map_err(|source| ToolIndexError::UnreadableBinDir {
        path: bin_dir.clone(),
        source,
    })?;

    let mut names = Vec::new();
    for entry in entries {
        let path = entry
            .map_err(|source| ToolIndexError::UnreadableBinDir {
                path: bin_dir.clone(),
                source,
            })?
            .path();

        let (stem, relative) = if path.is_file() && path.extension().is_some_and(|ext| ext == RS) {
            (path.file_stem(), format!("{SRC_BIN}/{}", file_name(&path)?))
        } else if path.is_dir() && path.join(MAIN_RS).is_file() {
            (
                path.file_name(),
                format!("{SRC_BIN}/{}/{MAIN_RS}", file_name(&path)?),
            )
        } else {
            continue;
        };

        if claimed.contains(&relative) {
            continue;
        }
        names.push(
            stem.and_then(|s| s.to_str())
                .ok_or(ToolIndexError::NonUtf8BinName { path: path.clone() })?
                .to_owned(),
        );
    }
    Ok(names)
}

/// The final component of `path` as UTF-8, or a refusal.
fn file_name(path: &Path) -> Result<&str, ToolIndexError> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or(ToolIndexError::NonUtf8BinName {
            path: path.to_path_buf(),
        })
}

/// The depth of the events of each top-level item of the index list: the list
/// opens at depth 0, so its items open at depth 1.
const ITEM_DEPTH: usize = 1;

/// The depth of the direct children of an item. A tight list puts the text of
/// the item here. A loose list puts a paragraph here.
const ITEM_CHILD_DEPTH: usize = 2;

/// The depth of the text of the paragraph of an item in a loose list.
const LOOSE_TEXT_DEPTH: usize = 3;

/// What the guard reads from `README.md`.
struct Index {
    /// Each top-level item of the list under `## The tools`, in source order.
    entries: Vec<Entry>,
    /// Each block of the tools section other than its list: line and kind.
    stray_blocks: Vec<(usize, Block)>,
    /// Each level-2 heading other than the tools heading: line and text.
    headings: Vec<(usize, String)>,
}

/// One top-level item of the list under `## The tools`.
struct Entry {
    /// The line of the marker of the item.
    line: usize,
    /// The number of characters on that line, the marker included.
    chars: usize,
    /// True when the source of the item, without its trailing blank lines,
    /// holds a line break.
    multi_line: bool,
    /// The link that the item starts with, when it starts with one.
    link: Option<Link>,
    /// The first block of the item other than its one paragraph.
    extra_block: Option<Block>,
}

/// The link that an entry starts with.
struct Link {
    /// The text of the link, without its markup.
    text: String,
    /// The target of the link, as written.
    target: String,
}

impl Index {
    /// Parse `markdown`. Returns `None` when it has no `## The tools` heading,
    /// which is a refusal rather than an empty answer — a README that lost its
    /// list would otherwise report every tool undocumented.
    fn parse(markdown: &str) -> Option<Self> {
        let mut scan = Scan::new(markdown);
        for (event, range) in Parser::new_ext(markdown, Options::empty()).into_offset_iter() {
            scan.event(&event, range);
        }
        scan.finish()
    }

    /// Each way that this index breaks the rule for the binaries in `tools`.
    ///
    /// The faults that have a line come first, in source order. The binaries
    /// with no entry or with more than one come after them, in name order.
    fn violations(&self, tools: &Tools, repo_root: &Path) -> Vec<Violation> {
        let mut located = Vec::new();
        let mut lines_of: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for entry in &self.entries {
            entry.check(tools, repo_root, &mut lines_of, &mut located);
        }
        located.extend(
            self.stray_blocks
                .iter()
                .map(|&(line, block)| (line, Violation::StrayBlock { line, block })),
        );
        located.extend(self.headings.iter().filter_map(|(line, text)| {
            tool_at_start(text, tools).map(|binary| {
                (
                    *line,
                    Violation::ToolHeading {
                        line: *line,
                        binary: binary.to_owned(),
                    },
                )
            })
        }));
        located.sort_by_key(|&(line, _)| line);

        let mut violations: Vec<Violation> = located.into_iter().map(|(_, v)| v).collect();
        for binary in tools.keys() {
            match lines_of.get(binary.as_str()) {
                None => violations.push(Violation::Missing {
                    binary: binary.clone(),
                }),
                Some(lines) if lines.len() > 1 => violations.push(Violation::Duplicate {
                    binary: binary.clone(),
                    lines: lines.clone(),
                }),
                Some(_) => {}
            }
        }
        violations
    }
}

impl Entry {
    /// Check this entry against rules 2, 3 and 4, push each fault onto
    /// `found` with its line, and record the line under the binary that the
    /// entry names, for rule 1.
    fn check<'t>(
        &self,
        tools: &'t Tools,
        repo_root: &Path,
        lines_of: &mut BTreeMap<&'t str, Vec<usize>>,
        found: &mut Vec<(usize, Violation)>,
    ) {
        let line = self.line;
        let mut push = |violation| found.push((line, violation));
        if self.multi_line {
            push(Violation::MultiLine { line });
        }
        if self.chars > MAX_ENTRY_CHARS {
            push(Violation::TooLong {
                line,
                chars: self.chars,
            });
        }
        if let Some(block) = self.extra_block {
            push(Violation::ExtraBlock { line, block });
        }

        let Some(link) = &self.link else {
            push(Violation::NoLink { line });
            return;
        };

        if let Some((binary, targets)) = tools.get_key_value(link.text.as_str()) {
            lines_of.entry(binary.as_str()).or_default().push(line);
            if !targets.contains(&link.target) {
                push(Violation::WrongTarget {
                    line,
                    binary: binary.clone(),
                    target: link.target.clone(),
                    expected: targets.first().cloned().unwrap_or_default(),
                });
            } else if !repo_root.join(&link.target).is_file() {
                push(Violation::MissingReadme {
                    line,
                    binary: binary.clone(),
                    path: link.target.clone(),
                });
            }
            return;
        }

        let owners: Vec<String> = tools
            .iter()
            .filter(|(_, targets)| targets.contains(&link.target))
            .map(|(binary, _)| binary.clone())
            .collect();
        if owners.is_empty() {
            push(Violation::UnknownTool {
                line,
                name: link.text.clone(),
            });
        } else {
            push(Violation::LinkTextNotTool {
                line,
                text: link.text.clone(),
                binaries: owners,
            });
        }
    }
}

/// Where the scan stands with respect to the tools section.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Section {
    /// No `## The tools` heading yet.
    Before,
    /// Inside the section.
    Tools,
    /// After the heading that ended the section.
    After,
}

/// The state of one pass over the events of `README.md`.
struct Scan<'a> {
    /// The source, for the line of an event and the source of an item.
    markdown: &'a str,
    /// The number of tags that are open.
    depth: usize,
    /// Where the scan stands with respect to the tools section.
    section: Section,
    /// True when the tools section already has its list.
    list_taken: bool,
    /// True inside the list of the tools section.
    in_list: bool,
    /// The top-level heading that is open: its level, line, and text so far.
    heading: Option<(HeadingLevel, usize, String)>,
    /// The entry that is open.
    entry: Option<EntryScan>,
    /// What the scan found.
    index: Index,
}

impl<'a> Scan<'a> {
    /// A scan of `markdown` before its first event.
    fn new(markdown: &'a str) -> Self {
        Self {
            markdown,
            depth: 0,
            section: Section::Before,
            list_taken: false,
            in_list: false,
            heading: None,
            entry: None,
            index: Index {
                entries: Vec::new(),
                stray_blocks: Vec::new(),
                headings: Vec::new(),
            },
        }
    }

    /// The index, or `None` when the scan found no tools section.
    fn finish(self) -> Option<Index> {
        (self.section != Section::Before).then_some(self.index)
    }

    /// Take one event and the source range it came from.
    fn event(&mut self, event: &Event<'_>, range: Range<usize>) {
        match event {
            Event::Start(tag) => {
                self.start(tag, range);
                self.depth += 1;
            }
            Event::End(tag_end) => {
                self.depth = self.depth.saturating_sub(1);
                self.end(*tag_end);
            }
            Event::Rule => {
                if self.depth == 0 {
                    self.stray(range.start, Block::ThematicBreak);
                } else if let Some(entry) = &mut self.entry {
                    entry.block(self.depth, Block::ThematicBreak);
                }
            }
            Event::Text(text) | Event::Code(text) => {
                if let Some((_, _, heading)) = &mut self.heading {
                    heading.push_str(text);
                }
                if let Some(entry) = &mut self.entry {
                    entry.text(self.depth, text);
                }
            }
            _ => {
                if let Some(entry) = &mut self.entry {
                    entry.content(self.depth, None);
                }
            }
        }
    }

    /// Take the start of `tag`, at the depth before it opens.
    fn start(&mut self, tag: &Tag<'_>, range: Range<usize>) {
        if self.depth == 0 {
            self.top_level_start(tag, range);
            return;
        }
        if let Some(entry) = &mut self.entry {
            entry.start(self.depth, tag);
        } else if self.in_list && self.depth == ITEM_DEPTH && matches!(tag, Tag::Item) {
            self.entry = Some(EntryScan::new(self.markdown, range));
        }
    }

    /// Take the start of a top-level block.
    fn top_level_start(&mut self, tag: &Tag<'_>, range: Range<usize>) {
        if let Tag::Heading { level, .. } = tag {
            let ends_section = matches!(level, HeadingLevel::H1 | HeadingLevel::H2);
            if self.section == Section::Tools {
                if ends_section {
                    self.section = Section::After;
                } else {
                    self.stray(range.start, Block::Heading);
                }
            }
            self.heading = Some((*level, line_at(self.markdown, range.start), String::new()));
            return;
        }
        if self.section != Section::Tools {
            return;
        }
        if matches!(tag, Tag::List(_)) && !self.list_taken {
            self.list_taken = true;
            self.in_list = true;
        } else {
            self.stray(range.start, block_of(tag));
        }
    }

    /// Take the end of a tag, at the depth after it closes.
    fn end(&mut self, tag_end: TagEnd) {
        if let Some(entry) = &mut self.entry {
            if self.depth == ITEM_DEPTH && tag_end == TagEnd::Item {
                let done = self.entry.take().map(EntryScan::finish);
                self.index.entries.extend(done);
            } else {
                entry.end(self.depth, tag_end);
            }
            return;
        }
        if self.depth != 0 {
            return;
        }
        match tag_end {
            TagEnd::Heading(HeadingLevel::H2) => {
                if let Some((_, line, text)) = self.heading.take() {
                    if self.section == Section::Before && text.trim().starts_with(TOOLS_SECTION) {
                        self.section = Section::Tools;
                    } else {
                        self.index.headings.push((line, text));
                    }
                }
            }
            TagEnd::Heading(_) => self.heading = None,
            TagEnd::List(_) => self.in_list = false,
            _ => {}
        }
    }

    /// Record `block`, which starts at `offset`, as a stray block of the tools
    /// section.
    fn stray(&mut self, offset: usize, block: Block) {
        if self.section == Section::Tools {
            self.index
                .stray_blocks
                .push((line_at(self.markdown, offset), block));
        }
    }
}

/// The state of one entry while its events arrive.
struct EntryScan {
    /// What the scan knows of the entry so far.
    entry: Entry,
    /// True once the entry has its one paragraph.
    has_paragraph: bool,
    /// True once the first content of the entry arrived, so a link after it
    /// is not the link that the entry starts with.
    first_seen: bool,
    /// The depth of the link that the entry starts with, while it is open.
    link_depth: Option<usize>,
    /// The target of that link.
    link_target: String,
    /// The text of that link so far.
    link_text: String,
}

impl EntryScan {
    /// An entry whose item spans `range` of `markdown`.
    fn new(markdown: &str, range: Range<usize>) -> Self {
        let source = markdown.get(range.clone()).unwrap_or_default();
        let line_start = markdown
            .get(..range.start)
            .and_then(|before| before.rfind('\n'))
            .map_or(0, |newline| newline + 1);
        let line_end = markdown
            .get(range.start..)
            .and_then(|after| after.find('\n'))
            .map_or(markdown.len(), |newline| range.start + newline);
        let chars = markdown
            .get(line_start..line_end)
            .map_or(0, |line| line.trim_end_matches('\r').chars().count());
        Self {
            entry: Entry {
                line: line_at(markdown, range.start),
                chars,
                multi_line: source.trim_end().contains('\n'),
                link: None,
                extra_block: None,
            },
            has_paragraph: false,
            first_seen: false,
            link_depth: None,
            link_target: String::new(),
            link_text: String::new(),
        }
    }

    /// The entry, once its item closed.
    fn finish(self) -> Entry {
        self.entry
    }

    /// Take the start of `tag` at `depth`.
    fn start(&mut self, depth: usize, tag: &Tag<'_>) {
        if is_inline(tag) {
            let target = match tag {
                Tag::Link { dest_url, .. } => Some(dest_url.as_ref()),
                _ => None,
            };
            self.content(depth, target);
        } else if depth == ITEM_CHILD_DEPTH && matches!(tag, Tag::Paragraph) && !self.has_paragraph
        {
            self.has_paragraph = true;
        } else {
            self.block(depth, block_of(tag));
        }
    }

    /// Take the end of a tag at `depth`.
    fn end(&mut self, depth: usize, tag_end: TagEnd) {
        if tag_end == TagEnd::Link && self.link_depth == Some(depth) {
            self.link_depth = None;
            self.entry.link = Some(Link {
                text: std::mem::take(&mut self.link_text),
                target: std::mem::take(&mut self.link_target),
            });
        }
    }

    /// Take a block of kind `block` that starts at `depth`. A direct child of
    /// the item other than its one paragraph breaks rule 3.
    fn block(&mut self, depth: usize, block: Block) {
        if depth == ITEM_CHILD_DEPTH {
            self.first_seen = true;
            self.entry.extra_block.get_or_insert(block);
        }
    }

    /// Take a text or a code span at `depth`.
    fn text(&mut self, depth: usize, text: &str) {
        if self.link_depth.is_some_and(|link| depth > link) {
            self.link_text.push_str(text);
        }
        self.content(depth, None);
    }

    /// Take inline content at `depth`. `link_target` is the target when the
    /// content is the start of a link.
    ///
    /// Inline content at [`ITEM_CHILD_DEPTH`] is the paragraph of a tight item.
    /// The first inline content of the paragraph decides whether the entry
    /// starts with a link.
    fn content(&mut self, depth: usize, link_target: Option<&str>) {
        if depth == ITEM_CHILD_DEPTH {
            self.has_paragraph = true;
        } else if depth != LOOSE_TEXT_DEPTH {
            return;
        }
        if self.first_seen {
            return;
        }
        self.first_seen = true;
        if let Some(target) = link_target {
            self.link_depth = Some(depth);
            target.clone_into(&mut self.link_target);
        }
    }
}

/// The binary that `heading` starts with, when it starts with the name of one.
///
/// A name is the start of the heading only when no character of a name comes
/// after it, so `aardvark` and `aa-core` do not start with `aa`.
fn tool_at_start<'t>(heading: &str, tools: &'t Tools) -> Option<&'t str> {
    let heading = heading.trim_start();
    tools.keys().map(String::as_str).find(|name| {
        heading
            .strip_prefix(name)
            .is_some_and(|rest| !rest.starts_with(is_name_char))
    })
}

/// True for a character that can be part of the name of a binary.
fn is_name_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_'
}

/// True for a tag that opens inline content rather than a block.
fn is_inline(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::Emphasis
            | Tag::Strong
            | Tag::Strikethrough
            | Tag::Superscript
            | Tag::Subscript
            | Tag::Link { .. }
            | Tag::Image { .. }
    )
}

/// The kind of the block that `tag` opens.
fn block_of(tag: &Tag<'_>) -> Block {
    match tag {
        Tag::Paragraph => Block::Paragraph,
        Tag::List(_) => Block::List,
        Tag::Heading { .. } => Block::Heading,
        Tag::CodeBlock(_) => Block::CodeBlock,
        Tag::BlockQuote(_) => Block::BlockQuote,
        Tag::HtmlBlock => Block::HtmlBlock,
        _ => Block::Other,
    }
}

/// The 1-based line of `markdown` that holds the byte at `offset`.
fn line_at(markdown: &str, offset: usize) -> usize {
    markdown
        .get(..offset)
        .map_or(0, |before| before.matches('\n').count())
        + 1
}
