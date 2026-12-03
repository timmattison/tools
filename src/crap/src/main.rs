//! crap — "Claude, Resume Anywhere Please".
//!
//! Resume a Claude Code session from whatever directory it was originally
//! started in, no matter where you are now. Given a session id, `crap` looks
//! up that session under `~/.claude/projects`, recovers the directory it ran
//! in, changes into it, and re-launches Claude with `--resume <id>`.
//!
//! With `--here`, it instead brings the session to *you*: Claude resolves a
//! `--resume <id>` only against the project folder matching the current working
//! directory, so `crap --here` symlinks the session's transcript into that
//! folder and resumes it as a `--fork-session` (a fresh id), leaving the
//! original transcript untouched. Because the fork only reads that transcript,
//! `--here` works even while the original session is still live in another
//! process. The symlink is removed once the session ends.
//!
//! Every fork gets an id that `crap` knows before Claude starts. A second
//! argument (`crap --here <id> <new-id>`) gives that id. Without it, `crap`
//! generates a UUID v4. Either way the shell function passes the id to
//! `claude --session-id`, and `crap` refuses an id that is not a UUID or that
//! already names a session. When Claude exits, the shell function prints
//! `Resume this fork with: crap <new-id>`, and that command works from any
//! directory. It prints the line only when Claude saved the fork. Claude
//! writes the fork transcript only after the first new input, so a fork that
//! got no input has nothing to resume. The cross-user resume below and
//! `crap --expand <id>` get the same id and the same line.
//!
//! `--here` also accepts a cross-user source
//! (`crap --here <id> --user <name>`): the foreign transcript is *copied* into
//! your own tree instead of symlinked, so nothing is ever linked into another
//! user's home, and the copy is cleaned up the same way the symlink is.
//!
//! With `--expand`, the fork gets the full history of a compacted session.
//! `/compact` keeps the old messages in the transcript, but a resume starts at
//! the last message, follows `parentUuid` back, and stops at the compact
//! boundary, whose `parentUuid` is `null`. Thus `crap` writes an expanded
//! import: a copy of the transcript under a new id, in the project folder where
//! the fork runs, with each boundary and summary removed and the messages
//! linked to the `logicalParentUuid` of the boundary (see [`expand`]). The wire
//! output names the import as the session to resume, and the shell function
//! forks it and removes it as it removes any import, so the function does not
//! change. `crap --here --expand <id>` forks in the current directory, and
//! `crap --expand <id>` forks in the original directory. The original is only
//! read, so `--expand` never refuses a live session. A transcript that `crap`
//! cannot expand stops the run, and no import stays. The size of the expanded
//! history goes to stderr, because it can be larger than the context window.
//!
//! With `--status`, it resumes nothing: it classifies where the session left
//! off — `waiting-for-user`, `busy`, `awaiting-assistant`, or `empty`, inferred
//! from the last conversational turn in the transcript (or the live process's
//! own status when one is attached) — and prints that one scriptable token.
//! `--status <id>` gets the same cross-user discovery as a resume: it honors
//! `--user <name>`, and with no flag falls back self-first to the sibling homes
//! and then to the machine backups, so a session under another account or in a
//! backup is reported without any flag. Status only ever *reads* — a foreign hit
//! is classified in place, never copied or forked, and no tree is written — and a
//! cross-user miss that stepped over an owner-only directory prints the same
//! copy-it-first guidance the resume forms do.
//! Given no id, `--status` instead lists every session recorded for the current
//! directory, each with its state and the times its transcript was started and
//! last written (read from the transcript's own timestamps, not file mtimes).
//! That per-directory listing is inherently the current user's, so it stays
//! current-user-only and ignores `--user`.
//!
//! Each fork that `crap` starts adds one line to a fork log: `forks.jsonl` in
//! the `crap` directory of the data directory of the current user (see
//! [`fork_log`]). That is each `--here` fork, each `--expand` fork, each
//! cross-user resume, and each resume from a backup. The binary writes the line
//! immediately before it prints the fork output, so the line names the source, the
//! fork id, the account that owns the source (or the label of its backup), both
//! directories, and the kind of fork. Claude Code records no link between a fork
//! and its source, so the log is the only record of a fork that `crap` made. A
//! cross-user fork writes to the log of the current user, never into the other
//! home. If the log cannot be written, `crap` shows a warning and continues the
//! fork.
//!
//! With `--forks <id>`, it resumes nothing: it reads the log and lists each
//! fork of the session, with `saved` or `not saved` (the lookup of
//! `--status <fork-id>`), and the chain of sources up to a session that is not
//! a fork. `--scan` adds the forks that the log does not have: older forks,
//! and forks that another tool made. Claude keeps the `uuid` of each line that
//! it copies into a fork, so the scan reads every transcript in the tree of
//! the current user and reports each one that shares a top-level `uuid` with
//! the session (see [`fork_scan`]).
//!
//! A session that belongs to another account is found automatically, with no
//! flag at all: `crap <id>` searches your own tree first (the fast path,
//! unchanged) and, only on a miss, falls back to scanning every sibling home
//! that has run Claude, resuming the first readable match. The lookup is
//! self-first, so an id that exists in two accounts always resolves to your own
//! copy. A foreign hit cannot be resumed in place — the transcript belongs to
//! another user, so a `claude --resume` run by *you* could never find it.
//! Instead, `crap` copies it into your own tree and resumes it as a
//! `--fork-session` (a fresh id) at its original recorded directory: the foreign
//! transcript is only ever read, every write lands under your home, and the
//! transient copy is removed once Claude writes the forked transcript, the same
//! way `--here` cleans up its import (a symlink for a same-user source, a copy
//! for a cross-user one).
//!
//! `--user <name>` forces that cross-user path onto one specific account: it
//! searches only that sibling home's `~/.claude/projects` tree (resolved as
//! `<home>/../<name>`) and skips your own entirely, which is also how you
//! disambiguate an id on purpose. The resume itself is the same copy-and-fork.
//! A `--user` that names your own account is a same-user hit and resumes in
//! place as usual. A `--user` that names no account with a `.claude/projects`
//! tree — a typo, or an account that never ran Claude — fails up front with
//! `INVALID_USER`, listing the accounts you *can* resume from, rather than
//! searching a phantom tree and reporting a misleading "no session found". (An
//! account whose tree is merely unreadable to you is real, not invalid: it
//! resolves, and the owner-only guidance below takes over.)
//!
//! Last, the lookup searches the machine backups: copies of the `~/.claude`
//! directory of other machines, in `~/claude-backups/<user>-<host>-dot-claude`
//! (see [`claude_transcript::backups`]). The order is your own tree, the other
//! accounts, then the backups by label. A backup is an older copy, so a live tree
//! comes before it. A hit in a backup gets the same copy-and-fork as a hit in
//! another account, and the backup is only read. `--user` never searches a
//! backup, and the label of a backup is never used as an account name.
//!
//! A cross-user default resume lands at the session's *original* recorded
//! directory, and refuses rather than silently substituting the current one when
//! that directory is unusable — exactly as a same-user resume already does. If
//! the directory no longer exists the miss is `DIRECTORY_MISSING`; if it exists
//! but cannot be entered from your account (a sealed parent, or a missing search
//! bit) it is `DIRECTORY_UNREADABLE`, kept distinct because "gone" and "sealed"
//! are different facts. Both point you at the escape hatch that works precisely
//! when the recorded directory does not: `crap --here <id>` ignores it and forks
//! in the current directory instead.
//!
//! Scanning another account's tree runs with exactly the privileges `crap` was
//! invoked with, so a project directory it is refused — typically `0o700` and
//! owned by that account, which makes it opaque rather than merely unreadable:
//! it cannot be listed, so whether the session is inside cannot be known — is
//! skipped and *recorded* rather than fatal. One unreadable directory therefore
//! never hides a session that is readable further along. If the id then turns up
//! nowhere readable and at least one directory was skipped, the miss says so:
//! it hedges to "no *readable* session", counts the skipped directories per
//! owning account, and prints copy-paste `sudo -u <user> …` commands that locate
//! the transcript, copy it into the current directory's project folder (the
//! transcript being unreadable, its own recorded directory cannot be known), and
//! resume it with `crap --here <id>`. That is where it stops: `crap` prints the
//! escalation for the user to run and never runs one itself, which a test
//! enforces by allowlisting every program the binary may spawn.
//!
//! Because a binary cannot change its parent shell's working directory (nor see
//! the shell alias that `CRAP_LAUNCHER` can name), the user-facing `crap`
//! command is a shell function installed via `crap --shell-setup`. This binary
//! resolves the session id — printing the original directory to resume from,
//! or (for `--here`, for `--expand`, and for a cross-user hit) importing the
//! transcript into the right project folder and printing what the function
//! should run and clean up.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::exit;

use buildinfo::version_string;
use clap::Parser;
use claude_transcript::{is_valid_session_id, projects_dir};
use colored::Colorize;
use comfy_table::{presets::UTF8_FULL, ContentArrangement, Table};
use serde::Serialize;
use shellsetup::ShellIntegration;

mod expand;
mod fork_log;
mod fork_scan;

/// Exit codes for the different failure conditions.
mod exit_codes {
    /// No session file matched the given id.
    pub const SESSION_NOT_FOUND: i32 = 1;
    /// The session file had no recorded working directory.
    pub const NO_CWD_IN_SESSION: i32 = 2;
    /// The recorded working directory no longer exists.
    pub const DIRECTORY_MISSING: i32 = 3;
    /// The session id was not a valid filename component.
    pub const INVALID_SESSION_ID: i32 = 4;
    /// Shell setup failed.
    pub const SHELL_SETUP_ERROR: i32 = 5;
    /// The user's home directory could not be determined.
    pub const NO_HOME_DIR: i32 = 6;
    /// The session is already running in another process.
    pub const SESSION_ALREADY_RUNNING: i32 = 7;
    /// `--here`, `--expand`, a cross-user resume, or a resume from a backup: the
    /// project folder or the import (a symlink, a copy, or an expanded import)
    /// could not be made, or `--expand` could not read the transcript.
    pub const HERE_LINK_ERROR: i32 = 8;
    /// `--here`: the current working directory could not be determined.
    pub const HERE_PWD_UNAVAILABLE: i32 = 9;
    /// `--here`: the requested new session id already names a transcript.
    pub const NEW_SESSION_ID_EXISTS: i32 = 10;
    /// The recorded working directory exists but cannot be entered from this
    /// account.
    pub const DIRECTORY_UNREADABLE: i32 = 11;
    /// `--user <name>` named a sibling that does not exist, or exists but has no
    /// `.claude/projects` tree — so there is nothing for `--user` to search.
    pub const INVALID_USER: i32 = 12;
    /// `--expand`: the transcript has a compaction that crap cannot undo.
    pub const EXPAND_FAILED: i32 = 13;
}

/// Why a located session transcript could not be resolved to an existing
/// directory. (Id validity is checked separately, before a transcript is even
/// located, so it is not represented here.)
#[derive(Debug)]
enum ResolveError {
    /// The transcript could not be read.
    SessionNotFound,
    /// The session file exists but records no working directory.
    NoCwdInSession,
    /// The recorded working directory no longer exists on disk.
    DirectoryMissing(PathBuf),
    /// The recorded working directory is still there, but this account cannot
    /// enter it — either an ancestor is opaque to us, so even asking about the
    /// directory is refused, or the directory itself lacks the search (`x`) bit
    /// that `cd` needs.
    ///
    /// Deliberately distinct from [`ResolveError::DirectoryMissing`]: we were
    /// *refused*, not told the directory is gone. Reporting "no longer exists"
    /// for a directory that is sitting right there sends the user hunting for
    /// the wrong problem, and treating it as usable would hand the shell
    /// function a `cd` that fails only after `crap` has already exited 0.
    DirectoryUnreadable(PathBuf),
}

/// Returns the `cwd` of one transcript line, or `None` when the line has none.
///
/// A line has a usable `cwd` when it is a JSON object with a non-empty string
/// `cwd`. Blank lines, non-JSON lines, and a `cwd` that is `null`, empty, or
/// not a string give `None`.
fn cwd_of_line(line: &str) -> Option<String> {
    claude_transcript::Record::parse(line.trim().as_bytes())?.cwd()
}

/// Extracts the first non-empty `cwd` value from Claude session JSONL contents.
///
/// Each line is an independent JSON object; the early bookkeeping lines often
/// carry `"cwd": null`, so the first line with a non-empty string `cwd` wins.
/// Non-JSON lines are skipped. Returns `None` if no usable `cwd` is present.
fn extract_cwd(contents: &str) -> Option<String> {
    contents.lines().find_map(cwd_of_line)
}

/// Reads the first non-empty `cwd` that the transcript at `transcript` records.
///
/// The rule per line is the one of [`extract_cwd`] ([`cwd_of_line`]). The
/// function reads line by line and stops at the first hit, because a
/// transcript can reach tens of megabytes and the `cwd` is near its start.
/// Returns `None` when the file cannot be opened or read, or when it records
/// no `cwd`.
fn recorded_cwd(transcript: &Path) -> Option<String> {
    use std::io::BufRead;

    let file = std::fs::File::open(transcript).ok()?;
    std::io::BufReader::new(file)
        .lines()
        .map_while(Result::ok)
        .find_map(|line| cwd_of_line(&line))
}

/// Locates `<session_id>.jsonl` inside any immediate subdirectory of
/// `projects_dir`, returning its full path if found.
fn find_session_file(projects_dir: &Path, session_id: &str) -> Option<PathBuf> {
    let file_name = format!("{session_id}.jsonl");
    for entry in std::fs::read_dir(projects_dir).ok()?.flatten() {
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            let candidate = entry.path().join(&file_name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Who owns a search root.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owner {
    /// The invoking user's own tree. Carries the account name.
    Me(String),
    /// Another account of this machine. Carries the account name.
    Account(String),
    /// A machine backup in `~/claude-backups`. Carries the label, which is not
    /// an account name.
    Backup(String),
    /// The directory of the machine backups, when its list could not be read.
    /// Carries the name of the directory, for example `claude-backups`. The
    /// search never lists it. It records the directory as skipped.
    UnlistedBackups(String),
}

impl Owner {
    /// Whether this is the invoking user's own tree.
    fn is_self(&self) -> bool {
        matches!(self, Owner::Me(_))
    }

    /// The account name, or the label of a backup. The fork log records it as
    /// `source_user`.
    fn name(&self) -> &str {
        match self {
            Owner::Me(name)
            | Owner::Account(name)
            | Owner::Backup(name)
            | Owner::UnlistedBackups(name) => name,
        }
    }

    /// The account name, for a message that names an account. A backup has none.
    fn account(&self) -> Option<&str> {
        match self {
            Owner::Me(name) | Owner::Account(name) => Some(name),
            Owner::Backup(_) | Owner::UnlistedBackups(_) => None,
        }
    }

    /// Whether this is a machine backup, or the directory of the backups when
    /// its list failed.
    fn is_backup(&self) -> bool {
        matches!(self, Owner::Backup(_) | Owner::UnlistedBackups(_))
    }
}

/// One `~/.claude/projects` directory, tagged with who owns it.
///
/// Cross-user discovery searches an ordered list of these roots. The owner lets
/// the resume logic pick "resume in place" (the current user's own session)
/// versus "copy into my tree and fork" (any other owner).
#[derive(Debug, Clone, PartialEq, Eq)]
struct UserProjects {
    /// Who owns the tree.
    owner: Owner,
    /// The `.../.claude/projects` directory.
    projects_dir: PathBuf,
}

/// The current user's own `~/.claude/projects` root ([`Owner::Me`]).
///
/// `home` is passed explicitly rather than read from the environment here, so
/// the mapping stays tempdir-testable; the one place that reads
/// `dirs::home_dir()` is `main`.
fn self_projects(home: &Path) -> UserProjects {
    let user = home
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or_default()
        .to_string();
    UserProjects {
        owner: Owner::Me(user),
        projects_dir: projects_dir(home),
    }
}

/// A sibling user's `~/.claude/projects` root, resolved as `users_parent/name`.
///
/// The owner is [`Owner::Me`] when `name` names the tree of `self_name` (the
/// invoking user), so a `--user` that names the current account is treated as a
/// same-user hit. One home can answer to several names: a case variant on a
/// case-insensitive filesystem (`Tim` for `tim` on the macOS default, or on an
/// ext4 casefold, CIFS or ntfs3 home on Linux), or a symlinked alias. A name
/// compare misses both, and sent such a hit down the cross-user fork path, past
/// the live-session guard of an in-place resume (issue #314). So when the names
/// differ, the two trees are compared on their identity (see [`tree_key`]): the
/// device and the inode, the same key that [`enumerate_user_projects`] dedupes
/// on. A tree that does not exist has no inode, so the compare then falls back
/// to the plain name test. Like [`self_projects`], every input is explicit so
/// the mapping is tempdir-testable.
fn user_projects(users_parent: &Path, name: &str, self_name: &str) -> UserProjects {
    let dir = projects_dir(&users_parent.join(name));
    let is_self = name == self_name
        || tree_key(&dir) == tree_key(&projects_dir(&users_parent.join(self_name)));
    let name = name.to_string();
    UserProjects {
        owner: if is_self {
            Owner::Me(name)
        } else {
            Owner::Account(name)
        },
        projects_dir: dir,
    }
}

/// The identity of one directory tree, which is the same for each name of it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum TreeKey {
    /// The device and the inode of a directory that exists (`st_dev`,
    /// `st_ino`).
    #[cfg(unix)]
    Inode {
        /// The device that holds the directory.
        dev: u64,
        /// The inode of the directory on that device.
        ino: u64,
    },
    /// The canonical path, for a directory that has no inode to read (see
    /// [`canonical_or_verbatim`]).
    Path(PathBuf),
}

/// The identity of the tree at `path`, to find two names of one tree.
///
/// On unix the identity is the device and the inode of the directory, which
/// the filesystem gives each name of it. A canonical path is not sufficient.
/// macOS `realpath` gives the on-disk name of each component, but glibc
/// `realpath` keeps the spelling of each component that is not a symlink. Thus
/// on a case-insensitive Linux home (ext4 casefold, CIFS, ntfs3), `/home/Tim`
/// and `/home/tim` give two canonical paths for one tree.
///
/// When the read of the metadata fails, usually because the tree does not
/// exist, and on a platform with no inode, the identity is the canonical path.
/// Two names of a tree that does not exist then match only when they are the
/// same path.
fn tree_key(path: &Path) -> TreeKey {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(metadata) = std::fs::metadata(path) {
            return TreeKey::Inode {
                dev: metadata.dev(),
                ino: metadata.ino(),
            };
        }
    }
    TreeKey::Path(canonical_or_verbatim(path))
}

/// The canonical form of `path`, falling back to `path` verbatim when it cannot
/// be resolved.
///
/// [`std::fs::canonicalize`] resolves symlinks and `.`/`..` components, but only
/// for a path that actually exists — and the roots this compares include the
/// current user's `~/.claude/projects`, which is frequently absent (they have
/// never run Claude). A failure therefore has to mean "no better answer than the
/// path I was given" rather than "drop this root": two non-existent paths still
/// compare equal when they are literally the same path, which is exactly the
/// self-versus-self case that must dedupe.
fn canonical_or_verbatim(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

/// Every `~/.claude/projects` root worth searching for a no-flag `crap <id>`,
/// ordered self-first for a stable, deterministic scan, with each physical tree
/// appearing exactly once.
///
/// The current user's own entry is always included and comes first, so a
/// self-first search short-circuits on a session the current user already owns
/// before ever reaching into another home — today's fast path, preserved even
/// when the current user has never run Claude (their entry is still root zero).
/// Sibling entries are included only when they actually have a `.claude/projects`
/// directory (an account that never ran Claude is not a search root), and are
/// ordered after self by account name so the result never depends on the order
/// the filesystem happens to list the parent directory in.
///
/// Roots are then deduped on the identity of their `projects_dir` (see
/// [`tree_key`]) rather than on account name, because one home can
/// answer to several names: a symlinked alias (`/Users/me-alias -> /Users/me`),
/// or a `HOME` whose case differs from the on-disk directory on a
/// case-insensitive filesystem. Name comparison misses both, so the same tree
/// would be searched twice and the second copy — self included — would be
/// mislabelled as another user's, sending a hit down the foreign-user fork path
/// for a session the current user already owns. Because self is inserted first
/// and siblings are deduped against self *and* against each other, the surviving
/// entry for any tree is self when self is one of its names, and otherwise the
/// alphabetically first sibling name.
///
/// Every input is explicit (no `home_dir()` read here) so the enumeration is
/// tempdir-testable; the sole env-coupled caller in `main` derives `users_parent`
/// from `home.parent()` and `self_name` from `home.file_name()`.
fn enumerate_user_projects(users_parent: &Path, self_name: &str) -> Vec<UserProjects> {
    let mut others: Vec<UserProjects> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(users_parent) {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                continue;
            };
            let dir = projects_dir(&users_parent.join(name));
            // Only accounts that have actually run Claude are search roots;
            // `is_dir` follows symlinks, so a symlinked home still counts.
            if dir.is_dir() {
                // Foreign by construction, with no alias compare per entry:
                // a sibling that names the tree of self is dropped below.
                others.push(UserProjects {
                    owner: Owner::Account(name.to_string()),
                    projects_dir: dir,
                });
            }
        }
    }
    // Sort the siblings by account name so the order is independent of however
    // the filesystem enumerated the parent directory.
    others.sort_by(|a, b| a.owner.name().cmp(b.owner.name()));

    let mut roots = Vec::with_capacity(others.len() + 1);
    // Self goes in first and unconditionally, claiming the key of its tree, so it
    // stays root zero and is the only entry that can ever be `Owner::Me`. A
    // sibling that names this tree, by the name of self or by an alias, has the
    // same tree key, so the dedupe below drops it.
    let me = user_projects(users_parent, self_name, self_name);
    let mut seen: HashSet<TreeKey> = HashSet::new();
    seen.insert(tree_key(&me.projects_dir));
    roots.push(me);
    for root in others {
        if seen.insert(tree_key(&root.projects_dir)) {
            roots.push(root);
        }
    }
    roots
}

/// The roots to search for `--user <name>`, or the error to print when the named
/// account is not a resumable target.
///
/// `--user` narrows the search to exactly one tree, with none of the self-first
/// fallback that rescues a no-flag miss — so a `<name>` that points at nothing
/// has nowhere else to be found and can only ever surface as a bare "session not
/// found". That is the wrong diagnosis: it sends the user to re-check the id when
/// the account they typed is the thing that is wrong. Making the account check
/// its own outcome, distinct from a session miss, is what lets `main` say so up
/// front.
enum UserRoots {
    /// `<name>` resolved to a real projects tree (possibly owner-only); search it.
    Resolved(Vec<UserProjects>),
    /// `<name>` names no account with a `.claude/projects` tree. Carries the
    /// accounts that DO have one, for the message.
    Invalid {
        /// The `--user` value that did not resolve.
        name: String,
        /// Accounts on this machine that have a `.claude/projects` tree, in
        /// [`enumerate_user_projects`] order (self first, then siblings by name).
        available: Vec<String>,
    },
}

/// Validates a `--user <name>` target against the sibling homes, returning the
/// single root to search or the accounts that *are* resumable when it names none.
///
/// A target counts as resumable exactly when `<name>/.claude/projects` is a
/// directory — the same test [`enumerate_user_projects`] uses to decide a sibling
/// is a search root, so `--user <self>` and `--user <sibling>` agree with the
/// no-flag enumeration and a same-user `--user` stays a valid in-place hit.
///
/// The classification is deliberately four-way, mirroring
/// [`session_dir_from_transcript`], because "the tree is not there" and "the tree
/// is there but sealed to me" are different realities that a plain `is_dir()`
/// (which reports `false` for a path it may not even `stat`) collapses into one
/// wrong answer:
///
/// - `Ok` + directory → a real, readable tree: resolve it.
/// - `PermissionDenied` → the tree, or an ancestor of it, is opaque to us. Only a
///   genuine account with real data can refuse us like that, so this is a *valid*
///   target: resolve it and let the normal search re-hit the refusal, record the
///   owner-only skip, and print the copy-it-first guidance. Calling it "invalid"
///   here would be a lie — the account plainly exists — and would swap the
///   actionable owner-only remedy for a dead end.
/// - `Ok` + not a directory (a stray file at that name), or any other error
///   (`NotFound` and the rest) → there is no tree to search and none we were
///   merely refused: the account is not a resumable target.
fn resolve_user_roots(users_parent: &Path, name: &str, self_name: &str) -> UserRoots {
    let root = user_projects(users_parent, name, self_name);
    match std::fs::metadata(&root.projects_dir) {
        // A real, readable projects tree: the ordinary cross-user (or same-user)
        // target.
        Ok(meta) if meta.is_dir() => UserRoots::Resolved(vec![root]),
        // Refused before we could learn anything — an ancestor is owner-only.
        // Being locked out is proof the account is real, not proof it is absent,
        // so treat it as valid and defer to the search's owner-only handling.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            UserRoots::Resolved(vec![root])
        }
        // Absent, or something that is not a directory sitting at the name: no
        // tree to search and none we were refused. Report the accounts that *are*
        // resumable, best-effort, from the same sibling scan the no-flag path uses.
        Ok(_) | Err(_) => UserRoots::Invalid {
            name: name.to_string(),
            available: enumerate_user_projects(users_parent, self_name)
                .into_iter()
                .filter_map(|root| root.owner.account().map(str::to_string))
                .collect(),
        },
    }
}

/// The message body for a `--user <name>` that names no resumable account,
/// carried as plain text with the caller colorizing the `Error:` prefix — like
/// every other formatter in this file — so the mapping stays unit-testable
/// without spawning a subprocess.
///
/// The headline names the bad `<name>`; the detail then either lists the accounts
/// that *do* have a projects tree (one per line under the same hanging indent the
/// other multi-account messages use) or, when none do, says so plainly rather
/// than printing an empty list under a heading that promises entries. No `sudo`
/// remedy appears here: this is "you named the wrong account", not "the account's
/// data is sealed" — that guidance belongs to the owner-only path, which a
/// `PermissionDenied` target reaches instead of this one.
fn format_invalid_user(name: &str, available: &[String]) -> String {
    /// The hanging indent that aligns a detail line under the `Error:` prefix,
    /// matching every other multi-line message in this binary.
    const INDENT: &str = "       ";
    /// Account names are indented one step further so they read as a list under
    /// the heading rather than as prose.
    const ITEM_INDENT: &str = "         ";

    let mut out =
        format!("--user '{name}' does not name an account with a Claude projects tree.\n");
    if available.is_empty() {
        // Nothing to point them at: neither our own tree nor any sibling home has
        // ever run Claude, so there is no resumable account to suggest instead.
        out.push_str(&format!(
            "{INDENT}no account on this machine has a Claude projects tree to resume from.\n"
        ));
    } else {
        out.push_str(&format!(
            "{INDENT}accounts you can resume from with --user:\n"
        ));
        for account in available {
            out.push_str(&format!("{ITEM_INDENT}{account}\n"));
        }
    }
    out
}

/// A project directory the scan could not enter, tagged with the account that
/// owns the tree it was found in.
///
/// A cross-user scan reaches into other people's homes, where a `0o700` project
/// directory is completely opaque to us: we cannot list it, and we cannot tell
/// whether the session we are hunting for is sitting inside it. That is a
/// materially different answer from "the id is not on this machine", and the
/// difference is only actionable if the scan remembers *which* directories it
/// could not see and *whose* they were — the user name is what turns a dead end
/// into a remedy the caller can name ("resume it as that account"). Carrying the
/// pair together means the miss itself contains everything guidance needs, so no
/// caller has to re-walk the tree to work out what it was denied.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SkippedDir {
    /// The owner of the `~/.claude/projects` tree the directory belongs to.
    owner: Owner,
    /// The directory itself, unreadable to the invoking user.
    dir: PathBuf,
}

/// The outcome of searching an ordered list of roots for a session id.
#[derive(Debug)]
enum FoundSession {
    /// The transcript, and the root it came from, which carries its owner.
    Found {
        /// The `<id>.jsonl` transcript that matched.
        path: PathBuf,
        /// The root it was found under, which carries its owner.
        root: UserProjects,
    },
    /// The id was not found in any *readable* location under the searched roots.
    ///
    /// This is deliberately not a bare unit variant: a miss on a cross-user scan
    /// is only half an answer until you also know what the scan was not allowed
    /// to look at, so the variant carries the owner-only directories it stepped
    /// over. An empty `skipped` therefore means "the id genuinely is not here",
    /// while a non-empty one means "not in anything I could read" — and the
    /// caller can say so instead of asserting a certainty it does not have.
    NotFound {
        /// The owner-only directories skipped during the scan, in scan order.
        skipped: Vec<SkippedDir>,
    },
}

/// Searches an ordered list of roots for a session id, first match winning, and
/// records every directory it was refused.
///
/// Roots are searched in order and the search short-circuits on the first match,
/// so a self-first ordering makes a session the current user already owns always
/// win, and a hit is tagged with the root it came from (hence its owning user
/// and whether it is the current user's own tree).
///
/// The per-root inner loop is spelled out here rather than delegated to
/// [`find_session_file`] because that function answers a strictly smaller
/// question: it can only say "no `<id>.jsonl` here", collapsing "I looked and it
/// is absent" together with "I was not allowed to look". Across users those are
/// different answers. A `0o700` project directory owned by another account is
/// completely opaque without `sudo` — we cannot list it, and we cannot say
/// whether the session is inside — and `crap` must never run `sudo` itself: it
/// searches other homes with exactly the privileges it was invoked with, and
/// escalating on the user's behalf is not its call to make. Given that, the only
/// useful thing it can do with a refusal is remember it, so a miss can tell the
/// user precisely what it could not see and let them decide. Hence a
/// `PermissionDenied` probe becomes a [`SkippedDir`] tagged with the root's
/// user; every other IO error stays ignored, since a vanished or malformed entry
/// says nothing the user could act on.
///
/// A root whose `projects_dir` cannot even be listed is the same failure one
/// level up, and is recorded as a single skip naming the root itself. For a
/// backup root, each error of that listing counts, not only `PermissionDenied`.
/// An [`Owner::UnlistedBackups`] root is always recorded as skipped, and the
/// search does not read it, because the list of backups already failed.
fn find_session_across(roots: &[UserProjects], id: &str) -> FoundSession {
    let file_name = format!("{id}.jsonl");
    let mut skipped = Vec::new();
    for root in roots {
        if matches!(root.owner, Owner::UnlistedBackups(_)) {
            skipped.push(SkippedDir {
                owner: root.owner.clone(),
                dir: root.projects_dir.clone(),
            });
            continue;
        }
        let entries = match std::fs::read_dir(&root.projects_dir) {
            Ok(entries) => entries,
            // A backup can fail in other ways, for example a symlink to a volume
            // that is not mounted. The user can act on each of them.
            Err(err)
                if err.kind() == std::io::ErrorKind::PermissionDenied || root.owner.is_backup() =>
            {
                skipped.push(SkippedDir {
                    owner: root.owner.clone(),
                    dir: root.projects_dir.clone(),
                });
                continue;
            }
            Err(_) => continue,
        };
        for entry in entries.flatten() {
            if !entry.file_type().is_ok_and(|t| t.is_dir()) {
                continue;
            }
            let dir = entry.path();
            let candidate = dir.join(&file_name);
            match std::fs::metadata(&candidate) {
                Ok(meta) if meta.is_file() => {
                    return FoundSession::Found {
                        path: candidate,
                        root: root.clone(),
                    };
                }
                Err(err) if err.kind() == std::io::ErrorKind::PermissionDenied => {
                    skipped.push(SkippedDir {
                        owner: root.owner.clone(),
                        dir,
                    });
                }
                // A non-file `<id>.jsonl`, or any other IO error, is a plain
                // miss: nothing here the user could be told to act on.
                Ok(_) | Err(_) => {}
            }
        }
    }
    FoundSession::NotFound { skipped }
}

/// The "where I looked" detail lines for a not-found session, indented to hang
/// under the `Error:` line that precedes them.
///
/// The first root is named in full — on the no-flag path that is always the
/// current user's own tree, and on the `--user <name>` path it is the only root
/// there is — because it is the one location the user can act on. Any remaining
/// roots collapse into one count for the accounts and one count for the backups,
/// deliberately *without* their names: the automatic cross-user fallback searches
/// every sibling home that has ever run Claude, so naming them would turn a
/// mistyped id on a shared machine into a roster of who else has an account
/// there. A count of zero gets no line. The block is therefore never more than
/// three lines, however many roots were searched.
///
/// Returns an empty string for an empty root list. No caller can produce one
/// (the current user is always root zero), but keeping the function total means
/// the not-found path can never print a dangling `Error:` with a stray indent.
fn format_searched_roots(roots: &[UserProjects]) -> String {
    /// The hanging indent that aligns a detail line under the `Error:` prefix.
    const INDENT: &str = "       ";

    let Some(first) = roots.first() else {
        return String::new();
    };
    let mut lines = format!("{INDENT}looked under {}\n", first.projects_dir.display());
    let rest = roots.iter().skip(1);
    let backups = rest.clone().filter(|root| root.owner.is_backup()).count();
    let accounts = rest.count() - backups;
    if accounts > 0 {
        let noun = if accounts == 1 { "account" } else { "accounts" };
        lines.push_str(&format!(
            "{INDENT}…and {accounts} other {noun} on this machine\n"
        ));
    }
    if backups > 0 {
        let noun = if backups == 1 {
            "directory"
        } else {
            "directories"
        };
        lines.push_str(&format!("{INDENT}…and {backups} backup {noun}\n"));
    }
    lines
}

/// The most backup paths that [`format_unreadable_backups`] names.
const MAX_UNREADABLE_BACKUPS_NAMED: usize = 10;

/// The lines for a miss that could not read part of the machine backups,
/// indented to hang under the `Error:` line.
///
/// Returns an empty string when no backup directory was skipped. It names no
/// `sudo` command: the user owns the backups, and a backup label is not an
/// account. A backup that a root account made can hold hundreds of sealed
/// folders, thus the list stops after [`MAX_UNREADABLE_BACKUPS_NAMED`] paths.
fn format_unreadable_backups(skipped: &[SkippedDir]) -> String {
    /// The hanging indent that aligns a detail line under the `Error:` prefix.
    const INDENT: &str = "       ";

    let dirs: Vec<&SkippedDir> = skipped.iter().filter(|dir| dir.owner.is_backup()).collect();
    if dirs.is_empty() {
        return String::new();
    }
    let (noun, verb) = if dirs.len() == 1 {
        ("directory", "cannot be read and was skipped")
    } else {
        ("directories", "cannot be read and were skipped")
    };
    let mut out = format!("{INDENT}{} {noun} of your backups {verb}:\n", dirs.len());
    for dir in dirs.iter().take(MAX_UNREADABLE_BACKUPS_NAMED) {
        out.push_str(&format!("{INDENT}  {}\n", dir.dir.display()));
    }
    if dirs.len() > MAX_UNREADABLE_BACKUPS_NAMED {
        out.push_str(&format!(
            "{INDENT}  …and {} more\n",
            dirs.len() - MAX_UNREADABLE_BACKUPS_NAMED
        ));
    }
    out
}

