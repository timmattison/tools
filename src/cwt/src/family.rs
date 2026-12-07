//! A family of repositories.
//!
//! Some repositories are containers: they track a map of a workspace, and the
//! real repositories sit one level below them, kept out of the parent's history
//! by `.gitignore`. `cwt` treats the parent and its children as one family, so
//! a single listing shows every worktree the user can reach and a single name
//! can select any of them.
//!
//! The family is anchored at a directory: the parent repository if there is
//! one, otherwise the repository the user stands in. Every repository directly
//! below the anchor that has a worktree joins the family. The search stops
//! there — a child of a child is that child's business.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use colored::Colorize;
use ghrest::PullNumber;
use repowalker::{child_repositories, holds_git_entry};

use crate::ascent::{climb, main_branch_rank};
use crate::files::{self, FileCounts};
use crate::pulls::{self, Lookup};
use crate::worktree::{canonical, list_worktrees, paths_equal, RepoWorktrees, Worktree};

/// The indent that puts a worktree under its repository heading.
const GROUP_INDENT: &str = "  ";

/// Where `--main` sends the user.
#[derive(Debug)]
pub enum MainTarget {
    /// The main worktree to change to.
    Worktree(PathBuf),
    /// The repository the user stands in has no worktree on a main branch, so
    /// it has no main worktree to offer.
    NoMainBranch,
    /// The user's directory is the main worktree itself, and no repository
    /// above the one named here has a main worktree either. The path is where
    /// that repository sits on disk, which is what the climb started from.
    AtTheTop(PathBuf),
}

/// Result of searching for a worktree by name.
#[derive(Debug)]
pub enum WorktreeMatch {
    /// Found exactly one matching worktree.
    Single(usize),
    /// Found multiple matching worktrees (indices into the entry list).
    Multiple(Vec<usize>),
    /// No matching worktree found.
    None,
}

/// How near a repository is to the user, which is the order a name is answered in.
mod rank {
    /// The repository the user is standing in.
    pub const HOME: u8 = 0;
    /// The parent repository the family is anchored at.
    pub const ANCHOR: u8 = 1;
    /// Every other repository in the family.
    pub const OTHER: u8 = 2;
}

/// One repository of the family.
#[derive(Debug, Clone)]
struct Group {
    /// The name that selects this repository and heads its worktrees in the
    /// listing: the directory name of its main worktree, or — when another
    /// repository of the family has that same directory name — the path that
    /// leads to it. See [`qualify_shared_names`].
    name: String,
    /// The directory of the repository's main worktree, which is what tells two
    /// repositories of the same directory name apart.
    dir: PathBuf,
    /// How near this repository is to the user. See [`rank`].
    rank: u8,
    /// Index into the family's entries of this repository's main worktree, or
    /// `None` when the repository lists worktrees but not that one — a bare
    /// repository with linked worktrees is reported without a HEAD, so it never
    /// appears among the entries it owns.
    main: Option<usize>,
}

/// One worktree, and the repository it belongs to.
#[derive(Debug, Clone)]
struct Entry {
    /// Index into the family's groups.
    group: usize,
    /// The worktree itself.
    worktree: Worktree,
}

/// Every worktree of every repository in the family, in display order.
pub struct Family {
    /// The parent repository's worktrees first, then each child repository's.
    entries: Vec<Entry>,
    /// The repositories that contributed, in the same order.
    groups: Vec<Group>,
    /// True when more than one repository contributed, which turns on the
    /// grouped display and the `repo:target` names in messages.
    grouped: bool,
    /// The entry the user is standing in.
    current: Option<usize>,
    /// Repositories left out of the family, for the caller to report.
    warnings: Vec<String>,
}

/// The open pull requests of every repository of a family, in the order of the
/// family's groups.
///
/// `Family::open_pull_requests` builds it. `Family::render` reads it. The
/// default value holds no lookup, so it shows no number and it warns of
/// nothing.
#[derive(Debug, Default)]
pub struct PullRequests {
    by_group: Vec<Lookup>,
}

impl PullRequests {
    /// The warnings of the lookups, one line each, in group order, without a
    /// `Warning: ` prefix.
    pub fn warnings(&self) -> impl Iterator<Item = &str> {
        self.by_group.iter().filter_map(Lookup::warning)
    }

    /// The numbers for `branch` in group `group`.
    ///
    /// The slice is empty when the group has no lookup, which is the case for
    /// the default value, and when the branch has no pull request.
    fn numbers(&self, group: usize, branch: &str) -> &[PullNumber] {
        self.by_group
            .get(group)
            .map_or(&[], |lookup| lookup.pulls().numbers(branch))
    }
}

/// The state of the files of every worktree of a family, in the order of the
/// entries of the family.
///
/// `Family::file_states` builds it. `Family::render` reads it. The default
/// value holds no state, so it shows no mark and it warns of nothing. A
/// worktree whose state could not be read holds the cause of the failure.
#[derive(Debug, Default)]
pub struct FileStates {
    by_entry: Vec<Result<FileCounts, String>>,
}

impl FileStates {
    /// The warnings of the reads that failed, one line each, in the order of
    /// the entries, without a `Warning: ` prefix.
    pub fn warnings(&self) -> impl Iterator<Item = &str> {
        self.by_entry
            .iter()
            .filter_map(|state| state.as_ref().err().map(String::as_str))
    }

    /// The painted text for the end of the row of entry `index`.
    ///
    /// It is the marks of the files when the worktree has changes. It is
    /// [`STATUS_UNKNOWN`] in yellow when the state could not be read. It is
    /// `None` when the worktree is clean, and when there is no state for it.
    fn shown_of(&self, index: usize) -> Option<String> {
        match self.by_entry.get(index)? {
            Ok(counts) => counts.marks(),
            Err(_) => Some(STATUS_UNKNOWN.yellow().to_string()),
        }
    }
}

impl Family {
    /// Discovers every worktree reachable from the repository at `repo_root`.
    ///
    /// With `scan_children` off, the family is just that repository — the
    /// behavior of `cwt` before families existed.
    ///
    /// A repository the scan reaches but cannot use — one that will not be
    /// read, or one that lists no worktree of its own — is left out of the
    /// family and named in [`warnings`](Self::warnings) instead.
    pub fn discover(repo_root: &Path, scan_children: bool) -> Result<Self, String> {
        let own = list_worktrees(repo_root)?;
        let anchor_dir = anchor_of(&own.main);

        let mut roll = Roll::default();

        if scan_children {
            // The anchor repository leads, then its children by directory name.
            // Standing in a child means the anchor is a different repository, so
            // it has to be read separately. Standing in the anchor itself, the
            // list already in hand is the same one.
            let anchor = if paths_equal(&anchor_dir, &own.main) {
                Ok(own.clone())
            } else {
                list_worktrees(&anchor_dir)
            };
            match anchor {
                Ok(repo) => roll.claim(&repo),
                Err(e) => roll.skip(&anchor_dir, &e),
            }

            // The children are read together but claimed one at a time, in the
            // order `child_repositories` sorted them: claiming is what decides
            // a repository's place in the listing and which of two repositories
            // owns a worktree they both name, so it stays on this thread.
            for (child, listing) in read_children(&anchor_dir) {
                match listing {
                    Ok(repo) => roll.claim(&repo),
                    Err(e) => roll.skip(&child, &e),
                }
            }
        }

        // Without children, and as a backstop if the anchor could not be read,
        // the user's own repository is the family.
        if roll.entries.is_empty() {
            roll.claim(&own);
        }

        let Roll {
            entries,
            mut groups,
            warnings,
            ..
        } = roll;

        // Before anything is printed or looked up, every repository needs a name
        // that reaches it and nothing else. The anchor's own name is measured
        // from the directory above it, so a child that shares it becomes
        // `anchor/child`.
        qualify_shared_names(&mut groups, anchor_dir.parent().unwrap_or(&anchor_dir));

        let current = find_current(&entries, repo_root);

        // Nearest first: the repository the user stands in, then the anchor —
        // which is the first repository claimed — then everything else.
        if let Some(anchor) = groups.first_mut() {
            anchor.rank = rank::ANCHOR;
        }
        if let Some(index) = current {
            groups[entries[index].group].rank = rank::HOME;
        }

        let grouped = groups.len() > 1;

        Ok(Self {
            entries,
            groups,
            grouped,
            current,
            warnings,
        })
    }

