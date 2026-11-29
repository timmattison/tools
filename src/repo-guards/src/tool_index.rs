//! Guard: every binary the workspace builds must appear in the tool index.
//!
//! The long entry of a tool — what the tool is for, how to run it, how to
//! install it — is in `src/<tool>/README.md`. `README.md` gives each tool one
//! line, with a link to that file. A tool missing from the index is a tool
//! nobody finds.
//!
//! Nothing enforced this before. The omission is spelled as an *absence*, which
//! is why it spread: a crate that nobody remembers to document is born
//! undocumented, and no build step ever says so.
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
//!    `sirn` names `portplz`, and the line of `prgz` names `prcp`. Delete
//!    either of those tools' own lines and a text search still reports clean —
//!    which is indistinguishable from a guard doing real work.
//! 3. **Refuse rather than shrink.** Everything that could quietly reduce the
//!    audited set — an unreadable index, a `README.md` with no tools section, a
//!    workspace with no binaries, a manifest that moves cargo's target
//!    discovery — is an error rather than a clean verdict. See
//!    [`ToolIndexError`].
//!
//! # What counts as an entry
//!
//! `README.md` uses two forms, both of which are in service today, so the guard
//! accepts either:
//!
//! - a **top-level list item** under the `## The tools` heading, whose first
//!   word is the tool name (`- zth (zero the hero)`), and
//! - a **level-2 section heading** whose first word is the tool name
//!   (`## zth (zero the hero)`).
//!
//! Nested list items are not entries. The `- To install: …` line under a tool's
//! own entry would otherwise document a tool named `To`.

use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use thiserror::Error;
use toml::Value;

use crate::workspace_lints::{self, parse_manifest, WorkspaceLintsError, CARGO_TOML};

/// The tool index, at the repository root.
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

    /// `README.md` has no `## The tools` heading, so the list index is gone.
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
    /// Each fault, in the order of [`audit`].
    violations: Vec<Violation>,
}

impl Report {
    /// True when `README.md` obeys the rule of the tool index.
    #[must_use]
    pub fn is_compliant(&self) -> bool {
        self.violations.is_empty()
    }

    /// Each fault that the audit found, in the order of [`audit`].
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
    let names = binaries(repo_root)?;

    let readme_path = repo_root.join(README);
    let readme_names =
        readme_entries(&read_index(&readme_path)?).ok_or(ToolIndexError::NoToolsSection {
            path: readme_path.clone(),
        })?;

    Ok(Report {
        binaries_examined: names.len(),
        violations: absent(&names, &readme_names)
            .into_iter()
            .map(|binary| Violation::Missing { binary })
            .collect(),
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
    let mut names = BTreeSet::new();
    for dir in workspace_lints::members(repo_root)? {
        let manifest_path = dir.join(CARGO_TOML);
        let manifest = parse_manifest(&manifest_path)?;
        names.extend(binary_names(&dir, &manifest, &manifest_path)?);
    }

    if names.is_empty() {
        return Err(ToolIndexError::NoBinaries);
    }
    Ok(names)
}

/// The names in `wanted` that `documented` does not hold, in sorted order.
fn absent(wanted: &BTreeSet<String>, documented: &BTreeSet<String>) -> Vec<String> {
    wanted.difference(documented).cloned().collect()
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

/// The tool names `markdown` documents: the first word of every top-level list
/// item under `## The tools`, and the first word of every other level-2
/// heading.
///
/// Returns `None` when the tools section is absent, which is a refusal rather
/// than an empty answer — a README that lost its list would otherwise report
/// every tool undocumented.
fn readme_entries(markdown: &str) -> Option<BTreeSet<String>> {
    let mut names = BTreeSet::new();
    let mut found_section = false;
    let mut in_tools = false;
    let mut heading = None;
    let mut list_depth = 0_usize;
    let mut capturing_item = false;
    let mut buffer = String::new();

    for event in Parser::new_ext(markdown, Options::empty()) {
        match event {
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some(level);
                buffer.clear();
            }
            Event::End(TagEnd::Heading(_)) => {
                if heading == Some(HeadingLevel::H2) {
                    in_tools = buffer.trim().starts_with(TOOLS_SECTION);
                    if in_tools {
                        found_section = true;
                    } else {
                        insert_first_word(&mut names, &buffer);
                    }
                }
                heading = None;
            }
            Event::Start(Tag::List(_)) => list_depth += 1,
            Event::End(TagEnd::List(_)) => list_depth = list_depth.saturating_sub(1),
            Event::Start(Tag::Item) if list_depth == 1 => {
                capturing_item = in_tools;
                buffer.clear();
            }
            Event::End(TagEnd::Item) if list_depth == 1 => {
                if capturing_item {
                    insert_first_word(&mut names, &buffer);
                }
                capturing_item = false;
            }
            Event::Text(text) | Event::Code(text)
                if heading.is_some() || (capturing_item && list_depth == 1) =>
            {
                buffer.push_str(&text);
            }
            _ => {}
        }
    }

    found_section.then_some(names)
}

/// Insert `text`'s first whitespace-separated word, when it has one.
fn insert_first_word(names: &mut BTreeSet<String>, text: &str) {
    if let Some(word) = text.split_whitespace().next() {
        names.insert(word.to_owned());
    }
}
