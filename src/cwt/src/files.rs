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
            (
                self.conflicted,
                format!("!{}", self.conflicted).red().bold(),
            ),
            (self.staged, format!("●{}", self.staged).green()),
            (self.unstaged, format!("○{}", self.unstaged).yellow()),
            (
                self.untracked,
                format!("?{}", self.untracked).cyan().dimmed(),
            ),
        ]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(_, mark)| mark.to_string())
        .collect();
        if parts.is_empty() {
            None
        } else {
            Some(parts.join(" "))
        }
    }
}

/// Reads the state of the files of `worktree`. Git has `limit` to answer.
///
/// `--no-optional-locks` keeps `git status` from taking `index.lock`. Without
/// it, a commit in that worktree can fail while `cwt` reads. `-C` names the
/// directory, because a spawn with a missing `current_dir` fails as if git is
/// not installed. No `--untracked-files` option is given, so a repository that
/// sets `status.showUntrackedFiles` keeps its choice.
///
/// `GIT_CEILING_DIRECTORIES` names the parent of `worktree`. A worktree that
/// lost its `.git` file, and that sits inside another repository, would
/// otherwise make git search upward and report the state of that other
/// repository. With the ceiling, git stops at the parent and fails. The
/// variable does not stop git from reading the worktree itself, a yadm git
/// directory, or the git directory of a submodule.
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
    if let Some(parent) = worktree.parent() {
        command.env("GIT_CEILING_DIRECTORIES", parent);
    }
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
                "●2".green().to_string(),
                "○3".yellow().to_string(),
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

    /// A line of a changed entry, with the two status letters `xy`.
    fn changed(kind: char, xy: &str, path: &str) -> String {
        format!("{kind} {xy} N... 100644 100644 100644 1111111 2222222 {path}\n")
    }

    #[test]
    fn each_kind_of_line_counts_in_its_own_state() {
        let text = [
            changed('1', "M.", "staged.txt"),
            changed('1', ".M", "unstaged.txt"),
            "u UU N... 100644 100644 100644 100644 1 2 3 conflict.txt\n".to_string(),
            "? untracked.txt\n".to_string(),
        ]
        .concat();
        assert_eq!(
            FileCounts::parse(&text),
            FileCounts {
                conflicted: 1,
                staged: 1,
                unstaged: 1,
                untracked: 1,
            }
        );
    }

    #[test]
    fn both_sides_of_xy_count_on_their_own() {
        let both = FileCounts::parse(&changed('1', "MM", "both.txt"));
        assert_eq!((both.staged, both.unstaged), (1, 1));
        let added = FileCounts::parse(&changed('1', "A.", "added.txt"));
        assert_eq!((added.staged, added.unstaged), (1, 0));
        let deleted = FileCounts::parse(&changed('1', ".D", "deleted.txt"));
        assert_eq!((deleted.staged, deleted.unstaged), (0, 1));
        let none = FileCounts::parse(&changed('1', "..", "none.txt"));
        assert_eq!(none, FileCounts::default());
    }

    #[test]
    fn a_rename_counts_one_time() {
        let text = "2 R. N... 100644 100644 100644 1111111 2222222 R100 new.txt\told.txt\n";
        let counts = FileCounts::parse(text);
        assert_eq!((counts.staged, counts.unstaged), (1, 0));
        assert_eq!(counts.untracked, 0);
    }

    #[test]
    fn header_lines_and_ignored_paths_count_for_nothing() {
        let text = "# branch.oid abc\n# branch.head main\n# branch.ab +1 -0\n! target/\n";
        assert_eq!(FileCounts::parse(text), FileCounts::default());
    }

    #[test]
    fn a_quoted_path_is_one_line_and_counts_one_time() {
        let text = "? \"two\\nlines.txt\"\n? \"caf\\303\\251.txt\"\n";
        assert_eq!(FileCounts::parse(text).untracked, 2);
    }

    #[test]
    fn multibyte_paths_count_and_never_panic() {
        let text = [
            "? \u{65e5}\u{672c}\u{8a9e}.txt\n".to_string(),
            "? \u{1f389}\n".to_string(),
            changed('1', ".M", "caf\u{e9} au lait.txt"),
            "u UU N... 1 2 3 4 5 6 7 \u{65e5}\u{672c}\n".to_string(),
        ]
        .concat();
        let counts = FileCounts::parse(&text);
        assert_eq!(
            (counts.conflicted, counts.unstaged, counts.untracked),
            (1, 1, 2)
        );
    }

    #[test]
    fn empty_text_and_a_short_line_count_for_nothing() {
        assert_eq!(FileCounts::parse(""), FileCounts::default());
        assert_eq!(FileCounts::parse("1 \n?\nu\n"), FileCounts::default());
    }
}