    /// True when the family has no worktrees at all.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Repositories the scan reached but left out of the family, and why.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The path of the worktree at `index`.
    pub fn path(&self, index: usize) -> &Path {
        &self.entries[index].worktree.path
    }

    /// The worktree after the current one, wrapping around the whole family.
    pub fn next(&self) -> Option<usize> {
        let current = self.current?;
        Some((current + 1) % self.entries.len())
    }

    /// The worktree before the current one, wrapping around the whole family.
    pub fn previous(&self) -> Option<usize> {
        let current = self.current?;
        Some(if current == 0 {
            self.entries.len() - 1
        } else {
            current - 1
        })
    }

    /// Where `--main` sends the user, standing in `cwd`.
    ///
    /// The first answer is the main worktree of the repository the user stands
    /// in, which [`own_main_worktree`] finds. That answer holds from anywhere
    /// inside the repository, a subdirectory of the main worktree included: a
    /// user below a worktree root asked to be taken to the top of it.
    ///
    /// Only a user whose directory *is* the main worktree has asked to go up,
    /// so the answer becomes the main worktree of the repository that holds
    /// theirs — see [`climb`], which repeats for as deep as the repositories
    /// are nested.
    ///
    /// That is why `cwd` is asked for rather than the worktree the user is in:
    /// the whole subtree of the main worktree is "in" it, and the climb belongs
    /// to one directory of that subtree. A `cwd` that is no worktree — the
    /// empty path the caller passes when the current directory cannot be read —
    /// therefore never climbs, and `--main` keeps the meaning it has always had.
    ///
    /// The climb starts at the main worktree of the user's repository, never at
    /// the worktree they stand in. A repository sits on disk where its main
    /// worktree is, so that is the only place the repository above it can be
    /// measured from.
    ///
    /// [`own_main_worktree`]: Family::own_main_worktree
    pub fn main_worktree(&self, cwd: &Path) -> MainTarget {
        let Some(index) = self.own_main_worktree() else {
            return MainTarget::NoMainBranch;
        };

        let main = self.entries[index].worktree.path.clone();
        if Some(index) != self.current || !paths_equal(&canonical(cwd), &canonical(&main)) {
            return MainTarget::Worktree(main);
        }

        let home = self.groups[self.entries[index].group].dir.clone();
        climb(&home).map_or(MainTarget::AtTheTop(home), MainTarget::Worktree)
    }

    /// The main worktree of the repository the user stands in: the one on
    /// branch `main`, or the one on branch `master` when no worktree of that
    /// repository is on `main`.
    ///
    /// A family holds one main worktree for each repository in it, so the
    /// shortcut has to choose between them. It chooses the repository that owns
    /// the current worktree, which keeps the user inside the repository they
    /// work in instead of sending them to the anchor of the family.
    ///
    /// [`main_branch_rank`] ranks the branches, so the name must match exactly.
    /// The substring match that [`find`] does is wrong here: in a repository
    /// that has no `main` branch, a branch such as `wt-main-master` would
    /// capture the shortcut and send the user somewhere that is not the main
    /// worktree. A detached worktree has no branch, so it is never the main
    /// worktree.
    ///
    /// Two worktrees of one repository cannot share a branch, so the lowest
    /// rank belongs to one entry and the tie-break on the index never decides
    /// anything a user can see.
    ///
    /// [`find`]: Family::find
    fn own_main_worktree(&self) -> Option<usize> {
        let group = self.entries.get(self.current?)?.group;

        self.entries
            .iter()
            .enumerate()
            .filter(|(_, entry)| entry.group == group)
            .filter_map(|(index, entry)| {
                main_branch_rank(entry.worktree.branch.as_deref()).map(|rank| (rank, index))
            })
            .min()
            .map(|(_, index)| index)
    }

    /// How to name the worktree at `index` in a message, so that the name can
    /// be handed straight back to `cwt`.
    ///
    /// In a family the name is prefixed with the repository's own name, which
    /// answers for that repository alone — see [`qualify_shared_names`] — so
    /// every name a message prints selects the worktree it was printed for.
    pub fn label(&self, index: usize) -> String {
        let entry = &self.entries[index];
        let dir = entry.worktree.dir_name().unwrap_or("<unknown>");
        let branch = entry.worktree.display_branch();
        if self.grouped {
            format!("{}:{dir} [{branch}]", self.groups[entry.group].name)
        } else {
            format!("{dir} [{branch}]")
        }
    }

    /// Every worktree, named the way `label` names them.
    pub fn labels(&self) -> Vec<String> {
        (0..self.entries.len()).map(|i| self.label(i)).collect()
    }

    /// Finds a worktree by name (directory name, branch name, or branch substring).
    ///
    /// The family is searched a repository at a time, nearest first: the
    /// repository the user stands in, then the parent, then the rest. Within a
    /// repository the priority is:
    /// 1. Exact directory name match
    /// 2. Exact branch name match (supports branch names with `/` like `feature/login`)
    ///
    /// An exact match anywhere in the family beats a substring anywhere, so the
    /// substrings are only tried after every repository has been asked for an
    /// exact name. Substrings are then tried nearest first in the same way.
    ///
    /// Rejects names containing `..` or `\` to prevent path traversal. Forward
    /// slashes are allowed since they are common in branch names (for example
    /// `feature/login`) and directory names cannot contain `/` on Unix
    /// filesystems.
    pub fn find(&self, name: &str) -> WorktreeMatch {
        // Reject empty search terms (which would match every branch by
        // substring) and path traversal attempts.
        // Note: `/` is intentionally allowed because:
        // - Branch names commonly contain `/` (for example `feature/login`)
        // - Directory names cannot contain `/` on Unix, so no security risk
        // - Worktree paths come from `git worktree list`, not from user input
        if name.is_empty() || name.contains('\\') || name.contains("..") {
            return WorktreeMatch::None;
        }

        // A repository prefix narrows the search to one repository of the
        // family. Git forbids `:` in a branch name, so the separator can never
        // be part of the name the user means.
        if let Some((repo, rest)) = name.split_once(':') {
            return self.find_in_repo(repo, rest);
        }

        let pool: Vec<usize> = (0..self.entries.len()).collect();
        self.search(&pool, name)
    }

