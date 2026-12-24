//! The one definition of the facts that `crap`, `chf` and `ccviz` share about
//! Claude Code transcripts.
//!
//! The tools must agree on where the store lives and on what a line of a
//! transcript is. `crap` and `chf` must also agree on what a session id is, on
//! where the machine backups live, and on what a compaction is. This crate
//! holds each rule once, so that the definitions cannot drift apart.
#![deny(unsafe_code)]
#![warn(clippy::pedantic)]

use std::collections::HashSet;
use std::ffi::OsStr;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::value::RawValue;

/// Hyphen positions in a canonical UUID.
const HYPHEN_POSITIONS: [usize; 4] = [8, 13, 18, 23];
/// The length of a canonical UUID.
const UUID_LEN: usize = 36;
/// The extension of a transcript file.
const TRANSCRIPT_EXTENSION: &str = ".jsonl";
/// The folder of the store, below `<home>`.
const CLAUDE_DIR: &str = ".claude";
/// The folder of the transcripts, below the store.
const PROJECTS_DIR: &str = "projects";
/// The folder of the machine backups, below `<home>`.
const BACKUPS_DIR: &str = "claude-backups";
/// The end of the name of each backup directory. The label comes before it.
const BACKUP_SUFFIX: &str = "-dot-claude";

const KEY_SUBTYPE: &str = "subtype";
const KEY_IS_COMPACT_SUMMARY: &str = "isCompactSummary";
const KEY_COMPACT_METADATA: &str = "compactMetadata";
const KEY_PRE_TOKENS: &str = "preTokens";
const KEY_UUID: &str = "uuid";
const KEY_CWD: &str = "cwd";
const SUBTYPE_COMPACT_BOUNDARY: &str = "compact_boundary";

/// The rule for a session id: a canonical UUID, 8-4-4-4-12 hex digits, either case.
#[must_use]
pub fn is_valid_session_id(id: &str) -> bool {
    if id.len() != UUID_LEN {
        return false;
    }
    id.bytes().enumerate().all(|(index, byte)| {
        if HYPHEN_POSITIONS.contains(&index) {
            byte == b'-'
        } else {
            byte.is_ascii_hexdigit()
        }
    })
}

/// A session id that obeys the rule. The field is private.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct SessionId(String);

impl SessionId {
    /// Check `id` against the rule. Give `None` when it fails.
    #[must_use]
    pub fn parse(id: &str) -> Option<Self> {
        is_valid_session_id(id).then(|| Self(id.to_string()))
    }

    /// `<uuid>.jsonl` gives the id. Each other name gives `None`.
    #[must_use]
    pub fn from_file_name(name: &OsStr) -> Option<Self> {
        Self::parse(name.to_str()?.strip_suffix(TRANSCRIPT_EXTENSION)?)
    }

    /// The id as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for SessionId {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        if is_valid_session_id(&value) {
            Ok(Self(value))
        } else {
            Err(format!("{value:?} is not a canonical UUID"))
        }
    }
}

impl From<SessionId> for String {
    fn from(id: SessionId) -> Self {
        id.0
    }
}

/// `<home>/.claude/projects`. The one store location of crap, chf and
/// ccviz.
#[must_use]
pub fn projects_dir(home: &Path) -> PathBuf {
    home.join(CLAUDE_DIR).join(PROJECTS_DIR)
}

/// `<home>/claude-backups`. The directory that holds the machine backups.
#[must_use]
pub fn backups_dir(home: &Path) -> PathBuf {
    home.join(BACKUPS_DIR)
}

/// A copy of the `~/.claude` directory of a machine, in [`backups_dir`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Backup {
    /// The name of the backup directory without `-dot-claude`, for example
    /// `alice-work-mac`.
    pub label: String,
    /// The directory of the transcripts, with the layout of [`projects_dir`].
    pub projects: PathBuf,
}