/// The actionable guidance for a miss whose scan was refused entry to owner-only
/// project directories, indented to hang under the `Error:` line.
///
/// Returns an empty string when nothing was skipped, so the not-found path can
/// print it unconditionally: a genuine "that id is not on this machine" gains
/// nothing, and a caller never has to branch on the shape of the miss. It reads
/// only the skipped directories of an account. A skipped backup directory has no
/// account, thus [`format_unreadable_backups`] reports it.
///
/// The guidance stops at *telling the user what to run*. `crap` searches other
/// homes with exactly the privileges it was invoked with, and reading a `0o700`
/// directory owned by someone else needs more than that — but escalating on the
/// user's behalf is not a tool's call to make, so `crap` never runs `sudo`
/// itself. Printing the exact commands is the most it can do and still leave the
/// decision (and the audit trail) with the person at the keyboard.
///
/// Every account with skipped directories gets a count line, in scan order, so
/// nobody has to guess how much of the machine was opaque. The remedy that
/// follows is keyed on the *first* such account — one worked example beats four
/// near-identical ones — and names that account explicitly whenever there is more
/// than one, so the reader can tell which of the counts above the commands are
/// for.
///
/// The remedy anchors on `pwd` rather than on the session's own recorded
/// directory for the reason the guidance exists at all: the transcript is
/// unreadable, so the directory recorded inside it cannot be known. The current
/// directory is the one location that is both knowable and almost certainly what
/// the user wants — they typed the id while standing where they intend to work —
/// so the copy lands in that directory's project folder and the trailing
/// `crap --here <id>` picks it straight back up.
fn format_owner_only_guidance(
    session_id: &str,
    roots: &[UserProjects],
    skipped: &[SkippedDir],
    pwd: &Path,
) -> String {
    /// The hanging indent that aligns a detail line under the `Error:` prefix.
    const INDENT: &str = "       ";
    /// Commands are indented one step further so they read as a copy-paste block
    /// rather than as prose.
    const COMMAND_INDENT: &str = "         ";

    // Only an account can get a `sudo -u` command. A backup label is not one.
    let accounts: Vec<(&str, &SkippedDir)> = skipped
        .iter()
        .filter_map(|dir| dir.owner.account().map(|account| (account, dir)))
        .collect();
    let Some(&(owner, first)) = accounts.first() else {
        return String::new();
    };

    // Count per account, keeping first-seen (scan) order: the roots were searched
    // in a deliberate order (self first, then siblings by name), and reporting in
    // that same order keeps the message stable run to run.
    let mut counts: Vec<(&str, usize)> = Vec::new();
    for &(account, _) in &accounts {
        match counts.iter_mut().find(|(user, _)| *user == account) {
            Some((_, count)) => *count += 1,
            None => counts.push((account, 1)),
        }
    }

    let mut out = String::new();
    for &(user, count) in &counts {
        let (noun, verb) = if count == 1 {
            ("project dir", "is owner-only and was skipped")
        } else {
            ("project dirs", "are owner-only and were skipped")
        };
        out.push_str(&format!(
            "{INDENT}{count} {noun} under user '{user}' {verb}.\n"
        ));
    }

    out.push_str(&format!(
        "{INDENT}if the session is in one of those, crap cannot read it — and crap never\n"
    ));
    if counts.len() > 1 {
        out.push_str(&format!(
            "{INDENT}runs sudo itself. copy it into your own tree first — for user '{owner}',\n\
             {INDENT}for example:\n"
        ));
    } else {
        out.push_str(&format!(
            "{INDENT}runs sudo itself. copy it into your own tree first, for example:\n"
        ));
    }

    // Search the owning account's whole tree, since which project folder holds
    // the session is exactly what could not be seen. The root is looked up by
    // account name; a skipped directory always came from a root, so the lookup
    // cannot really miss — but keeping it total (falling back to the skipped
    // directory itself, a real path inside that same tree) means a future caller
    // that assembles the two lists separately degrades to a narrower `find`
    // rather than panicking on a message that only exists to be helpful.
    let search_root = roots
        .iter()
        .find(|root| root.owner.account() == Some(owner))
        .map_or(first.dir.as_path(), |root| root.projects_dir.as_path());
    // The project folder for the current directory. An unavailable `pwd` encodes
    // to the empty string, which leaves a still-runnable `mkdir -p` the user can
    // point wherever they like.
    let folder = encode_project_dir(pwd);
    out.push_str(&format!(
        "{COMMAND_INDENT}SRC=$(sudo -u {owner} find {} -name '{session_id}.jsonl')\n",
        search_root.display()
    ));
    out.push_str(&format!(
        "{COMMAND_INDENT}mkdir -p ~/.claude/projects/{folder}\n"
    ));
    out.push_str(&format!(
        "{COMMAND_INDENT}sudo -u {owner} cat \"$SRC\" > ~/.claude/projects/{folder}/{session_id}.jsonl\n"
    ));
    out.push_str(&format!("{COMMAND_INDENT}crap --here {session_id}\n"));
    out
}

/// The conversational state of a session, inferred from its transcript.
///
/// Claude Code never writes an explicit "turn finished, waiting for input"
/// marker, so the state is derived from the shape of the last *conversational*
/// turn (subagent/`isSidechain` and injected `isMeta` entries, and trailing
/// bookkeeping lines, are not turns and are ignored).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionState {
    /// The transcript records no conversational turns yet.
    Empty,
    /// Claude finished its turn and is waiting for the user: the last turn is
    /// an assistant message that ended with prose, with no pending tool call.
    WaitingForUser,
    /// Work is in flight — the assistant has an unanswered tool call, or a tool
    /// result was just delivered and the assistant has yet to respond.
    Busy,
    /// The user sent the last message and Claude has not replied yet (an active
    /// turn, or a session abandoned before the reply).
    AwaitingAssistant,
}

impl SessionState {
    /// The stable lowercase token printed by `crap --status`, suitable for
    /// scripting.
    fn as_token(self) -> &'static str {
        match self {
            SessionState::Empty => "empty",
            SessionState::WaitingForUser => "waiting-for-user",
            SessionState::Busy => "busy",
            SessionState::AwaitingAssistant => "awaiting-assistant",
        }
    }
}

/// Reports whether an assistant turn has ended (it is now the user's turn)
/// rather than leaving a tool call pending.
///
/// `stop_reason` is authoritative when present and is replicated onto every
/// JSONL line of a message, so the message's last line carries it even when
/// that line holds only a `thinking` or `text` block. When the field is absent
/// or null — which happens when a turn was interrupted mid-stream — the type of
/// the last content block is used as a fallback: a trailing `tool_use` block
/// means a tool call is still pending.
fn assistant_turn_ended(message: &serde_json::Value) -> bool {
    match message
        .get("stop_reason")
        .and_then(serde_json::Value::as_str)
    {
        Some("tool_use") => false,
        Some("end_turn" | "stop_sequence") => true,
        _ => {
            let last_block = message
                .get("content")
                .and_then(serde_json::Value::as_array)
                .and_then(|blocks| blocks.last())
                .and_then(|block| block.get("type"))
                .and_then(serde_json::Value::as_str);
            last_block != Some("tool_use")
        }
    }
}

/// Reports whether a `user` turn carries a tool result (the model is expected
/// to respond next) rather than a genuine user prompt.
fn user_turn_is_tool_result(message: &serde_json::Value) -> bool {
    message
        .get("content")
        .and_then(serde_json::Value::as_array)
        .is_some_and(|blocks| {
            blocks.iter().any(|block| {
                block.get("type").and_then(serde_json::Value::as_str) == Some("tool_result")
            })
        })
}

/// Infers the [`SessionState`] from the raw contents of a session transcript.
///
/// Each line is an independent JSON object. Subagent turns (`isSidechain`) and
/// injected entries (`isMeta`) belong to other threads, and bookkeeping lines
/// (`last-prompt`, `ai-title`, `file-history-snapshot`, …) are not turns at
/// all; all are skipped. The state is decided by the last surviving
/// conversational turn — there is no explicit "waiting for input" marker in the
/// transcript to read directly.
fn classify_session_state(contents: &str) -> SessionState {
    let mut state = SessionState::Empty;
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        if value
            .get("isSidechain")
            .and_then(serde_json::Value::as_bool)
            == Some(true)
            || value.get("isMeta").and_then(serde_json::Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(message) = value.get("message") else {
            continue;
        };
        state = match value.get("type").and_then(serde_json::Value::as_str) {
            Some("assistant") => {
                if assistant_turn_ended(message) {
                    SessionState::WaitingForUser
                } else {
                    SessionState::Busy
                }
            }
            Some("user") => {
                if user_turn_is_tool_result(message) {
                    SessionState::Busy
                } else {
                    SessionState::AwaitingAssistant
                }
            }
            // Any other entry type is bookkeeping, not a turn: leave the state.
            _ => continue,
        };
    }
    state
}

/// Reads the existing directory a session ran in out of its located transcript.
///
/// The transcript's first non-empty `cwd` is taken as the working directory; the
/// call fails if the transcript cannot be read, records no `cwd`, or names a
/// directory that no longer exists or cannot be entered.
///
/// "Gone" and "refused" are answered separately because they are separate
/// realities, and the obvious `path.is_dir()` gets both of them wrong in a
/// cross-user world. A directory behind an ancestor that is opaque to this
/// account cannot even be `stat`ed, so `is_dir()` reports `false` and we would
/// tell the user a directory that is sitting right there is gone. A directory
/// that `stat`s fine but carries no search (`x`) bit reports `true`, so we would
/// print a resume, exit 0, and leave the shell function's `cd` to fail with the
/// binary that knew better already gone. `crap` must never hand the shell a
/// directory it cannot enter, so entering is *probed* rather than inferred.
///
/// The probe is what `cd` itself needs and nothing more: `0o600` (readable but
/// not searchable) is correctly unreadable, while `0o100` (searchable but not
/// listable) is correctly usable.
///
/// # Errors
///
/// Returns a [`ResolveError`] when the transcript cannot be read, records no
/// working directory, or names a directory that no longer exists
/// ([`ResolveError::DirectoryMissing`]) or cannot be entered from this account
/// ([`ResolveError::DirectoryUnreadable`]).
fn session_dir_from_transcript(transcript: &Path) -> Result<PathBuf, ResolveError> {
    let contents =
        std::fs::read_to_string(transcript).map_err(|_| ResolveError::SessionNotFound)?;
    let cwd = extract_cwd(&contents).ok_or(ResolveError::NoCwdInSession)?;
    let path = PathBuf::from(cwd);

    match std::fs::metadata(&path) {
        // Refused before we learned anything: an ancestor is opaque to us. Not
        // being allowed to look is not the same as knowing there is nothing
        // there, and only one of those two is the user's actual problem.
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            Err(ResolveError::DirectoryUnreadable(path))
        }
        // `NotFound`, and every other error too: none of them leaves a directory
        // we could hand to `cd`, and "no longer exists" is the useful summary.
        Err(_) => Err(ResolveError::DirectoryMissing(path)),
        // Something is at that path, but it is a file, a socket, …: the recorded
        // directory is not there any more even though the name is taken.
        Ok(meta) if !meta.is_dir() => Err(ResolveError::DirectoryMissing(path)),
        Ok(_) => {
            // A successful `stat` only proves the *parent* let us look; it says
            // nothing about whether we may enter. Resolving a path *inside* the
            // directory does, because that is the lookup the search (`x`) bit
            // guards — exactly the permission `cd` needs.
            //
            // This works because `Path::join(".")` appends a literal `.`
            // component (Rust does not normalize it away) and `std::fs::metadata`
            // passes the path straight to `stat(2)`, so the trailing `.` really
            // is resolved through the directory by the kernel. Do not "simplify"
            // this back to `metadata(&path)`: that is precisely the check that
            // cannot tell an enterable directory from a sealed one.
            match std::fs::metadata(path.join(".")) {
                Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                    Err(ResolveError::DirectoryUnreadable(path))
                }
                // Either the probe succeeded, or it failed for some reason that
                // is not a refusal — in which case we were allowed to traverse,
                // which is all `cd` asks for.
                _ => Ok(path),
            }
        }
    }
}

/// Encodes a working directory into the project-folder name Claude Code uses
/// under `~/.claude/projects`.
///
/// Claude derives the folder name by replacing every character of the absolute
/// path that is not an ASCII letter or digit with `-`. So `/` and `.` both
/// become `-` (and a `/.` run becomes `--`), while existing hyphens are kept.
/// This is the lookup `claude --resume` performs against the *current*
/// directory, so reproducing it exactly is what lets `--here` drop a session
/// where Claude will find it.
///
/// The mapping is per Unicode scalar, which matches Claude for the ASCII paths
/// that real project directories use; non-ASCII characters each collapse to a
/// single `-`.
fn encode_project_dir(path: &Path) -> String {
    path.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// How [`prepare_import`] should make a session's transcript resolvable from a
/// target directory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ImportMode {
    /// Symlink the target name to the source (same-user `--here`): the original
    /// is only ever read, and the link is cheap and trivially removable.
    Symlink,
    /// Copy the source into the target folder (cross-user): a self-contained
    /// snapshot owned by the current user, so nothing under another user's home
    /// is written and the import survives the source moving.
    Copy,
}

/// Makes the session `source_jsonl` resolvable by `claude --resume` from
/// `target_dir`, by placing it into `target_dir`'s project folder under
/// `dest_projects_dir` — either as a symlink to the original ([`ImportMode::Symlink`])
/// or as a self-contained copy ([`ImportMode::Copy`]).
///
/// `dest_projects_dir` is always the current user's tree, so every write lands
/// under the current user's home even when `source_jsonl` belongs to another
/// user.
///
/// Returns the path that was created (so the caller can remove it once the
/// session ends), or `None` when the session is *already* resolvable from
/// `target_dir` — because `target_dir` is its own directory, or an earlier
/// import already placed it. Anything already at the target name is left
/// untouched: a session id is a UUID, so a file there can only be this very
/// session, and clobbering it would never be correct.
///
/// Runs that import the same session at the same moment all succeed, and only
/// one of them creates the file. The others get `None`.
///
/// # Errors
///
/// Returns the underlying [`std::io::Error`] if the project folder cannot be
/// created or the symlink/copy cannot be made.
fn prepare_import(
    dest_projects_dir: &Path,
    source_jsonl: &Path,
    target_dir: &Path,
    session_id: &str,
    mode: ImportMode,
) -> std::io::Result<Option<PathBuf>> {
    let folder = dest_projects_dir.join(encode_project_dir(target_dir));
    let link_path = folder.join(format!("{session_id}.jsonl"));

    // Anything already at this name means the session resolves from here
    // already. `symlink_metadata` does not follow links, so even a dangling
    // symlink left by an earlier import counts as "present".
    if link_path.symlink_metadata().is_ok() {
        return Ok(None);
    }

    std::fs::create_dir_all(&folder)?;

    match mode {
        ImportMode::Symlink => {
            #[cfg(unix)]
            let made = std::os::unix::fs::symlink(source_jsonl, &link_path);
            #[cfg(not(unix))]
            let made = std::os::windows::fs::symlink_file(source_jsonl, &link_path);
            placed_or_lost_race(made, link_path)
        }
        ImportMode::Copy => {
            // Each call copies into its own new directory with a random name.
            // No transcript listing reads that directory, and no other call
            // shares it. Then the call hard-links the copy into place.
            // `hard_link` never replaces a file, so the target appears complete
            // and at most once.
            let scratch = tempfile::Builder::new()
                .prefix(&format!(".{session_id}.jsonl."))
                .suffix(".tmp")
                .tempdir_in(&folder)?;
            let copy = scratch.path().join(format!("{session_id}.jsonl"));
            let linked = std::fs::copy(source_jsonl, &copy)
                .and_then(|_| std::fs::hard_link(&copy, &link_path));
            // Best effort: the target no longer needs the scratch directory.
            drop(scratch);
            placed_or_lost_race(linked, link_path)
        }
    }
}

/// Turns the result of placing the import into the return value of
/// [`prepare_import`]. `AlreadyExists` means that another run placed the file
/// first, so this run has nothing to create and nothing to clean up.
fn placed_or_lost_race(
    placed: std::io::Result<()>,
    link_path: PathBuf,
) -> std::io::Result<Option<PathBuf>> {
    match placed {
        Ok(()) => Ok(Some(link_path)),
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => Ok(None),
        Err(err) => Err(err),
    }
}

/// Writes the bytes of an expanded import into the project folder of
/// `target_dir` under `dest_projects_dir`, as `<import id>.jsonl`, and returns
/// the path of the file.
///
/// The bytes go to a temp file in the same folder first. A rename then puts
/// the file in place, and the rename never replaces a file. Thus the import
/// appears complete or not at all. The temp file has mode 0600, as a Claude
/// transcript has. If a step fails, the temp file is removed, so no import
/// stays. The import is a regular file. It is never a symlink to the original.
///
/// # Errors
///
/// Returns the underlying [`std::io::Error`] if the folder, the temp file, or
/// the final file cannot be made.
fn write_expanded_import(
    dest_projects_dir: &Path,
    target_dir: &Path,
    import_id: &ImportId,
    transcript: &[u8],
) -> std::io::Result<PathBuf> {
    use std::io::Write;

    let folder = dest_projects_dir.join(encode_project_dir(target_dir));
    std::fs::create_dir_all(&folder)?;
    let final_path = folder.join(format!("{}.jsonl", import_id.as_str()));
    let mut temp = tempfile::Builder::new()
        .prefix(&format!(".{}.jsonl.", import_id.as_str()))
        .suffix(".tmp")
        .tempfile_in(&folder)?;
    temp.write_all(transcript)?;
    temp.flush()?;
    temp.persist_noclobber(&final_path)
        .map_err(|err| err.error)?;
    Ok(final_path)
}

/// Why `--here` could not place a session under the current directory.
#[derive(Debug)]
enum HereResolveError {
    /// The session id was not a valid UUID.
    InvalidSessionId,
    /// No `<session_id>.jsonl` file was found under any *readable* location in
    /// the searched roots.
    ///
    /// Carries the owner-only directories the scan had to step over (see
    /// [`SkippedDir`]), so the failure the user sees can distinguish "that id is
    /// not on this machine" from "it is not anywhere I was allowed to look".
    SessionNotFound {
        /// The owner-only directories skipped while searching, in scan order.
        skipped: Vec<SkippedDir>,
    },
    /// Creating the project folder, or the symlink/copy, failed.
    Io(std::io::Error),
}

/// What [`resolve_here_import`] found and did for one `--here` fork.
#[derive(Debug, PartialEq, Eq)]
struct HereImport {
    /// The symlink or copy to clean up afterwards, or `None` when the session
    /// is already resolvable from the current directory (no import needed).
    link: Option<PathBuf>,
    /// The transcript that the fork reads, in the tree where it was found.
    source_transcript: PathBuf,
    /// The account that owns the tree where the transcript was found.
    source_user: String,
}

/// Validates `session_id` and locates its transcript across `roots`.
///
/// `--here` and `--here --expand` both start with this lookup.
///
/// # Errors
///
/// Returns [`HereResolveError::InvalidSessionId`] if the id is not a valid
/// session id, and [`HereResolveError::SessionNotFound`] if no readable root
/// holds the transcript.
fn locate_here_source(
    roots: &[UserProjects],
    session_id: &str,
) -> Result<(PathBuf, UserProjects), HereResolveError> {
    if !is_valid_session_id(session_id) {
        return Err(HereResolveError::InvalidSessionId);
    }
    match find_session_across(roots, session_id) {
        FoundSession::Found { path, root } => Ok((path, root)),
        FoundSession::NotFound { skipped } => Err(HereResolveError::SessionNotFound { skipped }),
    }
}

/// Validates `session_id`, locates its transcript across `roots`, and imports it
/// into `pwd`'s project folder under `dest_projects_dir` so `claude --resume`
/// will find it from there.
///
/// A hit in the current user's own tree (`is_self`) is symlinked, exactly as
/// before. A hit in another user's tree (`--here <id> --user <name>`) is
/// *copied* instead, so nothing is symlinked into another user's home and the
/// import is a self-contained snapshot owned by the current user.
/// `dest_projects_dir` is always the current user's tree, so every write lands
/// under the current user's home even when the source is foreign.
///
/// Returns a [`HereImport`]: the path of the symlink or copy to clean up
/// afterwards (`None` when the session is already resolvable from `pwd`), and
/// the transcript and owner of the source.
///
/// # Errors
///
/// See [`HereResolveError`].
fn resolve_here_import(
    roots: &[UserProjects],
    dest_projects_dir: &Path,
    pwd: &Path,
    session_id: &str,
) -> Result<HereImport, HereResolveError> {
    let (path, root) = locate_here_source(roots, session_id)?;
    // Same-user hit → symlink (unchanged). Cross-user hit → copy, so nothing is
    // symlinked into another user's home and the import is a self-contained
    // snapshot owned by the current user.
    let mode = if root.owner.is_self() {
        ImportMode::Symlink
    } else {
        ImportMode::Copy
    };
    let link = prepare_import(dest_projects_dir, &path, pwd, session_id, mode)
        .map_err(HereResolveError::Io)?;
    Ok(HereImport {
        link,
        source_transcript: path,
        source_user: root.owner.name().to_string(),
    })
}

/// The id of the fork that `--here`, `--expand`, and the cross-user resume make.
///
/// This module holds [`ForkId`] and the one function that makes it. The field
/// of `ForkId` is private to this module, so no other code can make a
/// `ForkId` that did not pass the checks.
mod fork_id {
    use std::path::Path;

    use super::{find_session_file, is_valid_session_id};

    /// A session id that `crap` pins a fork to with `claude --session-id`.
    ///
    /// Invariant: the id is a valid session id, and it named no transcript in
    /// the current user's projects tree when [`choose_fork_id`] chose it.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ForkId(String);

    impl ForkId {
        /// Returns the id as text.
        pub fn as_str(&self) -> &str {
            &self.0
        }
    }

    /// Where a fork id came from.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum ForkIdOrigin {
        /// The user gave the id as the second `--here` argument.
        Supplied,
        /// `crap` generated the id, because the user gave none.
        Generated,
    }

    /// Why [`choose_fork_id`] refused an id.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ForkIdError {
        /// The id is not a valid session id.
        Invalid {
            /// The refused id.
            id: String,
            /// Where the refused id came from.
            origin: ForkIdOrigin,
        },
        /// The id already names a transcript in the current user's projects
        /// tree.
        Exists {
            /// The refused id.
            id: String,
            /// Where the refused id came from.
            origin: ForkIdOrigin,
        },
    }

    /// Chooses the id that a fork gets with `claude --session-id`.
    ///
    /// The id is `supplied` when the user gave one. Otherwise `generate` makes
    /// it, one time. Production passes a UUID v4 generator, and tests pass a
    /// generator that gives a known id.
    ///
    /// The same two checks apply to a supplied id and to a generated id. The id
    /// must be a valid session id, so no bad text gets to the shell function.
    /// And the id must not name a transcript under `projects_dir`, because
    /// `claude --session-id <id>` writes `<id>.jsonl` and thus overwrites that
    /// conversation. The fork always lands in the current user's tree, so
    /// `projects_dir` is that tree.
    ///
    /// The function does not retry a generated id. A UUID v4 collision does
    /// not occur with a random source that works.
    ///
    /// # Errors
    ///
    /// Returns [`ForkIdError::Invalid`] if the id is not a valid session id,
    /// and [`ForkIdError::Exists`] if a transcript under `projects_dir` has
    /// that id. Each tells whether the user supplied the id.
    pub fn choose_fork_id(
        projects_dir: &Path,
        supplied: Option<&str>,
        generate: impl FnOnce() -> String,
    ) -> Result<ForkId, ForkIdError> {
        let (id, origin) = match supplied {
            Some(id) => (id.to_string(), ForkIdOrigin::Supplied),
            None => (generate(), ForkIdOrigin::Generated),
        };
        if !is_valid_session_id(&id) {
            return Err(ForkIdError::Invalid { id, origin });
        }
        if find_session_file(projects_dir, &id).is_some() {
            return Err(ForkIdError::Exists { id, origin });
        }
        Ok(ForkId(id))
    }

    /// The id of an expanded import: the copy of a transcript that
    /// `crap --expand` writes with each compaction undone.
    ///
    /// Invariant: the id is a valid session id, and it named no transcript in
    /// the current user's projects tree when [`choose_import_id`] chose it.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ImportId(String);

    impl ImportId {
        /// Returns the id as text.
        pub fn as_str(&self) -> &str {
            &self.0
        }
    }

    /// Why [`choose_import_id`] refused an id. `crap` generates the id, thus
    /// the user never supplies it.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub enum ImportIdError {
        /// The generated id is not a valid session id.
        Invalid {
            /// The refused id.
            id: String,
        },
        /// The generated id already names a transcript in the current user's
        /// projects tree.
        Exists {
            /// The refused id.
            id: String,
        },
    }

    /// Chooses the id of an expanded import. `generate` makes it.
    ///
    /// The two checks are the checks of [`choose_fork_id`]: the id must be a
    /// valid session id, and it must not name a transcript under
    /// `projects_dir`.
    ///
    /// # Errors
    ///
    /// Returns [`ImportIdError::Invalid`] if the id is not a valid session
    /// id, and [`ImportIdError::Exists`] if a transcript under `projects_dir`
    /// has that id.
    pub fn choose_import_id(
        projects_dir: &Path,
        generate: impl FnOnce() -> String,
    ) -> Result<ImportId, ImportIdError> {
        match choose_fork_id(projects_dir, None, generate) {
            Ok(id) => Ok(ImportId(id.0)),
            Err(ForkIdError::Invalid { id, .. }) => Err(ImportIdError::Invalid { id }),
            Err(ForkIdError::Exists { id, .. }) => Err(ImportIdError::Exists { id }),
        }
    }
}

use fork_id::{choose_fork_id, ForkId, ForkIdError, ForkIdOrigin, ImportId};

/// Chooses the fork id with [`choose_fork_id`] and a UUID v4 generator, or
/// prints why the id is refused and exits.
///
/// `--here`, `--expand`, and the cross-user resume call this before they import
/// anything, so a refusal leaves no stray symlink or copy.
fn fork_id_or_exit(projects_dir: &Path, supplied: Option<&str>) -> ForkId {
    match choose_fork_id(projects_dir, supplied, || uuid::Uuid::new_v4().to_string()) {
        Ok(id) => id,
        Err(err) => exit_with_failure(&describe_fork_id_error(&err)),
    }
}

/// Chooses the id of an expanded import with [`fork_id::choose_import_id`] and
/// a UUID v4 generator, or prints why the id is refused and exits.
///
/// The caller chooses the fork id first, then the import id, both before any
/// write.
fn import_id_or_exit(projects_dir: &Path) -> ImportId {
    match fork_id::choose_import_id(projects_dir, || uuid::Uuid::new_v4().to_string()) {
        Ok(id) => id,
        Err(err) => exit_with_failure(&describe_import_id_error(&err)),
    }
}

/// Returns the `~/.claude/sessions` directory, or `None` if the home directory
/// cannot be determined.
///
/// Claude Code writes one `<pid>.json` file here per live CLI session and
/// removes it on clean exit, so it serves as a registry of running sessions.
fn claude_sessions_dir() -> Option<PathBuf> {
    Some(dirs::home_dir()?.join(".claude").join("sessions"))
}

/// A running Claude CLI session, as recorded under `~/.claude/sessions`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SessionRecord {
    /// The process id of the running `claude` process.
    pid: u32,
    /// The session id this process is attached to.
    session_id: String,
    /// The directory the session is running in.
    cwd: String,
    /// The reported activity status (e.g. `"busy"` or `"idle"`), if present.
    status: Option<String>,
}

/// Parses a `~/.claude/sessions/<pid>.json` record.
///
/// Returns `None` if the JSON is malformed or is missing the `pid`/`sessionId`
/// fields that uniquely identify a running session.
fn parse_session_record(json: &str) -> Option<SessionRecord> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let pid = u32::try_from(value.get("pid")?.as_u64()?).ok()?;
    let session_id = value.get("sessionId")?.as_str()?.to_string();
    let cwd = value
        .get("cwd")
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string();
    let status = value
        .get("status")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string);
    Some(SessionRecord {
        pid,
        session_id,
        cwd,
        status,
    })
}

/// Finds a currently-running session attached to `session_id`.
///
/// Scans every `<pid>.json` under `sessions_dir` and returns the first record
/// whose `session_id` matches and whose pid `is_alive` reports as still
/// running. The `is_alive` predicate is injected so this logic is testable
/// without spawning real processes.
fn find_live_session<F>(sessions_dir: &Path, session_id: &str, is_alive: F) -> Option<SessionRecord>
where
    F: Fn(u32) -> bool,
{
    for entry in std::fs::read_dir(sessions_dir).ok()?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(contents) = std::fs::read_to_string(&path) else {
            continue;
        };
        let Some(record) = parse_session_record(&contents) else {
            continue;
        };
        if record.session_id == session_id && is_alive(record.pid) {
            return Some(record);
        }
    }
    None
}

/// Reports whether `pid` is a currently-running Claude CLI process.
///
/// Uses `ps -p <pid> -o command=`: a non-empty, successful result means the pid
/// exists, and requiring `claude` in the command line guards against a stale
/// session file whose pid has since been reused by an unrelated process.
fn pid_is_alive(pid: u32) -> bool {
    let Ok(output) = childenv::command("ps")
        .args(["-p", &pid.to_string(), "-o", "command="])
        .output()
    else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    String::from_utf8_lossy(&output.stdout)
        .to_lowercase()
        .contains("claude")
}

/// Why `crap --status` could not report a session's state.
#[derive(Debug)]
enum StatusError {
    /// The session id was not a valid UUID.
    InvalidSessionId,
    /// No `<session_id>.jsonl` file was found under any *readable* location in
    /// the searched roots.
    ///
    /// Carries the owner-only directories the cross-user scan had to step over
    /// (see [`SkippedDir`]), so a status miss can hand back the same "it is not
    /// anywhere I was allowed to look" guidance the resume forms do, rather than
    /// asserting a "not on this machine" certainty an opaque directory denies it.
    SessionNotFound {
        /// The owner-only directories skipped while searching, in scan order.
        skipped: Vec<SkippedDir>,
    },
}

/// Returns the state line for a session that is open in a live `claude`
/// process — `"<status> (live, pid <pid>)"` — or `None` when no such process is
/// attached. A live process's own reported status is more authoritative than
/// anything inferred from the transcript, so callers prefer it.
fn live_state_string<F>(sessions_dir: &Path, session_id: &str, is_alive: F) -> Option<String>
where
    F: Fn(u32) -> bool,
{
    find_live_session(sessions_dir, session_id, is_alive).map(|live| {
        let status = live.status.as_deref().unwrap_or("running");
        format!("{status} (live, pid {})", live.pid)
    })
}

/// One session's status for the per-directory listing `crap --status` prints
/// when given no id.
///
/// Serializes to camelCase JSON (`sessionId`, …) for the `--json` form;
/// `started`/`last` become `null` when no timestamp was recorded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
struct SessionStatusReport {
    /// The session id (the `.jsonl` filename stem under the project folder).
    session_id: String,
    /// The state line: a [`SessionState`] token, or `"<status> (live, pid N)"`
    /// when a `claude` process is attached.
    state: String,
    /// The earliest `timestamp` recorded in the transcript (ISO 8601 UTC), or
    /// `None` if no line carries one.
    started: Option<String>,
    /// The latest `timestamp` recorded in the transcript (ISO 8601 UTC), or
    /// `None` if no line carries one.
    last: Option<String>,
}

/// Returns the earliest and latest `timestamp` values found in a transcript.
///
/// Claude writes ISO 8601 UTC timestamps (`…Z`, fixed width) on conversational
/// and system entries, but not on bookkeeping lines. Because the format is
/// fixed-width and always UTC, lexicographic ordering matches chronological
/// ordering, so the earliest/latest are just the string min/max — no date
/// parsing, and the result is independent of line order. Returns `(None, None)`
/// when no line carries a timestamp.
fn transcript_time_span(contents: &str) -> (Option<String>, Option<String>) {
    let mut earliest: Option<String> = None;
    let mut latest: Option<String> = None;
    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(line) else {
            continue;
        };
        let Some(ts) = value.get("timestamp").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if earliest.as_deref().is_none_or(|e| ts < e) {
            earliest = Some(ts.to_string());
        }
        if latest.as_deref().is_none_or(|l| ts > l) {
            latest = Some(ts.to_string());
        }
    }
    (earliest, latest)
}

/// Prettifies an ISO 8601 UTC timestamp (`2026-05-25T18:43:05.109Z`) into a
/// human `2026-05-25 18:43:05`, dropping the sub-second fraction and zone.
///
/// Input that does not match the expected shape is returned unchanged.
fn format_timestamp(raw: &str) -> String {
    let Some((date, rest)) = raw.split_once('T') else {
        return raw.to_string();
    };
    let time = rest.split(['.', 'Z']).next().unwrap_or(rest);
    if date.is_empty() || time.is_empty() {
        return raw.to_string();
    }
    format!("{date} {time}")
}

/// Lists the status of every session whose transcript lives in `pwd`'s project
/// folder under `projects_dir`.
///
/// This backs `crap --status` with no id: it enumerates `<uuid>.jsonl` files in
/// the folder Claude would use for `pwd`, classifying each (live process status
/// taking precedence over transcript inference) and recording its time span.
/// Results are ordered ascending by last-activity, so the most recently used
/// session is last. `is_alive` is injected so liveness can be tested without
/// spawning processes.
fn resolve_dir_statuses<F>(
    projects_dir: &Path,
    sessions_dir: &Path,
    pwd: &Path,
    is_alive: F,
) -> Vec<SessionStatusReport>
where
    F: Fn(u32) -> bool + Copy,
{
    let folder = projects_dir.join(encode_project_dir(pwd));
    let mut reports = Vec::new();
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return reports;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("jsonl") {
            continue;
        }
        let Some(session_id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_valid_session_id(session_id) {
            continue;
        }
        let Ok(contents) = std::fs::read_to_string(&path) else {
            continue;
        };
        let state = live_state_string(sessions_dir, session_id, is_alive)
            .unwrap_or_else(|| classify_session_state(&contents).as_token().to_string());
        let (started, last) = transcript_time_span(&contents);
        reports.push(SessionStatusReport {
            session_id: session_id.to_string(),
            state,
            started,
            last,
        });
    }
    // Ascending by last-activity, so the most recently used session sits at the
    // bottom of the printed table; timestamp-less sessions (which sort first)
    // and ties break by id, keeping the order deterministic regardless of
    // directory iteration order.
    reports.sort_by(|a, b| {
        a.last
            .cmp(&b.last)
            .then_with(|| a.session_id.cmp(&b.session_id))
    });
    reports
}