    /// Finds `name` inside the repository the prefix names.
    ///
    /// The prefix names a repository the way the listing heads it — see
    /// [`groups_named`](Self::groups_named) — and a prefix that names more than
    /// one repository searches all of them.
    ///
    /// An empty `name` selects that repository's main worktree, so `child-b:`
    /// reaches child-b even when another repository holds the better match for
    /// every name child-b has. A repository whose main worktree is not among the
    /// entries has nothing to offer a bare prefix and is passed over.
    fn find_in_repo(&self, repo: &str, name: &str) -> WorktreeMatch {
        if repo.is_empty() {
            return WorktreeMatch::None;
        }

        let groups = self.groups_named(repo);
        if groups.is_empty() {
            return WorktreeMatch::None;
        }

        if name.is_empty() {
            return decide(
                groups
                    .iter()
                    .filter_map(|&group| self.groups[group].main)
                    .collect(),
            );
        }

        let pool: Vec<usize> = (0..self.entries.len())
            .filter(|&index| groups.contains(&self.entries[index].group))
            .collect();
        self.search(&pool, name)
    }

    /// The repositories a prefix names: every one whose name it matches exactly,
    /// or, failing that, every one whose name contains it.
    ///
    /// [`qualify_shared_names`] makes the names unique, so an exact match is one
    /// repository. Every exact match is collected all the same: two
    /// repositories that answered to one name would have to be reported to the
    /// user, never quietly reduced to whichever was found first.
    fn groups_named(&self, prefix: &str) -> Vec<usize> {
        let exact: Vec<usize> = self
            .groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.name == prefix)
            .map(|(index, _)| index)
            .collect();
        if !exact.is_empty() {
            return exact;
        }

        let wanted = prefix.to_lowercase();
        self.groups
            .iter()
            .enumerate()
            .filter(|(_, group)| group.name.to_lowercase().contains(&wanted))
            .map(|(index, _)| index)
            .collect()
    }

    /// Searches `pool` for `name`, nearest repository first.
    fn search(&self, pool: &[usize], name: &str) -> WorktreeMatch {
        for tier in rank::HOME..=rank::OTHER {
            let near = self.tier(pool, tier);

            // Every match is collected, not just the first: two repositories of
            // the same rank can each hold a worktree of this name, and picking
            // one of them silently is how a user lands somewhere they did not ask for.
            let by_directory: Vec<usize> = near
                .iter()
                .copied()
                .filter(|&i| self.entries[i].worktree.dir_name() == Some(name))
                .collect();
            if !by_directory.is_empty() {
                return decide(by_directory);
            }

            let by_branch: Vec<usize> = near
                .iter()
                .copied()
                .filter(|&i| self.entries[i].worktree.branch.as_deref() == Some(name))
                .collect();
            if !by_branch.is_empty() {
                return decide(by_branch);
            }
        }

        // No exact name anywhere in the family. Every substring match in the
        // nearest repository that has one is collected, because they all have to
        // be shown when there is more than one.
        let wanted = name.to_lowercase();
        for tier in rank::HOME..=rank::OTHER {
            let matches: Vec<usize> = self
                .tier(pool, tier)
                .into_iter()
                .filter(|&i| {
                    self.entries[i]
                        .worktree
                        .branch
                        .as_ref()
                        .is_some_and(|branch| branch.to_lowercase().contains(&wanted))
                })
                .collect();

            if !matches.is_empty() {
                return decide(matches);
            }
        }

        WorktreeMatch::None
    }

    /// The entries of `pool` that belong to a repository of the given rank.
    fn tier(&self, pool: &[usize], rank: u8) -> Vec<usize> {
        pool.iter()
            .copied()
            .filter(|&index| self.groups[self.entries[index].group].rank == rank)
            .collect()
    }

    /// Asks GitHub for the open pull requests of every repository of the family.
    ///
    /// This is the second wave of the listing. `discover` stays offline, so
    /// every other command of `cwt` never calls `gh`. Only the listing calls
    /// this method. Every repository is asked once, in the main worktree of the
    /// repository, where `git remote get-url origin` works for a bare
    /// repository and for a yadm git directory too. The repositories run at the
    /// same time, `SCAN_WIDTH` at once, and each one has `limit` to answer.
    ///
    /// A lookup that panics gives a warning for its repository and no other
    /// repository loses its numbers.
    pub fn open_pull_requests(&self, limit: Duration) -> PullRequests {
        self.open_pull_requests_with(|dir| pulls::lookup(dir, limit))
    }

    /// The same as `open_pull_requests`, with the lookup as a parameter.
    ///
    /// A test passes a lookup that panics, to reach the warning of a lookup
    /// that died. `lookup` gets the main worktree of one repository.
    fn open_pull_requests_with(&self, lookup: impl Fn(&Path) -> Lookup + Sync) -> PullRequests {
        let by_group = in_waves(
            &self.groups,
            |group| lookup(&group.dir),
            |group| {
                Lookup::failed(format!(
                    "{LOOKUP_DIED} {} {LOOKUP_DIED_END}",
                    group.dir.display()
                ))
            },
        );
        PullRequests { by_group }
    }

    /// Reads the state of the files of every worktree of the family.
    ///
    /// This is the same kind of wave as [`open_pull_requests`](Self::open_pull_requests).
    /// Only the listing calls it, so moving to a worktree never runs `git
    /// status`. The worktrees run at the same time, `SCAN_WIDTH` at once, and
    /// each one has `limit` to answer.
    pub fn file_states(&self, limit: Duration) -> FileStates {
        self.file_states_with(|dir| files::read(dir, limit))
    }

    /// The same as `file_states`, with the read as a parameter.
    ///
    /// A test passes a read that panics, to reach the answer of a read that
    /// died. `read` gets the directory of one worktree.
    fn file_states_with(
        &self,
        read: impl Fn(&Path) -> Result<FileCounts, String> + Sync,
    ) -> FileStates {
        let by_entry = in_waves(
            &self.entries,
            |entry| read(&entry.worktree.path),
            |entry| Err(files::unreadable(&entry.worktree.path, READ_DIED)),
        );
        FileStates { by_entry }
    }

    /// The numbers of the open pull requests of the branch of `entry`, joined
    /// by single spaces, or `None` when there is nothing to show.
    ///
    /// A worktree with no branch has no number, and a branch with no open pull
    /// request has none either. Such a row does not change.
    fn pull_numbers_of(entry: &Entry, pulls: &PullRequests) -> Option<String> {
        let branch = entry.worktree.branch.as_deref()?;
        let numbers = pulls.numbers(entry.group, branch);
        if numbers.is_empty() {
            return None;
        }
        let joined: Vec<String> = numbers.iter().map(ToString::to_string).collect();
        Some(joined.join(" "))
    }

    /// Renders the listing, with the current worktree highlighted.
    ///
    /// One repository prints as a plain list. More than one prints grouped, with
    /// each repository's name above its worktrees.
    ///
    /// A worktree whose branch has open pull requests in `pulls` shows their
    /// numbers after the branch, for example `[main] #512 #519`. The numbers
    /// have the paint of the branch: green on the current row, dimmed on the
    /// others. A row with no number does not change. Pass
    /// `&PullRequests::default()` to list with no lookup.
    ///
    /// A worktree with changed files shows its marks after the numbers, for
    /// example `[main] #512 !1 ●2 ○1 ?3`. A clean worktree adds nothing. A
    /// worktree whose state could not be read shows `status unknown` in yellow
    /// in place of the marks, on the current row and on the other rows. Pass
    /// `&FileStates::default()` to list with no state.
    pub fn render(&self, pulls: &PullRequests, files: &FileStates) -> String {
        let mut out = String::new();
        // The heading is remembered by which repository it was: two
        // repositories of one family can have the same directory name, and a
        // heading compared by name would swallow the second one's worktrees.
        let mut heading: Option<usize> = None;

        for (index, entry) in self.entries.iter().enumerate() {
            if self.grouped && heading != Some(entry.group) {
                if heading.is_some() {
                    out.push('\n');
                }
                let _ = writeln!(out, "{}", self.groups[entry.group].name.as_str().bold());
                heading = Some(entry.group);
            }

            let is_current = self.current == Some(index);
            let marker = if is_current { ">" } else { " " };
            let indent = if self.grouped { GROUP_INDENT } else { "" };
            let path = entry.worktree.path.display().to_string();
            let branch = entry.worktree.display_branch();
            let numbers = Self::pull_numbers_of(entry, pulls);
            let numbers = |paint: fn(&str) -> String| {
                numbers
                    .as_deref()
                    .map_or_else(String::new, |text| format!(" {}", paint(text)))
            };

            let marks = files
                .shown_of(index)
                .map_or_else(String::new, |text| format!(" {text}"));

            let _ = if is_current {
                writeln!(
                    out,
                    "{} {indent}{} [{}]{}{marks}",
                    marker.green().bold(),
                    path.green().bold(),
                    branch.green(),
                    numbers(|text| text.green().to_string())
                )
            } else {
                writeln!(
                    out,
                    "{marker} {indent}{path} [{}]{}{marks}",
                    branch.dimmed(),
                    numbers(|text| text.dimmed().to_string())
                )
            };
        }

        out
    }
}