/// The label in `<user>-<host>-dot-claude`. Each other name gives `None`.
///
/// The user and the host can both hold a hyphen, thus the label is never split.
/// The rule only needs one hyphen that has text on both sides.
fn backup_label(name: &str) -> Option<&str> {
    let label = name.strip_suffix(BACKUP_SUFFIX)?;
    label
        .match_indices('-')
        .any(|(at, _)| at > 0 && at + 1 < label.len())
        .then_some(label)
}

/// Whether `path` is a symlink that has no target, for example a link to a
/// volume that is not mounted.
///
/// `symlink_metadata` does not follow the link, thus it sees the link itself.
fn is_dangling_symlink(path: &Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|link| link.file_type().is_symlink())
        && matches!(
            std::fs::metadata(path),
            Err(err) if err.kind() == io::ErrorKind::NotFound
        )
}

/// Whether the `projects` path of a backup `entry` is a directory, or can be
/// one that this account cannot see.
///
/// Only a path that is certainly not a directory gives `false`. A backup that
/// is refused stays in the list, so the caller can report it. A backup whose
/// `entry` or `projects` is a symlink with no target also stays, because its
/// volume can be one that is not mounted. A real directory with no `projects`
/// is not a backup.
fn can_be_directory(entry: &Path, projects: &Path) -> bool {
    match std::fs::metadata(projects) {
        Ok(metadata) => metadata.is_dir(),
        Err(err) if err.kind() == io::ErrorKind::NotFound => {
            is_dangling_symlink(entry) || is_dangling_symlink(projects)
        }
        Err(err) => err.kind() != io::ErrorKind::NotADirectory,
    }
}

/// The machine backups of `home`, in the order of their labels. The one rule of
/// crap and chf.
///
/// A backup is an entry `<user>-<host>-dot-claude` of [`backups_dir`] with a
/// `projects` directory. The function skips each other entry. [`backups_dir`]
/// and each backup can be a symlink. A backup that this account cannot read
/// stays in the list. So does a backup that is a symlink with no target, or
/// whose `projects` is one, for example a link to a volume that is not mounted.
///
/// A `home` with no [`backups_dir`] has no backups, and that is not an error.
///
/// # Errors
///
/// Returns the [`io::Error`] when [`backups_dir`] exists but cannot be listed
/// to its end, for example because this account has no permission, or because
/// it is a symlink to a volume that is not mounted. Thus an empty list always
/// means that there are no backups.
pub fn backups(home: &Path) -> io::Result<Vec<Backup>> {
    let dir = backups_dir(home);
    let entries = match std::fs::read_dir(&dir) {
        Ok(entries) => entries,
        // `symlink_metadata` does not follow a symlink, thus it finds a symlink
        // that has no target.
        Err(err) if err.kind() == io::ErrorKind::NotFound && dir.symlink_metadata().is_err() => {
            return Ok(Vec::new());
        }
        Err(err) => return Err(err),
    };
    let mut backups = Vec::new();
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(label) = name.to_str().and_then(backup_label) else {
            continue;
        };
        let entry_path = entry.path();
        let projects = entry_path.join(PROJECTS_DIR);
        if can_be_directory(&entry_path, &projects) {
            backups.push(Backup {
                label: label.to_string(),
                projects,
            });
        }
    }
    backups.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(backups)
}

/// The top-level pairs of a JSON object, in file order.
struct Pairs<'a>(Vec<(String, &'a RawValue)>);

impl<'de> Deserialize<'de> for Pairs<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PairsVisitor;

        impl<'de> Visitor<'de> for PairsVisitor {
            type Value = Pairs<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut pairs = Vec::new();
                while let Some((key, value)) = map.next_entry::<String, &'de RawValue>()? {
                    pairs.push((key, value));
                }
                Ok(Pairs(pairs))
            }
        }

        deserializer.deserialize_map(PairsVisitor)
    }
}

/// One line of a transcript that parses as a JSON object. The pairs keep file order.
#[derive(Debug)]
pub struct Record<'a> {
    pairs: Vec<(String, &'a RawValue)>,
}