/// Resolves the full [`SessionStatusReport`] for a single session id, searching
/// the given `roots` in order.
///
/// Unlike the bare token, this also carries the transcript's time span, so the
/// JSON form of `crap --status <id>` can include start/last times. A live
/// process's status still takes precedence for the `state` field; the
/// transcript is read (best-effort) for the times either way.
///
/// Status only ever *reads*: it reports where a session left off without copying
/// or forking, so a foreign hit under another user's root is simply classified
/// in place. The current user's own `~/.claude/sessions` registry is the only one
/// consulted for liveness, so a foreign session that is live in another account's
/// process is reported from its transcript rather than as live — the registry
/// under another home is typically unreadable anyway, and status never writes.
///
/// # Errors
///
/// Returns [`StatusError::InvalidSessionId`] for a malformed id, or
/// [`StatusError::SessionNotFound`] when the id is neither live nor on disk.
fn resolve_status_report<F>(
    roots: &[UserProjects],
    sessions_dir: &Path,
    session_id: &str,
    is_alive: F,
) -> Result<SessionStatusReport, StatusError>
where
    F: Fn(u32) -> bool,
{
    if !is_valid_session_id(session_id) {
        return Err(StatusError::InvalidSessionId);
    }
    let live = live_state_string(sessions_dir, session_id, is_alive);
    // Locate the transcript across the roots (self first, then siblings, or one
    // sibling for `--user`), so a session under another user is reported in
    // place. The match is only ever read here — status copies and forks nothing.
    // A miss keeps the owner-only directories the scan stepped over, so a
    // not-found can carry the same guidance the resume forms print.
    let (contents, skipped) = match find_session_across(roots, session_id) {
        FoundSession::Found { path, .. } => (std::fs::read_to_string(&path).ok(), Vec::new()),
        FoundSession::NotFound { skipped } => (None, skipped),
    };
    let (started, last) = contents
        .as_deref()
        .map_or((None, None), transcript_time_span);
    let state = match live {
        Some(line) => line,
        None => {
            // Not live: the transcript is the only evidence, so it must exist.
            let contents = contents.ok_or(StatusError::SessionNotFound { skipped })?;
            classify_session_state(&contents).as_token().to_string()
        }
    };
    Ok(SessionStatusReport {
        session_id: session_id.to_string(),
        state,
        started,
        last,
    })
}

/// Serializes a single session's status report as pretty JSON.
fn format_status_json(report: &SessionStatusReport) -> String {
    serde_json::to_string_pretty(report).unwrap_or_else(|_| "{}".to_string())
}

/// Serializes a directory's session status reports as a pretty JSON array.
fn format_dir_statuses_json(reports: &[SessionStatusReport]) -> String {
    serde_json::to_string_pretty(reports).unwrap_or_else(|_| "[]".to_string())
}

/// Renders the per-directory `crap --status` listing for `pwd` as a table.
///
/// An empty listing reports that nothing was found; otherwise a heading line is
/// followed by a table with one row per session. A session with no recorded
/// activity shows an em-dash in its time columns.
fn format_dir_statuses(pwd: &Path, reports: &[SessionStatusReport]) -> String {
    if reports.is_empty() {
        return format!("No Claude sessions found for {}\n", pwd.display());
    }
    let count = reports.len();
    let noun = if count == 1 { "session" } else { "sessions" };
    let table = dir_statuses_table(reports);
    format!("{count} {noun} for {}\n\n{table}\n", pwd.display())
}

/// Builds the session-status table — one row per report, timestamps prettified
/// into the cells — ready for rendering.
///
/// Rendered with [`ContentArrangement::Disabled`] so each column is sized to its
/// own content and the table is laid out at its natural width, **never wrapping
/// a cell to fit the terminal**. Wrapping would chop a session UUID or timestamp
/// across lines (unreadable), and — because the dynamic arrangement reads the
/// ambient terminal width — would make the output depend on a shared,
/// uncontrolled resource, so the rendering (and any test asserting on it) would
/// silently change with the window size. Long rows simply overflow and let the
/// terminal soft-wrap.
fn dir_statuses_table(reports: &[SessionStatusReport]) -> Table {
    let mut table = Table::new();
    table
        .load_preset(UTF8_FULL)
        .set_content_arrangement(ContentArrangement::Disabled)
        .set_header(vec!["SESSION", "STATE", "STARTED", "LAST"]);
    for report in reports {
        let started = report
            .started
            .as_deref()
            .map_or_else(|| "—".to_string(), format_timestamp);
        let last = report
            .last
            .as_deref()
            .map_or_else(|| "—".to_string(), format_timestamp);
        table.add_row(vec![
            report.session_id.clone(),
            report.state.clone(),
            started,
            last,
        ]);
    }
    table
}

/// Formats the binary's success output for the shell function to read back.
///
/// The session id (a validated UUID) is emitted first, on its own line; the
/// directory comes last. Putting the variable-content directory last means a
/// path that itself contains a newline can't be mistaken for the end of the
/// session-id field — the shell function takes the first line as the session id
/// and everything after it as the directory.
fn format_output(dir: &Path, session_id: &str) -> String {
    format!("{session_id}\n{}\n", dir.display())
}

/// Leading token marking `--here` output, distinguishing it from the default
/// `<session-id>\n<dir>` resume output the shell function otherwise expects.
const HERE_SENTINEL: &str = "__CRAP_HERE__";

/// Placeholder used in the link field when no import was created — because
/// `--here`'s target directory already is the session's own folder, or, via
/// [`format_fork_at_output`], a cross-user resume needed none — so the shell
/// function can tell "nothing to clean up" apart from a real path.
const NO_LINK_SENTINEL: &str = "__CRAP_NO_LINK__";

/// Leading token marking cross-user default-resume output and the output of
/// `crap --expand <id>`, for a same-user or a cross-user session: unlike
/// [`HERE_SENTINEL`] (which stays in the current directory), this tells the
/// shell function to `cd` into the session's original recorded directory *and
/// then* fork, so a foreign session resumes where it originally ran.
const FORK_AT_SENTINEL: &str = "__CRAP_FORK_AT__";

/// Formats `--here` output for the shell function: the [`HERE_SENTINEL`], then
/// the session id, then the fork id that the shell function pins the fork to
/// with `--session-id`, then the import to remove once the session ends (or
/// [`NO_LINK_SENTINEL`] when none was created).
///
/// The cleanup path is emitted last so that — like [`format_output`] — a path
/// containing a newline survives intact as "everything after the final field
/// separator". The fork id is a valid session id (a [`ForkId`] invariant), so
/// it never contains a newline and is safe in the middle.
fn format_here_output(
    session_id: &str,
    fork_id: &ForkId,
    link_to_cleanup: Option<&Path>,
) -> String {
    let new_id = fork_id.as_str();
    let link = match link_to_cleanup {
        Some(path) => path.display().to_string(),
        None => NO_LINK_SENTINEL.to_string(),
    };
    format!("{HERE_SENTINEL}\n{session_id}\n{new_id}\n{link}\n")
}

/// Formats cross-user default-resume output, and the output of
/// `crap --expand <id>`, for the shell function: the [`FORK_AT_SENTINEL`],
/// then the session id, then the fork id that the shell function pins the fork
/// to with `--session-id`, then the imported transcript to remove once the
/// session ends (or [`NO_LINK_SENTINEL`]), and finally the session's original
/// directory to `cd` into before forking.
///
/// The directory is emitted **last** so — like [`format_output`] — a path
/// containing a newline survives intact as "everything after the final field
/// separator". The middle fields are all newline-free: the ids are validated
/// UUIDs, and the link path lives under
/// `~/.claude/projects/<encoded>`, whose encoding maps every non-alphanumeric
/// character (including newline) to `-`.
fn format_fork_at_output(
    session_id: &str,
    fork_id: &ForkId,
    link_to_cleanup: Option<&Path>,
    dir: &Path,
) -> String {
    let new_id = fork_id.as_str();
    let link = match link_to_cleanup {
        Some(path) => path.display().to_string(),
        None => NO_LINK_SENTINEL.to_string(),
    };
    format!(
        "{FORK_AT_SENTINEL}\n{session_id}\n{new_id}\n{link}\n{}\n",
        dir.display()
    )
}

/// The shell function installed by `crap --shell-setup`.
///
/// `crap` shadows the binary, so the function reaches the binary explicitly via
/// `command crap`, forwarding all arguments (so flags like `--force` and
/// `--here` work). The helper `__crap_launch` starts Claude, with the same argv
/// on every path. It starts Claude through the shell text in `CRAP_LAUNCHER`
/// when that variable is set and not empty, else through plain `claude`. The
/// function never guesses at a generic name such as `c`, because many users
/// give `c` to a command that is not Claude. The helper evaluates the launcher
/// through `eval`, so an alias is expanded at call time (shell aliases are
/// otherwise not expanded inside function bodies), and a launcher with flags
/// of its own works. A launcher that keeps the session id in its own argv lets
/// a Zellij resurrect resume a fork, because the fork argv pins the fork id. If
/// the binary exits non-zero (session not found, already running, …) its
/// message is shown and the function does nothing further.
///
/// The binary speaks one of three output shapes:
///
/// * **default** — `<session-id>\n<dir>`: the function `cd`s into the original
///   directory (splitting on the first newline so a path containing newlines
///   survives intact) and resumes.
/// * **`--here`** — `__CRAP_HERE__\n<session-id>\n<new-id>\n<link-or-sentinel>`:
///   the binary has already imported the session into the *current* directory's
///   project folder — a symlink for a same-user source, or a copy for a
///   cross-user `--user` source — so the function stays put, resumes with
///   `--fork-session` (a fresh session id, leaving the original transcript
///   untouched), and finally removes that import — unless the link field is
///   `__CRAP_NO_LINK__`, meaning none was created because this already is the
///   session's own directory. The function always pins the fork to `<new-id>`
///   with `--session-id`. The binary supplies that id in every run, so the
///   function knows the fork id after Claude exits.
/// * **cross-user** — `__CRAP_FORK_AT__\n<session-id>\n<new-id>\n<link-or-sentinel>\n<dir>`:
///   the binary has *copied* another user's transcript into our own tree, so the
///   function `cd`s into the session's original directory (the trailing `<dir>`,
///   emitted last so a newline in the path survives) and then runs the same
///   fork + cleanup sequence as `--here`.
///
/// The two fork shapes share one path through the function. It reads the
/// common fields, `cd`s only for the cross-user shape, and then runs one
/// sequence: watch the import, fork, clean up, and report.
///
/// After a fork, and after the cleanup, the function prints
/// `Resume this fork with: crap <new-id>` on stdout. Without that line, the
/// user resumes the old id later and loses the work of the fork. The line
/// shows only when `crap --status <new-id>` finds the fork transcript. Claude
/// writes that transcript only after the first new input, and `--status` uses
/// the same lookup as `crap <new-id>`. So the line shows exactly when
/// `crap <new-id>` can resume the fork.
const SHELL_CODE: &str = r#"
# Start Claude with the argv in "$@". CRAP_LAUNCHER holds the launcher as shell
# text: an alias, a function, or a command with flags. When it is empty, plain
# claude starts Claude. A shell does not expand an alias in a function body
# that it parsed before the alias existed, and eval parses the text when this
# function runs.
function __crap_launch() {
    eval "${CRAP_LAUNCHER:-claude}"' "$@"'
}
function crap() {
    # These flags make the binary print to stdout and exit 0 without mutating
    # the parent shell: --status queries, --forks prints a report from the fork
    # log, --help/-h/--version/-V emit
    # informational text, and --shell-setup writes the rc file (not the live
    # shell) and prints activation instructions. Run them straight through so
    # their output reaches the terminal instead of being parsed as a
    # "<session-id>\n<dir>" resume target (which would otherwise `cd` into that
    # text and mangle it). --shell-setup matters on upgrades, when this very
    # function is already loaded and would otherwise swallow its instructions.
    case " $* " in
        *" --status "*|*" --forks "*|*" --help "*|*" -h "*|*" --version "*|*" -V "*|*" --shell-setup "*)
            command crap "$@"; return $? ;;
    esac
    local __crap_out
    __crap_out=$(command crap "$@") || return $?
    local __crap_mode
    __crap_mode=${__crap_out%%$'\n'*}
    if [ "$__crap_mode" = "__CRAP_HERE__" ] || [ "$__crap_mode" = "__CRAP_FORK_AT__" ]; then
        # A fork. Both wire shapes start "<mode>\n<session>\n<new-id>\n<link>".
        # A cross-user resume (__CRAP_FORK_AT__) adds a trailing <dir>: the
        # session's ORIGINAL directory, where the fork must run. The field that
        # can hold any text is always last (the link for --here, the dir for a
        # cross-user fork), so a path that contains newlines survives intact.
        local __crap_rest __crap_session __crap_newid __crap_link __crap_dir __crap_folder __crap_n0 __crap_watcher
        __crap_rest=${__crap_out#*$'\n'}
        __crap_session=${__crap_rest%%$'\n'*}
        __crap_rest=${__crap_rest#*$'\n'}
        __crap_newid=${__crap_rest%%$'\n'*}
        __crap_rest=${__crap_rest#*$'\n'}
        if [ "$__crap_mode" = "__CRAP_FORK_AT__" ]; then
            __crap_link=${__crap_rest%%$'\n'*}
            __crap_dir=${__crap_rest#*$'\n'}
            cd -- "$__crap_dir" || return 1
        else
            __crap_link=$__crap_rest
        fi
        if [ "$__crap_link" != "__CRAP_NO_LINK__" ]; then
            # Claude only needs the import (a symlink, or a copy for a
            # cross-user source) while it reads the transcript at startup;
            # once it writes the forked session file, the import is
            # vestigial. Watch the folder and drop it the moment a new .jsonl
            # appears, rather than letting it linger for the whole session.
            __crap_folder=$(dirname -- "$__crap_link")
            __crap_n0=$(find "$__crap_folder" -maxdepth 1 -name '*.jsonl' 2>/dev/null | wc -l | tr -dc '0-9')
            (
                __crap_i=0
                while [ "$__crap_i" -lt 600 ]; do
                    if [ "$(find "$__crap_folder" -maxdepth 1 -name '*.jsonl' 2>/dev/null | wc -l | tr -dc '0-9')" -gt "$__crap_n0" ]; then
                        rm -f -- "$__crap_link"
                        exit 0
                    fi
                    __crap_i=$((__crap_i + 1))
                    sleep 0.1
                done
            ) &
            __crap_watcher=$!
            disown 2>/dev/null
        fi
        # Build the resume argv: always --fork-session, so the original
        # transcript is left untouched, and always --session-id with the id
        # that the binary supplied, so the fork id is known after Claude exits.
        # A launcher in CRAP_LAUNCHER that keeps that id in its own argv then
        # resumes the fork after a Zellij resurrect, not the original.
        # The earlier "command crap" call has already consumed the function's
        # own arguments, so reusing the positional parameters here is safe.
        set -- --resume "$__crap_session" --fork-session --session-id "$__crap_newid"
        __crap_launch "$@"
        if [ "$__crap_link" != "__CRAP_NO_LINK__" ]; then
            kill "$__crap_watcher" 2>/dev/null
            rm -f -- "$__crap_link"
        fi
        # Claude writes the fork transcript only after the first new input, so
        # a fork that the user leaves at once is not saved. --status finds the
        # fork exactly when "crap <new-id>" can resume it, so tell the id only
        # then.
        if command crap --status "$__crap_newid" >/dev/null 2>&1; then
            printf 'Resume this fork with: crap %s\n' "$__crap_newid"
        fi
        return
    fi
    local __crap_session __crap_dir
    __crap_session=${__crap_out%%$'\n'*}
    __crap_dir=${__crap_out#*$'\n'}
    cd -- "$__crap_dir" || return 1
    __crap_launch --resume "$__crap_session"
}
"#;

/// Installs the `crap` shell function into the user's shell config.
fn setup_shell_integration() -> Result<(), shellsetup::ShellSetupError> {
    let integration = ShellIntegration::new("crap", "Claude, Resume Anywhere Please", SHELL_CODE)
        .with_command(
            "crap",
            "Resume a Claude session from its original directory",
        );
    integration.setup()
}

/// Command-line interface for `crap`.
#[derive(Parser)]
#[command(name = "crap")]
#[command(
    about = "Claude, Resume Anywhere Please — resume a Claude session from its original directory"
)]
#[command(version = version_string!())]
struct Cli {
    /// The Claude session id to resume (the `.jsonl` filename under
    /// `~/.claude/projects`).
    ///
    /// The lookup is self-first: your own tree is searched first and, only if
    /// the id isn't there, every sibling home that has run Claude — so an id
    /// that belongs to another account is found without any flag, copied into
    /// your own tree and forked there (see `--user`).
    ///
    /// Last, `crap` searches the backups of other machines in `~/claude-backups`,
    /// in the order of their names. A backup is a copy of a `~/.claude` directory
    /// with the name `<user>-<host>-dot-claude`. A session from a backup is also
    /// copied into your own tree and forked there. The backup is only read.
    ///
    /// Optional with `--status`: given no id, `--status` lists every session
    /// recorded for the current directory instead of resolving one.
    #[arg(
        value_name = "SESSION_ID",
        required_unless_present_any = ["shell_setup", "status"]
    )]
    session_id: Option<String>,

    /// Id to assign the forked session created by `--here` (must be a UUID).
    ///
    /// Only valid with `--here`. When given, the resumed fork is created with
    /// this exact id (`claude --fork-session --session-id <id>`) — useful when a
    /// caller needs to know the new id in advance. Without it, `crap` generates
    /// a random UUID and pins the fork to that id.
    #[arg(value_name = "NEW_SESSION_ID", requires = "here")]
    new_session_id: Option<String>,

    /// Resume even if the session appears to be running in another process.
    ///
    /// By default `crap` refuses to resume a session that is already open
    /// elsewhere, because two processes writing the same session log can
    /// corrupt it.
    ///
    /// This guard applies only when `crap` resumes the session in place.
    /// `--here`, and `--expand` when the session has a compaction, fork a
    /// fresh session that only reads the original transcript. Thus a live
    /// original never blocks them, and they ignore `--force`.
    #[arg(short, long)]
    force: bool,

    /// Resume the session in the *current* directory instead of its original.
    ///
    /// `crap` symlinks the session into the current directory's project folder
    /// so `claude --resume` can find it here, then resumes it as a forked
    /// (new-id) session — the original transcript is only read, never written,
    /// so this works even if the original session is still live. Use this to
    /// carry a conversation's context into a different working directory.
    ///
    /// Composes with `--user <name>`: a cross-user source is *copied* into your
    /// own tree rather than symlinked, so nothing is linked into another user's
    /// home; a same-user source is symlinked exactly as above.
    #[arg(long)]
    here: bool,

    /// Resume a fork of the session with each compaction undone.
    ///
    /// `/compact` keeps the old messages in the transcript, but a resume loads
    /// only the summary and the messages after it. With `--expand`, `crap` writes
    /// an expanded import: a copy of the transcript under a new id, with each
    /// compaction removed and the messages linked again. Claude resumes that copy
    /// as a fork, thus `/rewind` in the fork lists the prompts from before each
    /// compaction. The original transcript is only read.
    ///
    /// Use it with `--here` to fork in the current directory, or alone to fork in
    /// the original directory. It works with `--user`, and it ignores `--force`.
    /// If the session has no compaction, `crap` says so and continues as without
    /// `--expand`.
    ///
    /// The expanded history can be larger than the context window. `crap` prints
    /// its size on stderr. If it is larger, use `/rewind` before you send the
    /// first message. A short alias: `alias che='crap --here --expand'`.
    #[arg(long, conflicts_with_all = ["status", "forks", "shell_setup"])]
    expand: bool,

    /// Resume another user's session from a specific account.
    ///
    /// `<name>` is resolved as a sibling of your own home (`<home>/../<name>`,
    /// i.e. `/Users/<name>` on macOS or `/home/<name>` on Linux). Only that
    /// user's `~/.claude/projects` tree is searched — your own is skipped, so
    /// `--user` is also how you disambiguate an id on purpose. A readable
    /// foreign transcript is copied into your own tree and resumed as a fork (a
    /// fresh id) at its original directory; the original is only ever read, so
    /// this is safe even while that session is live elsewhere. A `--user`
    /// naming your own account is a same-user hit and resumes in place. With
    /// `--here`, the fork lands in the current directory instead of the
    /// session's original one.
    ///
    /// Not required for a cross-user resume: with no `--user` the lookup is
    /// self-first and falls back to the sibling homes on its own, so the flag
    /// is only for forcing one particular account. With `--user`, `crap` never
    /// searches the backups in `~/claude-backups`.
    #[arg(long, value_name = "NAME", conflicts_with = "shell_setup")]
    user: Option<String>,

    /// Print the session's conversational state and exit, without resuming.
    ///
    /// With a session id, emits one scriptable token: `waiting-for-user`
    /// (Claude finished and is waiting on you), `busy` (a tool call or reply is
    /// in flight), `awaiting-assistant` (you spoke last and Claude hasn't
    /// replied), or `empty`. If the session is currently open in a live `claude`
    /// process, its own status is reported instead, as
    /// `<status> (live, pid <pid>)`.
    ///
    /// With no id, lists every session recorded for the current directory —
    /// each with its state and the times its transcript was started and last
    /// written.
    #[arg(long)]
    status: bool,

    /// Show what the fork log of `crap` knows about the session, then exit.
    ///
    /// The report lists each fork of the session, with `saved` or `not saved`,
    /// and the chain of sessions that it was forked from. It resumes nothing and
    /// writes nothing. The log has only the forks that `crap` started: `--here`,
    /// `--expand`, the cross-user resume, and the resume from a backup. An
    /// `--expand` fork shows `(expanded)`.
    ///
    /// Each such fork adds one JSON line to `forks.jsonl` in the `crap`
    /// directory of your data directory: `~/Library/Application Support/crap`
    /// on macOS, `$XDG_DATA_HOME/crap` (else `~/.local/share/crap`) on Linux.
    #[arg(long, conflicts_with_all = ["here", "status", "shell_setup", "user", "force"])]
    forks: bool,

    /// With `--forks`: also read the transcripts of your own tree, then report
    /// each one that shares a uuid value with the session.
    ///
    /// The scan reads every transcript in your own `~/.claude/projects` tree. It
    /// reports each transcript that shares a top-level `uuid` value with the
    /// transcript of the id, with the count of shared values and the relation:
    /// `fork`, `source`, or `related`. It finds forks that are not in the fork
    /// log. It reads only your own tree, and it skips subagent transcripts.
    #[arg(long, requires = "forks")]
    scan: bool,

    /// Emit machine-readable JSON instead of human-formatted text.
    ///
    /// Only valid with `--status`. With a session id it prints one object;
    /// with no id it prints an array of one object per session. Timestamps are
    /// the raw ISO 8601 values from the transcript.
    #[arg(long, requires = "status")]
    json: bool,

    /// Install the `crap` shell function into your shell config, then exit.
    ///
    /// Run this once: `crap --shell-setup`. After re-sourcing your shell,
    /// `crap <session-id>` will cd into the session's directory and resume it.
    #[arg(long)]
    shell_setup: bool,
}

/// Whether a session that is already live in another process should block a
/// resume of it.
///
/// The default resume mode reuses the session id, so a second process would
/// append to the same transcript as the live one — that can corrupt it, so a
/// live session blocks the resume unless `--force` overrides it. `--here`
/// resumes with `--fork-session`, which only *reads* the original transcript
/// and writes a fresh file, so a live original can never be corrupted by it —
/// `--here` therefore never blocks (and `--force` is irrelevant to it).
/// `--expand` with a compaction forks too, and `run_resume` returns before it
/// asks this function.
fn should_block_for_live(here: bool, force: bool) -> bool {
    !here && !force
}

/// Aborts with a clear message if `session_id` is already open in another live
/// process and [`should_block_for_live`] says that should block this resume.
fn abort_if_session_live(session_id: &str, here: bool, force: bool) {
    if !should_block_for_live(here, force) {
        return;
    }
    if let Some(live) =
        claude_sessions_dir().and_then(|s| find_live_session(&s, session_id, pid_is_alive))
    {
        let status = live.status.as_deref().unwrap_or("running");
        eprintln!(
            "{} session '{session_id}' is already running (pid {}, {status})",
            "Error:".red().bold(),
            live.pid
        );
        eprintln!("       in {}", live.cwd);
        eprintln!("       resuming it again can corrupt the session log.");
        eprintln!(
            "       re-run with {} to resume anyway.",
            "--force".yellow()
        );
        exit(exit_codes::SESSION_ALREADY_RUNNING);
    }
}

/// Reports a session id that was not found under any searched root, and exits
/// with [`exit_codes::SESSION_NOT_FOUND`].
///
/// Every not-found path goes through here so the message is assembled in exactly
/// one place: the headline, the "where I looked" summary, the owner-only
/// guidance, and the list of unreadable backup directories are facets of one
/// answer, and splitting them across call sites is how they drift. The headline
/// hedges — "no *readable* Claude session" — precisely when the scan was refused
/// entry somewhere, because with an opaque directory in the way "it is not here"
/// is a certainty `crap` does not have; a clean miss keeps the flat wording it
/// has always had.
///
/// The working directory is resolved here rather than threaded in from the
/// callers, because it is only ever needed for the guidance. A failure is
/// harmless: it costs the `mkdir` line its destination, while the count lines,
/// the account name, and the `sudo -u <user> find` that actually locates the
/// transcript are all still there.
fn exit_session_not_found(session_id: &str, roots: &[UserProjects], skipped: &[SkippedDir]) -> ! {
    let pwd = std::env::current_dir().unwrap_or_default();
    let qualifier = if skipped.is_empty() { "" } else { "readable " };
    eprintln!(
        "{} no {qualifier}Claude session found with id '{session_id}'",
        "Error:".red().bold()
    );
    eprint!("{}", format_searched_roots(roots));
    eprint!(
        "{}",
        format_owner_only_guidance(session_id, roots, skipped, &pwd)
    );
    eprint!("{}", format_unreadable_backups(skipped));
    exit(exit_codes::SESSION_NOT_FOUND);
}

/// Handles `crap --here <id> [<new-id>] [--user <name>]`: import the session
/// into the current directory's project folder and emit the here-mode output
/// the shell function consumes.
///
/// The output always pins the fork to an id. That id is `new_session_id` when
/// the user gave one, or else a UUID v4 that `crap` generates. Both go through
/// [`fork_id_or_exit`], so the same checks apply to both.
///
/// The session is located across `roots` (the current user's own tree, or a
/// sibling's tree when `--user` was given). A same-user hit is symlinked; a
/// cross-user hit is copied into `dest_projects_dir` (always the current user's
/// tree). Either way `--here` stays in the current directory and forks, so a
/// live original is never blocked or corrupted. Each fork adds one line to the
/// fork log at `fork_log` (see [`log_fork`]) before the output is printed.
fn run_here(
    roots: &[UserProjects],
    dest_projects_dir: &Path,
    session_id: &str,
    new_session_id: Option<&str>,
    force: bool,
    expand: bool,
    fork_log: Option<&Path>,
) -> ! {
    let Ok(pwd) = std::env::current_dir() else {
        eprintln!(
            "{} could not determine the current directory",
            "Error:".red().bold()
        );
        exit(exit_codes::HERE_PWD_UNAVAILABLE);
    };

    // Choose the fork id before anything is imported, so a refused id leaves
    // no stray import. The fork lands in our own tree, so the collision check
    // looks there.
    let fork_id = fork_id_or_exit(dest_projects_dir, new_session_id);

    if expand {
        // Exits unless the session has no compaction. Then the run continues
        // as without `--expand`.
        expand_here_or_continue(
            roots,
            dest_projects_dir,
            &pwd,
            session_id,
            &fork_id,
            fork_log,
        );
    }

    // Guard before creating anything, so an aborted resume leaves no stray link.
    abort_if_session_live(session_id, true, force);

    match resolve_here_import(roots, dest_projects_dir, &pwd, session_id) {
        Ok(import) => {
            log_fork(
                fork_log,
                &fork_log::ForkRecord {
                    time: fork_time_now(),
                    source_id: session_id.to_string(),
                    fork_id: fork_id.as_str().to_string(),
                    source_user: import.source_user,
                    source_dir: recorded_cwd(&import.source_transcript),
                    fork_dir: pwd.to_string_lossy().into_owned(),
                    kind: fork_log::ForkKind::Here,
                    expanded: false,
                },
            );
            print!(
                "{}",
                format_here_output(session_id, &fork_id, import.link.as_deref())
            );
            exit(0);
        }
        Err(err) => exit_for_here_error(&err, session_id, roots),
    }
}

/// Prints why `--here` could not place `session_id`, and exits.
fn exit_for_here_error(err: &HereResolveError, session_id: &str, roots: &[UserProjects]) -> ! {
    match err {
        HereResolveError::InvalidSessionId => {
            eprintln!(
                "{} '{session_id}' is not a valid session id",
                "Error:".red().bold()
            );
            exit(exit_codes::INVALID_SESSION_ID);
        }
        HereResolveError::SessionNotFound { skipped } => {
            exit_session_not_found(session_id, roots, skipped);
        }
        HereResolveError::Io(err) => {
            eprintln!(
                "{} could not prepare this directory for '{session_id}': {err}",
                "Error:".red().bold()
            );
            exit(exit_codes::HERE_LINK_ERROR);
        }
    }
}

/// The hanging indent of the lines that follow `Note:` on stderr: the width of
/// `Note: `.
const NOTE_INDENT: &str = "      ";

/// The note that `crap` prints when `--expand` finds no compaction in the
/// session. Two lines, each ended with a newline.
fn format_no_compaction_note(session_id: &str) -> String {
    format!(
        "{} session {session_id} has no compaction, so there is nothing to expand.\n\
         {NOTE_INDENT}crap continues as without --expand.\n",
        "Note:".bold()
    )
}

/// The note that `crap` prints after it expanded a session. Up to four lines,
/// each ended with a newline.
///
/// `compactions` is the count of compactions that `crap` undid.
/// `last_pre_tokens` is the size of the context before the last compaction. The
/// line about it is left out when the transcript does not give the size.
fn format_expand_note(
    session_id: &str,
    compactions: usize,
    last_pre_tokens: Option<u64>,
) -> String {
    let plural = if compactions == 1 { "" } else { "s" };
    let mut note = format!(
        "{} crap expanded {compactions} compaction{plural} of session {session_id}.\n",
        "Note:".bold()
    );
    if let Some(tokens) = last_pre_tokens {
        note.push_str(&format!(
            "{NOTE_INDENT}Before the last compaction, the context held {tokens} tokens.\n"
        ));
    }
    note.push_str(&format!(
        "{NOTE_INDENT}The expanded history can be larger than the context window.\n\
         {NOTE_INDENT}If it is larger, use /rewind before you send the first message.\n"
    ));
    note
}

/// An expanded import that [`write_expansion_or_exit`] wrote.
#[derive(Debug)]
struct WrittenImport {
    /// The session id of the import. It is the first field of the wire output.
    id: ImportId,
    /// The path of the import file, in the project folder of the target
    /// directory.
    path: PathBuf,
}

/// The one shared step of both `--expand` modes: expands the transcript at
/// `source` and writes the import into the project folder of `target_dir`
/// under `dest_projects_dir`.
///
/// The function chooses the import id, reads the source, undoes each
/// compaction in memory, writes the import, and prints the size note on
/// stderr. It returns the import id and the path of the import. When the
/// transcript has no compaction, it prints the no-compaction note, writes
/// nothing, and returns `None`, so the caller continues as without
/// `--expand`. On every failure it prints the failure and exits: a read
/// failure of the source, an expansion that `crap` cannot do
/// ([`exit_codes::EXPAND_FAILED`]), a refused import id, and a write failure.
/// No failure leaves an import.
fn write_expansion_or_exit(
    source: &Path,
    dest_projects_dir: &Path,
    target_dir: &Path,
    session_id: &str,
) -> Option<WrittenImport> {
    // Choose the import id before any write, as the fork id was chosen.
    let id = import_id_or_exit(dest_projects_dir);
    let fail = |action: &str, err: &dyn std::fmt::Display| -> ! {
        eprintln!(
            "{} could not {action} of '{session_id}': {err}",
            "Error:".red().bold()
        );
        exit(exit_codes::HERE_LINK_ERROR);
    };
    let bytes = match std::fs::read(source) {
        Ok(bytes) => bytes,
        Err(err) => fail("read the transcript", &err),
    };
    let expansion = match expand::expand_transcript(&bytes, id.as_str()) {
        Ok(expand::ExpandOutcome::Expanded(expansion)) => expansion,
        Ok(expand::ExpandOutcome::NoCompaction) => {
            eprint!("{}", format_no_compaction_note(session_id));
            return None;
        }
        Err(err) => exit_with_failure(&describe_expand_error(session_id, &err)),
    };
    let path =
        match write_expanded_import(dest_projects_dir, target_dir, &id, &expansion.transcript) {
            Ok(path) => path,
            Err(err) => fail("write the expanded import", &err),
        };
    eprint!(
        "{}",
        format_expand_note(session_id, expansion.compactions, expansion.last_pre_tokens)
    );
    Some(WrittenImport { id, path })
}

/// The `--expand` part of `crap --here --expand <id>`.
///
/// It locates the transcript and calls [`write_expansion_or_exit`] with the
/// current directory `pwd` as the target. On success it logs the fork, prints
/// the here-mode output for the import, and exits. The fork log names the
/// ORIGINAL session as the source. When the transcript has no compaction, the
/// function writes nothing and returns, and the caller continues as without
/// `--expand`.
fn expand_here_or_continue(
    roots: &[UserProjects],
    dest_projects_dir: &Path,
    pwd: &Path,
    session_id: &str,
    fork_id: &ForkId,
    fork_log: Option<&Path>,
) {
    let (source, root) = match locate_here_source(roots, session_id) {
        Ok(found) => found,
        Err(err) => exit_for_here_error(&err, session_id, roots),
    };
    let Some(import) = write_expansion_or_exit(&source, dest_projects_dir, pwd, session_id) else {
        return;
    };
    log_fork(
        fork_log,
        &fork_log::ForkRecord {
            time: fork_time_now(),
            source_id: session_id.to_string(),
            fork_id: fork_id.as_str().to_string(),
            source_user: root.owner.name().to_string(),
            source_dir: recorded_cwd(&source),
            fork_dir: pwd.to_string_lossy().into_owned(),
            kind: fork_log::ForkKind::Here,
            expanded: true,
        },
    );
    print!(
        "{}",
        format_here_output(import.id.as_str(), fork_id, Some(&import.path))
    );
    exit(0);
}

/// Adds `record` to the fork log at `log`, or shows a warning on stderr.
/// The log must not stop a fork, so a failure never changes the exit status.
fn log_fork(log: Option<&Path>, record: &fork_log::ForkRecord) {
    match log {
        None => eprintln!(
            "{} the data directory of this user is not known, so the fork is not in the fork log",
            "Warning:".yellow().bold()
        ),
        Some(path) => {
            if let Err(err) = fork_log::append_fork_record(path, record) {
                eprintln!(
                    "{} could not add the fork to the fork log {}: {err}",
                    "Warning:".yellow().bold(),
                    path.display()
                );
            }
        }
    }
}