/// The directory whose children make up the family.
///
/// A repository checked out inside another repository is a child of that
/// parent, so the family is anchored one level up. Anywhere else, the
/// repository anchors its own family.
fn anchor_of(main_worktree: &Path) -> PathBuf {
    let parent = main_worktree.parent();
    match parent {
        Some(parent) if holds_git_entry(parent) => parent.to_path_buf(),
        _ => main_worktree.to_path_buf(),
    }
}

/// How many items one wave of [`in_waves`] works on at once.
///
/// Each of these threads spends its life waiting on a subprocess, so the useful
/// width is set by how many subprocesses the machine will carry at once rather
/// than by how many cores it has: a cap at the core count puts a 50-child
/// family through four waves and hands most of the saving back. Wider is not
/// better without limit either. 64 at a time measured slower than 32 on a
/// 14-core machine, and a directory of hundreds of repositories would ask the
/// operating system for hundreds of processes at once. The families this
/// feature is for sit well under this width and run in a single wave.
const SCAN_WIDTH: usize = 32;

/// What a repository whose scan did not finish is told to the user as.
const SCAN_DIED: &str = "the scan of this repository did not finish";

/// What a repository whose lookup of pull requests did not finish is told to
/// the user as. The directory of the repository follows it.
const LOOKUP_DIED: &str = "the lookup of the pull requests of";

/// The end of the sentence that [`LOOKUP_DIED`] starts.
const LOOKUP_DIED_END: &str = "did not finish";

/// The text that a row shows in place of the marks when the state of its files
/// could not be read.
const STATUS_UNKNOWN: &str = "status unknown";

/// What a worktree whose read of the file state did not finish is told to the
/// user as.
const READ_DIED: &str = "the read did not finish";

/// Runs `work` on every item, `SCAN_WIDTH` at a time, and gives the answers
/// back in item order.
///
/// A subprocess takes far longer to answer than the answer takes to use. So
/// `SCAN_WIDTH` items run at once, and the answers come back in the order of
/// the items. A family of children then costs about what one child costs, and
/// the caller sees the order it would see from one item at a time.
///
/// A thread that panics gets `died(item)` in its slot and no other slot
/// changes. One bad item must not cost the user the answers of the others.
fn in_waves<T: Sync, R: Send>(
    items: &[T],
    work: impl Fn(&T) -> R + Sync,
    died: impl Fn(&T) -> R,
) -> Vec<R> {
    let work = &work;
    let mut answers = Vec::with_capacity(items.len());

    for wave in items.chunks(SCAN_WIDTH) {
        std::thread::scope(|scope| {
            let threads: Vec<_> = wave
                .iter()
                .map(|item| scope.spawn(move || work(item)))
                .collect();

            for (item, thread) in wave.iter().zip(threads) {
                answers.push(thread.join().unwrap_or_else(|_| died(item)));
            }
        });
    }

    answers
}

/// Reads every child repository of `dir`, in the order [`child_repositories`]
/// sorted them.
///
/// A child that cannot be read keeps its place in the answer as an error.
fn read_children(dir: &Path) -> Vec<(PathBuf, Result<RepoWorktrees, String>)> {
    let children = child_repositories(dir);
    let listings = in_waves(
        &children,
        |child| list_worktrees(child),
        |_| Err(SCAN_DIED.to_string()),
    );
    children.into_iter().zip(listings).collect()
}

