//! The state of the files of one worktree.
//!
//! `cwt` shows four counts after each worktree in the list: the conflicted
//! files, the staged files, the unstaged files, and the untracked files. `git
//! status --porcelain=v2` gives one line for each entry, and this module counts
//! those lines.

use std::path::Path;
use std::time::Duration;

use colored::Colorize;

use crate::child::{self, NoAnswer};

/// How many files of a worktree are in each state.
///
/// A file that has a change on both sides of the index counts as staged and as
/// unstaged. So the four counts do not add up to the number of files.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct FileCounts {
    /// The files with an unresolved merge conflict.
    conflicted: usize,
    /// The files with a change in the index.
    staged: usize,
    /// The files with a change in the work tree that is not in the index.
    unstaged: usize,
    /// The files that git does not track.
    untracked: usize,
}

impl FileCounts {
    /// Counts the lines of the output of `git status --porcelain=v2`.
    ///
    /// Each entry is one line, because the output has no `-z`. A line that
    /// starts with `1 ` or `2 ` holds two status letters. The first one is the
    /// staged side and the second one is the unstaged side. A dot means no
    /// change. A line that starts with `u ` is a conflict, and a line that
    /// starts with `? ` is an untracked path. Each other line is a header or an
    /// ignored path, and it counts for nothing.
    pub(crate) fn parse(porcelain: &str) -> Self {
        let mut counts = Self::default();
        for line in porcelain.lines() {
            if let Some(entry) = line.strip_prefix("1 ").or_else(|| line.strip_prefix("2 ")) {
                let mut sides = entry.chars();
                if sides.next().is_some_and(|side| side != '.') {
                    counts.staged += 1;
                }
                if sides.next().is_some_and(|side| side != '.') {
                    counts.unstaged += 1;
                }
            } else if line.starts_with("u ") {
                counts.conflicted += 1;
            } else if line.starts_with("? ") {
                counts.untracked += 1;
            }
        }
        counts
    }

    /// The painted marks of the counts that are not zero, in the order
    /// conflicted, staged, unstaged, untracked, divided by one space. Returns
    /// `None` when the worktree is clean.
    ///
    /// Each mark and its count have one paint: bold red, green, yellow, and
    /// dimmed cyan. The paint is the same on each row.
    pub fn marks(&self) -> Option<String> {
        let parts: Vec<String> = [
            (self.conflicted, "!", Paint::Conflicted),
            (self.staged, "\u{25cf}", Paint::Staged),
            (self.unstaged, "\u{25cb}", Paint::Unstaged),
            (self.untracked, "?", Paint::Untracked),
        ]
        .into_iter()
        .filter(|&(count, _, _)| count > 0)
        .map(|(count, mark, paint)| paint.apply(&format!("{mark}{count}")))
        .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" "))
        }
    }
}

/// The paint of one kind of mark.
#[derive(Clone, Copy)]
enum Paint {
    /// Bold red.
    Conflicted,
    /// Green.
    Staged,
    /// Yellow.
    Unstaged,
    /// Dimmed cyan.
    Untracked,
}

impl Paint {
    /// Paints `text`.
    fn apply(self, text: &str) -> String {
        match self {
            Self::Conflicted => text.red().bold().to_string(),
            Self::Staged => text.green().to_string(),
            Self::Unstaged => text.yellow().to_string(),
            Self::Untracked => text.cyan().dimmed().to_string(),
        }
    }
}

/// Reads the state of the files of `worktree`. Git has `limit` to answer.
///
/// `--no-optional-locks` keeps `git status` from taking `index.lock`. Without
/// it, a commit in that worktree can fail while `cwt` reads. `-C` names the
/// directory, because a spawn with a missing `current_dir` fails with a
/// different error. No `--untracked-files` option is given, so a repository
/// that sets `status.showUntrackedFiles` keeps its choice.
///
/// # Errors
///
/// Returns one line that says why the state could not be read. It has no
/// `Warning: ` prefix.
pub fn read(worktree: &Path, limit: Duration) -> Result<FileCounts, String> {
    let mut command = childenv::command("git");
    command
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(worktree)
        .args(["status", "--porcelain=v2"]);
    match child::answer("git", &mut command, limit) {
        Ok(text) => Ok(FileCounts::parse(&text)),
        Err(NoAnswer::NotInstalled) => Err(unreadable(worktree, "git is not installed")),
        Err(NoAnswer::Failed(cause)) => Err(unreadable(worktree, &cause)),
    }
}

/// The line that says the state of `worktree` could not be read, and why.
pub fn unreadable(worktree: &Path, cause: &str) -> String {
    format!(
        "could not read the status of {}: {cause}",
        worktree.display()
    )
}

#[cfg(test)]
mod tests {
    use colored::Colorize;

    use super::*;

    /// A count with all four marks: one conflicted file, two staged files,
    /// three unstaged files, and four untracked files.
    fn all_four() -> FileCounts {
        FileCounts {
            conflicted: 1,
            staged: 2,
            unstaged: 3,
            untracked: 4,
        }
    }

    #[test]
    fn marks_paint_each_part_and_divide_them_with_one_space() {
        let (marks, expected) = testcolor::with_forced_ansi(|| {
            let expected = [
                "!1".red().bold().to_string(),
                "\u{25cf}2".green().to_string(),
                "\u{25cb}3".yellow().to_string(),
                "?4".cyan().dimmed().to_string(),
            ]
            .join(" ");
            (
                all_four().marks().expect("the counts are not zero"),
                expected,
            )
        });
        assert_eq!(marks, expected);
    }
}