/// Handles `crap --forks <id>`: print what the fork log knows about the session.
///
/// The report names each fork of the session, with `saved` or `not saved`, and
/// the chain of sessions that it was forked from. A fork is `saved` when
/// [`find_session_across`] finds its transcript, the same lookup that
/// `crap --status <fork-id>` uses. The function resumes nothing and writes
/// nothing. Three cases give a warning on stderr: the data directory is not
/// known, the log cannot be read, and some lines of the log cannot be read. A
/// log file that does not exist is an empty log and gives no warning. The
/// report uses the records that could be read. When the log does not know the
/// id (no fork and no source) and no transcript has the id, the function exits
/// with [`exit_codes::SESSION_NOT_FOUND`]. The miss names each backup directory
/// that could not be read. When the log knows the id, the
/// report prints and the exit code is 0, also when no transcript has the id.
///
/// With `scan`, the function then reads the transcripts of `projects_dir`, the
/// own projects tree of the user, and prints each one that shares a `uuid`
/// value with the transcript of the id (see [`fork_scan`]). It finds forks that
/// the log does not hold. When no transcript has the id, it says so. When the
/// transcript of the id cannot be read, or the search for its `uuid` values
/// cannot be made, the scan stops with a warning on stderr. Each other
/// transcript or folder that cannot be read adds to a count line of the report
/// on stdout. The exit code stays 0 in both cases.
fn run_forks(
    roots: &[UserProjects],
    projects_dir: &Path,
    fork_log: Option<&Path>,
    session_id: &str,
    scan: bool,
) -> ! {
    if !is_valid_session_id(session_id) {
        eprintln!(
            "{} '{session_id}' is not a valid session id",
            "Error:".red().bold()
        );
        exit(exit_codes::INVALID_SESSION_ID);
    }
    let warn = |message: String| eprintln!("{} {message}", "Warning:".yellow().bold());
    let records = match fork_log {
        None => {
            warn(
                "the data directory of this user is not known, so there is no fork log to read"
                    .to_string(),
            );
            Vec::new()
        }
        Some(path) => match fork_log::read_fork_log(path) {
            Ok(log) => {
                if log.unreadable_lines > 0 {
                    let noun = if log.unreadable_lines == 1 {
                        "line"
                    } else {
                        "lines"
                    };
                    warn(format!(
                        "{} {noun} of the fork log {} could not be read",
                        log.unreadable_lines,
                        path.display()
                    ));
                }
                log.records
            }
            Err(err) => {
                warn(format!(
                    "could not read the fork log {}: {err}",
                    path.display()
                ));
                Vec::new()
            }
        },
    };

    let forks: Vec<fork_log::ForkLine<'_>> = fork_log::forks_of(&records, session_id)
        .into_iter()
        .map(|record| fork_log::ForkLine {
            record,
            saved: matches!(
                find_session_across(roots, &record.fork_id),
                FoundSession::Found { .. }
            ),
        })
        .collect();
    let chain = fork_log::source_chain(&records, session_id);
    let transcript = find_session_across(roots, session_id);

    let log_knows_id = !forks.is_empty() || !chain.links.is_empty();
    if !log_knows_id {
        if let FoundSession::NotFound { skipped } = &transcript {
            eprintln!(
                "{} no Claude session and no fork log line has id '{session_id}'",
                "Error:".red().bold()
            );
            eprint!("{}", format_searched_roots(roots));
            eprint!("{}", format_unreadable_backups(skipped));
            exit(exit_codes::SESSION_NOT_FOUND);
        }
    }
    print!(
        "{}",
        fork_log::format_log_report(session_id, &forks, &chain)
    );
    if scan {
        println!();
        match transcript {
            FoundSession::Found { path, .. } => {
                match fork_scan::scan_for_relatives(projects_dir, session_id, &path) {
                    Ok(report) => print!(
                        "{}",
                        fork_scan::format_scan_report(session_id, projects_dir, &report)
                    ),
                    Err(err) => warn(format!(
                        "the scan stopped at the transcript {}: {err}",
                        path.display()
                    )),
                }
            }
            FoundSession::NotFound { .. } => {
                println!("The scan has nothing to compare: no transcript has id {session_id}.");
            }
        }
    }
    exit(0);
}

/// Returns the time of now in RFC 3339 and UTC, to the second, for a fork
/// record. Example: `2026-10-28T01:51:22Z`.
fn fork_time_now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Handles `crap --status <id> [--user <name>]`: print the session's state to
/// stdout and exit.
///
/// The session is located across `roots` — the current user's own tree (self
/// first, then sibling homes and backups on a miss), or a single sibling's tree
/// when `--user` was given — exactly like the resume forms, so a foreign
/// session's state is reported without ever copying, forking, or writing
/// anywhere. Prints the bare state token by default, or the full report as JSON
/// when `json` is set. A miss goes through the shared not-found path, so an id
/// that turned up in nothing readable while owner-only directories were skipped
/// gets the same actionable guidance the resume forms print.
fn run_status(roots: &[UserProjects], session_id: &str, json: bool) -> ! {
    let sessions_dir = claude_sessions_dir().unwrap_or_default();
    match resolve_status_report(roots, &sessions_dir, session_id, pid_is_alive) {
        Ok(report) => {
            if json {
                println!("{}", format_status_json(&report));
            } else {
                println!("{}", report.state);
            }
            exit(0);
        }
        Err(StatusError::InvalidSessionId) => {
            eprintln!(
                "{} '{session_id}' is not a valid session id",
                "Error:".red().bold()
            );
            exit(exit_codes::INVALID_SESSION_ID);
        }
        Err(StatusError::SessionNotFound { skipped }) => {
            exit_session_not_found(session_id, roots, &skipped);
        }
    }
}

/// Handles `crap --status` with no id: list every session recorded for the
/// current directory, then exit.
///
/// Prints a table by default, or a JSON array when `json` is set.
fn run_dir_status(projects_dir: &Path, json: bool) -> ! {
    let Ok(pwd) = std::env::current_dir() else {
        eprintln!(
            "{} could not determine the current directory",
            "Error:".red().bold()
        );
        exit(exit_codes::HERE_PWD_UNAVAILABLE);
    };
    let sessions_dir = claude_sessions_dir().unwrap_or_default();
    let reports = resolve_dir_statuses(projects_dir, &sessions_dir, &pwd, pid_is_alive);
    if json {
        println!("{}", format_dir_statuses_json(&reports));
    } else {
        print!("{}", format_dir_statuses(&pwd, &reports));
    }
    exit(0);
}

/// What `crap` should print, and exit with, for a session it located but could
/// not resolve to a usable working directory.
///
/// A fork id that [`choose_fork_id`] refused uses the same shape, through
/// [`describe_fork_id_error`].
///
/// Bundling the three facets of one answer — headline, detail, exit code — is
/// what keeps them from drifting: the `--here` hint is only ever true advice
/// when the *directory* is the problem (the transcript read fine, only its cwd
/// is gone or sealed), and welding "print the hint" to "exit `DIRECTORY_MISSING`
/// / `DIRECTORY_UNREADABLE`" in a single value is what guarantees the two always
/// travel together. Carried as plain text with the caller colorizing the
/// `Error:` prefix, matching every other formatter in this file, so the mapping
/// stays unit-testable without spawning a subprocess.
struct ResolveFailure {
    /// The headline, printed after the red `Error:` prefix.
    headline: String,
    /// The indented detail lines that follow it, already newline-terminated —
    /// empty when there is nothing more to say.
    detail: String,
    /// The process exit code.
    code: i32,
}

/// Maps a [`ResolveError`] to the failure it should produce, for the form of
/// the command that failed.
///
/// The two directory variants carry the `crap --here <id>` escape hatch because
/// `--here` ignores the recorded directory entirely, so it succeeds in exactly
/// the case that just failed. The two non-directory variants deliberately do
/// not: a transcript that could not be read, or that records no cwd at all, is
/// not something `--here` can route around, and dangling the hint there would
/// be a false lead. That "only the directory failures get the hint" rule lives
/// here, in one place, precisely so it cannot be half-applied.
///
/// With `expand`, the hint for a directory failure names `crap --here
/// --expand <id>`, so the user keeps the expansion when the fork moves to
/// the current directory.
fn describe_resolve_error_for(
    session_id: &str,
    err: &ResolveError,
    expand: bool,
) -> ResolveFailure {
    let here_command = if expand {
        format!("crap --here --expand {session_id}")
    } else {
        format!("crap --here {session_id}")
    };
    /// The hanging indent that aligns a detail line under the `Error:` prefix,
    /// matching every other multi-line message in this binary.
    const INDENT: &str = "       ";

    // Both directory failures share one detail body: the offending path, then the
    // escape hatch. Only the headline distinguishes "gone" from "sealed", so the
    // shared shape is built once and the two arms supply just the headline.
    let directory_failure = |headline: String, path: &Path, code: i32| ResolveFailure {
        headline,
        detail: format!(
            "{INDENT}{}\n\
             {INDENT}use '{here_command}' to fork it in the current directory instead.\n",
            path.display()
        ),
        code,
    };

    match err {
        ResolveError::SessionNotFound => ResolveFailure {
            headline: format!("no Claude session found with id '{session_id}'"),
            detail: String::new(),
            code: exit_codes::SESSION_NOT_FOUND,
        },
        ResolveError::NoCwdInSession => ResolveFailure {
            headline: format!("session '{session_id}' has no recorded working directory"),
            detail: String::new(),
            code: exit_codes::NO_CWD_IN_SESSION,
        },
        ResolveError::DirectoryMissing(path) => directory_failure(
            format!("the directory for session '{session_id}' no longer exists:"),
            path,
            exit_codes::DIRECTORY_MISSING,
        ),
        ResolveError::DirectoryUnreadable(path) => directory_failure(
            format!(
                "the directory for session '{session_id}' cannot be entered from this account:"
            ),
            path,
            exit_codes::DIRECTORY_UNREADABLE,
        ),
    }
}

/// Maps a [`ForkIdError`] to the failure that `crap` prints and exits with.
///
/// A supplied id keeps the messages and the exit codes that
/// `crap --here <id> <new-id>` always had. A generated id gets its own words,
/// because the user typed no id. So a message about a generated id says that
/// `crap` generated it, and the advice for a generated collision is to run the
/// command again, which generates a new id. The exit code depends only on the
/// check that failed.
fn describe_fork_id_error(err: &ForkIdError) -> ResolveFailure {
    /// The hanging indent that aligns a detail line under the `Error:` prefix,
    /// matching every other multi-line message in this binary.
    const INDENT: &str = "       ";

    match err {
        ForkIdError::Invalid { id, origin } => ResolveFailure {
            headline: match origin {
                ForkIdOrigin::Supplied => format!("'{id}' is not a valid session id"),
                ForkIdOrigin::Generated => {
                    format!("the generated fork id '{id}' is not a valid session id")
                }
            },
            detail: String::new(),
            code: exit_codes::INVALID_SESSION_ID,
        },
        ForkIdError::Exists { id, origin } => match origin {
            ForkIdOrigin::Supplied => ResolveFailure {
                headline: format!("a session with id '{id}' already exists"),
                detail: format!("{INDENT}choose a fresh id so the fork does not overwrite it\n"),
                code: exit_codes::NEW_SESSION_ID_EXISTS,
            },
            ForkIdOrigin::Generated => ResolveFailure {
                headline: format!("the generated fork id '{id}' already names a session"),
                detail: format!("{INDENT}run the command again to get a new id\n"),
                code: exit_codes::NEW_SESSION_ID_EXISTS,
            },
        },
    }
}

/// Maps a [`fork_id::ImportIdError`] to the failure that `crap` prints and
/// exits with. `crap` generates the import id, so both messages say so.
fn describe_import_id_error(err: &fork_id::ImportIdError) -> ResolveFailure {
    match err {
        fork_id::ImportIdError::Invalid { id } => ResolveFailure {
            headline: format!("the generated import id '{id}' is not a valid session id"),
            detail: String::new(),
            code: exit_codes::INVALID_SESSION_ID,
        },
        fork_id::ImportIdError::Exists { id } => ResolveFailure {
            headline: format!("the generated import id '{id}' already names a session"),
            detail: "       run the command again to get a new id\n".to_string(),
            code: exit_codes::NEW_SESSION_ID_EXISTS,
        },
    }
}

/// Maps an [`expand::ExpandError`] to the failure that `crap` prints and exits
/// with ([`exit_codes::EXPAND_FAILED`]).
///
/// Every error ends with the line `No import was written.`, because `crap`
/// writes the import only after the expansion succeeds. `HistoryMissing`
/// gets two more lines: it names the case of a fork that Claude made after a
/// compaction, and the way to find the session that holds the full history.
fn describe_expand_error(session_id: &str, err: &expand::ExpandError) -> ResolveFailure {
    /// The hanging indent that aligns a detail line under the `Error:` prefix,
    /// matching every other multi-line message in this binary.
    const INDENT: &str = "       ";

    let hint = match err {
        expand::ExpandError::HistoryMissing { .. } => format!(
            "{INDENT}A fork that Claude made after a compaction starts at the summary.\n\
             {INDENT}Expand the session that the fork came from. 'crap --forks {session_id}' names it when crap made the fork.\n"
        ),
        _ => String::new(),
    };
    ResolveFailure {
        headline: format!("cannot expand session '{session_id}': {err}"),
        detail: format!("{hint}{INDENT}No import was written.\n"),
        code: exit_codes::EXPAND_FAILED,
    }
}

/// Prints `failure` to stderr, with a red `Error:` prefix on the headline, and
/// exits with its code.
fn exit_with_failure(failure: &ResolveFailure) -> ! {
    eprintln!("{} {}", "Error:".red().bold(), failure.headline);
    eprint!("{}", failure.detail);
    exit(failure.code);
}

/// Handles the default resume (`crap <id> [--user X]`): locate the session
/// across `roots`, then resume it and exit.
///
/// A hit in the current user's own tree (`is_self`) resumes in place — `cd` to
/// the recorded directory and `claude --resume <id>` — exactly as before. A hit
/// in another user's tree is copied into the current user's tree
/// (`dest_projects_dir`, always our own) and forked at its original directory:
/// the foreign transcript is only ever read, and every write lands under the
/// current user's home. That fork is pinned to a UUID v4 that `crap` generates
/// and checks with [`fork_id_or_exit`]. Emits the output the shell function
/// consumes.
///
/// With `expand` (`crap --expand <id>`), a session with a compaction always
/// forks, also a same-user hit: [`write_expansion_or_exit`] writes the expanded
/// import into the project folder of the original directory, and the output is
/// the cross-user shape with the import as the session to resume. The live
/// check does not apply, because a fork never writes to the original. A session
/// with no compaction continues as without `expand`.
fn run_resume(
    roots: &[UserProjects],
    dest_projects_dir: &Path,
    session_id: &str,
    force: bool,
    expand: bool,
    fork_log: Option<&Path>,
) -> ! {
    if !is_valid_session_id(session_id) {
        eprintln!(
            "{} '{session_id}' is not a valid session id",
            "Error:".red().bold()
        );
        exit(exit_codes::INVALID_SESSION_ID);
    }

    let (path, root) = match find_session_across(roots, session_id) {
        FoundSession::Found { path, root } => (path, root),
        FoundSession::NotFound { skipped } => {
            exit_session_not_found(session_id, roots, &skipped);
        }
    };

    let dir = match session_dir_from_transcript(&path) {
        Ok(dir) => dir,
        // One decision function owns which message, which detail, and which exit
        // code every resolve failure gets; the call site only colorizes the
        // `Error:` prefix and prints what it is handed. Keeping the mapping out of
        // this `match` is what stops the four cases — and in particular the
        // `--here` hint that only two of them carry — from drifting apart.
        Err(err) => exit_with_failure(&describe_resolve_error_for(session_id, &err, expand)),
    };

    if expand {
        // A fork never writes to the original, so a live original never
        // blocks it. Choose the fork id first, so a refused id leaves no
        // import. When the session has no compaction, the run continues as
        // without `--expand`.
        let fork_id = fork_id_or_exit(dest_projects_dir, None);
        if let Some(import) = write_expansion_or_exit(&path, dest_projects_dir, &dir, session_id) {
            log_fork(
                fork_log,
                &fork_log::ForkRecord {
                    time: fork_time_now(),
                    source_id: session_id.to_string(),
                    fork_id: fork_id.as_str().to_string(),
                    source_user: root.owner.name().to_string(),
                    source_dir: Some(dir.to_string_lossy().into_owned()),
                    fork_dir: dir.to_string_lossy().into_owned(),
                    kind: fork_log::ForkKind::ForkAt,
                    expanded: true,
                },
            );
            print!(
                "{}",
                format_fork_at_output(import.id.as_str(), &fork_id, Some(&import.path), &dir)
            );
            exit(0);
        }
    }

    if root.owner.is_self() {
        // Same-user hit: resume the very session in place, as today.
        abort_if_session_live(session_id, false, force);
        print!("{}", format_output(&dir, session_id));
        exit(0);
    }

    // Cross-user hit: copy the foreign transcript into our own tree at the
    // original directory's project folder, then fork it there. The fork only
    // reads the copy, so a live original is never blocked and never corrupted.
    // Choose the fork id before the copy is made, so a refused id leaves no
    // stray copy. The fork lands in our own tree, so the collision check looks
    // there.
    let fork_id = fork_id_or_exit(dest_projects_dir, None);
    match prepare_import(dest_projects_dir, &path, &dir, session_id, ImportMode::Copy) {
        Ok(link) => {
            log_fork(
                fork_log,
                &fork_log::ForkRecord {
                    time: fork_time_now(),
                    source_id: session_id.to_string(),
                    fork_id: fork_id.as_str().to_string(),
                    source_user: root.owner.name().to_string(),
                    source_dir: Some(dir.to_string_lossy().into_owned()),
                    fork_dir: dir.to_string_lossy().into_owned(),
                    kind: fork_log::ForkKind::ForkAt,
                    expanded: false,
                },
            );
            print!(
                "{}",
                format_fork_at_output(session_id, &fork_id, link.as_deref(), &dir)
            );
            exit(0);
        }
        Err(err) => {
            eprintln!(
                "{} could not import session '{session_id}': {err}",
                "Error:".red().bold()
            );
            exit(exit_codes::HERE_LINK_ERROR);
        }
    }
}

/// Adds the machine backups of `~/claude-backups` after `roots`, sorted by label.
///
/// Only a search with no `--user` calls this. When the list of backups cannot be
/// read, one [`Owner::UnlistedBackups`] root names `~/claude-backups` itself.
/// The search records that root as skipped and does not read it again.
///
/// `dir` is the directory of the backups, and `listed` is the result of reading it.
fn with_backups(
    mut roots: Vec<UserProjects>,
    dir: PathBuf,
    listed: std::io::Result<Vec<claude_transcript::Backup>>,
) -> Vec<UserProjects> {
    match listed {
        Ok(backups) => roots.extend(backups.into_iter().map(|backup| UserProjects {
            owner: Owner::Backup(backup.label),
            projects_dir: backup.projects,
        })),
        Err(_) => {
            let label = dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default()
                .to_string();
            roots.push(UserProjects {
                owner: Owner::UnlistedBackups(label),
                projects_dir: dir,
            });
        }
    }
    roots
}

/// Builds the ordered search roots for a session lookup, honoring `--user`.
///
/// This is the one place that reads the env-coupled home layout —
/// `home.file_name()` (the current account name) and `home.parent()` (the users'
/// parent directory) — so [`self_projects`], [`user_projects`], and
/// [`enumerate_user_projects`] stay pure and tempdir-testable. The default
/// resume, `--here`, and `--status <id>` all resolve their roots through here, so
/// a cross-user source is reachable identically from every form.
///
/// With no `--user`, the current user's own tree is searched first and, only on a
/// miss, every sibling home that has run Claude (self-first, so an id the current
/// user already owns always wins and the common case never reaches another home).
/// The machine backups of `~/claude-backups` come last, after all the accounts
/// (see [`with_backups`]). `--user` never searches a backup.
/// With `--user <name>`, only that sibling's tree is searched — the current user's
/// is skipped, which is also how an id is disambiguated on purpose.
///
/// A `--user` naming no account with a `.claude/projects` tree (a typo, or an
/// account that never ran Claude) exits with [`exit_codes::INVALID_USER`] *here*,
/// before any lookup, so the message points at the account rather than at the id.
/// An owner-only tree is a valid target — a real account merely sealed to us — so
/// it resolves and the search's owner-only guidance handles it. A home with no
/// resolvable parent/name keeps today's single-user behavior with no fallback.
fn resolve_search_roots(home: &Path, user: Option<&str>) -> Vec<UserProjects> {
    match user {
        None => {
            let roots = match (home.file_name().and_then(|n| n.to_str()), home.parent()) {
                (Some(self_name), Some(users_parent)) => {
                    enumerate_user_projects(users_parent, self_name)
                }
                // A home with no resolvable parent/name (unusual): keep today's
                // single-user behavior exactly, with no cross-user fallback.
                _ => vec![self_projects(home)],
            };
            with_backups(
                roots,
                claude_transcript::backups_dir(home),
                claude_transcript::backups(home),
            )
        }
        Some(name) => {
            let (Some(self_name), Some(users_parent)) =
                (home.file_name().and_then(|n| n.to_str()), home.parent())
            else {
                eprintln!(
                    "{} could not resolve sibling users from your home {}",
                    "Error:".red().bold(),
                    home.display()
                );
                exit(exit_codes::NO_HOME_DIR);
            };
            match resolve_user_roots(users_parent, name, self_name) {
                UserRoots::Resolved(roots) => roots,
                UserRoots::Invalid { name, available } => {
                    eprint!(
                        "{} {}",
                        "Error:".red().bold(),
                        format_invalid_user(&name, &available)
                    );
                    exit(exit_codes::INVALID_USER);
                }
            }
        }
    }
}