/// Gives every repository of the family a name that reaches it alone.
///
/// A repository is normally known by the directory name of its main worktree:
/// short, and what the user already sees on disk. A parent that holds a child
/// named after itself breaks that — one name would stand for two repositories,
/// the listing would head both under it, and a `REPO:NAME` prefix would answer
/// from whichever repository came first while the other stayed out of reach.
///
/// So each repository that shares its directory name is renamed to the path
/// from `base` down to it — `keyboards/keyboards` rather than `keyboards` —
/// which no other repository of the family can have, because no two of them
/// stand in the same directory. `base` is the directory above the family's
/// anchor, so the anchor keeps its own directory name and the child inside it
/// is named after the way there.
///
/// The parts are always joined with `/`, whatever the platform writes paths
/// with, because that is what a `REPO:NAME` target accepts.
fn qualify_shared_names(groups: &mut [Group], base: &Path) {
    let shared: Vec<bool> = groups
        .iter()
        .map(|group| {
            groups
                .iter()
                .filter(|other| other.name == group.name)
                .count()
                > 1
        })
        .collect();

    for (group, shared) in groups.iter_mut().zip(shared) {
        if shared {
            let path = group.dir.strip_prefix(base).unwrap_or(&group.dir);
            group.name = path
                .components()
                .map(|part| part.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
        }
    }
}

/// Turns the matches found in one tier into an answer. More than one match is
/// reported rather than resolved: only the user knows which one they meant.
fn decide(matches: Vec<usize>) -> WorktreeMatch {
    match matches.len() {
        0 => WorktreeMatch::None,
        1 => WorktreeMatch::Single(matches[0]),
        _ => WorktreeMatch::Multiple(matches),
    }
}

/// The family under construction.
#[derive(Default)]
struct Roll {
    /// The worktrees claimed so far, in display order.
    entries: Vec<Entry>,
    /// The repositories that claimed them, in the same order.
    groups: Vec<Group>,
    /// The main worktree of every repository already claimed.
    claimed: Vec<PathBuf>,
    /// The repositories left out, and why.
    warnings: Vec<String>,
}

/// What a repository that lists no worktree is told to the user as.
const NO_WORKTREES: &str = "no worktrees to list";

impl Roll {
    /// Adds a repository's worktrees to the family, unless another repository
    /// already claimed them.
    ///
    /// A repository is claimed by its main worktree, so a directory that is
    /// really a linked worktree of a repository already in the family adds
    /// nothing new.
    ///
    /// A repository that lists no worktree at all does not become a group. A
    /// bare repository is the case that reaches here: `git worktree list`
    /// reports it without a HEAD, so it owns no entry a group could point at,
    /// and a group with nothing behind it can only answer for its neighbors.
    /// It goes to the warnings instead, so the user is told why a directory
    /// they can see is missing from the listing.
    fn claim(&mut self, repo: &RepoWorktrees) {
        let key = canonical(&repo.main);
        if self.claimed.iter().any(|seen| paths_equal(seen, &key)) {
            return;
        }
        self.claimed.push(key);

        if repo.all.is_empty() {
            self.skip(&repo.main, NO_WORKTREES);
            return;
        }

        let group = self.groups.len();
        let first = self.entries.len();
        self.groups.push(Group {
            name: repo
                .main
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("<unknown>")
                .to_string(),
            dir: repo.main.clone(),
            rank: rank::OTHER,
            // Filled in below if the main worktree is among the entries. A bare
            // repository with linked worktrees is listed without a HEAD, so it
            // contributes worktrees without contributing its own.
            main: None,
        });

        for worktree in &repo.all {
            self.entries.push(Entry {
                group,
                worktree: worktree.clone(),
            });
        }

        if let Some(index) = self.entries[first..]
            .iter()
            .position(|entry| paths_equal(&entry.worktree.path, &repo.main))
        {
            self.groups[group].main = Some(first + index);
        }
    }

    /// Records a repository that the scan reached but the family left out.
    fn skip(&mut self, dir: &Path, reason: &str) {
        self.warnings.push(format!("{}: {reason}", dir.display()));
    }
}

/// Finds the entry for the worktree the user is standing in.
fn find_current(entries: &[Entry], repo_root: &Path) -> Option<usize> {
    let here = std::fs::canonicalize(repo_root).ok()?;
    entries.iter().position(|entry| {
        std::fs::canonicalize(&entry.worktree.path).is_ok_and(|path| paths_equal(&path, &here))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The visible glyphs of a render, with the escape codes of the `colored`
    /// crate forced on and then taken back out.
    ///
    /// `render` paints its output, and `colored` writes escape codes only when
    /// it believes the output goes to a terminal. A test that reads `render`
    /// raw thus asserts on something the test does not control: it passes in a
    /// redirected run and fails under a hand-typed `git commit`, where the hook
    /// hands the test binary a terminal.
    ///
    /// Forcing the codes on and then stripping them makes the terminal
    /// irrelevant. It also makes the assertion stronger than a plain `render`
    /// call, because the painted output is the one a user reads.
    fn glyphs_of(whole: &Family) -> String {
        testcolor::strip_ansi(&testcolor::with_forced_ansi(|| {
            whole.render(&PullRequests::default(), &FileStates::default())
        }))
    }

    /// Build a family by hand, without touching the filesystem.
    ///
    /// Each entry is `(repository, path, branch)`. Repositories are ranked the
    /// way `discover` ranks them: the first repository named is the anchor, and
    /// the one holding the current worktree is home.
    ///
    /// Repositories are keyed by name here, so a family whose repositories
    /// share one has to be built without this helper.
    /// One worktree at `path`, with `branch` checked out.
    fn worktree(path: &str, branch: &str) -> Worktree {
        detachable_worktree(path, Some(branch))
    }

    /// The same, for a worktree that has to be detached.
    ///
    /// Pass `None` as the branch for a detached HEAD.
    fn detachable_worktree(path: &str, branch: Option<&str>) -> Worktree {
        Worktree {
            path: PathBuf::from(path),
            head: "abc1234567890".to_string(),
            branch: branch.map(str::to_string),
        }
    }

    fn family(entries: Vec<(&str, &str, &str)>, grouped: bool, current: Option<usize>) -> Family {
        let entries = entries
            .into_iter()
            .map(|(repo, path, branch)| (repo, path, Some(branch)))
            .collect();
        detachable_family(entries, grouped, current)
    }

    /// The same, for a family that has to hold a detached worktree.
    ///
    /// Pass `None` as the branch for a detached HEAD.
    fn detachable_family(
        entries: Vec<(&str, &str, Option<&str>)>,
        grouped: bool,
        current: Option<usize>,
    ) -> Family {
        let mut groups: Vec<Group> = Vec::new();
        let entries: Vec<Entry> = entries
            .into_iter()
            .enumerate()
            .map(|(next, (repo, path, branch))| {
                let group = groups
                    .iter()
                    .position(|g| g.name == repo)
                    .unwrap_or_else(|| {
                        groups.push(Group {
                            name: repo.to_string(),
                            dir: PathBuf::from(path),
                            rank: rank::OTHER,
                            // The first worktree named for a repository stands
                            // in for its main worktree.
                            main: Some(next),
                        });
                        groups.len() - 1
                    });
                Entry {
                    group,
                    worktree: detachable_worktree(path, branch),
                }
            })
            .collect();

        if let Some(anchor) = groups.first_mut() {
            anchor.rank = rank::ANCHOR;
        }
        if let Some(index) = current {
            groups[entries[index].group].rank = rank::HOME;
        }

        Family {
            entries,
            groups,
            grouped,
            current,
            warnings: Vec::new(),
        }
    }

    /// The pull requests of a family, one list of `(branch, number)` pairs for
    /// each group, in group order.
    fn pull_requests(groups: &[&[(&str, u64)]]) -> PullRequests {
        PullRequests {
            by_group: groups
                .iter()
                .map(|pairs| Lookup::found(pulls::OpenPulls::from_pairs(pairs)))
                .collect(),
        }
    }

    /// The glyphs of a render that shows `pulls`.
    fn glyphs_with(whole: &Family, pulls: &PullRequests) -> String {
        testcolor::strip_ansi(&testcolor::with_forced_ansi(|| {
            whole.render(pulls, &FileStates::default())
        }))
    }

    #[test]
    fn render_shows_the_pull_request_of_the_current_branch() {
        let one = family(
            vec![("solo", "/repo", "main"), ("solo", "/repo-wt/x", "feature")],
            false,
            Some(0),
        );
        let pulls = pull_requests(&[&[("main", 547)]]);
        assert_eq!(
            glyphs_with(&one, &pulls),
            "> /repo [main] #547\n  /repo-wt/x [feature]\n",
            "a row with no pull request keeps its exact text, with no trailing space"
        );
    }

    #[test]
    fn render_paints_the_numbers_of_the_current_row_green_and_the_others_dimmed() {
        let one = family(
            vec![("solo", "/repo", "main"), ("solo", "/repo-wt/x", "feature")],
            false,
            Some(0),
        );
        let pulls = pull_requests(&[&[("main", 547), ("feature", 512), ("feature", 519)]]);
        let painted = testcolor::with_forced_ansi(|| {
            let current = "#547".green().to_string();
            let other = "#512 #519".dimmed().to_string();
            (one.render(&pulls, &FileStates::default()), current, other)
        });
        let (rendered, current, other) = painted;
        let lines: Vec<&str> = rendered.lines().collect();
        assert!(lines[0].ends_with(&format!("] {current}")), "{rendered:?}");
        assert!(lines[1].ends_with(&format!("] {other}")), "{rendered:?}");
    }

    #[test]
    fn the_marks_come_after_the_pull_request_numbers() {
        let one = family(
            vec![("solo", "/repo", "main"), ("solo", "/repo-wt/x", "feature")],
            false,
            Some(0),
        );
        let pulls = pull_requests(&[&[("main", 547), ("feature", 512)]]);
        let files = FileStates {
            by_entry: vec![
                Ok(FileCounts::parse("? a\n? b\n")),
                Ok(FileCounts::parse("1 M. x\n")),
            ],
        };
        let rendered =
            testcolor::strip_ansi(&testcolor::with_forced_ansi(|| one.render(&pulls, &files)));
        assert_eq!(
            rendered,
            "> /repo [main] #547 ?2\n  /repo-wt/x [feature] #512 ●1\n"
        );
    }

    #[test]
    fn the_current_row_and_another_row_have_the_same_painted_marks() {
        let one = family(
            vec![("solo", "/repo", "main"), ("solo", "/repo-wt/x", "feature")],
            false,
            Some(0),
        );
        let counts = FileCounts::parse("u x\n1 M. x\n1 .M x\n? x\n");
        let files = FileStates {
            by_entry: vec![Ok(counts), Ok(counts)],
        };
        let (rendered, expected) = testcolor::with_forced_ansi(|| {
            let expected = [
                "!1".red().bold().to_string(),
                "●1".green().to_string(),
                "○1".yellow().to_string(),
                "?1".cyan().dimmed().to_string(),
            ]
            .join(" ");
            (one.render(&PullRequests::default(), &files), expected)
        });
        for line in rendered.lines() {
            assert!(
                line.ends_with(&format!("] {expected}")),
                "{line:?} must end with the painted marks"
            );
        }
        assert_eq!(rendered.lines().count(), 2);
    }

    #[test]
    fn an_unreadable_state_shows_status_unknown_in_yellow_on_each_kind_of_row() {
        let one = family(
            vec![("solo", "/repo", "main"), ("solo", "/repo-wt/x", "feature")],
            false,
            Some(0),
        );
        let files = FileStates {
            by_entry: vec![Err("first".to_string()), Err("second".to_string())],
        };
        let (rendered, expected) = testcolor::with_forced_ansi(|| {
            (
                one.render(&PullRequests::default(), &files),
                "status unknown".yellow().to_string(),
            )
        });
        for line in rendered.lines() {
            assert!(
                line.ends_with(&format!("] {expected}")),
                "{line:?} must end with the yellow text"
            );
        }
        assert_eq!(rendered.lines().count(), 2);
        assert_eq!(files.warnings().collect::<Vec<_>>(), ["first", "second"]);
    }

    #[test]
    fn warnings_come_in_group_order_and_skip_lookups_without_one() {
        let pulls = PullRequests {
            by_group: vec![
                Lookup::failed("first".to_string()),
                Lookup::default(),
                Lookup::found(pulls::OpenPulls::from_pairs(&[("main", 1)])),
                Lookup::failed("last".to_string()),
            ],
        };
        assert_eq!(pulls.warnings().collect::<Vec<_>>(), ["first", "last"]);
        assert_eq!(PullRequests::default().warnings().count(), 0);
    }

    #[test]
    fn render_shows_ascending_numbers_whatever_the_order_they_came_in() {
        let one = family(vec![("solo", "/repo", "feature")], false, Some(0));
        let pulls = pull_requests(&[&[("feature", 519), ("feature", 512)]]);
        assert_eq!(glyphs_with(&one, &pulls), "> /repo [feature] #512 #519\n");
    }

    #[test]
    fn a_detached_worktree_never_shows_numbers() {
        let one = detachable_family(vec![("solo", "/repo", None)], false, Some(0));
        let shown = one.entries[0].worktree.display_branch();
        let pulls = pull_requests(&[&[(shown.as_str(), 9)]]);
        let rendered = glyphs_with(&one, &pulls);
        assert_eq!(rendered, glyphs_of(&one));
        assert!(!rendered.contains("#9"), "{rendered}");
    }

    #[test]
    fn each_row_shows_the_numbers_of_its_own_repository() {
        let two = family(
            vec![("parent", "/p", "shared"), ("child", "/p/c", "shared")],
            true,
            Some(1),
        );
        let pulls = pull_requests(&[&[], &[("shared", 77)]]);
        assert_eq!(
            glyphs_with(&two, &pulls),
            "parent\n    /p [shared]\n\nchild\n>   /p/c [shared] #77\n"
        );
    }

    #[test]
    fn multibyte_branch_names_show_their_numbers() {
        let one = family(
            vec![
                ("solo", "/a", "\u{65e5}\u{672c}\u{8a9e}"),
                ("solo", "/b", "\u{1f389}"),
                ("solo", "/c", "caf\u{e9}"),
            ],
            false,
            None,
        );
        let pulls = pull_requests(&[&[
            ("\u{65e5}\u{672c}\u{8a9e}", 1),
            ("\u{1f389}", 2),
            ("caf\u{e9}", 3),
        ]]);
        assert_eq!(
            glyphs_with(&one, &pulls),
            "  /a [\u{65e5}\u{672c}\u{8a9e}] #1\n  /b [\u{1f389}] #2\n  /c [caf\u{e9}] #3\n"
        );
    }

    #[test]
    fn no_pull_requests_render_a_family_as_before() {
        let two = family(
            vec![("parent", "/p", "main"), ("child", "/p/c", "trunk")],
            true,
            Some(1),
        );
        assert_eq!(
            glyphs_with(&two, &PullRequests::default()),
            "parent\n    /p [main]\n\nchild\n>   /p/c [trunk]\n"
        );
    }

    #[test]
    fn a_lookup_that_panics_warns_for_its_repository_and_the_others_keep_their_numbers() {
        let whole = family(
            vec![
                ("parent", "/p", "main"),
                ("child", "/p/c", "trunk"),
                ("third", "/p/d", "dev"),
            ],
            true,
            None,
        );
        let pulls = whole.open_pull_requests_with(|dir| {
            assert_ne!(dir, Path::new("/p/c"), "this lookup panics on purpose");
            Lookup::found(pulls::OpenPulls::from_pairs(&[
                ("main", 1),
                ("trunk", 2),
                ("dev", 3),
            ]))
        });
        assert_eq!(
            pulls.warnings().collect::<Vec<_>>(),
            ["the lookup of the pull requests of /p/c did not finish"]
        );
        assert_eq!(
            glyphs_with(&whole, &pulls),
            "parent\n    /p [main] #1\n\nchild\n    /p/c [trunk]\n\nthird\n    /p/d [dev] #3\n"
        );
    }

    #[test]
    fn a_read_that_panics_warns_for_its_worktree_and_the_others_keep_their_marks() {
        let whole = family(
            vec![
                ("parent", "/p", "main"),
                ("child", "/p/c", "trunk"),
                ("third", "/p/d", "dev"),
            ],
            true,
            None,
        );
        let files = whole.file_states_with(|dir| {
            assert_ne!(dir, Path::new("/p/c"), "this read panics on purpose");
            Ok(FileCounts::parse("? a\n"))
        });
        assert_eq!(
            files.warnings().collect::<Vec<_>>(),
            ["could not read the status of /p/c: the read did not finish"]
        );
        let rendered = testcolor::strip_ansi(&testcolor::with_forced_ansi(|| {
            whole.render(&PullRequests::default(), &files)
        }));
        assert_eq!(
            rendered,
            "parent\n    /p [main] ?1\n\nchild\n    /p/c [trunk] status unknown\n\nthird\n    /p/d [dev] ?1\n"
        );
    }

    #[test]
    fn in_waves_keeps_item_order_and_replaces_only_the_item_that_died() {
        let items: Vec<usize> = (0..SCAN_WIDTH * 2 + 3).collect();
        let answers = in_waves(
            &items,
            |&item| {
                assert_ne!(item, 5, "this item panics on purpose");
                item * 10
            },
            |&item| item + 1_000_000,
        );
        let expected: Vec<usize> = items
            .iter()
            .map(|&item| {
                if item == 5 {
                    item + 1_000_000
                } else {
                    item * 10
                }
            })
            .collect();
        assert_eq!(answers, expected);
    }

    #[test]
    fn main_worktree_picks_main() {
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/wt1", "feature"),
            ],
            false,
            Some(1),
        );
        assert_eq!(one.own_main_worktree(), Some(0));
    }

    #[test]
    fn main_worktree_falls_back_to_master() {
        // A repository that never renamed master still has a main worktree.
        let one = family(
            vec![
                ("solo", "/repo-wt/wt1", "feature"),
                ("solo", "/repo", "master"),
            ],
            false,
            Some(0),
        );
        assert_eq!(one.own_main_worktree(), Some(1));
    }

    #[test]
    fn main_worktree_prefers_main_over_master() {
        // Both branches exist. main wins, whatever the order of the list.
        let one = family(
            vec![
                ("solo", "/repo-wt/old", "master"),
                ("solo", "/repo", "main"),
            ],
            false,
            Some(0),
        );
        assert_eq!(one.own_main_worktree(), Some(1));
    }

    #[test]
    fn main_worktree_ignores_substring_branches() {
        // The branch name must match exactly. A branch that merely contains
        // "main" must not capture the main worktree of a master repository.
        let one = family(
            vec![
                ("solo", "/repo-wt/wt1", "wt-main-master"),
                ("solo", "/repo", "master"),
            ],
            false,
            Some(0),
        );
        assert_eq!(one.own_main_worktree(), Some(1));
    }

    #[test]
    fn main_worktree_ignores_detached_head() {
        let one = detachable_family(
            vec![
                ("solo", "/repo-wt/wt1", None),
                ("solo", "/repo", Some("master")),
            ],
            false,
            Some(0),
        );
        assert_eq!(one.own_main_worktree(), Some(1));
    }

    #[test]
    fn main_worktree_reports_nothing_without_main_or_master() {
        let one = family(
            vec![
                ("solo", "/repo", "trunk"),
                ("solo", "/repo-wt/wt1", "wt-main-master"),
            ],
            false,
            Some(0),
        );
        assert_eq!(one.own_main_worktree(), None);
    }

    #[test]
    fn main_worktree_stays_in_the_repository_the_user_stands_in() {
        // Every repository of a family has a main worktree of its own. The
        // shortcut must not send the user out of the repository they work in.
        let whole = family(
            vec![
                ("parent", "/p", "main"),
                ("child-a", "/p/child-a", "main"),
                ("child-b", "/p/child-b", "master"),
                ("child-b", "/p/child-b-wt/feature", "feature"),
            ],
            true,
            Some(3),
        );
        assert_eq!(whole.own_main_worktree(), Some(2));
    }

    #[test]
    fn main_worktree_answers_with_the_main_worktree_from_below_its_root() {
        // The user is inside the main worktree, not at it. `--main` means "take
        // me to the top of this worktree" from there, and never a climb out of
        // the repository.
        let one = family(vec![("solo", "/repo", "main")], false, Some(0));
        match one.main_worktree(Path::new("/repo/src/deep")) {
            MainTarget::Worktree(path) => assert_eq!(path, PathBuf::from("/repo")),
            other => panic!("Expected the main worktree, got {other:?}"),
        }
    }

    #[test]
    fn main_worktree_does_not_climb_when_the_current_directory_is_unknown() {
        // The caller passes the empty path when the current directory cannot be
        // read. It is at no worktree, so the answer stays the one `--main` gave
        // before the climb existed: a directory that cannot be identified must
        // never be taken for the root of the main worktree.
        let one = family(vec![("solo", "/repo", "main")], false, Some(0));
        match one.main_worktree(Path::new("")) {
            MainTarget::Worktree(path) => assert_eq!(path, PathBuf::from("/repo")),
            other => panic!("Expected the main worktree, got {other:?}"),
        }
    }

    #[test]
    fn main_worktree_reports_nothing_when_the_current_worktree_is_unknown() {
        // Without a current worktree there is no repository to stay inside of.
        let whole = family(
            vec![("parent", "/p", "main"), ("child", "/p/child", "main")],
            true,
            None,
        );
        assert_eq!(whole.own_main_worktree(), None);
    }

    #[test]
    fn anchor_stays_put_when_the_parent_is_not_a_repository() {
        // /tmp is not a repository, so a repository directly inside it anchors
        // its own family.
        let root = std::env::temp_dir();
        let repo = root.join("no-parent-repo-should-exist-here");
        assert_eq!(anchor_of(&repo), repo);
    }

    #[test]
    fn render_of_one_repository_has_no_headings() {
        let one = family(
            vec![("solo", "/repo", "main"), ("solo", "/repo-wt/x", "feature")],
            false,
            Some(0),
        );
        let rendered = glyphs_of(&one);
        assert_eq!(
            rendered, "> /repo [main]\n  /repo-wt/x [feature]\n",
            "a lone repository prints exactly as it always has"
        );
    }

    #[test]
    fn render_of_a_family_heads_each_group_with_its_repository() {
        let two = family(
            vec![("parent", "/p", "main"), ("child", "/p/c", "trunk")],
            true,
            Some(1),
        );
        assert_eq!(
            glyphs_of(&two),
            "parent\n    /p [main]\n\nchild\n>   /p/c [trunk]\n",
            "each repository heads its own group, and the marker keeps its column"
        );
    }

    #[test]
    fn label_names_the_repository_only_when_there_is_more_than_one() {
        let one = family(vec![("solo", "/repo-wt/x", "feature")], false, None);
        assert_eq!(one.label(0), "x [feature]");

        let two = family(vec![("child", "/p/c-wt/x", "feature")], true, None);
        assert_eq!(two.label(0), "child:x [feature]");
    }

    #[test]
    fn find_prefers_a_directory_name_to_a_branch_name() {
        let two = family(
            vec![("a", "/a/thing", "main"), ("b", "/b/other", "thing")],
            true,
            None,
        );
        assert!(matches!(two.find("thing"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_rejects_path_traversal_and_the_empty_name() {
        let one = family(vec![("solo", "/repo", "main")], false, None);
        assert!(matches!(one.find(""), WorktreeMatch::None));
        assert!(matches!(one.find(".."), WorktreeMatch::None));
        assert!(matches!(one.find("../etc/passwd"), WorktreeMatch::None));
        assert!(matches!(one.find("foo\\bar"), WorktreeMatch::None));
    }

    #[test]
    fn find_matches_an_exact_directory_name() {
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/absurd-rock", "feature"),
            ],
            false,
            None,
        );
        assert!(matches!(one.find("absurd-rock"), WorktreeMatch::Single(1)));
    }

    #[test]
    fn find_matches_an_exact_branch_name() {
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/absurd-rock", "feature"),
            ],
            false,
            None,
        );
        assert!(matches!(one.find("feature"), WorktreeMatch::Single(1)));
        assert!(matches!(one.find("main"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_reports_nothing_for_an_unknown_name() {
        let one = family(vec![("solo", "/repo", "main")], false, None);
        assert!(matches!(one.find("nonexistent"), WorktreeMatch::None));
    }

    #[test]
    fn find_allows_forward_slashes_in_branch_names() {
        // Forward slashes are common in branch names (feature/*, bugfix/*) and
        // must work for both exact and substring matching.
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/wt1", "feature/user-auth"),
                ("solo", "/repo-wt/wt2", "feature/login-page"),
            ],
            false,
            None,
        );

        assert!(matches!(
            one.find("feature/user-auth"),
            WorktreeMatch::Single(1)
        ));

        match one.find("feature/") {
            WorktreeMatch::Multiple(indices) => {
                assert_eq!(indices.len(), 2);
                assert!(indices.contains(&1));
                assert!(indices.contains(&2));
            }
            other => panic!("Expected Multiple, got {other:?}"),
        }

        assert!(matches!(one.find("ure/user"), WorktreeMatch::Single(1)));
    }

    #[test]
    fn find_matches_one_branch_by_substring() {
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/wt1", "feature/login-page"),
                ("solo", "/repo-wt/wt2", "bugfix/header"),
            ],
            false,
            None,
        );
        assert!(matches!(one.find("login"), WorktreeMatch::Single(1)));
        assert!(matches!(one.find("LOGIN"), WorktreeMatch::Single(1)));
        assert!(matches!(one.find("header"), WorktreeMatch::Single(2)));
    }

    #[test]
    fn find_reports_every_branch_a_substring_matches() {
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/wt1", "feature/login-page"),
                ("solo", "/repo-wt/wt2", "feature/logout-page"),
            ],
            false,
            None,
        );
        match one.find("feature") {
            WorktreeMatch::Multiple(indices) => assert_eq!(indices.len(), 2),
            other => panic!("Expected Multiple, got {other:?}"),
        }
        match one.find("page") {
            WorktreeMatch::Multiple(indices) => assert_eq!(indices.len(), 2),
            other => panic!("Expected Multiple, got {other:?}"),
        }
    }

    #[test]
    fn find_prefers_an_exact_branch_to_a_substring() {
        let one = family(
            vec![
                ("solo", "/repo", "main"),
                ("solo", "/repo-wt/wt1", "main-feature"),
            ],
            false,
            None,
        );
        // "main" is exactly one branch and part of another. The exact one wins.
        assert!(matches!(one.find("main"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_ignores_case_in_a_substring() {
        let one = family(vec![("solo", "/repo", "Feature/UserAuth")], false, None);
        assert!(matches!(one.find("userauth"), WorktreeMatch::Single(0)));
        assert!(matches!(one.find("USERAUTH"), WorktreeMatch::Single(0)));
        assert!(matches!(one.find("UserAuth"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_prefers_the_home_repository_to_the_parent() {
        // Both repositories have a `main` branch. The user stands in the child.
        let two = family(
            vec![("parent", "/p", "main"), ("child", "/p/c", "main")],
            true,
            Some(1),
        );
        assert!(matches!(two.find("main"), WorktreeMatch::Single(1)));

        // Standing in the parent, the same name answers from the parent.
        let two = family(
            vec![("parent", "/p", "main"), ("child", "/p/c", "main")],
            true,
            Some(0),
        );
        assert!(matches!(two.find("main"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_prefers_the_parent_to_an_unrelated_repository() {
        // Neither the parent nor the sibling is home, and both have `shared`.
        let three = family(
            vec![
                ("parent", "/p", "shared"),
                ("home", "/p/home", "work"),
                ("other", "/p/other", "shared"),
            ],
            true,
            Some(1),
        );
        assert!(matches!(three.find("shared"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_prefers_an_exact_name_elsewhere_to_a_substring_at_home() {
        // Home has `beta-old`, which contains "beta". Another repository has the
        // branch `beta` itself. The exact name wins even though it is further away.
        let two = family(
            vec![("home", "/h", "beta-old"), ("other", "/h/o", "beta")],
            true,
            Some(0),
        );
        assert!(matches!(two.find("beta"), WorktreeMatch::Single(1)));
    }

    #[test]
    fn find_prefers_a_substring_at_home_to_a_substring_elsewhere() {
        let two = family(
            vec![("home", "/h", "feature-x"), ("other", "/h/o", "feature-y")],
            true,
            Some(0),
        );
        assert!(matches!(two.find("feature"), WorktreeMatch::Single(0)));
    }

    #[test]
    fn find_refuses_a_name_two_repositories_of_the_same_rank_share() {
        let three = family(
            vec![
                ("parent", "/p", "main"),
                ("one", "/p/one-wt/shared", "shared"),
                ("two", "/p/two-wt/shared", "shared"),
            ],
            true,
            Some(0),
        );
        match three.find("shared") {
            WorktreeMatch::Multiple(indices) => assert_eq!(indices, vec![1, 2]),
            other => panic!("Expected Multiple, got {other:?}"),
        }
    }

    #[test]
    fn a_prefix_narrows_the_search_to_one_repository() {
        let three = family(
            vec![
                ("parent", "/p", "main"),
                ("one", "/p/one-wt/shared", "shared"),
                ("two", "/p/two-wt/shared", "shared"),
            ],
            true,
            Some(0),
        );
        assert!(matches!(three.find("two:shared"), WorktreeMatch::Single(2)));
    }

    #[test]
    fn a_prefix_may_name_a_repository_by_part_of_its_name() {
        let two = family(
            vec![("parent", "/p", "main"), ("child-b", "/p/child-b", "trunk")],
            true,
            Some(0),
        );
        assert!(matches!(two.find("ild-b:trunk"), WorktreeMatch::Single(1)));
    }

    #[test]
    fn a_prefix_two_repositories_answer_to_is_refused() {
        // `qualify_shared_names` gives every repository a name of its own, so a
        // family this shape should never reach `find`. If one ever does, the
        // answer is to report both repositories, never to hand back whichever
        // was found first.
        let two = Family {
            entries: vec![
                Entry {
                    group: 0,
                    worktree: worktree("/one", "first"),
                },
                Entry {
                    group: 1,
                    worktree: worktree("/two", "second"),
                },
            ],
            groups: vec![
                Group {
                    name: "dup".to_string(),
                    dir: PathBuf::from("/one"),
                    rank: rank::ANCHOR,
                    main: Some(0),
                },
                Group {
                    name: "dup".to_string(),
                    dir: PathBuf::from("/two"),
                    rank: rank::OTHER,
                    main: Some(1),
                },
            ],
            grouped: true,
            current: None,
            warnings: Vec::new(),
        };
        match two.find("dup:") {
            WorktreeMatch::Multiple(indices) => assert_eq!(indices, vec![0, 1]),
            other => panic!("Expected Multiple, got {other:?}"),
        }
    }

    #[test]
    fn a_prefix_naming_no_repository_finds_nothing() {
        let two = family(
            vec![("parent", "/p", "main"), ("child", "/p/child", "trunk")],
            true,
            Some(0),
        );
        assert!(matches!(two.find("nope:trunk"), WorktreeMatch::None));
        // A separator with nothing before it names no repository at all.
        assert!(matches!(two.find(":trunk"), WorktreeMatch::None));
    }

    #[test]
    fn a_bare_prefix_selects_the_main_worktree_not_the_first_listed() {
        let mut two = family(
            vec![
                ("parent", "/p", "main"),
                ("child", "/aaa-wt", "feature"),
                ("child", "/p/child", "trunk"),
            ],
            true,
            Some(0),
        );
        // The child's main worktree sorts after one of its linked worktrees.
        two.groups[1].main = Some(2);
        assert!(matches!(two.find("child:"), WorktreeMatch::Single(2)));
    }

    #[test]
    fn cycling_reports_nothing_when_the_current_worktree_is_unknown() {
        let one = family(vec![("solo", "/repo", "main")], false, None);
        assert_eq!(one.next(), None);
        assert_eq!(one.previous(), None);
    }

    #[test]
    fn cycling_wraps_around_the_whole_family() {
        let three = family(
            vec![
                ("a", "/a", "main"),
                ("b", "/a/b", "main"),
                ("c", "/a/c", "main"),
            ],
            true,
            Some(2),
        );
        assert_eq!(three.next(), Some(0), "the last entry wraps to the first");
        assert_eq!(three.previous(), Some(1));
    }
}
