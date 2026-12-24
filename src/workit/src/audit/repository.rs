//! Puts the workspaces of a run into their repositories, and names each one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::discover::Workspace;
use super::{Finding, Problem};
use crate::{Checkout, GIT_ENTRY};

/// One repository, or one workspace that is in no repository.
pub struct Repository {
    /// `owner/repo` of the remote `origin`. With no such remote, the name of the
    /// directory.
    pub name: String,
    /// The top directory.
    pub path: PathBuf,
    /// The workspaces, sorted by path.
    pub workspaces: Vec<Workspace>,
    pub findings: Vec<Finding>,
    /// False when the audit could not read a part of the repository.
    pub complete: bool,
    /// False when the directories of the run do not hold the top directory. The
    /// repository can then have a workspace that the run did not see.
    pub whole: bool,
    /// The number of the findings that `--allow` removed.
    pub accepted: usize,
}

impl Repository {
    /// Whether `path` is in this repository, and not in a different one below
    /// its top directory.
    fn holds(&self, path: &Path) -> bool {
        path.starts_with(&self.path) && top_of(path).is_none_or(|top| self.path.starts_with(top))
    }

    /// Whether a problem at `path` leaves a part of this repository unread.
    pub fn is_touched_by(&self, path: &Path) -> bool {
        self.holds(path) || self.path.starts_with(path)
    }

    /// The path `path` relative to the top directory, with `/` between its
    /// parts.
    pub fn relative(&self, path: &Path) -> String {
        path.strip_prefix(&self.path)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/")
    }
}

/// The top directory of the checkout that holds `path`: the nearest directory
/// with a `.git`. `None` when no checkout holds it.
fn top_of(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|directory| Checkout::at(directory).is_some())
        .map(Path::to_path_buf)
}

/// Puts each workspace into its repository. The result is sorted by path.
pub fn group(workspaces: Vec<Workspace>, problems: &mut Vec<Problem>) -> Vec<Repository> {
    let mut tops: BTreeMap<PathBuf, Vec<Workspace>> = BTreeMap::new();
    for workspace in workspaces {
        let top = top_of(&workspace.root).unwrap_or_else(|| workspace.root.clone());
        tops.entry(top).or_default().push(workspace);
    }

    let mut repositories = Vec::new();
    for (path, workspaces) in tops {
        let origin = origin(&path).unwrap_or_else(|fault| {
            problems.push(Problem {
                // Not the top directory: that also touches each repository below.
                paths: vec![path.join(GIT_ENTRY)],
                message: format!(
                    "cannot read the remote `origin` of {}: {fault}. Correct the cause, and then \
                     run the audit again.",
                    path.display()
                ),
            });
            None
        });
        let directory = || {
            path.file_name()
                .unwrap_or(path.as_os_str())
                .to_string_lossy()
                .into_owned()
        };
        repositories.push(Repository {
            name: origin.unwrap_or_else(directory),
            path,
            workspaces,
            findings: Vec::new(),
            complete: true,
            whole: true,
            accepted: 0,
        });
    }
    repositories
}

/// `owner/repo` of the remote `origin` of the checkout at `top`. `None` when
/// the directory is in no checkout, when the checkout has no `origin`, and when
/// the URL of `origin` names no owner, as a local path does.
///
/// # Errors
///
/// Gives the fault when git does not start or refuses the repository.
fn origin(top: &Path) -> Result<Option<String>, String> {
    if Checkout::at(top).is_none() {
        return Ok(None);
    }
    let output = childenv::command("git")
        // `get-url` applies the `insteadOf` rewrites, thus it gives the URL that
        // git uses.
        .args(["remote", "get-url", "origin"])
        .current_dir(top)
        .output()
        .map_err(|error| format!("cannot start git: {error}"))?;
    match output.status.code() {
        Some(0) => Ok(ghrest::owner_and_name(
            String::from_utf8_lossy(&output.stdout).trim(),
        )),
        // Git exits with 2 when the checkout has no such remote.
        Some(2) => Ok(None),
        _ => Err(String::from_utf8_lossy(&output.stderr).trim().to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_problem_in_or_above_a_repository_touches_it() {
        let repository = Repository {
            name: "repo".to_owned(),
            path: PathBuf::from("/nowhere/u/repo"),
            workspaces: Vec::new(),
            findings: Vec::new(),
            complete: true,
            whole: true,
            accepted: 0,
        };
        for (path, expected) in [
            ("/nowhere/u/repo/a", true),
            ("/nowhere/u", true),
            ("/nowhere/u/other", false),
        ] {
            assert_eq!(
                repository.is_touched_by(Path::new(path)),
                expected,
                "{path}"
            );
        }
    }
}