fn main() {
    let cli = Cli::parse();

    if cli.shell_setup {
        match setup_shell_integration() {
            Ok(()) => exit(0),
            Err(e) => {
                eprintln!("{} {e}", "Error:".red().bold());
                exit(exit_codes::SHELL_SETUP_ERROR);
            }
        }
    }

    let Some(home) = dirs::home_dir() else {
        eprintln!(
            "{} could not determine your home directory",
            "Error:".red().bold()
        );
        exit(exit_codes::NO_HOME_DIR);
    };
    let projects_dir = claude_transcript::projects_dir(&home);

    if cli.status {
        match cli.session_id.as_deref() {
            // `--status <id>` gains the same cross-user discovery as resume: build
            // the search roots (self-first, or one sibling for `--user`) and look
            // the id up across them, read-only. The no-id form lists sessions for
            // the current directory, which is inherently the current user's, so it
            // stays self-only and ignores `--user`.
            Some(id) => {
                let roots = resolve_search_roots(&home, cli.user.as_deref());
                run_status(&roots, id, cli.json);
            }
            None => run_dir_status(&projects_dir, cli.json),
        }
    }

    // The clap `required_unless_present_any` guarantees an id is present once we
    // are past the `--shell-setup` and `--status` paths above.
    let session_id = cli
        .session_id
        .expect("session id is required without --shell-setup or --status");

    // The one place that reads the environment for the fork log, like
    // `self_projects` for the home layout.
    let fork_log = dirs::data_dir().map(|data| fork_log::fork_log_path(&data));

    if cli.forks {
        let roots = resolve_search_roots(&home, None);
        run_forks(
            &roots,
            &projects_dir,
            fork_log.as_deref(),
            &session_id,
            cli.scan,
        );
    }

    // Build the search roots (self-first, or one sibling for `--user`); a bad
    // `--user` exits here, before either `run_here` or `run_resume`, so
    // `--here --user <ghost>` rejects for free. Both `--here` and the default
    // resume search the same roots, so a cross-user source is reachable either
    // way.
    let roots = resolve_search_roots(&home, cli.user.as_deref());

    if cli.here {
        run_here(
            &roots,
            &projects_dir,
            &session_id,
            cli.new_session_id.as_deref(),
            cli.force,
            cli.expand,
            fork_log.as_deref(),
        );
    }

    run_resume(
        &roots,
        &projects_dir,
        &session_id,
        cli.force,
        cli.expand,
        fork_log.as_deref(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    /// A representative session id used across tests.
    const SAMPLE_ID: &str = "11111111-2222-3333-4444-555555555555";

    /// Builds a single JSONL line recording `cwd`.
    fn cwd_line(cwd: &str) -> String {
        format!("{}\n", serde_json::json!({ "cwd": cwd }))
    }

    /// The failure that a command without `--expand` gives. The tests of the
    /// old hint read the failure through this helper.
    fn describe_resolve_error(session_id: &str, err: &ResolveError) -> ResolveFailure {
        describe_resolve_error_for(session_id, err, false)
    }

    #[test]
    fn default_mode_blocks_a_live_session_unless_forced() {
        // Default resume reuses the session id, so a live original must block.
        assert!(should_block_for_live(false, false));
    }

    #[test]
    fn force_overrides_the_live_block_in_default_mode() {
        assert!(!should_block_for_live(false, true));
    }

    #[test]
    fn here_accepts_session_and_new_id_positionals() {
        let cli = Cli::try_parse_from(["crap", "--here", ID_A, ID_B]).expect("should parse");
        assert!(cli.here);
        assert_eq!(cli.session_id.as_deref(), Some(ID_A));
        assert_eq!(cli.new_session_id.as_deref(), Some(ID_B));
    }

    #[test]
    fn new_session_id_positional_requires_here() {
        // A forked id is meaningless without --here, so clap must reject it.
        assert!(Cli::try_parse_from(["crap", ID_A, ID_B]).is_err());
    }

    #[test]
    fn expand_conflicts_with_status_forks_and_shell_setup() {
        for other in ["--status", "--forks", "--shell-setup"] {
            let err = Cli::try_parse_from(["crap", "--expand", ID_A, other])
                .err()
                .unwrap_or_else(|| panic!("--expand with {other} must not parse"));
            assert_eq!(
                err.kind(),
                clap::error::ErrorKind::ArgumentConflict,
                "--expand with {other}"
            );
        }
    }

    #[test]
    fn expand_composes_with_here_a_new_id_and_user() {
        let cli =
            Cli::try_parse_from(["crap", "--here", "--expand", ID_A, ID_B]).expect("should parse");
        assert!(cli.here && cli.expand);
        assert_eq!(cli.session_id.as_deref(), Some(ID_A));
        assert_eq!(cli.new_session_id.as_deref(), Some(ID_B));

        let cli =
            Cli::try_parse_from(["crap", "--expand", ID_A, "--user", "x"]).expect("should parse");
        assert!(cli.expand && !cli.here);
        assert_eq!(cli.user.as_deref(), Some("x"));
    }

    /// Makes a projects tree that holds one transcript for each id in `ids`.
    fn projects_with_transcripts(ids: &[&str]) -> tempfile::TempDir {
        let projects = tempdir().unwrap();
        let folder = projects.path().join("some-project");
        fs::create_dir_all(&folder).unwrap();
        for id in ids {
            fs::write(folder.join(format!("{id}.jsonl")), "{}\n").unwrap();
        }
        projects
    }

    /// A generator for [`choose_fork_id`] that must not run, because the user
    /// supplied an id.
    fn no_generation() -> String {
        panic!("choose_fork_id must not generate an id when the user supplied one")
    }

    #[test]
    fn choose_fork_id_accepts_a_supplied_valid_id() {
        // A transcript with another id is not a collision.
        let projects = projects_with_transcripts(&[ID_A]);
        let id = choose_fork_id(projects.path(), Some(ID_B), no_generation).unwrap();
        assert_eq!(id.as_str(), ID_B);
    }

    #[test]
    fn choose_fork_id_refuses_a_supplied_invalid_id() {
        // A malformed id must stop before it gets to `claude --session-id`.
        let projects = projects_with_transcripts(&[]);
        assert_eq!(
            choose_fork_id(projects.path(), Some("not-a-uuid"), no_generation),
            Err(ForkIdError::Invalid {
                id: "not-a-uuid".to_string(),
                origin: ForkIdOrigin::Supplied,
            })
        );
    }

    #[test]
    fn choose_fork_id_refuses_a_supplied_id_that_names_a_transcript() {
        // `claude --session-id <id>` writes `<id>.jsonl`. A fork with the id of
        // a transcript that exists thus overwrites that conversation.
        let projects = projects_with_transcripts(&[ID_B]);
        assert_eq!(
            choose_fork_id(projects.path(), Some(ID_B), no_generation),
            Err(ForkIdError::Exists {
                id: ID_B.to_string(),
                origin: ForkIdOrigin::Supplied,
            })
        );
    }

    #[test]
    fn choose_fork_id_generates_an_id_when_none_is_supplied() {
        // With no second argument, crap makes the id itself. Then the shell
        // function knows the fork id before Claude starts.
        let projects = projects_with_transcripts(&[ID_A]);
        let id = choose_fork_id(projects.path(), None, || ID_B.to_string()).unwrap();
        assert_eq!(id.as_str(), ID_B);
    }

    #[test]
    fn choose_fork_id_refuses_a_generated_id_that_names_a_transcript() {
        // A generated id gets the same collision check as a supplied id. The
        // injected generator gives the id of a transcript that exists.
        let projects = projects_with_transcripts(&[ID_B]);
        assert_eq!(
            choose_fork_id(projects.path(), None, || ID_B.to_string()),
            Err(ForkIdError::Exists {
                id: ID_B.to_string(),
                origin: ForkIdOrigin::Generated,
            })
        );
    }

    #[test]
    fn choose_fork_id_refuses_a_generated_invalid_id() {
        // A generated id gets the same validity check as a supplied id, so a
        // broken generator cannot send a bad id to `claude --session-id`.
        let projects = projects_with_transcripts(&[]);
        assert_eq!(
            choose_fork_id(projects.path(), None, || "not-a-uuid".to_string()),
            Err(ForkIdError::Invalid {
                id: "not-a-uuid".to_string(),
                origin: ForkIdOrigin::Generated,
            })
        );
    }

    #[test]
    fn choose_import_id_accepts_a_generated_valid_id() {
        // A transcript with another id is not a collision.
        let projects = projects_with_transcripts(&[ID_A]);
        let id = fork_id::choose_import_id(projects.path(), || ID_B.to_string()).unwrap();
        assert_eq!(id.as_str(), ID_B);
    }

    #[test]
    fn choose_import_id_refuses_a_generated_invalid_id() {
        let projects = projects_with_transcripts(&[]);
        assert_eq!(
            fork_id::choose_import_id(projects.path(), || "not-a-uuid".to_string()),
            Err(fork_id::ImportIdError::Invalid {
                id: "not-a-uuid".to_string(),
            })
        );
    }

    #[test]
    fn choose_import_id_refuses_an_id_that_names_a_transcript() {
        // The import is written as `<id>.jsonl`. An id of a transcript that
        // exists thus would replace that conversation.
        let projects = projects_with_transcripts(&[ID_B]);
        assert_eq!(
            fork_id::choose_import_id(projects.path(), || ID_B.to_string()),
            Err(fork_id::ImportIdError::Exists {
                id: ID_B.to_string(),
            })
        );
    }

    #[test]
    fn describe_import_id_error_says_the_id_is_generated_and_not_valid() {
        let failure = describe_import_id_error(&fork_id::ImportIdError::Invalid {
            id: "not-a-uuid".to_string(),
        });
        assert_eq!(
            failure.headline,
            "the generated import id 'not-a-uuid' is not a valid session id"
        );
        assert_eq!(failure.detail, "");
        assert_eq!(failure.code, exit_codes::INVALID_SESSION_ID);
    }

    #[test]
    fn describe_import_id_error_for_a_collision_asks_for_a_new_run() {
        let failure = describe_import_id_error(&fork_id::ImportIdError::Exists {
            id: ID_B.to_string(),
        });
        assert_eq!(
            failure.headline,
            format!("the generated import id '{ID_B}' already names a session")
        );
        assert_eq!(
            failure.detail,
            "       run the command again to get a new id\n"
        );
        assert_eq!(failure.code, exit_codes::NEW_SESSION_ID_EXISTS);
    }

    #[test]
    fn describe_expand_error_names_the_session_and_says_no_import_was_written() {
        let failure = describe_expand_error(
            ID_A,
            &expand::ExpandError::NoSummary {
                boundary: "b1".to_string(),
            },
        );
        assert_eq!(
            failure.headline,
            format!("cannot expand session '{ID_A}': compact boundary b1 has no compact summary")
        );
        assert_eq!(failure.detail, "       No import was written.\n");
        assert_eq!(failure.code, exit_codes::EXPAND_FAILED);
        assert_eq!(failure.code, 13);
    }

    #[test]
    fn describe_expand_error_adds_the_fork_hint_only_for_missing_history() {
        let missing = describe_expand_error(
            ID_A,
            &expand::ExpandError::HistoryMissing {
                boundary: "b1".to_string(),
            },
        );
        assert_eq!(
            missing.detail,
            format!(
                "       A fork that Claude made after a compaction starts at the summary.\n\
                 \x20      Expand the session that the fork came from. 'crap --forks {ID_A}' names it when crap made the fork.\n\
                 \x20      No import was written.\n"
            )
        );
        assert_eq!(missing.code, exit_codes::EXPAND_FAILED);

        let others = [
            expand::ExpandError::MissingUuid { line: 3 },
            expand::ExpandError::MissingLogicalParent {
                boundary: "b1".to_string(),
            },
            expand::ExpandError::UnknownLogicalParent {
                boundary: "b1".to_string(),
                logical_parent: "gone".to_string(),
            },
            expand::ExpandError::NoSummary {
                boundary: "b1".to_string(),
            },
            expand::ExpandError::OrphanSummary {
                summary: "s1".to_string(),
            },
            expand::ExpandError::SummaryMissingUuid { line: 4 },
        ];
        for err in &others {
            let failure = describe_expand_error(ID_A, err);
            assert!(!failure.detail.contains("--forks"), "{err}");
            assert_eq!(failure.detail, "       No import was written.\n", "{err}");
        }
    }

    /// The glyphs of `render`, with the color codes forced on and taken out.
    fn glyphs(render: impl FnOnce() -> String) -> String {
        testcolor::strip_ansi(&testcolor::with_forced_ansi(render))
    }

    #[test]
    fn format_no_compaction_note_has_two_lines() {
        assert_eq!(
            glyphs(|| format_no_compaction_note(ID_A)),
            format!(
                "Note: session {ID_A} has no compaction, so there is nothing to expand.\n\
                 \x20     crap continues as without --expand.\n"
            )
        );
    }

    #[test]
    fn format_expand_note_uses_the_singular_for_one_compaction() {
        assert_eq!(
            glyphs(|| format_expand_note(ID_A, 1, Some(480_231))),
            format!(
                "Note: crap expanded 1 compaction of session {ID_A}.\n\
                 \x20     Before the last compaction, the context held 480231 tokens.\n\
                 \x20     The expanded history can be larger than the context window.\n\
                 \x20     If it is larger, use /rewind before you send the first message.\n"
            )
        );
    }

    #[test]
    fn format_expand_note_uses_the_plural_for_more_compactions() {
        let note = glyphs(|| format_expand_note(ID_A, 3, Some(2000)));
        assert!(
            note.starts_with(&format!(
                "Note: crap expanded 3 compactions of session {ID_A}.\n"
            )),
            "{note}"
        );
        assert!(note.contains("the context held 2000 tokens.\n"), "{note}");
    }

    #[test]
    fn format_expand_note_leaves_out_the_tokens_line_without_a_size() {
        assert_eq!(
            glyphs(|| format_expand_note(ID_A, 2, None)),
            format!(
                "Note: crap expanded 2 compactions of session {ID_A}.\n\
                 \x20     The expanded history can be larger than the context window.\n\
                 \x20     If it is larger, use /rewind before you send the first message.\n"
            )
        );
    }

    #[test]
    fn describe_fork_id_error_keeps_the_messages_for_a_supplied_id() {
        // The messages and exit codes of a supplied id do not change. The
        // integration tests in `here_new_id.rs` read these words.
        let invalid = describe_fork_id_error(&ForkIdError::Invalid {
            id: "not-a-uuid".to_string(),
            origin: ForkIdOrigin::Supplied,
        });
        assert_eq!(invalid.headline, "'not-a-uuid' is not a valid session id");
        assert!(invalid.detail.is_empty(), "detail: {:?}", invalid.detail);
        assert_eq!(invalid.code, exit_codes::INVALID_SESSION_ID);

        let exists = describe_fork_id_error(&ForkIdError::Exists {
            id: ID_B.to_string(),
            origin: ForkIdOrigin::Supplied,
        });
        assert_eq!(
            exists.headline,
            format!("a session with id '{ID_B}' already exists")
        );
        assert_eq!(
            exists.detail,
            "       choose a fresh id so the fork does not overwrite it\n"
        );
        assert_eq!(exists.code, exit_codes::NEW_SESSION_ID_EXISTS);
    }

    #[test]
    fn describe_fork_id_error_for_a_generated_collision_does_not_ask_for_an_id() {
        // The user chose no id, so "choose a fresh id" is wrong advice. A new
        // run generates a new id, so that is the advice.
        let failure = describe_fork_id_error(&ForkIdError::Exists {
            id: ID_B.to_string(),
            origin: ForkIdOrigin::Generated,
        });
        assert_eq!(
            failure.headline,
            format!("the generated fork id '{ID_B}' already names a session")
        );
        assert_eq!(
            failure.detail,
            "       run the command again to get a new id\n"
        );
        assert_eq!(failure.code, exit_codes::NEW_SESSION_ID_EXISTS);
    }

    #[test]
    fn describe_fork_id_error_for_a_generated_invalid_id_says_it_was_generated() {
        // The user typed no id, so a message that blames "'<id>'" alone points
        // the user at an argument that does not exist.
        let failure = describe_fork_id_error(&ForkIdError::Invalid {
            id: "not-a-uuid".to_string(),
            origin: ForkIdOrigin::Generated,
        });
        assert_eq!(
            failure.headline,
            "the generated fork id 'not-a-uuid' is not a valid session id"
        );
        assert_eq!(failure.code, exit_codes::INVALID_SESSION_ID);
    }

    #[test]
    fn here_mode_never_blocks_a_live_session() {
        // `--here` resumes with `--fork-session`: it only reads the original
        // transcript and writes a fresh file, so a live original can never be
        // corrupted by it. A live session must therefore not block `--here`.
        assert!(!should_block_for_live(true, false));
    }

    #[test]
    fn extract_cwd_returns_first_non_null_cwd() {
        let contents = format!(
            "{}{}{}{}",
            "{\"type\":\"summary\"}\n",
            "{\"cwd\":null}\n",
            cwd_line("/Users/tim/code/foo"),
            cwd_line("/Users/tim/code/bar"),
        );
        assert_eq!(
            extract_cwd(&contents).as_deref(),
            Some("/Users/tim/code/foo")
        );
    }

    #[test]
    fn extract_cwd_skips_non_json_and_missing_or_empty() {
        let contents = "not json at all\n{\"foo\":1}\n{\"cwd\":\"\"}\n";
        assert_eq!(extract_cwd(contents), None);
    }

    #[test]
    fn recorded_cwd_first_non_empty_cwd_wins_over_earlier_null_and_empty() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("t.jsonl");
        let contents = format!(
            "{}{}{}{}{}",
            "{\"cwd\":null}\n",
            "{\"cwd\":\"\"}\n",
            "not json\n",
            cwd_line("/first"),
            cwd_line("/second"),
        );
        fs::write(&file, contents).unwrap();
        assert_eq!(recorded_cwd(&file).as_deref(), Some("/first"));
    }

    #[test]
    fn recorded_cwd_is_none_without_a_cwd_or_a_file() {
        let dir = tempdir().unwrap();
        let file = dir.path().join("t.jsonl");
        fs::write(&file, "{\"foo\":1}\n{\"cwd\":null}\n").unwrap();
        assert_eq!(recorded_cwd(&file), None);
        assert_eq!(recorded_cwd(&dir.path().join("missing.jsonl")), None);
    }

    #[test]
    fn extract_cwd_empty_input_is_none() {
        assert_eq!(extract_cwd(""), None);
    }

    #[test]
    fn extract_cwd_handles_multibyte_paths() {
        let contents = cwd_line("/Users/tim/コード/café");
        assert_eq!(
            extract_cwd(&contents).as_deref(),
            Some("/Users/tim/コード/café")
        );
    }

    /// Builds an `assistant` transcript line with the given content blocks and
    /// `stop_reason` (pass `serde_json::Value::Null` for an interrupted turn).
    fn assistant_line(content: serde_json::Value, stop_reason: serde_json::Value) -> String {
        format!(
            "{}\n",
            serde_json::json!({
                "type": "assistant",
                "message": { "stop_reason": stop_reason, "content": content },
            })
        )
    }

    /// Builds a `user` transcript line carrying the given content.
    fn user_line(content: serde_json::Value) -> String {
        format!(
            "{}\n",
            serde_json::json!({ "type": "user", "message": { "content": content } })
        )
    }

    /// A single content block of the given `type`.
    fn block(kind: &str) -> serde_json::Value {
        serde_json::json!([{ "type": kind }])
    }

    #[test]
    fn classify_empty_input_is_empty() {
        assert_eq!(classify_session_state(""), SessionState::Empty);
    }

    #[test]
    fn classify_only_bookkeeping_is_empty() {
        // Lines that are not conversational turns never establish a state.
        let contents = format!(
            "{}{}{}",
            "{\"type\":\"file-history-snapshot\"}\n",
            "{\"type\":\"last-prompt\"}\n",
            "{\"type\":\"ai-title\"}\n",
        );
        assert_eq!(classify_session_state(&contents), SessionState::Empty);
    }

    #[test]
    fn classify_assistant_end_turn_waits_for_user() {
        let contents = assistant_line(block("text"), serde_json::json!("end_turn"));
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn classify_assistant_stop_sequence_waits_for_user() {
        let contents = assistant_line(block("text"), serde_json::json!("stop_sequence"));
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn classify_assistant_pending_tool_use_is_busy() {
        let contents = assistant_line(block("tool_use"), serde_json::json!("tool_use"));
        assert_eq!(classify_session_state(&contents), SessionState::Busy);
    }

    #[test]
    fn classify_uses_stop_reason_over_block_type() {
        // `stop_reason` is replicated onto every line of a message, so a line
        // holding only a `thinking` block still carries the turn's real
        // `stop_reason`. A tool_use stop means a tool call is pending → busy,
        // even though this line's block is not itself a tool_use.
        let contents = assistant_line(block("thinking"), serde_json::json!("tool_use"));
        assert_eq!(classify_session_state(&contents), SessionState::Busy);
    }

    #[test]
    fn classify_interrupted_text_turn_waits_for_user() {
        // A null stop_reason means the turn was cut off mid-stream; with no
        // pending tool call (last block is text) the user is still up next.
        let contents = assistant_line(block("text"), serde_json::Value::Null);
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn classify_interrupted_tool_use_is_busy() {
        // Interrupted, but the last block is a tool_use awaiting a result → busy.
        let contents = assistant_line(block("tool_use"), serde_json::Value::Null);
        assert_eq!(classify_session_state(&contents), SessionState::Busy);
    }

    #[test]
    fn classify_tool_result_is_busy() {
        // A tool result was just delivered; the assistant has yet to respond.
        let contents = format!(
            "{}{}",
            assistant_line(block("tool_use"), serde_json::json!("tool_use")),
            user_line(block("tool_result")),
        );
        assert_eq!(classify_session_state(&contents), SessionState::Busy);
    }

    #[test]
    fn classify_user_prompt_string_awaits_assistant() {
        // A real user prompt (string content) with no assistant reply yet.
        let contents = user_line(serde_json::json!("please continue"));
        assert_eq!(
            classify_session_state(&contents),
            SessionState::AwaitingAssistant
        );
    }

    #[test]
    fn classify_user_prompt_text_block_awaits_assistant() {
        let contents = user_line(serde_json::json!([{ "type": "text", "text": "hi" }]));
        assert_eq!(
            classify_session_state(&contents),
            SessionState::AwaitingAssistant
        );
    }

    #[test]
    fn classify_ignores_meta_user_entries() {
        // An injected `isMeta` user entry (system reminder, command output) is
        // not the user speaking, so the prior assistant end-of-turn wins.
        let mut contents = assistant_line(block("text"), serde_json::json!("end_turn"));
        contents.push_str(&format!(
            "{}\n",
            serde_json::json!({
                "type": "user",
                "isMeta": true,
                "message": { "content": [{ "type": "text", "text": "<reminder>" }] },
            })
        ));
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn classify_ignores_sidechain_turns() {
        // Subagent (`isSidechain`) turns are interleaved in the same file but
        // belong to a different thread, so they never set the main-thread state.
        let mut contents = assistant_line(block("text"), serde_json::json!("end_turn"));
        contents.push_str(&format!(
            "{}\n",
            serde_json::json!({
                "type": "assistant",
                "isSidechain": true,
                "message": { "stop_reason": "tool_use", "content": [{ "type": "tool_use" }] },
            })
        ));
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn classify_ignores_trailing_bookkeeping() {
        // Bookkeeping lines are appended after the conversation; they must not
        // override the last real turn's state.
        let mut contents = assistant_line(block("text"), serde_json::json!("end_turn"));
        contents.push_str("{\"type\":\"file-history-snapshot\"}\n");
        contents.push_str("{\"type\":\"last-prompt\"}\n");
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn classify_follows_a_realistic_sequence() {
        // user prompt → assistant tool_use → tool_result → assistant end_turn:
        // Claude has finished and is waiting for the user.
        let contents = format!(
            "{}{}{}{}",
            user_line(serde_json::json!("do the thing")),
            assistant_line(block("tool_use"), serde_json::json!("tool_use")),
            user_line(block("tool_result")),
            assistant_line(block("text"), serde_json::json!("end_turn")),
        );
        assert_eq!(
            classify_session_state(&contents),
            SessionState::WaitingForUser
        );
    }

    #[test]
    fn session_state_tokens_are_stable() {
        assert_eq!(SessionState::Empty.as_token(), "empty");
        assert_eq!(SessionState::WaitingForUser.as_token(), "waiting-for-user");
        assert_eq!(SessionState::Busy.as_token(), "busy");
        assert_eq!(
            SessionState::AwaitingAssistant.as_token(),
            "awaiting-assistant"
        );
    }

    #[test]
    fn valid_session_id_accepts_uuid() {
        assert!(is_valid_session_id("4733ee2a-1ad6-4619-a01a-11840b8e1901"));
    }

    #[test]
    fn valid_session_id_rejects_traversal_and_separators() {
        assert!(!is_valid_session_id(""));
        assert!(!is_valid_session_id(".."));
        assert!(!is_valid_session_id("../etc/passwd"));
        assert!(!is_valid_session_id("a/b"));
        assert!(!is_valid_session_id("a\\b"));
    }

    #[test]
    fn valid_session_id_requires_uuid_shape() {
        // Anything that isn't a canonical 8-4-4-4-12 UUID is rejected, so a
        // typo'd id fails fast and shell metacharacters never reach the binary.
        assert!(!is_valid_session_id("not-a-uuid"));
        assert!(!is_valid_session_id("4733ee2a-1ad6-4619-a01a-11840b8e190")); // too short
        assert!(!is_valid_session_id(
            "4733ee2a-1ad6-4619-a01a-11840b8e19011"
        )); // too long
        assert!(!is_valid_session_id("4733ee2a1ad64619a01a11840b8e1901")); // no hyphens
        assert!(!is_valid_session_id("4733ee2g-1ad6-4619-a01a-11840b8e1901")); // 'g' not hex
        assert!(!is_valid_session_id(
            "4733ee2a-1ad6-4619-a01a-11840b8e1901 ; rm -rf ~"
        ));
        assert!(!is_valid_session_id("4733ee2a 1ad6 4619 a01a 11840b8e1901")); // spaces
    }

    #[test]
    fn valid_session_id_accepts_uppercase_hex() {
        // Hex is case-insensitive even though Claude writes lowercase ids.
        assert!(is_valid_session_id("4733EE2A-1AD6-4619-A01A-11840B8E1901"));
    }

    #[test]
    fn encode_project_dir_matches_claude_folder_naming() {
        // Plain path: every separator becomes a dash, the leading slash too.
        assert_eq!(
            encode_project_dir(Path::new("/Volumes/SamsungSSDs/code/claude-vibecoding")),
            "-Volumes-SamsungSSDs-code-claude-vibecoding"
        );
        // A `/.` run (hidden directory) collapses to a double dash, and the
        // hyphen already in the final component is preserved verbatim. This is
        // a real example observed under ~/.claude/projects.
        assert_eq!(
            encode_project_dir(Path::new("/Users/timmattison/.config/qbittorrent-vpn")),
            "-Users-timmattison--config-qbittorrent-vpn"
        );
        // Digits survive; only non-alphanumerics are rewritten.
        assert_eq!(
            encode_project_dir(Path::new("/a/day-3-planning")),
            "-a-day-3-planning"
        );
        // Non-ASCII characters each collapse to a single dash.
        assert_eq!(encode_project_dir(Path::new("/x/café")), "-x-caf-");
    }

    #[test]
    fn prepare_import_symlink_creates_symlink_in_target_project_folder() {
        let dir = tempdir().unwrap();
        let projects = dir.path();
        let orig = projects.join("-orig");
        fs::create_dir_all(&orig).unwrap();
        let original = orig.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&original, "{}\n").unwrap();

        // A target dir whose encoded project folder does not exist yet.
        let target = Path::new("/Volumes/x/here-cwd");
        let link = prepare_import(projects, &original, target, SAMPLE_ID, ImportMode::Symlink)
            .expect("should succeed")
            .expect("a symlink should be created");

        assert_eq!(
            link,
            projects
                .join("-Volumes-x-here-cwd")
                .join(format!("{SAMPLE_ID}.jsonl"))
        );
        assert!(fs::symlink_metadata(&link)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read_link(&link).unwrap(), original);
    }

    #[test]
    fn prepare_import_symlink_returns_none_when_already_in_session_folder() {
        let dir = tempdir().unwrap();
        let projects = dir.path();
        // encode_project_dir("/orig") == "-orig", so target resolves to the
        // folder the session already lives in: no symlink is needed.
        let orig = projects.join("-orig");
        fs::create_dir_all(&orig).unwrap();
        let original = orig.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&original, "{}\n").unwrap();

        let result = prepare_import(
            projects,
            &original,
            Path::new("/orig"),
            SAMPLE_ID,
            ImportMode::Symlink,
        )
        .expect("ok");
        assert_eq!(result, None);
        assert!(original.is_file(), "original must be left untouched");
    }

    #[cfg(unix)]
    #[test]
    fn prepare_import_symlink_leaves_an_existing_link_in_place() {
        // A symlink dropped by an earlier `--here` already makes the session
        // resolvable here, so a repeat returns `None` (nothing to clean up) and
        // does not disturb the existing link.
        let dir = tempdir().unwrap();
        let projects = dir.path();
        let orig = projects.join("-orig");
        fs::create_dir_all(&orig).unwrap();
        let original = orig.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&original, "{}\n").unwrap();

        let target = Path::new("/Volumes/x/here");
        let folder = projects.join("-Volumes-x-here");
        fs::create_dir_all(&folder).unwrap();
        let link = folder.join(format!("{SAMPLE_ID}.jsonl"));
        std::os::unix::fs::symlink(&original, &link).unwrap();

        assert_eq!(
            prepare_import(projects, &original, target, SAMPLE_ID, ImportMode::Symlink)
                .expect("ok"),
            None
        );
        assert_eq!(fs::read_link(&link).unwrap(), original);
    }

    #[test]
    fn prepare_import_symlink_returns_none_when_a_real_file_is_already_present() {
        // A session id is a UUID, so a real file at the target name can only be
        // this very session living here already: resolve it in place, untouched.
        let dir = tempdir().unwrap();
        let projects = dir.path();
        let orig = projects.join("-orig");
        fs::create_dir_all(&orig).unwrap();
        let original = orig.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&original, "{}\n").unwrap();

        let target = Path::new("/Volumes/x/here");
        let folder = projects.join("-Volumes-x-here");
        fs::create_dir_all(&folder).unwrap();
        let real = folder.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&real, "a real session").unwrap();

        assert_eq!(
            prepare_import(projects, &original, target, SAMPLE_ID, ImportMode::Symlink)
                .expect("ok"),
            None
        );
        assert_eq!(
            fs::read_to_string(&real).unwrap(),
            "a real session",
            "the real file must be left untouched"
        );
    }

    #[test]
    fn prepare_import_copy_snapshots_source_and_is_idempotent() {
        // Cross-user import copies the transcript into the current user's tree:
        // a self-contained regular file (not a symlink) with identical bytes,
        // and a repeat import is a no-op.
        let dir = tempdir().unwrap();
        let projects = dir.path().join("dest/.claude/projects");
        fs::create_dir_all(&projects).unwrap();
        // The source lives under a *different* tree (another user's home).
        let src_dir = dir.path().join("other/.claude/projects/-orig");
        fs::create_dir_all(&src_dir).unwrap();
        let source = src_dir.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&source, "{\"cwd\":\"/work\"}\n").unwrap();

        let target = Path::new("/Volumes/x/work");
        let copy = prepare_import(&projects, &source, target, SAMPLE_ID, ImportMode::Copy)
            .expect("should succeed")
            .expect("a copy should be created");

        assert_eq!(
            copy,
            projects
                .join("-Volumes-x-work")
                .join(format!("{SAMPLE_ID}.jsonl"))
        );
        // A real file, not a symlink pointing back into the other user's tree.
        assert!(
            !fs::symlink_metadata(&copy)
                .unwrap()
                .file_type()
                .is_symlink(),
            "cross-user import must be a copy, not a symlink"
        );
        assert_eq!(
            fs::read_to_string(&copy).unwrap(),
            "{\"cwd\":\"/work\"}\n",
            "the copy must snapshot the source bytes"
        );

        // A second import finds the file already present and is a no-op.
        assert_eq!(
            prepare_import(&projects, &source, target, SAMPLE_ID, ImportMode::Copy).expect("ok"),
            None
        );
    }

    /// How many threads import the same session at the same moment.
    const RACE_THREADS: usize = 8;

    #[cfg(unix)]
    #[test]
    fn concurrent_symlink_imports_all_succeed_and_one_creates_the_link() {
        use std::sync::{Arc, Barrier};

        let dir = tempdir().unwrap();
        let projects = dir.path().to_path_buf();
        let orig = projects.join("-orig");
        fs::create_dir_all(&orig).unwrap();
        let original = orig.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&original, "{}\n").unwrap();

        let target = PathBuf::from("/Volumes/x/race-here");
        let barrier = Arc::new(Barrier::new(RACE_THREADS));
        let handles: Vec<_> = (0..RACE_THREADS)
            .map(|_| {
                let (projects, original, target) =
                    (projects.clone(), original.clone(), target.clone());
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    prepare_import(
                        &projects,
                        &original,
                        &target,
                        SAMPLE_ID,
                        ImportMode::Symlink,
                    )
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();

        for result in &results {
            assert!(result.is_ok(), "every import must succeed: {result:?}");
        }
        let created: Vec<_> = results.into_iter().filter_map(|r| r.unwrap()).collect();
        assert_eq!(created.len(), 1, "exactly one run creates the link");
        assert_eq!(fs::read_link(&created[0]).unwrap(), original);
    }

    /// How many times the copy race test runs the whole race. One round fails
    /// only some of the time at a 1 us clock, so the test runs enough rounds to
    /// fail every time.
    const COPY_RACE_ROUNDS: usize = 20;

    #[test]
    fn concurrent_copy_imports_never_show_a_partial_copy() {
        for round in 0..COPY_RACE_ROUNDS {
            copy_race_round(round);
        }
    }

    /// Runs one race of `RACE_THREADS` copy imports against a reader thread, in
    /// its own temporary directory.
    fn copy_race_round(round: usize) {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Barrier};

        let dir = tempdir().unwrap();
        let projects = dir.path().join("dest/.claude/projects");
        fs::create_dir_all(&projects).unwrap();
        let src_dir = dir.path().join("other/.claude/projects/-orig");
        fs::create_dir_all(&src_dir).unwrap();
        let source = src_dir.join(format!("{SAMPLE_ID}.jsonl"));
        let line = "{\"type\":\"user\",\"cwd\":\"/work\",\"text\":\"0123456789abcdef\"}\n";
        let bytes = line.repeat((4 * 1024 * 1024) / line.len());
        fs::write(&source, &bytes).unwrap();

        let target = PathBuf::from("/Volumes/x/race-copy");
        let folder = projects.join(encode_project_dir(&target));
        let link = folder.join(format!("{SAMPLE_ID}.jsonl"));

        let finished = Arc::new(AtomicBool::new(false));
        let reader = {
            let (link, finished) = (link.clone(), Arc::clone(&finished));
            let expected = bytes.len();
            std::thread::spawn(move || {
                let mut partial = Vec::new();
                while !finished.load(Ordering::Acquire) {
                    if let Ok(seen) = fs::read(&link) {
                        if seen.len() != expected {
                            partial.push(seen.len());
                        }
                    }
                }
                partial
            })
        };

        let barrier = Arc::new(Barrier::new(RACE_THREADS));
        let handles: Vec<_> = (0..RACE_THREADS)
            .map(|_| {
                let (projects, source, target) = (projects.clone(), source.clone(), target.clone());
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    prepare_import(&projects, &source, &target, SAMPLE_ID, ImportMode::Copy)
                })
            })
            .collect();
        let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        finished.store(true, Ordering::Release);
        let partial = reader.join().unwrap();

        assert!(
            partial.is_empty(),
            "round {round}: a reader saw partial lengths: {partial:?}"
        );
        for result in &results {
            assert!(
                result.is_ok(),
                "round {round}: every import must succeed: {result:?}"
            );
        }
        let created = results
            .into_iter()
            .filter(|r| matches!(r, Ok(Some(_))))
            .count();
        assert_eq!(
            created, 1,
            "round {round}: exactly one run creates the file"
        );
        assert_eq!(fs::read(&link).unwrap(), bytes.as_bytes());
        let names: Vec<_> = fs::read_dir(&folder)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(
            names.len(),
            1,
            "round {round}: no temporary file may remain: {names:?}"
        );
    }

    #[test]
    fn find_session_file_locates_jsonl_in_project_subdir() {
        let dir = tempdir().unwrap();
        let projects = dir.path();
        let proj = projects.join("-Users-tim-code-foo");
        fs::create_dir_all(&proj).unwrap();
        let file = proj.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&file, "{}\n").unwrap();

        assert_eq!(find_session_file(projects, SAMPLE_ID), Some(file));
    }

    #[test]
    fn find_session_file_returns_none_when_absent() {
        let dir = tempdir().unwrap();
        assert_eq!(find_session_file(dir.path(), SAMPLE_ID), None);
    }

    #[test]
    fn user_projects_sets_is_self_for_self_and_other() {
        let parent = Path::new("/Users");
        // A `--user` naming the current account is a same-user hit.
        let me = user_projects(parent, "timmattison", "timmattison");
        assert_eq!(me.owner.name(), "timmattison");
        assert_eq!(
            me.projects_dir,
            Path::new("/Users/timmattison/.claude/projects")
        );
        assert!(me.owner.is_self());

        // A different account is a cross-user root.
        let other = user_projects(parent, "scyloswork", "timmattison");
        assert_eq!(other.owner.name(), "scyloswork");
        assert_eq!(
            other.projects_dir,
            Path::new("/Users/scyloswork/.claude/projects")
        );
        assert!(!other.owner.is_self());
    }

    /// Makes the upper-case form of `name` a second name for the home
    /// `<parent>/<name>`, and returns that form.
    ///
    /// On a case-insensitive filesystem (the macOS default) the upper-case form
    /// names the same directory already, so the function adds nothing. On a
    /// case-sensitive filesystem it adds a symlink of that name, so the test gets
    /// the same aliasing on each filesystem.
    #[cfg(unix)]
    fn case_variant_of(parent: &Path, name: &str) -> String {
        let variant = name.to_uppercase();
        assert_ne!(variant, name, "the variant must differ from {name:?}");
        let alias = parent.join(&variant);
        if fs::symlink_metadata(&alias).is_err() {
            std::os::unix::fs::symlink(parent.join(name), &alias).unwrap();
        }
        variant
    }

    #[cfg(unix)]
    #[test]
    fn user_projects_treats_a_case_variant_of_self_as_self() {
        // `--user ME` names the current account `me` on a case-insensitive
        // filesystem. The names differ but the tree is the same, so the root is
        // the current user's own (issue #314).
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        let variant = case_variant_of(parent, "me");

        let root = user_projects(parent, &variant, "me");
        assert_eq!(root.owner.name(), variant);
        assert!(
            root.owner.is_self(),
            "--user {variant} names the tree of `me`, so it is a same-user root"
        );
    }

    #[cfg(unix)]
    #[test]
    fn user_projects_treats_a_symlinked_alias_of_self_as_self() {
        // A symlinked home alias (`me-alias -> me`) is the same tree as the
        // current user's own, whatever the filesystem does with case.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        std::os::unix::fs::symlink(parent.join("me"), parent.join("me-alias")).unwrap();

        let root = user_projects(parent, "me-alias", "me");
        assert!(
            root.owner.is_self(),
            "--user me-alias names the tree of `me`, so it is a same-user root"
        );
    }

    #[test]
    fn user_projects_keeps_a_distinct_account_foreign() {
        // Two real homes with two real trees are two accounts, also when both
        // trees resolve. Only the same tree makes a same-user root.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        for user in ["me", "other"] {
            fs::create_dir_all(parent.join(user).join(".claude").join("projects")).unwrap();
        }

        assert!(!user_projects(parent, "other", "me").owner.is_self());
    }

    /// The root of the data volume, which a firmlink joins to each top-level
    /// folder of the system volume (`/private`, `/Users`, `/Volumes`).
    #[cfg(target_os = "macos")]
    const DATA_VOLUME: &str = "/System/Volumes/Data";

    /// Makes a second name for the home `<parent>/<name>` that `realpath` does
    /// not fold to the first, and returns that name.
    ///
    /// The second name is a symlink to the same home through the firmlink of
    /// the data volume. `realpath` resolves the symlink but keeps the
    /// [`DATA_VOLUME`] prefix, so the two names give two canonical paths for
    /// one directory. glibc `realpath` does the same to a case variant on a
    /// case-insensitive Linux home (ext4 casefold, CIFS, ntfs3), which a test
    /// cannot make without root.
    #[cfg(target_os = "macos")]
    fn unfolded_alias_of(parent: &Path, name: &str) -> String {
        let home = fs::canonicalize(parent.join(name)).unwrap();
        let through_data_volume = Path::new(DATA_VOLUME).join(home.strip_prefix("/").unwrap());
        let alias = format!("{name}-data");
        std::os::unix::fs::symlink(&through_data_volume, parent.join(&alias)).unwrap();
        let resolved = fs::canonicalize(parent.join(&alias))
            .expect("the temp dir must sit on the data volume, under a firmlink");
        assert_ne!(
            resolved, home,
            "realpath must keep two spellings of one home, else this test proves nothing"
        );
        alias
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn user_projects_treats_a_name_that_realpath_does_not_fold_as_self() {
        // `realpath` gives two paths for the two names, but the tree is one
        // directory. The root is the current user's own, as it is for
        // `--user Tim` on a case-insensitive Linux home of `tim`.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        let alias = unfolded_alias_of(parent, "me");

        let root = user_projects(parent, &alias, "me");
        assert!(
            root.owner.is_self(),
            "--user {alias} names the tree of `me`, so it is a same-user root"
        );
    }

    #[test]
    fn self_projects_marks_the_current_users_tree() {
        let home = Path::new("/Users/timmattison");
        let mine = self_projects(home);
        assert_eq!(mine.owner.name(), "timmattison");
        assert_eq!(
            mine.projects_dir,
            Path::new("/Users/timmattison/.claude/projects")
        );
        assert!(mine.owner.is_self());
    }

    #[test]
    fn find_session_across_finds_id_in_a_single_root() {
        let dir = tempdir().unwrap();
        let projects = dir.path().join("home/.claude/projects");
        let proj = projects.join("-some-proj");
        fs::create_dir_all(&proj).unwrap();
        let file = proj.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&file, "{}\n").unwrap();

        let root = UserProjects {
            owner: Owner::Me("me".to_string()),
            projects_dir: projects,
        };
        match find_session_across(std::slice::from_ref(&root), SAMPLE_ID) {
            FoundSession::Found { path, root: found } => {
                assert_eq!(path, file);
                assert_eq!(found.owner.name(), "me");
                assert!(found.owner.is_self());
            }
            FoundSession::NotFound { .. } => panic!("expected the id to be found"),
        }
    }

    #[test]
    fn find_session_across_reports_not_found_when_absent() {
        let dir = tempdir().unwrap();
        let projects = dir.path().join("home/.claude/projects");
        fs::create_dir_all(&projects).unwrap();
        let root = UserProjects {
            owner: Owner::Me("me".to_string()),
            projects_dir: projects,
        };
        assert!(matches!(
            find_session_across(&[root], SAMPLE_ID),
            FoundSession::NotFound { .. }
        ));
    }

    #[test]
    fn find_session_across_prefers_self_when_id_exists_in_two_roots() {
        // The same id lives under both the current user's tree and a foreign
        // one. With the roots ordered self-first, the search must short-circuit
        // on the self copy and never resolve to the foreign transcript — the
        // guarantee that a UUID present in two trees always resumes as our own.
        let tmp = tempdir().unwrap();
        let self_projects = tmp.path().join("me/.claude/projects");
        let other_projects = tmp.path().join("other/.claude/projects");
        let self_proj = self_projects.join("-proj");
        let other_proj = other_projects.join("-proj");
        fs::create_dir_all(&self_proj).unwrap();
        fs::create_dir_all(&other_proj).unwrap();
        let self_file = self_proj.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&self_file, "{}\n").unwrap();
        fs::write(other_proj.join(format!("{SAMPLE_ID}.jsonl")), "{}\n").unwrap();

        let roots = vec![
            UserProjects {
                owner: Owner::Me("me".to_string()),
                projects_dir: self_projects,
            },
            UserProjects {
                owner: Owner::Account("other".to_string()),
                projects_dir: other_projects,
            },
        ];
        match find_session_across(&roots, SAMPLE_ID) {
            FoundSession::Found { path, root } => {
                assert_eq!(path, self_file, "must resolve to the self copy");
                assert!(root.owner.is_self());
                assert_eq!(root.owner.name(), "me");
            }
            FoundSession::NotFound { .. } => panic!("expected the id to be found in self"),
        }
    }

    /// Makes `dir` unreadable (`0o000`) and reports whether the invoking user is
    /// genuinely locked out of it.
    ///
    /// Returns `false` when the caller can still see inside. Root ignores the
    /// permission bits entirely, so under `sudo` — or in a container that runs
    /// every process as uid 0 — an owner-only directory is perfectly readable
    /// and the behavior these tests describe is simply not observable; a test
    /// that asserted it anyway would fail for a reason that has nothing to do
    /// with the code. Establishing that without adding a `libc`/`nix` dependency
    /// just to call `geteuid` means asking the filesystem the same question the
    /// scan will ask: probe a path inside the locked directory and see whether
    /// the answer really is `PermissionDenied`.
    #[cfg(unix)]
    fn lock_dir(dir: &Path) -> bool {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o000)).unwrap();
        std::fs::metadata(dir.join("probe")).err().map(|e| e.kind())
            == Some(std::io::ErrorKind::PermissionDenied)
    }

    /// Restores `dir` to a normal readable mode after [`lock_dir`].
    ///
    /// Every caller must do this *before* running any assertion that can panic:
    /// `TempDir`'s `Drop` is a recursive delete, and a `0o000` directory defeats
    /// it — so an unrestored lock leaks the tempdir and buries the real
    /// assertion failure under a cleanup error.
    #[cfg(unix)]
    fn unlock_dir(dir: &Path) {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn find_session_across_records_an_owner_only_subdir_as_skipped() {
        // A `0o700` project dir in someone else's home is opaque to us: the scan
        // cannot rule the session out, so stepping over it silently would turn
        // "I was not allowed to look" into a confident "it does not exist".
        let tmp = tempdir().unwrap();
        let projects = tmp.path().join("other/.claude/projects");
        let locked = projects.join("-locked");
        fs::create_dir_all(&locked).unwrap();
        if !lock_dir(&locked) {
            unlock_dir(&locked);
            return;
        }

        let root = UserProjects {
            owner: Owner::Account("other".to_string()),
            projects_dir: projects,
        };
        // Capture first, unlock second, assert last — a panic before the unlock
        // would strand an undeletable directory inside the tempdir.
        let found = find_session_across(std::slice::from_ref(&root), SAMPLE_ID);
        unlock_dir(&locked);

        match found {
            FoundSession::NotFound { skipped } => assert_eq!(
                skipped,
                vec![SkippedDir {
                    owner: Owner::Account("other".to_string()),
                    dir: locked,
                }],
                "the unreadable dir must be recorded against the user who owns it"
            ),
            FoundSession::Found { .. } => panic!("the id exists nowhere; it cannot be found"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn find_session_across_still_matches_a_readable_dir_when_another_is_owner_only() {
        // Recording a skip must never cost us a hit: one unreadable neighbour in
        // the same tree cannot be allowed to make a session that is right there,
        // readable, unfindable.
        let tmp = tempdir().unwrap();
        let projects = tmp.path().join("other/.claude/projects");
        let readable = projects.join("-readable");
        let locked = projects.join("-locked");
        fs::create_dir_all(&readable).unwrap();
        fs::create_dir_all(&locked).unwrap();
        let file = readable.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&file, "{}\n").unwrap();
        if !lock_dir(&locked) {
            unlock_dir(&locked);
            return;
        }

        let root = UserProjects {
            owner: Owner::Account("other".to_string()),
            projects_dir: projects,
        };
        let found = find_session_across(std::slice::from_ref(&root), SAMPLE_ID);
        unlock_dir(&locked);

        match found {
            FoundSession::Found { path, root: found } => {
                assert_eq!(path, file);
                assert_eq!(found.owner.name(), "other");
            }
            FoundSession::NotFound { .. } => {
                panic!("an unreadable neighbour must not hide a readable session")
            }
        }
    }

    #[cfg(unix)]
    #[test]
    fn find_session_across_records_an_unreadable_projects_root_as_skipped() {
        // The whole `~/.claude/projects` tree can be the thing we cannot open,
        // and it is the same class of miss as a single opaque project dir: one
        // skip, naming the root itself, so the user learns the tree exists and
        // is closed rather than being told the id is nowhere on the machine.
        let tmp = tempdir().unwrap();
        let projects = tmp.path().join("other/.claude/projects");
        fs::create_dir_all(&projects).unwrap();
        if !lock_dir(&projects) {
            unlock_dir(&projects);
            return;
        }

        let root = UserProjects {
            owner: Owner::Account("other".to_string()),
            projects_dir: projects.clone(),
        };
        let found = find_session_across(std::slice::from_ref(&root), SAMPLE_ID);
        unlock_dir(&projects);

        match found {
            FoundSession::NotFound { skipped } => assert_eq!(
                skipped,
                vec![SkippedDir {
                    owner: Owner::Account("other".to_string()),
                    dir: projects,
                }],
                "an unlistable root is one skip, named by the root itself"
            ),
            FoundSession::Found { .. } => panic!("nothing is readable here; nothing can be found"),
        }
    }

    #[test]
    fn find_session_across_reports_a_backup_list_that_failed_after_the_directory_opened() {
        // The list of backups can fail after `read_dir` of the directory worked,
        // for example on an I/O error of a network volume. A second `read_dir`
        // then succeeds, so the search must not rely on it to find the failure.
        let tmp = tempdir().unwrap();
        let backups_dir = tmp.path().join("claude-backups");
        fs::create_dir_all(backups_dir.join("alice-mac-dot-claude/projects/-proj")).unwrap();

        let roots = with_backups(
            Vec::new(),
            backups_dir.clone(),
            Err(std::io::Error::other("input/output error")),
        );
        let found = find_session_across(&roots, SAMPLE_ID);

        match found {
            FoundSession::NotFound { skipped } => {
                let dirs: Vec<&PathBuf> = skipped.iter().map(|skip| &skip.dir).collect();
                assert_eq!(
                    dirs,
                    vec![&backups_dir],
                    "a list that failed is one skip, named by the backups directory"
                );
                let text = testcolor::strip_ansi(&format_unreadable_backups(&skipped));
                assert!(
                    text.contains(&backups_dir.display().to_string()),
                    "the miss names the backups directory: {text}"
                );
            }
            FoundSession::Found { .. } => panic!("no backup holds the session"),
        }
    }

    #[test]
    fn enumerate_user_projects_lists_self_first_then_siblings_with_projects() {
        // Layout under a fake `/Users` parent:
        //   me    -> has .claude/projects (the current user)
        //   alice -> has .claude/projects (a search root)
        //   bob   -> has .claude/projects (a search root)
        //   carol -> no .claude/projects  (never ran Claude -> excluded)
        //   notes.txt -> a regular file   (not a home at all -> excluded)
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        for user in ["me", "alice", "bob"] {
            fs::create_dir_all(parent.join(user).join(".claude").join("projects")).unwrap();
        }
        fs::create_dir_all(parent.join("carol")).unwrap();
        fs::write(parent.join("notes.txt"), "x").unwrap();

        let roots = enumerate_user_projects(parent, "me");
        let users: Vec<&str> = roots.iter().map(|r| r.owner.name()).collect();
        // Self is first; the other roots follow sorted by name; carol (no
        // projects dir) and the regular file are excluded.
        assert_eq!(users, ["me", "alice", "bob"]);
        // Only the self entry is marked is_self, and it points at the current
        // user's own projects dir.
        assert!(roots[0].owner.is_self());
        assert!(roots[1..].iter().all(|r| !r.owner.is_self()));
        assert_eq!(
            roots[0].projects_dir,
            parent.join("me").join(".claude").join("projects")
        );
    }

    #[test]
    fn enumerate_user_projects_always_includes_self_even_without_a_projects_dir() {
        // The current user is always root zero, even if they have not run Claude
        // yet, so today's self-first fast path is preserved verbatim. A sibling
        // that has run Claude is still discovered.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me")).unwrap(); // no .claude/projects
        fs::create_dir_all(parent.join("alice").join(".claude").join("projects")).unwrap();

        let roots = enumerate_user_projects(parent, "me");
        assert_eq!(roots[0].owner.name(), "me");
        assert!(roots[0].owner.is_self());
        assert_eq!(roots.iter().filter(|r| r.owner.is_self()).count(), 1);
        assert!(roots
            .iter()
            .any(|r| r.owner.name() == "alice" && !r.owner.is_self()));
    }

    #[cfg(unix)]
    #[test]
    fn enumerate_user_projects_drops_an_aliased_home_pointing_back_at_self() {
        // A symlinked home alias (`me-alias -> me`) is the same physical tree as
        // the current user's own home, so it must not be searched a second time
        // — and certainly not tagged as another user's tree.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        std::os::unix::fs::symlink(parent.join("me"), parent.join("me-alias")).unwrap();

        let roots = enumerate_user_projects(parent, "me");
        let users: Vec<&str> = roots.iter().map(|r| r.owner.name()).collect();
        // Only the real self root survives: the alias reaches the same
        // projects dir (one tree key), so the dedupe drops it.
        assert_eq!(users, ["me"]);
        assert!(roots[0].owner.is_self());
        assert_eq!(roots.iter().filter(|r| r.owner.is_self()).count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn enumerate_user_projects_drops_sibling_aliases_of_one_another() {
        // Two names for one sibling home (`zoe -> alice`) are one search root,
        // not two. The alphabetically first name wins, so the survivor is stable
        // no matter how the filesystem enumerated the parent.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me")).unwrap(); // no .claude/projects
        fs::create_dir_all(parent.join("alice").join(".claude").join("projects")).unwrap();
        std::os::unix::fs::symlink(parent.join("alice"), parent.join("zoe")).unwrap();

        let roots = enumerate_user_projects(parent, "me");
        let users: Vec<&str> = roots.iter().map(|r| r.owner.name()).collect();
        assert_eq!(users, ["me", "alice"]);
        assert!(roots[0].owner.is_self());
        assert!(roots[1..].iter().all(|r| !r.owner.is_self()));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn enumerate_user_projects_drops_a_home_name_that_realpath_does_not_fold() {
        // A second name of the home of self is one tree, also when `realpath`
        // gives it a different path. A search of it is a second search of the
        // tree of self, under the label of another user.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        unfolded_alias_of(parent, "me");

        let roots = enumerate_user_projects(parent, "me");
        let users: Vec<&str> = roots.iter().map(|r| r.owner.name()).collect();
        assert_eq!(users, ["me"]);
        assert!(roots[0].owner.is_self());
    }

    #[test]
    fn resolve_user_roots_resolves_a_real_sibling_to_a_single_root() {
        // A sibling with a real projects tree resolves to exactly one root — that
        // sibling's, tagged as another user's — because `--user` searches only the
        // named tree and never the current user's.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        let other_projects = parent.join("other").join(".claude").join("projects");
        fs::create_dir_all(&other_projects).unwrap();

        match resolve_user_roots(parent, "other", "me") {
            UserRoots::Resolved(roots) => {
                assert_eq!(roots.len(), 1, "--user searches only the named tree");
                assert_eq!(roots[0].owner.name(), "other");
                assert_eq!(roots[0].projects_dir, other_projects);
                assert!(!roots[0].owner.is_self());
            }
            UserRoots::Invalid { .. } => panic!("a real sibling tree must resolve"),
        }
    }

    #[test]
    fn resolve_user_roots_resolves_the_current_users_own_name_as_self() {
        // `--user <self>` names the current account: a valid same-user target that
        // resolves in place with `is_self` set — the pure counterpart of the
        // `user_flag_self_resumes_in_place` integration test.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();

        match resolve_user_roots(parent, "me", "me") {
            UserRoots::Resolved(roots) => {
                assert_eq!(roots.len(), 1);
                assert_eq!(roots[0].owner.name(), "me");
                assert!(roots[0].owner.is_self(), "--user <self> is a same-user hit");
            }
            UserRoots::Invalid { .. } => panic!("the current user's own tree must resolve"),
        }
    }

    #[test]
    fn resolve_user_roots_invalid_lists_available_accounts_for_a_ghost() {
        // A name with no home at all under the parent names no projects tree: the
        // result must be Invalid and carry the accounts that DO have one — self
        // (always) plus any sibling with a `.claude/projects` dir — in
        // enumerate_user_projects order (self first, then siblings by name).
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        fs::create_dir_all(parent.join("alice").join(".claude").join("projects")).unwrap();

        match resolve_user_roots(parent, "ghost", "me") {
            UserRoots::Invalid { name, available } => {
                assert_eq!(
                    name, "ghost",
                    "carries the bad --user value for the message"
                );
                assert_eq!(available, vec!["me".to_string(), "alice".to_string()]);
            }
            UserRoots::Resolved(_) => panic!("a ghost account has no tree to resolve"),
        }
    }

    #[test]
    fn resolve_user_roots_invalid_when_a_real_home_never_ran_claude() {
        // The account exists but has no `.claude/projects` tree, so there is
        // nothing for `--user` to search: invalid, exactly like a ghost account.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        fs::create_dir_all(parent.join("me").join(".claude").join("projects")).unwrap();
        fs::create_dir_all(parent.join("bob")).unwrap(); // a home, but no projects tree

        assert!(matches!(
            resolve_user_roots(parent, "bob", "me"),
            UserRoots::Invalid { .. }
        ));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_user_roots_treats_an_owner_only_tree_as_a_valid_target() {
        // The account is real and has run Claude, but its `.claude` is opaque to
        // us, so we cannot even `stat` the projects dir. That is "locked out", not
        // "absent": it must resolve (letting the normal search's owner-only
        // guidance handle the refusal), never a misleading INVALID_USER.
        let tmp = tempdir().unwrap();
        let parent = tmp.path();
        let claude = parent.join("other").join(".claude");
        fs::create_dir_all(claude.join("projects")).unwrap();
        // Sealing `.claude` makes `stat`ing `.claude/projects` fail with
        // PermissionDenied — the exact refusal resolve_user_roots must treat as a
        // valid, real account rather than an absent one.
        if !lock_dir(&claude) {
            unlock_dir(&claude);
            return;
        }
        // Capture first, unlock second, assert last — a panic before the unlock
        // would strand an undeletable directory inside the tempdir.
        let resolved = resolve_user_roots(parent, "other", "me");
        unlock_dir(&claude);

        match resolved {
            UserRoots::Resolved(roots) => {
                assert_eq!(roots.len(), 1);
                assert_eq!(roots[0].owner.name(), "other");
                assert!(!roots[0].owner.is_self());
            }
            UserRoots::Invalid { .. } => {
                panic!("an owner-only tree is a real account, not an invalid user")
            }
        }
    }

    #[test]
    fn format_invalid_user_names_the_bad_account_and_lists_the_available_ones() {
        let msg = format_invalid_user("ghost", &["me".to_string(), "alice".to_string()]);
        assert!(msg.contains("ghost"), "must name the bad account: {msg}");
        // Each available account appears on its own line under the list heading.
        assert!(
            msg.lines().any(|l| l.trim() == "me"),
            "must list 'me' on its own line: {msg}"
        );
        assert!(
            msg.lines().any(|l| l.trim() == "alice"),
            "must list 'alice' on its own line: {msg}"
        );
        // Never a sudo remedy: this is the wrong-account case, not a sealed tree.
        assert!(
            !msg.contains("sudo"),
            "no sudo remedy on the invalid-user path: {msg}"
        );
    }

    #[test]
    fn format_invalid_user_empty_available_reads_sensibly() {
        // No account on the machine has a projects tree: there is nothing to list,
        // so say so plainly rather than printing a heading over an empty list.
        let msg = format_invalid_user("ghost", &[]);
        assert!(msg.contains("ghost"), "still names the bad account: {msg}");
        assert!(
            msg.contains("no account on this machine"),
            "must say plainly that nothing is resumable: {msg}"
        );
        assert!(
            !msg.contains("accounts you can resume from"),
            "no list heading when there is nothing to list: {msg}"
        );
    }

    /// A search root for the not-found message tests. Only `projects_dir` and
    /// how many roots there are can affect the message, so the paths are plain
    /// literals rather than tempdirs.
    fn search_root(user: &str, is_self: bool) -> UserProjects {
        UserProjects {
            owner: if is_self {
                Owner::Me(user.to_string())
            } else {
                Owner::Account(user.to_string())
            },
            projects_dir: Path::new("/Users").join(user).join(".claude/projects"),
        }
    }

    #[test]
    fn format_searched_roots_names_the_only_root_searched() {
        // A single root is both today's self-only case and the `--user <name>`
        // case: one plain `looked under` line, and no summary to append.
        let roots = [search_root("me", true)];
        assert_eq!(
            format_searched_roots(&roots),
            format!("       looked under {}\n", roots[0].projects_dir.display())
        );
    }

    #[test]
    fn format_searched_roots_summarizes_a_single_extra_account() {
        // Two roots: the first is named, the second is counted — and the count
        // is singular.
        let roots = [search_root("me", true), search_root("alice", false)];
        assert_eq!(
            format_searched_roots(&roots),
            format!(
                "       looked under {}\n       …and 1 other account on this machine\n",
                roots[0].projects_dir.display()
            )
        );
    }

    #[test]
    fn format_searched_roots_summarizes_extra_accounts_without_naming_them() {
        // The auto-fallback can search every home on a shared machine, so the
        // remainder is a plural count only: two detail lines no matter how many
        // accounts exist, and no sibling account name is ever disclosed.
        let roots = [
            search_root("me", true),
            search_root("alice", false),
            search_root("bob", false),
            search_root("carol", false),
        ];
        let out = format_searched_roots(&roots);
        assert_eq!(
            out,
            format!(
                "       looked under {}\n       …and 3 other accounts on this machine\n",
                roots[0].projects_dir.display()
            )
        );
        assert_eq!(out.lines().count(), 2, "at most two detail lines: {out}");
        for name in ["alice", "bob", "carol"] {
            assert!(!out.contains(name), "must not name {name}: {out}");
        }
    }

    #[test]
    fn format_searched_roots_is_empty_without_any_roots() {
        // Unreachable in practice (the current user is always root zero), but a
        // total function keeps a stray indent off the not-found output.
        assert_eq!(format_searched_roots(&[]), "");
    }

    /// A project directory under `user`'s tree that the scan was refused. Like
    /// [`search_root`], plain literals: only the account name, the count, and the
    /// owning root's path can affect the guidance.
    fn skipped_dir(user: &str, folder: &str) -> SkippedDir {
        SkippedDir {
            owner: Owner::Account(user.to_string()),
            dir: Path::new("/Users")
                .join(user)
                .join(".claude/projects")
                .join(folder),
        }
    }

    /// A skipped directory of the backup `label`.
    fn skipped_backup(label: &str, dir: &str) -> SkippedDir {
        SkippedDir {
            owner: Owner::Backup(label.to_string()),
            dir: PathBuf::from(dir),
        }
    }

    #[test]
    fn format_unreadable_backups_is_empty_without_a_backup_skip() {
        assert_eq!(format_unreadable_backups(&[]), "");
        assert_eq!(
            format_unreadable_backups(&[skipped_dir("other", "-locked")]),
            ""
        );
    }

    #[test]
    fn format_unreadable_backups_names_one_path_in_the_singular() {
        let skipped = [skipped_backup("alice-work-mac", "/b/alice/projects")];
        assert_eq!(
            format_unreadable_backups(&skipped),
            "       1 directory of your backups cannot be read and was skipped:\n         /b/alice/projects\n"
        );
    }

    #[test]
    fn format_unreadable_backups_stops_after_ten_paths() {
        let skipped: Vec<SkippedDir> = (0..12)
            .map(|i| skipped_backup("a-b", &format!("/b/{i:02}")))
            .collect();
        let out = format_unreadable_backups(&skipped);
        assert!(out.starts_with(
            "       12 directories of your backups cannot be read and were skipped:\n"
        ));
        assert!(out.contains("/b/09\n"));
        assert!(!out.contains("/b/10"));
        assert!(out.ends_with("         …and 2 more\n"));
    }

    #[test]
    fn format_owner_only_guidance_ignores_a_backup_skip() {
        let roots = [search_root("me", true)];
        let skipped = [skipped_backup("alice-work-mac", "/b/alice/projects")];
        assert_eq!(
            format_owner_only_guidance(SAMPLE_ID, &roots, &skipped, Path::new("/work")),
            ""
        );
    }

    #[test]
    fn format_owner_only_guidance_is_empty_when_nothing_was_skipped() {
        // A clean miss — everything was readable and the id simply is not here —
        // earns no guidance, so the not-found path can print the block
        // unconditionally instead of branching on the shape of the miss.
        let roots = [search_root("me", true)];
        assert_eq!(
            format_owner_only_guidance(SAMPLE_ID, &roots, &[], Path::new("/work")),
            ""
        );
    }

    #[test]
    fn format_owner_only_guidance_counts_a_single_dir_in_the_singular() {
        // One skipped directory reads as one, not as "1 project dirs ... were".
        let roots = [search_root("me", true), search_root("alice", false)];
        let skipped = [skipped_dir("alice", "-proj")];
        let out = format_owner_only_guidance(SAMPLE_ID, &roots, &skipped, Path::new("/work"));
        assert!(
            out.contains(
                "       1 project dir under user 'alice' is owner-only and was skipped.\n"
            ),
            "singular count line: {out}"
        );
        assert!(!out.contains("project dirs"), "no plural noun: {out}");
    }

    #[test]
    fn format_owner_only_guidance_counts_several_dirs_in_the_plural() {
        // Three skipped directories under one account: one line, pluralized.
        let roots = [search_root("me", true), search_root("alice", false)];
        let skipped = [
            skipped_dir("alice", "-one"),
            skipped_dir("alice", "-two"),
            skipped_dir("alice", "-three"),
        ];
        let out = format_owner_only_guidance(SAMPLE_ID, &roots, &skipped, Path::new("/work"));
        assert!(
            out.contains(
                "       3 project dirs under user 'alice' are owner-only and were skipped.\n"
            ),
            "plural count line: {out}"
        );
        assert_eq!(
            out.lines()
                .filter(|l| l.contains("owner-only and were skipped"))
                .count(),
            1,
            "one count line per account, not per directory: {out}"
        );
    }

    #[test]
    fn format_owner_only_guidance_counts_each_account_in_scan_order() {
        // Two accounts were opaque, and `alice`'s directories bracket `bob`'s in
        // the scan. Each account gets exactly one count line, in first-seen
        // order, and the single worked remedy is keyed on the first of them —
        // naming that account explicitly, so the reader knows which count the
        // commands belong to.
        let roots = [
            search_root("me", true),
            search_root("alice", false),
            search_root("bob", false),
        ];
        let skipped = [
            skipped_dir("alice", "-one"),
            skipped_dir("bob", "-x"),
            skipped_dir("alice", "-two"),
        ];
        let out = format_owner_only_guidance(SAMPLE_ID, &roots, &skipped, Path::new("/work"));
        let alice = out
            .find("2 project dirs under user 'alice' are owner-only and were skipped.")
            .expect("a count line for alice");
        let bob = out
            .find("1 project dir under user 'bob' is owner-only and was skipped.")
            .expect("a count line for bob");
        assert!(alice < bob, "accounts are listed in scan order: {out}");
        assert!(
            out.contains("for user 'alice',"),
            "the remedy must say which account it is for: {out}"
        );
        // Exactly one remedy, and every command in it is `alice`'s.
        assert_eq!(
            out.lines().filter(|l| l.contains("sudo -u ")).count(),
            2,
            "one remedy: a `find` and a `cat`: {out}"
        );
        assert!(!out.contains("sudo -u bob"), "not keyed on bob too: {out}");
    }

    #[test]
    fn format_owner_only_guidance_remedy_reads_that_tree_and_writes_this_directory() {
        // The `find` searches the owning account's whole tree — which project
        // folder holds the session is exactly what could not be seen — and the
        // copy lands in OUR project folder for the current directory, which is
        // what the trailing `crap --here` then resumes.
        let roots = [search_root("me", true), search_root("alice", false)];
        let skipped = [skipped_dir("alice", "-proj")];
        let out =
            format_owner_only_guidance(SAMPLE_ID, &roots, &skipped, Path::new("/Volumes/code/foo"));
        assert!(
            out.contains(&format!(
                "SRC=$(sudo -u alice find /Users/alice/.claude/projects -name '{SAMPLE_ID}.jsonl')"
            )),
            "the find must cover alice's whole tree: {out}"
        );
        assert!(
            out.contains("mkdir -p ~/.claude/projects/-Volumes-code-foo\n"),
            "the destination is this directory's project folder: {out}"
        );
        assert!(
            out.contains(&format!(
                "sudo -u alice cat \"$SRC\" > ~/.claude/projects/-Volumes-code-foo/{SAMPLE_ID}.jsonl"
            )),
            "the copy must land in our own tree: {out}"
        );
        assert!(
            out.contains(&format!("crap --here {SAMPLE_ID}\n")),
            "the remedy must end by resuming the copy: {out}"
        );
    }

    #[test]
    fn format_owner_only_guidance_falls_back_when_the_owner_has_no_root() {
        // Every skipped directory came from a root, so the lookup cannot really
        // miss — but the function stays total: with no matching root it narrows
        // the `find` to the skipped directory itself rather than panicking on a
        // message whose only job is to be helpful.
        let roots = [search_root("me", true)];
        let skipped = [skipped_dir("ghost", "-proj")];
        let out = format_owner_only_guidance(SAMPLE_ID, &roots, &skipped, Path::new("/work"));
        assert!(
            out.contains("SRC=$(sudo -u ghost find /Users/ghost/.claude/projects/-proj -name '"),
            "the find falls back to the directory that was refused: {out}"
        );
    }

    #[test]
    fn session_dir_from_transcript_errors_when_unreadable() {
        let dir = tempdir().unwrap();
        // A transcript that cannot be read resolves to SessionNotFound.
        let missing = dir.path().join(format!("{SAMPLE_ID}.jsonl"));
        assert!(matches!(
            session_dir_from_transcript(&missing),
            Err(ResolveError::SessionNotFound)
        ));
    }

    #[test]
    fn session_dir_from_transcript_errors_when_no_cwd() {
        let dir = tempdir().unwrap();
        let file = dir.path().join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&file, "{\"cwd\":null}\n").unwrap();

        assert!(matches!(
            session_dir_from_transcript(&file),
            Err(ResolveError::NoCwdInSession)
        ));
    }

    #[test]
    fn session_dir_from_transcript_errors_when_directory_missing() {
        let dir = tempdir().unwrap();
        let file = dir.path().join(format!("{SAMPLE_ID}.jsonl"));
        let missing = dir.path().join("gone");
        fs::write(&file, cwd_line(missing.to_str().unwrap())).unwrap();

        match session_dir_from_transcript(&file) {
            Err(ResolveError::DirectoryMissing(path)) => assert_eq!(path, missing),
            other => panic!("expected DirectoryMissing, got {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn session_dir_from_transcript_errors_when_directory_unreadable() {
        // A recorded cwd that still exists but cannot be entered is neither a
        // missing directory nor a usable one. Resolving it as usable is the
        // damaging case: `crap` would print a resume and exit 0, and the shell
        // function's `cd` would fail afterwards, with the binary that knew
        // better already gone.
        let tmp = tempdir().unwrap();
        let file = tmp.path().join(format!("{SAMPLE_ID}.jsonl"));
        let locked = tmp.path().join("locked-cwd");
        fs::create_dir_all(&locked).unwrap();
        fs::write(&file, cwd_line(locked.to_str().unwrap())).unwrap();
        if !lock_dir(&locked) {
            unlock_dir(&locked);
            return;
        }

        // Capture first, unlock second, assert last — a panic before the unlock
        // would strand an undeletable directory inside the tempdir.
        let resolved = session_dir_from_transcript(&file);
        unlock_dir(&locked);

        match resolved {
            Err(ResolveError::DirectoryUnreadable(path)) => assert_eq!(path, locked),
            other => panic!("expected DirectoryUnreadable, got {other:?}"),
        }
    }

    #[test]
    fn describe_resolve_error_session_not_found_is_plain_with_no_hint() {
        // A transcript that could not be read at all is not a problem `--here`
        // can route around — it would fork the same unreadable session — so the
        // hint would be a false lead. Exit code and headline only.
        let failure = describe_resolve_error(SAMPLE_ID, &ResolveError::SessionNotFound);
        assert_eq!(failure.code, exit_codes::SESSION_NOT_FOUND);
        assert!(
            failure.headline.contains(SAMPLE_ID),
            "headline names the id: {}",
            failure.headline
        );
        assert!(
            failure.detail.is_empty(),
            "no directory failed, so nothing points at --here: {:?}",
            failure.detail
        );
    }

    #[test]
    fn describe_resolve_error_no_cwd_is_plain_with_no_hint() {
        // A session that recorded no working directory has no directory to fork
        // *to*, so `--here` (which forks in the current directory) is not the
        // answer either; withholding the hint keeps it honest.
        let failure = describe_resolve_error(SAMPLE_ID, &ResolveError::NoCwdInSession);
        assert_eq!(failure.code, exit_codes::NO_CWD_IN_SESSION);
        assert!(
            !failure.detail.contains("crap --here"),
            "a transcript with no cwd earns no --here hint: {:?}",
            failure.detail
        );
    }

    #[test]
    fn describe_resolve_error_missing_directory_names_it_and_points_at_here() {
        // A gone directory is a dead end escaped only via --here, so the failure
        // must name the path, carry the hint keyed to this id, and select the
        // exit code that means "gone".
        let missing = PathBuf::from("/was/here/once");
        let failure =
            describe_resolve_error(SAMPLE_ID, &ResolveError::DirectoryMissing(missing.clone()));
        assert_eq!(failure.code, exit_codes::DIRECTORY_MISSING);
        assert!(
            failure.detail.contains(missing.to_str().unwrap()),
            "must name the gone directory: {:?}",
            failure.detail
        );
        assert!(
            failure.detail.contains(&format!("crap --here {SAMPLE_ID}")),
            "must hand back the escape hatch with this id: {:?}",
            failure.detail
        );
        assert!(
            failure.detail.contains("in the current directory instead"),
            "must say what --here does differently: {:?}",
            failure.detail
        );
    }

    #[test]
    fn describe_resolve_error_unreadable_directory_names_it_and_points_at_here() {
        // The harder-to-diagnose directory failure — sitting right there but
        // sealed — is the one most in need of the hint, and selects the
        // DIRECTORY_UNREADABLE code that distinguishes it from "gone". This is
        // the pure test #308's acceptance criteria call for.
        let sealed = PathBuf::from("/locked/out");
        let failure = describe_resolve_error(
            SAMPLE_ID,
            &ResolveError::DirectoryUnreadable(sealed.clone()),
        );
        assert_eq!(failure.code, exit_codes::DIRECTORY_UNREADABLE);
        assert!(
            failure.detail.contains(sealed.to_str().unwrap()),
            "must name the directory it cannot enter: {:?}",
            failure.detail
        );
        assert!(
            failure.detail.contains(&format!("crap --here {SAMPLE_ID}")),
            "must hand back the escape hatch with this id: {:?}",
            failure.detail
        );
        assert!(
            failure.detail.contains("in the current directory instead"),
            "must say what --here does differently: {:?}",
            failure.detail
        );
    }

    #[test]
    fn describe_resolve_error_for_expand_names_here_expand_in_both_directory_variants() {
        for err in [
            ResolveError::DirectoryMissing(PathBuf::from("/was/here/once")),
            ResolveError::DirectoryUnreadable(PathBuf::from("/locked/out")),
        ] {
            let failure = describe_resolve_error_for(SAMPLE_ID, &err, true);
            assert!(
                failure.detail.contains(&format!(
                    "use 'crap --here --expand {SAMPLE_ID}' to fork it in the current directory instead."
                )),
                "{:?}",
                failure.detail
            );
        }
    }

    #[test]
    fn describe_resolve_error_for_without_expand_keeps_the_old_hint() {
        let err = ResolveError::DirectoryMissing(PathBuf::from("/was/here/once"));
        let failure = describe_resolve_error_for(SAMPLE_ID, &err, false);
        assert!(
            failure.detail.contains(&format!(
                "use 'crap --here {SAMPLE_ID}' to fork it in the current directory instead."
            )),
            "{:?}",
            failure.detail
        );
        assert!(!failure.detail.contains("--expand"), "{:?}", failure.detail);
    }

    #[test]
    fn session_dir_from_transcript_returns_existing_directory() {
        let dir = tempdir().unwrap();
        let file = dir.path().join(format!("{SAMPLE_ID}.jsonl"));
        let cwd = dir.path().join("real-cwd");
        fs::create_dir_all(&cwd).unwrap();
        fs::write(&file, cwd_line(cwd.to_str().unwrap())).unwrap();

        assert_eq!(session_dir_from_transcript(&file).unwrap(), cwd);
    }

    /// A real session record as written by Claude Code.
    const SESSION_JSON: &str = r#"{"pid":17041,"sessionId":"3eafa9f8-9d1f-43cf-b417-eb9efcb8ed4d","cwd":"/Volumes/code/crap","startedAt":1779730239473,"version":"2.1.150","kind":"interactive","entrypoint":"cli","status":"busy","updatedAt":1779730460209}"#;

    #[test]
    fn parse_session_record_extracts_fields() {
        let rec = parse_session_record(SESSION_JSON).expect("should parse");
        assert_eq!(rec.pid, 17041);
        assert_eq!(rec.session_id, "3eafa9f8-9d1f-43cf-b417-eb9efcb8ed4d");
        assert_eq!(rec.cwd, "/Volumes/code/crap");
        assert_eq!(rec.status.as_deref(), Some("busy"));
    }

    #[test]
    fn parse_session_record_rejects_malformed_or_incomplete() {
        assert_eq!(parse_session_record("not json"), None);
        assert_eq!(parse_session_record("{\"pid\":1}"), None); // no sessionId
        assert_eq!(parse_session_record("{\"sessionId\":\"x\"}"), None); // no pid
    }

    #[test]
    fn find_live_session_matches_only_alive_pid_for_id() {
        let dir = tempdir().unwrap();
        let target = "3eafa9f8-9d1f-43cf-b417-eb9efcb8ed4d";

        // A different session, alive — must be ignored.
        fs::write(
            dir.path().join("100.json"),
            serde_json::json!({"pid":100,"sessionId":"other","cwd":"/x"}).to_string(),
        )
        .unwrap();
        // The target session — written with pid 17041.
        fs::write(dir.path().join("17041.json"), SESSION_JSON).unwrap();

        // Nothing alive -> no live session.
        assert_eq!(find_live_session(dir.path(), target, |_| false), None);

        // Only the target pid alive -> found.
        let found = find_live_session(dir.path(), target, |pid| pid == 17041)
            .expect("target session should be found");
        assert_eq!(found.pid, 17041);
        assert_eq!(found.cwd, "/Volumes/code/crap");
    }

    #[test]
    fn find_live_session_ignores_stale_record_for_target() {
        let dir = tempdir().unwrap();
        let target = "3eafa9f8-9d1f-43cf-b417-eb9efcb8ed4d";
        fs::write(dir.path().join("17041.json"), SESSION_JSON).unwrap();

        // The matching record exists but its pid is dead (process exited
        // uncleanly leaving the file behind) -> not a live session.
        assert_eq!(find_live_session(dir.path(), target, |_| false), None);
    }

    #[test]
    fn find_live_session_missing_dir_is_none() {
        let dir = tempdir().unwrap();
        let missing = dir.path().join("no-sessions-here");
        assert_eq!(find_live_session(&missing, "anything", |_| true), None);
    }

    /// The session id recorded in [`SESSION_JSON`].
    const LIVE_ID: &str = "3eafa9f8-9d1f-43cf-b417-eb9efcb8ed4d";

    /// Writes a transcript whose single assistant turn ended cleanly (so the
    /// classifier reports `waiting-for-user`) into a project subfolder.
    fn write_waiting_transcript(projects: &Path, session_id: &str) {
        let proj = projects.join("proj");
        fs::create_dir_all(&proj).unwrap();
        fs::write(
            proj.join(format!("{session_id}.jsonl")),
            assistant_line(block("text"), serde_json::json!("end_turn")),
        )
        .unwrap();
    }

    #[test]
    fn resolve_status_report_prefers_live_session_over_transcript() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        // A transcript that would classify as waiting-for-user...
        write_waiting_transcript(projects.path(), LIVE_ID);
        // ...but the session is live, so the live status wins for `state`.
        fs::write(sessions.path().join("17041.json"), SESSION_JSON).unwrap();

        let report = resolve_status_report(
            &self_root(projects.path()),
            sessions.path(),
            LIVE_ID,
            |pid| pid == 17041,
        )
        .unwrap();
        assert_eq!(report.state, "busy (live, pid 17041)");
    }

    #[test]
    fn output_emits_session_id_before_directory() {
        // The session id (a validated UUID) goes on the first line; the
        // directory comes last so any newline inside a path can't be mistaken
        // for the end of the session-id field.
        let weird_dir = Path::new("/Users/tim/od\nd\u{2009}dir");
        let out = format_output(weird_dir, SAMPLE_ID);

        assert_eq!(out.lines().next(), Some(SAMPLE_ID));
        // Everything after the first newline is the directory, intact.
        let rest = out.split_once('\n').map(|(_, rest)| rest).unwrap();
        assert_eq!(rest.trim_end_matches('\n'), weird_dir.to_str().unwrap());
    }

    /// A single self-owned search root over `projects`, for the `--here` import
    /// tests. `is_self` is true, so imports through it symlink (same-user).
    fn self_root(projects: &Path) -> Vec<UserProjects> {
        vec![UserProjects {
            owner: Owner::Me("me".to_string()),
            projects_dir: projects.to_path_buf(),
        }]
    }

    #[test]
    fn resolve_here_import_rejects_invalid_id() {
        let dir = tempdir().unwrap();
        assert!(matches!(
            resolve_here_import(
                &self_root(dir.path()),
                dir.path(),
                Path::new("/x"),
                "../escape"
            ),
            Err(HereResolveError::InvalidSessionId)
        ));
    }

    #[test]
    fn resolve_here_import_errors_when_session_missing() {
        let dir = tempdir().unwrap();
        assert!(matches!(
            resolve_here_import(
                &self_root(dir.path()),
                dir.path(),
                Path::new("/x"),
                SAMPLE_ID
            ),
            Err(HereResolveError::SessionNotFound { .. })
        ));
    }

    #[test]
    fn resolve_here_import_symlinks_a_same_user_source() {
        // Same-user `--here` must still symlink, exactly as before: the import
        // is a link back to the original in our own tree (regression guard).
        let dir = tempdir().unwrap();
        let projects = dir.path();
        let orig = projects.join("-orig");
        fs::create_dir_all(&orig).unwrap();
        let original = orig.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&original, "{}\n").unwrap();

        let import = resolve_here_import(
            &self_root(projects),
            projects,
            Path::new("/Volumes/x/here"),
            SAMPLE_ID,
        )
        .expect("ok");
        assert_eq!(import.source_user, "me");
        assert_eq!(import.source_transcript, original);
        let link = import.link.expect("a symlink should be created");
        assert_eq!(
            link,
            projects
                .join("-Volumes-x-here")
                .join(format!("{SAMPLE_ID}.jsonl"))
        );
        assert!(
            fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "same-user `--here` must symlink"
        );
        assert_eq!(fs::read_link(&link).unwrap(), original);
    }

    #[test]
    fn resolve_here_import_copies_a_cross_user_source() {
        // `--here <id> --user <name>`: the source lives under another user's
        // tree, so it must be COPIED into our own tree (a real file), never
        // symlinked into their home. The copy lands at pwd's encoded folder
        // under our own dest tree and snapshots the foreign bytes.
        let dir = tempdir().unwrap();
        let dest = dir.path().join("me/.claude/projects");
        fs::create_dir_all(&dest).unwrap();
        // A foreign root: another user's `.claude/projects` tree.
        let foreign = dir.path().join("them/.claude/projects");
        let foreign_proj = foreign.join("-orig");
        fs::create_dir_all(&foreign_proj).unwrap();
        let source = foreign_proj.join(format!("{SAMPLE_ID}.jsonl"));
        fs::write(&source, "{\"cwd\":\"/work\"}\n").unwrap();

        let roots = vec![UserProjects {
            owner: Owner::Account("them".to_string()),
            projects_dir: foreign,
        }];
        let pwd = Path::new("/Volumes/x/here");
        let import = resolve_here_import(&roots, &dest, pwd, SAMPLE_ID).expect("ok");
        assert_eq!(import.source_user, "them");
        assert_eq!(import.source_transcript, source);
        let link = import.link.expect("a copy should be created");

        // The import lands in OUR tree, at pwd's encoded project folder.
        assert_eq!(
            link,
            dest.join("-Volumes-x-here")
                .join(format!("{SAMPLE_ID}.jsonl"))
        );
        // It is a real copy, not a symlink pointing back into the foreign home.
        assert!(
            !fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink(),
            "cross-user `--here` must copy, not symlink into another user's home"
        );
        assert_eq!(
            fs::read_to_string(&link).unwrap(),
            "{\"cwd\":\"/work\"}\n",
            "the copy must snapshot the foreign transcript bytes"
        );
        // The foreign original is left untouched.
        assert!(source.is_file());
    }

    #[test]
    fn resolve_here_import_returns_none_when_session_already_here() {
        // The session already lives in the current directory's folder, so no
        // import is needed and there is nothing to clean up afterwards.
        let dir = tempdir().unwrap();
        let projects = dir.path();
        let folder = projects.join("-Volumes-x-here");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join(format!("{SAMPLE_ID}.jsonl")), "{}\n").unwrap();

        assert_eq!(
            resolve_here_import(
                &self_root(projects),
                projects,
                Path::new("/Volumes/x/here"),
                SAMPLE_ID
            )
            .expect("ok")
            .link,
            None
        );
    }

    #[test]
    fn shell_code_detects_here_sentinel_from_the_binary() {
        // The shell function branches on the exact sentinel the binary emits.
        assert!(SHELL_CODE.contains(HERE_SENTINEL));
    }

    #[test]
    fn shell_code_forks_and_cleans_up_in_here_mode() {
        // here-mode forks a fresh session instead of appending to the original
        // transcript...
        assert!(SHELL_CODE.contains("--fork-session"));
        // ...and removes the temporary symlink afterwards, unless there was
        // none to remove.
        assert!(SHELL_CODE.contains(r#"rm -f -- "$__crap_link""#));
        assert!(SHELL_CODE.contains(NO_LINK_SENTINEL));
    }

    #[test]
    fn shell_code_removes_here_symlink_early_via_background_watcher() {
        // A backgrounded watcher polls the project folder and removes the
        // symlink as soon as a new (forked) session file appears — Claude no
        // longer needs the symlink once it has read the transcript — instead of
        // letting it linger for the whole session.
        assert!(SHELL_CODE.contains(r#"find "$__crap_folder""#));
        assert!(SHELL_CODE.contains(r#"-gt "$__crap_n0""#));
        assert!(SHELL_CODE.contains(") &"));
        assert!(SHELL_CODE.contains("sleep 0.1"));
        // The watcher is stopped once claude exits, and the post-exit `rm`
        // remains as a safety net in case the fork file never appeared.
        assert!(SHELL_CODE.contains(r#"kill "$__crap_watcher""#));
    }

    /// A [`ForkId`] for `id`, made by [`choose_fork_id`] against an empty
    /// projects tree, because no other code can make one.
    fn fork_id(id: &str) -> ForkId {
        let projects = projects_with_transcripts(&[]);
        choose_fork_id(projects.path(), Some(id), no_generation).unwrap()
    }

    #[test]
    fn here_output_carries_sentinel_session_fork_id_and_link() {
        // The fork id rides as the third field, so the shell function can pass
        // it to `claude --session-id`.
        let link = Path::new("/Users/tim/.claude/projects/-x/abc.jsonl");
        let out = format_here_output(SAMPLE_ID, &fork_id(ID_B), Some(link));

        let mut lines = out.lines();
        assert_eq!(lines.next(), Some(HERE_SENTINEL));
        assert_eq!(lines.next(), Some(SAMPLE_ID));
        assert_eq!(lines.next(), Some(ID_B));
        // Everything after the third newline is the link path, intact.
        let rest = out.splitn(4, '\n').nth(3).unwrap();
        assert_eq!(rest.trim_end_matches('\n'), link.to_str().unwrap());
    }

    #[test]
    fn here_output_uses_no_link_sentinel_when_nothing_to_clean() {
        let out = format_here_output(SAMPLE_ID, &fork_id(ID_B), None);

        assert_eq!(out.lines().next(), Some(HERE_SENTINEL));
        let link_field = out.splitn(4, '\n').nth(3).unwrap();
        assert_eq!(link_field.trim_end_matches('\n'), NO_LINK_SENTINEL);
    }

    #[test]
    fn here_output_preserves_newline_in_link_path() {
        // The link lives last in the output, so a newline inside the path can't
        // be mistaken for a field boundary.
        let link = Path::new("/Users/tim/od\ndd/abc.jsonl");
        let out = format_here_output(SAMPLE_ID, &fork_id(ID_B), Some(link));

        let rest = out.splitn(4, '\n').nth(3).unwrap();
        assert_eq!(rest.trim_end_matches('\n'), link.to_str().unwrap());
    }

    #[test]
    fn fork_at_output_emits_dir_last_after_the_fork_id_and_link() {
        // Cross-user default resume: sentinel, session, fork id, link slot,
        // then the original directory last.
        let link = Path::new("/Users/tim/.claude/projects/-work/abc.jsonl");
        let dir = Path::new("/Volumes/x/work");
        let out = format_fork_at_output(SAMPLE_ID, &fork_id(ID_B), Some(link), dir);

        let mut lines = out.lines();
        assert_eq!(lines.next(), Some(FORK_AT_SENTINEL));
        assert_eq!(lines.next(), Some(SAMPLE_ID));
        // The fork id rides in the third slot for the shell's `--session-id`.
        assert_eq!(lines.next(), Some(ID_B));
        assert_eq!(lines.next(), Some(link.to_str().unwrap()));
        // Everything after the fourth newline is the directory, intact.
        let rest = out.splitn(5, '\n').nth(4).unwrap();
        assert_eq!(rest.trim_end_matches('\n'), dir.to_str().unwrap());
    }

    #[test]
    fn fork_at_output_uses_no_link_sentinel_when_nothing_to_clean() {
        // When the import was a no-op (already resolvable), the link slot is the
        // sentinel so the shell knows there is nothing to remove.
        let dir = Path::new("/Volumes/x/work");
        let out = format_fork_at_output(SAMPLE_ID, &fork_id(ID_B), None, dir);
        assert_eq!(out.lines().nth(3), Some(NO_LINK_SENTINEL));
    }

    #[test]
    fn fork_at_output_preserves_newline_in_dir() {
        // The directory lives last, so a newline inside it can't be mistaken for
        // a field boundary — the invariant the whole layout is designed around.
        let link = Path::new("/Users/tim/.claude/projects/-work/abc.jsonl");
        let dir = Path::new("/Volumes/x/od\ndd");
        let out = format_fork_at_output(SAMPLE_ID, &fork_id(ID_B), Some(link), dir);

        let rest = out.splitn(5, '\n').nth(4).unwrap();
        assert_eq!(rest.trim_end_matches('\n'), dir.to_str().unwrap());
    }

    #[test]
    fn shell_code_guards_cd_against_dash_prefixed_dirs() {
        // `cd -- "$dir"` stops option parsing, so a directory whose name begins
        // with '-' is treated as a path rather than a flag.
        assert!(SHELL_CODE.contains("cd -- \"$__crap_dir\""));
    }

    #[test]
    fn shell_code_defines_function_and_dispatches_to_claude() {
        assert!(SHELL_CODE.contains("function crap()"));
        // Forwards all args so --force reaches the binary.
        assert!(SHELL_CODE.contains("command crap \"$@\""));
        // Splits the output on the first newline: session id leads, directory
        // is the remainder (so a path with embedded newlines stays whole).
        assert!(SHELL_CODE.contains("__crap_session=${__crap_out%%$'\\n'*}"));
        assert!(SHELL_CODE.contains("__crap_dir=${__crap_out#*$'\\n'}"));
        // Both paths start Claude through the one launcher helper.
        assert!(SHELL_CODE.contains("function __crap_launch()"));
        assert!(SHELL_CODE.contains("__crap_launch --resume \"$__crap_session\""));
        assert!(SHELL_CODE.contains("__crap_launch \"$@\""));
    }

    #[test]
    fn shell_code_passes_informational_flags_through_untouched() {
        // `--status` queries, --help/-h/--version/-V print informational text,
        // and --shell-setup writes the rc file (not the live shell); none mutate
        // the parent shell, and each must reach the terminal rather than being
        // parsed as a "<session-id>\n<dir>" resume target.
        assert!(SHELL_CODE.contains(
            r#"*" --status "*|*" --forks "*|*" --help "*|*" -h "*|*" --version "*|*" -V "*|*" --shell-setup "*)"#
        ));
        assert!(SHELL_CODE.contains(r#"command crap "$@"; return $?"#));
    }

    /// The `### Manual Setup` block of the README of this crate is a copy of
    /// [`SHELL_CODE`] for a user who pastes the function by hand. That copy
    /// fell behind the binary twice, and a stale copy breaks every fork: it
    /// misreads the wire shapes, so the import stays behind. So the copy must
    /// equal the function exactly.
    #[test]
    fn readme_manual_setup_copy_equals_shell_code() {
        let readme: Vec<&str> = include_str!("../README.md").lines().collect();
        let setup = readme
            .iter()
            .position(|line| *line == "### Manual Setup")
            .expect("src/crap/README.md has no '### Manual Setup' heading");
        let open = readme[setup..]
            .iter()
            .position(|line| *line == "```bash")
            .map(|offset| setup + offset)
            .expect("no ```bash fence follows the crap '### Manual Setup' heading");
        let close = readme[open + 1..]
            .iter()
            .position(|line| *line == "```")
            .map(|offset| open + 1 + offset)
            .expect("the ```bash fence under the crap '### Manual Setup' heading never closes");

        assert_eq!(
            readme[open + 1..close].join("\n"),
            SHELL_CODE.trim(),
            "the README copy of the crap shell function differs from SHELL_CODE; \
             paste SHELL_CODE (without its first and last newline) into the \
             ```bash block under the '### Manual Setup' heading of src/crap/README.md"
        );
    }

    /// A shell that sources the real [`SHELL_CODE`] in a test.
    #[cfg(unix)]
    #[derive(Clone, Copy)]
    enum TestShell {
        Bash,
        /// Started with `-f`, so it reads no startup file.
        Zsh,
    }

    /// The directories that hold the tools that the shell function and the
    /// fakes use: `find`, `wc`, `cat`, `basename`, and the shells.
    ///
    /// A test does not inherit `PATH`. A launcher in a directory of the
    /// developer then cannot answer for a fake that the test leaves out on
    /// purpose.
    #[cfg(unix)]
    const SYSTEM_PATH: &str = "/usr/bin:/bin";

    /// Builds the command that runs `script` in `shell`, with `fake_dir` as
    /// the working directory and first on `PATH`, before [`SYSTEM_PATH`].
    ///
    /// The command inherits no environment. The shell function picks its
    /// launcher from `CRAP_LAUNCHER`, and `bash -c` sources the file that
    /// `BASH_ENV` names, so a value that the developer exports would make a
    /// test pass or fail by who runs it. A test that wants `CRAP_LAUNCHER`
    /// sets it on the command that this function returns.
    ///
    /// Each shell has its own `Command::new` literal, so the spawn guard in
    /// `crap_never_escalates_privilege_itself` sees both programs.
    #[cfg(unix)]
    fn shell_command(shell: TestShell, fake_dir: &Path, script: &str) -> std::process::Command {
        let mut command = match shell {
            TestShell::Bash => childenv::fixture_command("bash"),
            TestShell::Zsh => {
                let mut zsh = childenv::fixture_command("zsh");
                zsh.arg("-f");
                zsh
            }
        };
        command
            .env_clear()
            .env("PATH", format!("{}:{SYSTEM_PATH}", fake_dir.display()))
            .current_dir(fake_dir)
            .arg("-c")
            .arg(script);
        command
    }

    /// The lines of `file`, or no lines when the file does not exist. A fake
    /// that did not run writes no file.
    #[cfg(unix)]
    fn recorded_lines(file: &Path) -> Vec<String> {
        fs::read_to_string(file)
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// Sources `SHELL_CODE` in a real `bash`, with a fake `crap` binary (and
    /// fake `claude` and `c`) ahead of it on `PATH`, then runs `crap <args>`.
    ///
    /// The fake binary mimics clap: informational flags print a recognizable
    /// marker to stdout and exit 0; anything else emits a `<session>\n<dir>`
    /// resume target. Returns the captured stdout plus whether a launcher
    /// stub was invoked (each one drops the same marker file when called).
    ///
    /// Each call gets its own `tempfile::TempDir` (an `O_EXCL` random name) so
    /// concurrent runs of this test never share a directory. A pid+nanos name is
    /// NOT enough: two threads in the same test process can sample the clock in
    /// the same tick and collide, letting one run clobber the other's fakes.
    #[cfg(unix)]
    fn run_shell_function(args: &str) -> (String, bool) {
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp.path();

        let claude_marker = dir.join("claude_called");

        // Fake `crap`: informational flags print a marker and exit 0, exactly
        // as clap does; the default path prints a resume target.
        let fake_crap = "#!/bin/sh\n\
            case \" $* \" in\n\
            \x20 *\" --help \"*|*\" -h \"*) printf 'CRAP_HELP_MARKER\\nUsage: crap\\nmore\\n'; exit 0 ;;\n\
            \x20 *\" --version \"*|*\" -V \"*) printf 'CRAP_VERSION_MARKER 0.1.0\\n'; exit 0 ;;\n\
            \x20 *\" --forks \"*) printf 'CRAP_FORKS_MARKER\\n'; exit 0 ;;\n\
            \x20 *\" --shell-setup \"*) printf 'CRAP_SETUP_MARKER\\nTo activate, run:\\n  source ~/.zshrc\\n'; exit 0 ;;\n\
            esac\n\
            printf 'session-xyz\\n/tmp/crap-resume-dir\\n'\n";

        // Fake `claude` and `c`: record that a resume was attempted.
        let marker_q = shellquote::shell_quote(&claude_marker.to_string_lossy());
        let fake_claude = format!("#!/bin/sh\n: > {marker_q}\n");

        for (name, body) in [
            ("crap", fake_crap.to_string()),
            ("claude", fake_claude.clone()),
            ("c", fake_claude),
        ] {
            let path = dir.join(name);
            gitscratch::testing::executable::write_executable(&path, body).unwrap();
        }

        let script = format!("{SHELL_CODE}\ncrap {args}\n");
        let output = shell_command(TestShell::Bash, dir, &script)
            .output()
            .expect("bash should be available");

        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        let claude_called = claude_marker.exists();
        // `temp` drops at end of scope, removing the directory.
        (stdout, claude_called)
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_passes_informational_flags_through() {
        // These flags make the binary print to stdout and exit 0 without
        // mutating the parent shell. Without a pass-through, the function
        // captures that text and tries to `cd` into it as a resume directory.
        // Each must reach the terminal verbatim and never trigger a resume.
        // `--shell-setup` is included because, on an upgrade, the already-loaded
        // function would otherwise swallow its activation instructions.
        for (args, marker) in [
            ("--help", "CRAP_HELP_MARKER"),
            ("-h", "CRAP_HELP_MARKER"),
            ("--version", "CRAP_VERSION_MARKER"),
            ("-V", "CRAP_VERSION_MARKER"),
            ("--shell-setup", "CRAP_SETUP_MARKER"),
            (
                "--forks 33333333-4444-5555-6666-777777777777",
                "CRAP_FORKS_MARKER",
            ),
        ] {
            let (stdout, claude_called) = run_shell_function(args);
            assert!(
                stdout.contains(marker),
                "`crap {args}` should print the binary's output verbatim, got: {stdout:?}"
            );
            assert!(!claude_called, "`crap {args}` must not attempt a resume");
        }
    }

    /// The launchers that one run of the shell function can reach: the fakes
    /// on `PATH` in addition to the fake `claude`, and the value of
    /// `CRAP_LAUNCHER`.
    #[cfg(unix)]
    #[derive(Clone, Copy, Debug)]
    struct Launchers {
        /// The names of the fakes on `PATH` in addition to the fake `claude`.
        fakes: &'static [&'static str],
        /// The value of `CRAP_LAUNCHER`, or `None` to leave it unset.
        crap_launcher: Option<&'static str>,
    }

    #[cfg(unix)]
    impl Launchers {
        /// Only the fake `claude` is on `PATH`, and `CRAP_LAUNCHER` is unset.
        const PLAIN_CLAUDE: Self = Self {
            fakes: &[],
            crap_launcher: None,
        };

        /// A fake `c` is on `PATH`, and `CRAP_LAUNCHER` is unset. For many
        /// users `c` is `clear`, `code`, or a `cd` helper, not Claude.
        const UNNAMED_C: Self = Self {
            fakes: &["c"],
            crap_launcher: None,
        };

        /// `CRAP_LAUNCHER=c`, with a fake `c` on `PATH`.
        const NAMED_C: Self = Self {
            fakes: &["c"],
            crap_launcher: Some("c"),
        };

        /// One case for each branch of the launcher choice: `CRAP_LAUNCHER`,
        /// then plain `claude`.
        const EVERY_BRANCH: [Self; 2] = [Self::NAMED_C, Self::PLAIN_CLAUDE];
    }

    /// What one run of the shell function in a fork mode left behind.
    #[cfg(unix)]
    struct ForkShellRun {
        /// The arguments that the fake launcher got, in order.
        claude_args: Vec<String>,
        /// The directory that the fake launcher ran in. It is canonicalized
        /// while the temp directory still exists.
        claude_cwd: PathBuf,
        /// The name of the fake that ran, for example `c` or `claude`. It is
        /// empty when no fake ran.
        launcher: String,
        /// What the shell function wrote to standard output.
        stdout: String,
    }

    #[cfg(unix)]
    impl ForkShellRun {
        /// The argument that follows `--session-id`, or `None` when Claude got
        /// no `--session-id`.
        fn pinned_fork_id(&self) -> Option<&str> {
            let pos = self.claude_args.iter().position(|a| a == "--session-id")?;
            self.claude_args.get(pos + 1).map(String::as_str)
        }
    }

    /// Sources `SHELL_CODE` in a real `bash` in `dir`, with fakes in `dir`
    /// ahead of everything else on `PATH`, then runs `crap <args>`.
    ///
    /// The fake `crap` prints `wire` as its resume output. For
    /// `crap --status <id>` it prints a state token and exits 0 only when
    /// `<id>` is the id that the fake `claude` saved. Otherwise it prints an
    /// error to stderr and exits 1. The real binary does the same when it
    /// finds, or does not find, the transcript of `<id>`.
    ///
    /// The fake `claude` is always on `PATH`, and so is each fake that
    /// `launchers` names. `CRAP_LAUNCHER` holds the value that `launchers`
    /// gives. The fakes are identical except for their name. Each
    /// one records its arguments, the directory it ran in, and its own name.
    /// When `save_fork` is true, it also saves the id that follows
    /// `--session-id`. That is how the fakes show a fork that Claude saved:
    /// the real Claude writes the fork transcript only after the first new
    /// input.
    #[cfg(unix)]
    fn run_fork_shell_function(
        dir: &Path,
        args: &str,
        wire: &str,
        launchers: Launchers,
        save_fork: bool,
    ) -> ForkShellRun {
        let wire_file = dir.join("crap_wire");
        let saved_fork = dir.join("saved_fork");
        let args_file = dir.join("claude_args");
        let pwd_file = dir.join("claude_pwd");
        let launcher_file = dir.join("launcher");
        fs::write(&wire_file, wire).unwrap();

        // Each path goes into a `/bin/sh` script, so each one is one quoted
        // word. `dir` can hold `$`, a backtick, or a quote.
        let wire_q = shellquote::shell_quote(&wire_file.to_string_lossy());
        let saved_q = shellquote::shell_quote(&saved_fork.to_string_lossy());
        let args_q = shellquote::shell_quote(&args_file.to_string_lossy());
        let pwd_q = shellquote::shell_quote(&pwd_file.to_string_lossy());
        let launcher_q = shellquote::shell_quote(&launcher_file.to_string_lossy());

        // Fake `crap`: `--status <id>` finds only the fork that the fake
        // `claude` saved. Any other call prints the wire output.
        let fake_crap = format!(
            "#!/bin/sh\n\
             if [ \"$1\" = \"--status\" ]; then\n\
             \x20   if [ -f {saved_q} ] && [ \"$2\" = \"$(cat {saved_q})\" ]; then\n\
             \x20       echo waiting-for-user\n\
             \x20       exit 0\n\
             \x20   fi\n\
             \x20   echo \"Error: no Claude session found with id '$2'\" >&2\n\
             \x20   exit 1\n\
             fi\n\
             cat {wire_q}\n"
        );

        // Each fake launcher records the argv, the cwd, and its own name. When
        // the fork is saved, it also saves the id that follows `--session-id`.
        let save_step = if save_fork {
            format!(
                "prev=\n\
                 for arg in \"$@\"; do\n\
                 \x20   if [ \"$prev\" = \"--session-id\" ]; then\n\
                 \x20       printf '%s\\n' \"$arg\" > {saved_q}\n\
                 \x20   fi\n\
                 \x20   prev=$arg\n\
                 done\n"
            )
        } else {
            String::new()
        };
        let fake_claude =
            format!(
                "#!/bin/sh\nprintf '%s\\n' \"$@\" > {args_q}\npwd > {pwd_q}\nbasename \"$0\" > {launcher_q}\n{save_step}"
            );

        let mut tools = vec![("crap", fake_crap), ("claude", fake_claude.clone())];
        for &name in launchers.fakes {
            tools.push((name, fake_claude.clone()));
        }
        for (name, body) in tools {
            let path = dir.join(name);
            gitscratch::testing::executable::write_executable(&path, body).unwrap();
        }

        let script = format!("{SHELL_CODE}\ncrap {args}\n");
        let mut command = shell_command(TestShell::Bash, dir, &script);
        if let Some(value) = launchers.crap_launcher {
            command.env("CRAP_LAUNCHER", value);
        }
        let output = command.output().expect("bash should be available");
        assert!(
            output.status.success(),
            "the shell function failed for `crap {args}` ({launchers:?}): {}",
            String::from_utf8_lossy(&output.stderr)
        );

        let claude_args = recorded_lines(&args_file);
        let pwd = fs::read_to_string(&pwd_file).unwrap_or_default();
        let launcher = fs::read_to_string(&launcher_file)
            .unwrap_or_default()
            .trim()
            .to_string();
        let claude_cwd = std::fs::canonicalize(pwd.trim())
            .expect("claude should have recorded the directory it ran in");
        ForkShellRun {
            claude_args,
            claude_cwd,
            launcher,
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
        }
    }

    /// The session id the fake binary reports as the resumed original, in both
    /// fork modes.
    const FAKE_ORIGINAL_SESSION: &str = "33333333-4444-5555-6666-777777777777";

    /// Runs the shell function on here-mode output from a fake `crap`. The
    /// third field is `fork_id_field`, and the link field is
    /// `__CRAP_NO_LINK__`, so the symlink watcher does not start. See
    /// [`run_fork_shell_function`] for the fakes, `launchers`, and
    /// `save_fork`.
    ///
    /// Each call gets its own `tempfile::TempDir` (an `O_EXCL` random name) so
    /// concurrent runs never share a directory. A pid+nanos name is NOT enough:
    /// two threads in the same test process can sample the clock in the same
    /// tick and collide, letting one run read args the other recorded.
    #[cfg(unix)]
    fn run_here_shell_function(
        fork_id_field: &str,
        launchers: Launchers,
        save_fork: bool,
    ) -> ForkShellRun {
        let temp = tempfile::TempDir::new().unwrap();
        let wire = format!(
            "{HERE_SENTINEL}\n{FAKE_ORIGINAL_SESSION}\n{fork_id_field}\n{NO_LINK_SENTINEL}\n"
        );
        // `temp` drops at the end of this scope, removing the directory.
        run_fork_shell_function(
            temp.path(),
            &format!("--here {FAKE_ORIGINAL_SESSION}"),
            &wire,
            launchers,
            save_fork,
        )
    }

    /// A well-formed forked-session id for the here-mode dispatch tests.
    const FORCED_NEW_ID: &str = "99999999-8888-7777-6666-555555555555";

    /// A UUID v4 that a fake binary sends as the id it generated for a fork.
    const GENERATED_FORK_ID: &str = "0f5a9c3e-2b7d-4e1a-9c8b-6d4f2a1e3b5c";

    #[cfg(unix)]
    #[test]
    fn shell_function_pins_forced_new_id_via_session_id() {
        // When the binary supplies a forced id, the resume must fork *and* pin
        // the fork to that id with `--session-id`, on each dispatch path:
        // `CRAP_LAUNCHER` and plain `claude`.
        for launchers in Launchers::EVERY_BRANCH {
            let run = run_here_shell_function(FORCED_NEW_ID, launchers, true);
            assert!(
                run.claude_args.iter().any(|a| a == "--fork-session"),
                "must still fork ({launchers:?}); got {:?}",
                run.claude_args
            );
            assert_eq!(
                run.pinned_fork_id(),
                Some(FORCED_NEW_ID),
                "the forced id must follow --session-id ({launchers:?}); got {:?}",
                run.claude_args
            );
        }
    }

    #[test]
    fn shell_code_always_pins_the_fork_id() {
        // The binary supplies a fork id in every run, so the resume argv pins
        // the fork to it in the same step that forks, with no condition.
        assert!(SHELL_CODE.contains(r#"--fork-session --session-id "$__crap_newid""#));
    }

    #[test]
    fn shell_code_detects_fork_at_sentinel() {
        // The shell function branches on the exact cross-user sentinel the
        // binary emits for a resume at the session's original directory.
        assert!(SHELL_CODE.contains(FORK_AT_SENTINEL));
    }

    /// Runs the shell function on cross-user `__CRAP_FORK_AT__` output from a
    /// fake `crap`. The third field is `fork_id_field`, the link field is
    /// `__CRAP_NO_LINK__` (so no watcher or cleanup runs), and the last field
    /// names a real `orig-cwd` directory. See [`run_fork_shell_function`] for
    /// the fakes, `launchers`, and `save_fork`.
    ///
    /// Returns the run and the canonicalized `orig-cwd`. The helper
    /// canonicalizes it **before** the temp dir is dropped, so the caller can
    /// compare it with [`ForkShellRun::claude_cwd`] without touching a
    /// filesystem path that no longer exists.
    ///
    /// Each call gets its own `tempfile::TempDir` (an `O_EXCL` random name) so
    /// concurrent runs never share a directory.
    #[cfg(unix)]
    fn run_fork_at_shell_function(
        fork_id_field: &str,
        launchers: Launchers,
        save_fork: bool,
    ) -> (ForkShellRun, PathBuf) {
        let temp = tempfile::TempDir::new().unwrap();
        // The session's original recorded directory: the fork must land here.
        let orig = temp.path().join("orig-cwd");
        fs::create_dir_all(&orig).unwrap();
        let wire = format!(
            "{FORK_AT_SENTINEL}\n{FAKE_ORIGINAL_SESSION}\n{fork_id_field}\n{NO_LINK_SENTINEL}\n{}\n",
            orig.display()
        );
        let run = run_fork_shell_function(
            temp.path(),
            &format!("{FAKE_ORIGINAL_SESSION} --user someone"),
            &wire,
            launchers,
            save_fork,
        );
        // Canonicalize while `temp` is still alive — it drops (removing the
        // tree) at the end of this scope.
        let orig = std::fs::canonicalize(&orig).unwrap();
        (run, orig)
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_forks_at_original_dir_for_cross_user() {
        // Cross-user default resume: the function must `cd` into the session's
        // original directory and then fork it (`--resume <id> --fork-session`),
        // leaving the foreign transcript untouched.
        let (run, orig) = run_fork_at_shell_function(GENERATED_FORK_ID, Launchers::NAMED_C, true);
        assert!(
            run.claude_args.iter().any(|a| a == "--resume")
                && run.claude_args.iter().any(|a| a == "--fork-session"),
            "must fork-resume the original id; got {:?}",
            run.claude_args
        );
        assert_eq!(
            run.claude_cwd, orig,
            "the fork must run in the session's original directory"
        );
    }

    /// Asserts that the shell function pinned the fork to the id that the
    /// binary sent, and then told the user that id, and nothing else.
    #[cfg(unix)]
    fn assert_reports_the_pinned_fork_id(run: &ForkShellRun, context: &str) {
        let pinned = run.pinned_fork_id().unwrap_or_else(|| {
            panic!(
                "--session-id missing ({context}); got {:?}",
                run.claude_args
            )
        });
        assert_eq!(
            pinned, GENERATED_FORK_ID,
            "the fork must be pinned to the id the binary sent ({context})"
        );
        assert_eq!(
            run.stdout,
            format!("Resume this fork with: crap {pinned}\n"),
            "after Claude exits, the user must get the fork id ({context})"
        );
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_reports_the_fork_id_after_a_here_fork() {
        // `crap --here` forks to a new id. Without the report, the user later
        // resumes the old id and loses the work of the fork (#511).
        for launchers in Launchers::EVERY_BRANCH {
            let run = run_here_shell_function(GENERATED_FORK_ID, launchers, true);
            assert_reports_the_pinned_fork_id(&run, &format!("here, {launchers:?}"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_reports_the_fork_id_after_a_cross_user_fork() {
        // The cross-user default resume forks too, so the user needs the fork
        // id in the same way.
        for launchers in Launchers::EVERY_BRANCH {
            let (run, _orig) = run_fork_at_shell_function(GENERATED_FORK_ID, launchers, true);
            assert_reports_the_pinned_fork_id(&run, &format!("fork-at, {launchers:?}"));
        }
    }

    /// The Claude argv of a fork that the fakes send: `--here`, and the
    /// cross-user default resume.
    #[cfg(unix)]
    const FORK_ARGV: [&str; 5] = [
        "--resume",
        FAKE_ORIGINAL_SESSION,
        "--fork-session",
        "--session-id",
        GENERATED_FORK_ID,
    ];

    /// The Claude argv of the default resume that the fakes send.
    #[cfg(unix)]
    const RESUME_ARGV: [&str; 2] = ["--resume", FAKE_ORIGINAL_SESSION];

    /// Runs the shell function on default-resume output from a fake `crap`:
    /// `<session-id>\n<dir>`, where `<dir>` is the temp directory. See
    /// [`run_fork_shell_function`] for the fakes and `launchers`.
    #[cfg(unix)]
    fn run_resume_shell_function(launchers: Launchers) -> ForkShellRun {
        let temp = tempfile::TempDir::new().unwrap();
        let wire = format!("{FAKE_ORIGINAL_SESSION}\n{}\n", temp.path().display());
        // `temp` drops at the end of this scope, removing the directory.
        run_fork_shell_function(temp.path(), FAKE_ORIGINAL_SESSION, &wire, launchers, false)
    }

    /// Runs the shell function with `launchers` on each path that starts
    /// Claude: `--here`, the cross-user fork, and the default resume. Asserts
    /// that each path started the fake named `expected`, and that the fake got
    /// `flags` and then the exact Claude argv of the path.
    #[cfg(unix)]
    fn assert_launches_through(launchers: Launchers, expected: &str, flags: &[&str]) {
        let here = run_here_shell_function(GENERATED_FORK_ID, launchers, true);
        let (fork_at, _orig) = run_fork_at_shell_function(GENERATED_FORK_ID, launchers, true);
        let resume = run_resume_shell_function(launchers);
        for (run, path, claude_argv) in [
            (&here, "here", &FORK_ARGV[..]),
            (&fork_at, "fork-at", &FORK_ARGV[..]),
            (&resume, "resume", &RESUME_ARGV[..]),
        ] {
            let argv: Vec<&str> = flags.iter().chain(claude_argv).copied().collect();
            assert_eq!(
                run.launcher, expected,
                "the launcher that started Claude ({path}, {launchers:?})"
            );
            assert_eq!(
                run.claude_args, argv,
                "the argv of `{expected}` ({path}, {launchers:?})"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_starts_claude_through_crap_launcher() {
        // `CRAP_LAUNCHER` names the launcher, and it outranks plain `claude`. A
        // launcher that keeps the session id in its own argv lets a Zellij
        // resurrect resume a fork and not fork the original again, so the
        // Claude argv must get to it unchanged.
        assert_launches_through(Launchers::NAMED_C, "c", &[]);
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_puts_the_flags_of_crap_launcher_before_the_claude_argv() {
        // `CRAP_LAUNCHER` is shell text. The function evaluates it when it
        // runs, so a command with flags of its own works, and the Claude argv
        // comes after those flags.
        let launchers = Launchers {
            crap_launcher: Some("c --every-launch"),
            ..Launchers::NAMED_C
        };
        assert_launches_through(launchers, "c", &["--every-launch"]);
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_never_runs_a_c_that_crap_launcher_does_not_name() {
        // Many users give `c` to a command that is not Claude: `clear`,
        // `code`, or a `cd` helper. A `c` on `PATH` is not an opt-in, so
        // without `CRAP_LAUNCHER` the function starts plain `claude`.
        assert_launches_through(Launchers::UNNAMED_C, "claude", &[]);
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_never_starts_clauded() {
        // `clauded` was a launcher that added `--dangerously-skip-permissions`,
        // and nothing uses it now (issue #558). A `clauded` that stays on
        // `PATH` must not start Claude. When `CRAP_LAUNCHER` is unset or
        // empty, plain `claude` starts, and a `c` on `PATH` does not change
        // that.
        let unset = Launchers {
            fakes: &["clauded"],
            crap_launcher: None,
        };
        assert_launches_through(unset, "claude", &[]);
        let empty = Launchers {
            fakes: &["c", "clauded"],
            crap_launcher: Some(""),
        };
        assert_launches_through(empty, "claude", &[]);
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_starts_plain_claude_when_no_launcher_is_configured() {
        assert_launches_through(Launchers::PLAIN_CLAUDE, "claude", &[]);
    }

    /// What the fakes recorded in one zsh run of the shell function, where `c`
    /// is an alias for a recorder that is not Claude.
    #[cfg(unix)]
    struct ZshAliasRun {
        /// The path through the function: `here` or `resume`.
        path: &'static str,
        /// The Claude argv that this path passes.
        claude_argv: &'static [&'static str],
        /// The arguments that the recorder behind the alias got. It is empty
        /// when the alias did not run.
        alias_got: Vec<String>,
        /// The arguments that the fake `claude` got. It is empty when the fake
        /// `claude` did not run.
        claude_got: Vec<String>,
    }

    /// Sources `SHELL_CODE` in `zsh -f` after
    /// `alias c='<recorder> <alias_flags>'`, with `CRAP_LAUNCHER` set to
    /// `crap_launcher` (or unset), and runs the function once on each path:
    /// `crap --here <id>`, and the default resume `crap <id>`.
    ///
    /// zsh expands an alias when it parses a line, and it parses a function
    /// body when it defines the function. The alias here comes before the
    /// function, as it does in a typical rc file.
    ///
    /// The fake `crap` prints the wire output of the path, and `--status`
    /// finds no fork. The recorder behind the alias and the fake `claude` each
    /// record their arguments in a file of their own. Each path gets its own
    /// `tempfile::TempDir`.
    #[cfg(unix)]
    fn run_zsh_with_a_c_alias(alias_flags: &str, crap_launcher: Option<&str>) -> Vec<ZshAliasRun> {
        let mut runs = Vec::new();
        for (path, claude_argv) in [("here", &FORK_ARGV[..]), ("resume", &RESUME_ARGV[..])] {
            let temp = tempfile::TempDir::new().unwrap();
            let dir = temp.path();
            let (args, wire) = if path == "here" {
                (
                    format!("--here {FAKE_ORIGINAL_SESSION}"),
                    format!(
                        "{HERE_SENTINEL}\n{FAKE_ORIGINAL_SESSION}\n{GENERATED_FORK_ID}\n{NO_LINK_SENTINEL}\n"
                    ),
                )
            } else {
                (
                    FAKE_ORIGINAL_SESSION.to_string(),
                    format!("{FAKE_ORIGINAL_SESSION}\n{}\n", dir.display()),
                )
            };
            let wire_file = dir.join("crap_wire");
            let alias_file = dir.join("alias_args");
            let claude_file = dir.join("claude_args");
            fs::write(&wire_file, wire).unwrap();

            let wire_q = shellquote::shell_quote(&wire_file.to_string_lossy());
            let recorder = |file: &Path| {
                let file_q = shellquote::shell_quote(&file.to_string_lossy());
                format!("#!/bin/sh\nprintf '%s\\n' \"$@\" > {file_q}\n")
            };
            let fake_crap =
                format!("#!/bin/sh\nif [ \"$1\" = \"--status\" ]; then exit 1; fi\ncat {wire_q}\n");
            for (name, body) in [
                ("crap", fake_crap),
                ("not-claude", recorder(&alias_file)),
                ("claude", recorder(&claude_file)),
            ] {
                let fake = dir.join(name);
                gitscratch::testing::executable::write_executable(&fake, body).unwrap();
            }

            // An alias value that ends in a space makes zsh expand the next
            // word as an alias too, so the value has no trailing space.
            let target_q = shellquote::shell_quote(&dir.join("not-claude").to_string_lossy());
            let alias_text = format!("{target_q} {alias_flags}");
            let alias_value = shellquote::shell_quote(alias_text.trim_end());
            let script = format!("alias c={alias_value}\n{SHELL_CODE}\ncrap {args}\n");
            let mut command = shell_command(TestShell::Zsh, dir, &script);
            if let Some(value) = crap_launcher {
                command.env("CRAP_LAUNCHER", value);
            }
            let output = command.output().expect("zsh should be available");
            assert!(
                output.status.success(),
                "the shell function failed in zsh ({path}): {}",
                String::from_utf8_lossy(&output.stderr)
            );

            runs.push(ZshAliasRun {
                path,
                claude_argv,
                alias_got: recorded_lines(&alias_file),
                claude_got: recorded_lines(&claude_file),
            });
        }
        runs
    }

    /// The reproduction of review R-20260925T173639Z#I1: a user whose `c` is
    /// `alias c=clear`, and who sets no `CRAP_LAUNCHER`. `command -v c` finds
    /// the alias, so a function that probes the name `c` clears the screen
    /// and never starts Claude. The function must start plain `claude`.
    #[cfg(unix)]
    #[test]
    fn shell_function_never_runs_a_c_alias_that_crap_launcher_does_not_name_in_zsh() {
        for run in run_zsh_with_a_c_alias("", None) {
            assert!(
                run.alias_got.is_empty(),
                "the `c` alias ran ({}); it got {:?}",
                run.path,
                run.alias_got
            );
            assert_eq!(
                run.claude_got, run.claude_argv,
                "plain `claude` must start ({})",
                run.path
            );
        }
    }

    /// `CRAP_LAUNCHER=c`, where `c` is a zsh alias with flags of its own, for
    /// example `alias c='my-launcher --dangerously-skip-permissions --'`. The
    /// function evaluates `CRAP_LAUNCHER` when it runs, so the alias expands
    /// then. The Claude argv comes after the flags of the alias.
    #[cfg(unix)]
    #[test]
    fn shell_function_expands_a_crap_launcher_alias_at_call_time_in_zsh() {
        for run in run_zsh_with_a_c_alias("--every-launch --", Some("c")) {
            let argv: Vec<&str> = ["--every-launch", "--"]
                .iter()
                .chain(run.claude_argv)
                .copied()
                .collect();
            assert_eq!(
                run.alias_got, argv,
                "Claude must start through the `c` alias, after the flags of the alias ({})",
                run.path
            );
            assert!(
                run.claude_got.is_empty(),
                "plain `claude` must not start ({}); it got {:?}",
                run.path,
                run.claude_got
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_prints_no_resume_line_when_claude_saved_no_fork() {
        // Claude writes the fork transcript only after the first new input. A
        // fork that the user leaves at once has no transcript, so
        // `crap <fork-id>` cannot resume it, and the line must not show.
        let here = run_here_shell_function(GENERATED_FORK_ID, Launchers::NAMED_C, false);
        let (fork_at, _orig) =
            run_fork_at_shell_function(GENERATED_FORK_ID, Launchers::NAMED_C, false);
        for (run, mode) in [(&here, "here"), (&fork_at, "fork-at")] {
            // The fork was still pinned, so only the missing transcript stops
            // the line.
            assert_eq!(
                run.pinned_fork_id(),
                Some(GENERATED_FORK_ID),
                "the fork must still be pinned ({mode}); got {:?}",
                run.claude_args
            );
            assert_eq!(
                run.stdout, "",
                "no saved fork, so no resume line and no status output ({mode})"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn shell_function_removes_the_import_that_the_link_field_names() {
        // After Claude exits, the function removes the import that the link
        // field names. For --here the link is the last field, so a path that
        // holds a newline must survive. For a cross-user fork the link comes
        // before the directory, which is the last field.
        for (mode, folder_name) in [(HERE_SENTINEL, "od\ndd"), (FORK_AT_SENTINEL, "project")] {
            let temp = tempfile::TempDir::new().unwrap();
            let folder = temp.path().join(folder_name);
            fs::create_dir_all(&folder).unwrap();
            let link = folder.join(format!("{FAKE_ORIGINAL_SESSION}.jsonl"));
            fs::write(&link, "{}\n").unwrap();
            let orig = temp.path().join("orig-cwd");
            fs::create_dir_all(&orig).unwrap();

            let (wire, args) = if mode == HERE_SENTINEL {
                (
                    format!(
                        "{HERE_SENTINEL}\n{FAKE_ORIGINAL_SESSION}\n{GENERATED_FORK_ID}\n{}\n",
                        link.display()
                    ),
                    format!("--here {FAKE_ORIGINAL_SESSION}"),
                )
            } else {
                (
                    format!(
                        "{FORK_AT_SENTINEL}\n{FAKE_ORIGINAL_SESSION}\n{GENERATED_FORK_ID}\n{}\n{}\n",
                        link.display(),
                        orig.display()
                    ),
                    format!("{FAKE_ORIGINAL_SESSION} --user someone"),
                )
            };
            let run = run_fork_shell_function(temp.path(), &args, &wire, Launchers::NAMED_C, true);

            assert!(
                link.symlink_metadata().is_err(),
                "the import at {} must be gone after Claude exits ({mode})",
                link.display()
            );
            assert_reports_the_pinned_fork_id(&run, mode);
        }
    }

    /// The fakes of [`run_fork_shell_function`] get the correct paths when the
    /// directory name holds a `$`, a backtick pair, and a single quote. The
    /// fake scripts must quote each path, or `/bin/sh` expands the name and the
    /// test fails for a reason that is not the behavior of the shell function.
    #[cfg(unix)]
    #[test]
    fn fork_shell_function_fakes_work_in_a_path_that_holds_shell_metacharacters() {
        let temp = tempfile::TempDir::new().unwrap();
        let dir = temp
            .path()
            .join("dollar $CRAP_UNSET tick `true` quote ' dir");
        fs::create_dir_all(&dir).unwrap();
        let wire = format!(
            "{HERE_SENTINEL}\n{FAKE_ORIGINAL_SESSION}\n{GENERATED_FORK_ID}\n{NO_LINK_SENTINEL}\n"
        );

        let run = run_fork_shell_function(
            &dir,
            &format!("--here {FAKE_ORIGINAL_SESSION}"),
            &wire,
            Launchers::NAMED_C,
            true,
        );

        assert_reports_the_pinned_fork_id(&run, "a path that holds shell metacharacters");
    }

    // Two distinct session ids for the per-directory listing tests.
    const ID_A: &str = "aaaaaaaa-1111-2222-3333-444444444444";
    const ID_B: &str = "bbbbbbbb-1111-2222-3333-444444444444";

    /// Builds a transcript line of `kind` carrying a top-level `timestamp`.
    fn timestamped_line(kind: &str, timestamp: &str) -> String {
        format!(
            "{}\n",
            serde_json::json!({ "type": kind, "timestamp": timestamp, "message": {} })
        )
    }

    #[test]
    fn transcript_time_span_returns_earliest_and_latest() {
        let contents = format!(
            "{}{}{}",
            timestamped_line("user", "2026-05-25T18:43:05.109Z"),
            timestamped_line("assistant", "2026-05-25T19:00:00.000Z"),
            timestamped_line("assistant", "2026-05-25T20:17:39.732Z"),
        );
        assert_eq!(
            transcript_time_span(&contents),
            (
                Some("2026-05-25T18:43:05.109Z".to_string()),
                Some("2026-05-25T20:17:39.732Z".to_string())
            )
        );
    }

    #[test]
    fn transcript_time_span_ignores_lines_without_timestamps() {
        // Bookkeeping lines carry no timestamp and must not affect the span.
        let contents = format!(
            "{}{}{}",
            "{\"type\":\"last-prompt\"}\n",
            timestamped_line("user", "2026-05-25T18:43:05.109Z"),
            "{\"type\":\"ai-title\"}\n",
        );
        assert_eq!(
            transcript_time_span(&contents),
            (
                Some("2026-05-25T18:43:05.109Z".to_string()),
                Some("2026-05-25T18:43:05.109Z".to_string())
            )
        );
    }

    #[test]
    fn transcript_time_span_is_order_independent() {
        // A line written later may bear an earlier instant; min/max still hold.
        let contents = format!(
            "{}{}",
            timestamped_line("assistant", "2026-05-25T20:00:00.000Z"),
            timestamped_line("user", "2026-05-25T08:00:00.000Z"),
        );
        assert_eq!(
            transcript_time_span(&contents),
            (
                Some("2026-05-25T08:00:00.000Z".to_string()),
                Some("2026-05-25T20:00:00.000Z".to_string())
            )
        );
    }

    #[test]
    fn transcript_time_span_none_when_no_timestamps() {
        assert_eq!(
            transcript_time_span("{\"type\":\"last-prompt\"}\n"),
            (None, None)
        );
    }

    #[test]
    fn format_timestamp_prettifies_iso8601() {
        assert_eq!(
            format_timestamp("2026-05-25T18:43:05.109Z"),
            "2026-05-25 18:43:05"
        );
    }

    #[test]
    fn format_timestamp_handles_missing_subseconds() {
        assert_eq!(
            format_timestamp("2026-05-25T18:43:05Z"),
            "2026-05-25 18:43:05"
        );
    }

    #[test]
    fn format_timestamp_passes_through_unexpected_input() {
        assert_eq!(format_timestamp("not-a-timestamp"), "not-a-timestamp");
    }

    /// Writes a single-turn transcript (classifies as `waiting-for-user`) with
    /// one `timestamp` into `folder`.
    fn write_session_in(folder: &Path, session_id: &str, timestamp: &str) {
        fs::create_dir_all(folder).unwrap();
        let line = format!(
            "{}\n",
            serde_json::json!({
                "type": "assistant",
                "timestamp": timestamp,
                "message": { "stop_reason": "end_turn", "content": [{ "type": "text" }] },
            })
        );
        fs::write(folder.join(format!("{session_id}.jsonl")), line).unwrap();
    }

    #[test]
    fn resolve_dir_statuses_lists_all_sessions_in_pwd_folder() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        let pwd = Path::new("/Volumes/x/proj");
        let folder = projects.path().join(encode_project_dir(pwd));
        write_session_in(&folder, ID_A, "2026-05-25T10:00:00.000Z");
        write_session_in(&folder, ID_B, "2026-05-25T11:00:00.000Z");

        let reports = resolve_dir_statuses(projects.path(), sessions.path(), pwd, |_| false);
        assert_eq!(reports.len(), 2);
        // Ascending by last-activity: the most recently used session is last,
        // so it lands at the bottom of the printed table.
        assert_eq!(reports[0].session_id, ID_A);
        assert_eq!(reports[1].session_id, ID_B);
        assert!(reports.iter().all(|r| r.state == "waiting-for-user"));
        assert_eq!(
            reports[1].started.as_deref(),
            Some("2026-05-25T11:00:00.000Z")
        );
        assert_eq!(reports[1].last.as_deref(), Some("2026-05-25T11:00:00.000Z"));
    }

    #[test]
    fn resolve_dir_statuses_ignores_non_session_files() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        let pwd = Path::new("/Volumes/x/proj");
        let folder = projects.path().join(encode_project_dir(pwd));
        write_session_in(&folder, ID_A, "2026-05-25T10:00:00.000Z");
        fs::write(folder.join("notes.txt"), "hi").unwrap();
        fs::write(folder.join("not-a-uuid.jsonl"), "{}\n").unwrap();

        let reports = resolve_dir_statuses(projects.path(), sessions.path(), pwd, |_| false);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].session_id, ID_A);
    }

    #[test]
    fn resolve_dir_statuses_empty_when_folder_absent() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        let reports = resolve_dir_statuses(
            projects.path(),
            sessions.path(),
            Path::new("/no/such/dir"),
            |_| false,
        );
        assert!(reports.is_empty());
    }

    #[test]
    fn resolve_dir_statuses_marks_live_session() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        // The cwd's project folder holds the live session's transcript, but the
        // live process's own status wins over transcript inference.
        let pwd = Path::new("/Volumes/code/crap");
        let folder = projects.path().join(encode_project_dir(pwd));
        write_session_in(&folder, LIVE_ID, "2026-05-25T10:00:00.000Z");
        fs::write(sessions.path().join("17041.json"), SESSION_JSON).unwrap();

        let reports =
            resolve_dir_statuses(projects.path(), sessions.path(), pwd, |pid| pid == 17041);
        assert_eq!(reports.len(), 1);
        assert_eq!(reports[0].state, "busy (live, pid 17041)");
    }

    #[test]
    fn format_dir_statuses_reports_none_found_for_empty() {
        let out = format_dir_statuses(Path::new("/Volumes/x/proj"), &[]);
        assert!(out.contains("No Claude sessions found"));
        assert!(out.contains("/Volumes/x/proj"));
    }

    #[test]
    fn format_dir_statuses_tabulates_each_session_with_times() {
        let reports = vec![SessionStatusReport {
            session_id: ID_A.to_string(),
            state: "waiting-for-user".to_string(),
            started: Some("2026-05-25T10:00:00.000Z".to_string()),
            last: Some("2026-05-25T12:30:45.000Z".to_string()),
        }];
        let out = format_dir_statuses(Path::new("/Volumes/x/proj"), &reports);
        // A heading line, then a table with column headers.
        assert!(out.contains("1 session for /Volumes/x/proj"));
        assert!(out.contains("SESSION"));
        assert!(out.contains("STATE"));
        assert!(out.contains("STARTED"));
        assert!(out.contains("LAST"));
        assert!(out.contains(ID_A));
        assert!(out.contains("waiting-for-user"));
        // Times are prettified in the cells (no raw `T`/`Z`, no `started`/`last`
        // labels — those are column headers now).
        assert!(out.contains("2026-05-25 10:00:00"));
        assert!(out.contains("2026-05-25 12:30:45"));
    }

    #[test]
    fn dir_statuses_table_never_wraps_cells_to_fit_a_narrow_terminal() {
        // The status table must render at its natural content width regardless of
        // the terminal: a session UUID or timestamp chopped across lines is
        // unreadable, and tying the layout to the ambient terminal width makes the
        // output (and every test that asserts on it) depend on a shared,
        // uncontrolled resource — a flaky-test trap. Force an absurdly narrow
        // width and demand every cell still appears whole on one line.
        let reports = vec![SessionStatusReport {
            session_id: ID_A.to_string(),
            state: "waiting-for-user".to_string(),
            started: Some("2026-05-25T10:00:00.000Z".to_string()),
            last: Some("2026-05-25T12:30:45.000Z".to_string()),
        }];
        let mut table = dir_statuses_table(&reports);
        table.set_width(20);
        let rendered = table.to_string();
        assert!(
            rendered.contains(ID_A),
            "UUID must stay intact at narrow width, got:\n{rendered}"
        );
        assert!(rendered.contains("waiting-for-user"));
        assert!(rendered.contains("2026-05-25 10:00:00"));
        assert!(rendered.contains("2026-05-25 12:30:45"));
    }

    #[test]
    fn format_dir_statuses_uses_plural_and_dash_for_missing_times() {
        let reports = vec![
            SessionStatusReport {
                session_id: ID_A.to_string(),
                state: "empty".to_string(),
                started: None,
                last: None,
            },
            SessionStatusReport {
                session_id: ID_B.to_string(),
                state: "busy".to_string(),
                started: Some("2026-05-25T10:00:00.000Z".to_string()),
                last: Some("2026-05-25T10:05:00.000Z".to_string()),
            },
        ];
        let out = format_dir_statuses(Path::new("/x"), &reports);
        assert!(out.contains("2 sessions for /x"));
        // The session with no recorded activity shows an em dash placeholder.
        assert!(out.contains("—"));
    }

    #[test]
    fn format_dir_statuses_json_emits_array_with_raw_timestamps() {
        let reports = vec![SessionStatusReport {
            session_id: ID_A.to_string(),
            state: "busy (live, pid 17041)".to_string(),
            started: Some("2026-05-25T10:00:00.000Z".to_string()),
            last: Some("2026-05-25T12:30:45.000Z".to_string()),
        }];
        let out = format_dir_statuses_json(&reports);
        let parsed: serde_json::Value = serde_json::from_str(&out).expect("valid JSON");
        let arr = parsed.as_array().expect("a JSON array");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["sessionId"], ID_A);
        assert_eq!(arr[0]["state"], "busy (live, pid 17041)");
        // Raw ISO 8601 is preserved for machine consumers, not prettified.
        assert_eq!(arr[0]["started"], "2026-05-25T10:00:00.000Z");
        assert_eq!(arr[0]["last"], "2026-05-25T12:30:45.000Z");
    }

    #[test]
    fn format_dir_statuses_json_empty_is_empty_array() {
        let parsed: serde_json::Value =
            serde_json::from_str(&format_dir_statuses_json(&[])).expect("valid JSON");
        assert_eq!(parsed.as_array().expect("a JSON array").len(), 0);
    }

    #[test]
    fn format_status_json_emits_single_object() {
        let report = SessionStatusReport {
            session_id: ID_A.to_string(),
            state: "waiting-for-user".to_string(),
            started: Some("2026-05-25T10:00:00.000Z".to_string()),
            last: None,
        };
        let parsed: serde_json::Value =
            serde_json::from_str(&format_status_json(&report)).expect("valid JSON");
        assert_eq!(parsed["sessionId"], ID_A);
        assert_eq!(parsed["state"], "waiting-for-user");
        assert_eq!(parsed["started"], "2026-05-25T10:00:00.000Z");
        assert!(parsed["last"].is_null());
    }

    #[test]
    fn resolve_status_report_carries_state_and_time_span() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        let proj = projects.path().join("proj");
        fs::create_dir_all(&proj).unwrap();
        let line = format!(
            "{}\n",
            serde_json::json!({
                "type": "assistant",
                "timestamp": "2026-05-25T10:00:00.000Z",
                "message": { "stop_reason": "end_turn", "content": [{ "type": "text" }] },
            })
        );
        fs::write(proj.join(format!("{SAMPLE_ID}.jsonl")), line).unwrap();

        let report = resolve_status_report(
            &self_root(projects.path()),
            sessions.path(),
            SAMPLE_ID,
            |_| false,
        )
        .unwrap();
        assert_eq!(report.session_id, SAMPLE_ID);
        assert_eq!(report.state, "waiting-for-user");
        assert_eq!(report.started.as_deref(), Some("2026-05-25T10:00:00.000Z"));
        assert_eq!(report.last.as_deref(), Some("2026-05-25T10:00:00.000Z"));
    }

    #[test]
    fn resolve_status_report_uses_live_state_for_the_state_field() {
        let projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        fs::write(sessions.path().join("17041.json"), SESSION_JSON).unwrap();

        let report = resolve_status_report(
            &self_root(projects.path()),
            sessions.path(),
            LIVE_ID,
            |pid| pid == 17041,
        )
        .unwrap();
        assert_eq!(report.state, "busy (live, pid 17041)");
    }

    #[test]
    fn resolve_status_report_rejects_invalid_id() {
        let dir = tempdir().unwrap();
        assert!(matches!(
            resolve_status_report(&self_root(dir.path()), dir.path(), "../escape", |_| true),
            Err(StatusError::InvalidSessionId)
        ));
    }

    #[test]
    fn resolve_status_report_errors_when_session_missing() {
        let dir = tempdir().unwrap();
        assert!(matches!(
            resolve_status_report(&self_root(dir.path()), dir.path(), SAMPLE_ID, |_| false),
            Err(StatusError::SessionNotFound { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_status_report_carries_skipped_owner_only_dirs_on_a_miss() {
        // A cross-user status miss that stepped over an owner-only project dir
        // must carry that skip, so run_status can print the same copy-it-first
        // guidance the resume forms do. A bare "not found" would assert a
        // certainty an opaque directory denies the scan.
        let self_projects = tempdir().unwrap();
        let sibling_projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        let locked = sibling_projects.path().join("-locked");
        fs::create_dir_all(&locked).unwrap();
        if !lock_dir(&locked) {
            unlock_dir(&locked);
            return;
        }

        let roots = vec![
            UserProjects {
                owner: Owner::Me("me".to_string()),
                projects_dir: self_projects.path().to_path_buf(),
            },
            UserProjects {
                owner: Owner::Account("other".to_string()),
                projects_dir: sibling_projects.path().to_path_buf(),
            },
        ];
        // Capture first, unlock second, assert last: a panic before the unlock
        // would strand a 0o000 directory that defeats the tempdir's cleanup.
        let result = resolve_status_report(&roots, sessions.path(), SAMPLE_ID, |_| false);
        unlock_dir(&locked);

        match result {
            Err(StatusError::SessionNotFound { skipped }) => assert_eq!(
                skipped,
                vec![SkippedDir {
                    owner: Owner::Account("other".to_string()),
                    dir: locked,
                }],
                "the miss must record the owner-only dir against the user who owns it"
            ),
            other => panic!("expected SessionNotFound with a skip, got {other:?}"),
        }
    }

    #[test]
    fn resolve_status_report_finds_a_session_in_a_sibling_root() {
        // The id lives only under a *sibling* root; the current user's own tree
        // (root zero) is empty. `--status <id>` must fall through to the sibling
        // and report its state — reading it in place, never copying or forking.
        let self_projects = tempdir().unwrap();
        let sibling_projects = tempdir().unwrap();
        let sessions = tempdir().unwrap();
        write_waiting_transcript(sibling_projects.path(), SAMPLE_ID);

        let roots = vec![
            UserProjects {
                owner: Owner::Me("me".to_string()),
                projects_dir: self_projects.path().to_path_buf(),
            },
            UserProjects {
                owner: Owner::Account("other".to_string()),
                projects_dir: sibling_projects.path().to_path_buf(),
            },
        ];

        let report = resolve_status_report(&roots, sessions.path(), SAMPLE_ID, |_| false).unwrap();
        assert_eq!(report.session_id, SAMPLE_ID);
        assert_eq!(report.state, "waiting-for-user");
    }

    #[test]
    fn cli_json_requires_status() {
        use clap::Parser;
        // --json without --status is rejected.
        assert!(Cli::try_parse_from(["crap", "--json", SAMPLE_ID]).is_err());
    }

    #[test]
    fn cli_status_json_parses() {
        use clap::Parser;
        let cli = Cli::try_parse_from(["crap", "--status", "--json"]).expect("should parse");
        assert!(cli.status && cli.json);
    }

    #[test]
    fn cli_allows_status_without_session_id() {
        use clap::Parser;
        let cli =
            Cli::try_parse_from(["crap", "--status"]).expect("--status with no id should parse");
        assert!(cli.status);
        assert!(cli.session_id.is_none());
    }

    #[test]
    fn cli_still_requires_session_id_without_flags() {
        use clap::Parser;
        assert!(Cli::try_parse_from(["crap"]).is_err());
    }

    #[test]
    fn cli_user_parses_and_carries_value() {
        use clap::Parser;
        let cli =
            Cli::try_parse_from(["crap", SAMPLE_ID, "--user", "scyloswork"]).expect("should parse");
        assert_eq!(cli.session_id.as_deref(), Some(SAMPLE_ID));
        assert_eq!(cli.user.as_deref(), Some("scyloswork"));
    }

    #[test]
    fn cli_status_user_composes() {
        use clap::Parser;
        // `--user` scopes a `--status <id>` query to one account, so the two must
        // parse together alongside the id.
        let cli = Cli::try_parse_from(["crap", "--status", SAMPLE_ID, "--user", "scyloswork"])
            .expect("--status with --user and an id should parse");
        assert!(cli.status);
        assert_eq!(cli.session_id.as_deref(), Some(SAMPLE_ID));
        assert_eq!(cli.user.as_deref(), Some("scyloswork"));
    }

    #[test]
    fn cli_user_rejected_with_shell_setup() {
        use clap::Parser;
        // Cross-user discovery makes no sense while installing the shell
        // function, so the two flags must be mutually exclusive.
        assert!(Cli::try_parse_from(["crap", "--shell-setup", "--user", "x"]).is_err());
    }

    #[test]
    fn cli_forks_parses_alone_and_conflicts_with_here_and_status() {
        use clap::Parser;
        let cli = Cli::try_parse_from(["crap", "--forks", SAMPLE_ID]).unwrap();
        assert!(cli.forks);
        assert!(Cli::try_parse_from(["crap", "--forks", "--here", SAMPLE_ID]).is_err());
        assert!(Cli::try_parse_from(["crap", "--forks", "--status", SAMPLE_ID]).is_err());
    }

    #[test]
    fn cli_scan_needs_forks() {
        use clap::Parser;
        assert!(Cli::try_parse_from(["crap", "--scan", SAMPLE_ID]).is_err());
        let cli = Cli::try_parse_from(["crap", "--forks", SAMPLE_ID, "--scan"]).unwrap();
        assert!(cli.forks && cli.scan);
    }

    #[test]
    fn cli_bare_user_is_a_parse_error() {
        use clap::Parser;
        // `--user` requires a NAME; a bare flag is rejected.
        assert!(Cli::try_parse_from(["crap", SAMPLE_ID, "--user"]).is_err());
    }

    /// Extracts every program literal handed to a process spawn in `source` —
    /// the string inside each call of a constructor of `childenv`, and inside
    /// each raw `Command::new(…)` call, however the type is qualified at the
    /// call site. The ban in `clippy.toml` sends each spawn through a
    /// constructor, and it leaves the raw call to a site that says so.
    ///
    /// Each needle is assembled at runtime rather than written as one literal so
    /// that this function's own text cannot satisfy the scan. Spelled out, the
    /// guard would find itself in every file it reads, and a matcher that
    /// reports its own source is indistinguishable from one that reports
    /// nothing.
    ///
    /// Splitting on the needle and reading characters up to the closing quote
    /// keeps this free of byte offsets entirely — the workspace denies
    /// `clippy::string_slice`, and slicing a source file (which may hold
    /// multi-byte characters anywhere) is exactly the panic that lint exists to
    /// prevent.
    fn spawned_programs(source: &str) -> Vec<String> {
        let needles = [
            ["childenv::", "command(\""].concat(),
            ["childenv::", "fixture_command(\""].concat(),
            ["Command", "::new(\""].concat(),
        ];
        needles
            .iter()
            .flat_map(|needle| {
                source
                    .split(needle.as_str())
                    // The first chunk is whatever preceded the first spawn, so
                    // it never begins with a program name.
                    .skip(1)
                    .map(|rest| rest.chars().take_while(|c| *c != '"').collect::<String>())
                    .collect::<Vec<String>>()
            })
            .collect()
    }

    /// The privilege-escalation binaries `crap` must never run.
    ///
    /// Assembled at runtime for the same reason as the spawn needle: the
    /// guard's vocabulary stays out of the text the guard reads, so no check
    /// here can ever be satisfied — or defeated — by this test's own source.
    fn escalation_binaries() -> Vec<String> {
        vec![
            ["su", "do"].concat(),
            ["s", "u"].concat(),
            ["do", "as"].concat(),
            ["pk", "exec"].concat(),
            ["run", "0"].concat(),
        ]
    }

    /// Every escalation binary named as a bare word in `shell`.
    ///
    /// Words, not substrings: `--resume` and `sure` both contain `su`, and a
    /// naive `contains` would report the shell function's own `claude --resume`
    /// as an escalation. Splitting on everything that cannot be part of a
    /// command name also catches path-qualified forms, since `/usr/bin/sudo`
    /// tokenises to `usr`, `bin`, `sudo`.
    fn shell_escalations(shell: &str, escalators: &[String]) -> Vec<String> {
        shell
            .split(|c: char| !c.is_alphanumeric() && c != '_')
            .filter(|word| escalators.iter().any(|e| e == word))
            .map(String::from)
            .collect()
    }

    /// `crap`'s whole answer to a session it cannot read — another account's
    /// `0o700` project directory — is *detect and guide, never escalate*. It
    /// names the owning account and prints the `sudo -u <account> …` commands
    /// that would recover the transcript, for the user to read, weigh, and run
    /// themselves. It never runs one. That line is what keeps the person at the
    /// keyboard the one who authorizes the privilege, and keeps the audit trail
    /// pointing at them rather than at a tool that escalated quietly on their
    /// behalf.
    ///
    /// Nothing in the type system holds that line, and the source now carries
    /// the word `sudo` in guidance text, so a future edit could slide from
    /// *printing* a command to *running* one without anyone noticing. This test
    /// is the enforcement point. Every program the binary spawns must appear in
    /// `ALLOWED` below — `ps`, the liveness probe in `pid_is_alive`, and `bash`
    /// and `zsh`, which the shell-integration tests use to source the real
    /// function — so adding a spawn is a deliberate act that has to edit this
    /// list, in a diff a reviewer will see. None of them may be an escalation
    /// binary. The shell function `--shell-setup` writes into the user's rc
    /// file is held to the same rule: an escalation there would be `crap`
    /// escalating just as surely as spawning one, only with the user's own
    /// shell doing it.
    ///
    /// Both matchers are mutation-tested against synthetic violations before
    /// they are pointed at the real thing, because a guard that has never been
    /// shown to fire is indistinguishable from one that is broken.
    #[test]
    fn crap_never_escalates_privilege_itself() {
        let escalators = escalation_binaries();
        let escalator = escalators[0].clone();

        // Mutation test 1: a source snippet that really does spawn an
        // escalation binary must be extracted and classified as one.
        let needle = ["Command", "::new(\""].concat();
        let violating_source = format!("fn oops() {{ let _ = {needle}{escalator}\").status(); }}");
        let caught = spawned_programs(&violating_source);
        assert_eq!(
            caught,
            vec![escalator.clone()],
            "the spawn matcher must extract the program from a known violation"
        );
        assert!(
            escalators.contains(&caught[0]),
            "a known violation must classify as an escalation binary"
        );

        // The same for each constructor of the entrance, which is the spelling
        // that a real spawn takes.
        for constructor in ["command", "fixture_command"] {
            let spawn = ["childenv::", constructor, "(\""].concat();
            let through_the_entrance = format!("let _ = {spawn}{escalator}\");");
            assert_eq!(
                spawned_programs(&through_the_entrance),
                vec![escalator.clone()],
                "the spawn matcher must see a spawn through `{constructor}`"
            );
        }

        // Mutation test 2: the same for shell text, which is scanned by words.
        let violating_shell = format!("function crap() {{ {escalator} -u someone claude; }}");
        assert_eq!(
            shell_escalations(&violating_shell, &escalators),
            vec![escalator],
            "the shell matcher must flag a known violation"
        );

        // The real source: every `.rs` file under `src/`, read at test run
        // time, so a new module cannot hide a spawn from the guard.
        fn rust_files(dir: &Path, found: &mut Vec<PathBuf>) {
            for entry in fs::read_dir(dir).expect("the guard must list the source directory") {
                let path = entry
                    .expect("a source directory entry must be readable")
                    .path();
                if path.is_dir() {
                    rust_files(&path, found);
                } else if path.extension().is_some_and(|ext| ext == "rs") {
                    found.push(path);
                }
            }
        }
        let source_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        rust_files(&source_dir, &mut files);
        files.sort();
        assert!(
            !files.is_empty(),
            "the guard read no source files from {}",
            source_dir.display()
        );
        let names: Vec<String> = files
            .iter()
            .filter_map(|file| file.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .collect();
        for expected in ["main.rs", "fork_log.rs"] {
            assert!(
                names.iter().any(|name| name == expected),
                "the guard did not read `{expected}`; it read {names:?}"
            );
        }

        const ALLOWED: [&str; 3] = ["ps", "bash", "zsh"];
        let mut total_spawns = 0;
        for file in &files {
            let source = fs::read_to_string(file).expect("a source file must be readable");
            let programs = spawned_programs(&source);
            total_spawns += programs.len();
            for program in &programs {
                assert!(
                    ALLOWED.contains(&program.as_str()),
                    "`{}` spawns `{program}`, which is not in the allowlist {ALLOWED:?}; \
                     every new spawn must be added here deliberately",
                    file.display()
                );
                assert!(
                    !escalators.contains(program),
                    "`{}` spawns `{program}`, a privilege-escalation binary; \
                     `crap` detects and guides, it never escalates itself",
                    file.display()
                );
            }
        }
        assert!(
            total_spawns > 0,
            "the scan found no spawns at all — `crap` does spawn `ps`, so the matcher is broken"
        );

        // The shell function installed by `--shell-setup` runs in the user's
        // own shell, so it is held to the same rule.
        assert!(
            shell_escalations(SHELL_CODE, &escalators).is_empty(),
            "the shell function installed by --shell-setup names an escalation binary: {:?}",
            shell_escalations(SHELL_CODE, &escalators)
        );
    }
}