impl<'a> Record<'a> {
    /// Parse one line. A trailing `\n` or `\r\n` is removed first.
    /// A line that is not UTF-8 or not a JSON object gives `None`.
    #[must_use]
    pub fn parse(line: &'a [u8]) -> Option<Self> {
        let text = std::str::from_utf8(line).ok()?;
        let body = text.strip_suffix('\n').unwrap_or(text);
        let body = body.strip_suffix('\r').unwrap_or(body);
        let pairs = serde_json::from_str::<Pairs<'a>>(body).ok()?;
        Some(Self { pairs: pairs.0 })
    }

    /// The top-level pairs, in file order.
    #[must_use]
    pub fn pairs(&self) -> &[(String, &'a RawValue)] {
        &self.pairs
    }

    /// The raw value of the first pair named `key`.
    #[must_use]
    pub fn raw(&self, key: &str) -> Option<&'a RawValue> {
        self.pairs
            .iter()
            .find(|(name, _)| name == key)
            .map(|(_, value)| *value)
    }

    /// The value of `key`, read as `T`. A missing key or a wrong type gives `None`.
    #[must_use]
    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        serde_json::from_str(self.raw(key)?.get()).ok()
    }

    /// Whether the line has a pair named `key`.
    #[must_use]
    pub fn has_key(&self, key: &str) -> bool {
        self.pairs.iter().any(|(name, _)| name == key)
    }

    /// `subtype` is the string `compact_boundary`.
    #[must_use]
    pub fn is_compact_boundary(&self) -> bool {
        self.get::<String>(KEY_SUBTYPE).as_deref() == Some(SUBTYPE_COMPACT_BOUNDARY)
    }

    /// `isCompactSummary` is `true`.
    #[must_use]
    pub fn is_compact_summary(&self) -> bool {
        self.get::<bool>(KEY_IS_COMPACT_SUMMARY) == Some(true)
    }

    /// `compactMetadata.preTokens`, when it is a u64.
    #[must_use]
    pub fn pre_tokens(&self) -> Option<u64> {
        let metadata = self.get::<serde_json::Value>(KEY_COMPACT_METADATA)?;
        metadata.get(KEY_PRE_TOKENS)?.as_u64()
    }

    /// A non-empty string `cwd`. The rule of crap: the first such value of a transcript wins.
    #[must_use]
    pub fn cwd(&self) -> Option<String> {
        self.get::<String>(KEY_CWD).filter(|cwd| !cwd.is_empty())
    }
}

/// What a transcript says about its compactions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompactionFacts {
    /// At least one compact boundary or one compact summary.
    pub compacted: bool,
    /// The count of distinct uuids of the compact boundaries.
    pub compactions: usize,
    /// `preTokens` of the LAST boundary line in file order. `None` when that line has none.
    pub last_pre_tokens: Option<u64>,
}

/// Collects the facts one record at a time, for a caller that reads each line for its own reason.
#[derive(Debug, Default)]
pub struct CompactionTally {
    facts: CompactionFacts,
    boundary_uuids: HashSet<String>,
}

impl CompactionTally {
    /// Add one record to the tally.
    pub fn observe(&mut self, record: &Record<'_>) {
        if record.is_compact_boundary() {
            self.facts.compacted = true;
            if let Some(uuid) = record.get::<String>(KEY_UUID) {
                self.boundary_uuids.insert(uuid);
                self.facts.compactions = self.boundary_uuids.len();
            }
            self.facts.last_pre_tokens = record.pre_tokens();
        }
        if record.is_compact_summary() {
            self.facts.compacted = true;
        }
    }

    /// The facts of the records seen so far.
    #[must_use]
    pub fn facts(&self) -> CompactionFacts {
        self.facts
    }
}

/// The facts of a whole transcript. Lines that do not parse are skipped.
#[must_use]
pub fn compaction_facts(transcript: &[u8]) -> CompactionFacts {
    let mut tally = CompactionTally::default();
    for line in transcript.split_inclusive(|byte| *byte == b'\n') {
        if let Some(record) = Record::parse(line) {
            tally.observe(&record);
        }
    }
    tally.facts()
}
