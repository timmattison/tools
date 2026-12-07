//! The options that the cleanup tools share: `rr`, `nodenuke` and `cdknuke`.
//!
//! The feature `cli` turns this module on. It keeps `clap` out of the other
//! users of `repowalker`.
//!
//! Each tool once kept its own copy of these options and of the code that
//! finds the start directory, and the copies drifted. `nodenuke` and `cdknuke`
//! had no `--dry-run`, and `cdknuke` had no `--worktrees`. One struct gives
//! each option the same long name, the same help text and the same behavior in
//! each tool.

use std::env;
use std::io;
use std::path::{Path, PathBuf};

use crate::find_git_repo_at;

/// The help text of `--no-root`.
pub const NO_ROOT_HELP: &str = "Don't go to the git repository root before running";

/// The help text of `--dry-run`.
pub const DRY_RUN_HELP: &str = "Dry run - show what would be cleaned without actually cleaning";

/// The help text of `--worktrees`.
pub const WORKTREES_HELP: &str = "Include git worktrees in the search";

/// Each long flag of [`CleanupArgs`] with its help text, in the order of the
/// help.
///
/// The help test of each cleanup tool reads this list, thus the tests of the
/// three tools hold one set of words. A unit test of this module holds the
/// list equal to the flags that `clap` builds from [`CleanupArgs`].
pub const FLAG_HELP: [(&str, &str); 3] = [
    ("--no-root", NO_ROOT_HELP),
    ("--dry-run", DRY_RUN_HELP),
    ("--worktrees", WORKTREES_HELP),
];

/// The options that `rr`, `nodenuke` and `cdknuke` share.
///
/// Each tool takes this struct with `#[command(flatten)]`:
///
/// ```
/// use clap::Parser;
/// use repowalker::cleanup::CleanupArgs;
///
/// #[derive(Parser)]
/// struct Cli {
///     #[command(flatten)]
///     cleanup: CleanupArgs,
/// }
///
/// let cli = Cli::parse_from(["tool", "--dry-run"]);
/// assert!(cli.cleanup.dry_run);
/// assert!(!cli.cleanup.no_root);
/// ```
#[derive(Debug, Clone, Default, clap::Args)]
pub struct CleanupArgs {
    /// Start from the current directory, and not from the root of the git
    /// repository that holds it.
    #[arg(long, help = NO_ROOT_HELP)]
    pub no_root: bool,

    /// Show each path that a real run cleans, and change nothing.
    #[arg(long, help = DRY_RUN_HELP)]
    pub dry_run: bool,

    /// Go into the linked git worktrees below the start directory.
    #[arg(long, help = WORKTREES_HELP)]
    pub worktrees: bool,
}

/// The directory where a cleanup tool starts its walk.
///
/// The tool prints its own lines from this value. `rr` says that it starts
/// from the root, and `nodenuke` and `cdknuke` say that they change to it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartDir {
    /// The root of the git repository that holds the current directory, as
    /// [`crate::find_git_repo`] finds it.
    RepositoryRoot(PathBuf),
    /// The current directory. `--no-root` was given, or no git repository
    /// holds the current directory.
    CurrentDir(PathBuf),
}

impl StartDir {
    /// The path of the start directory.
    pub fn path(&self) -> &Path {
        match self {
            Self::RepositoryRoot(path) | Self::CurrentDir(path) => path,
        }
    }

    /// The path of the start directory, by value.
    pub fn into_path(self) -> PathBuf {
        match self {
            Self::RepositoryRoot(path) | Self::CurrentDir(path) => path,
        }
    }
}

impl CleanupArgs {
    /// Finds the directory where the walk starts.
    ///
    /// With `--no-root`, it is the current directory. Else it is the root of
    /// the git repository that holds the current directory, or the current
    /// directory when no repository holds it.
    ///
    /// # Errors
    ///
    /// Returns the error of [`std::env::current_dir`] when the process cannot
    /// read its current directory, for example because another process
    /// removed it.
    pub fn start_dir(&self) -> io::Result<StartDir> {
        Ok(self.start_dir_at(&env::current_dir()?))
    }

    /// Finds the start directory for a process that runs in `dir`.
    ///
    /// This is the seam the tests use. A test cannot change the process
    /// directory without a race with each other test in the binary.
    fn start_dir_at(&self, dir: &Path) -> StartDir {
        if self.no_root {
            return StartDir::CurrentDir(dir.to_path_buf());
        }

        match find_git_repo_at(dir) {
            Some(root) => StartDir::RepositoryRoot(root),
            None => StartDir::CurrentDir(dir.to_path_buf()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, Parser};
    use std::fs;

    /// A tool that takes the shared options and nothing else.
    #[derive(Parser)]
    struct Tool {
        #[command(flatten)]
        cleanup: CleanupArgs,
    }

    /// Parses `args` as the command line of [`Tool`].
    fn parse(args: &[&str]) -> CleanupArgs {
        Tool::try_parse_from(std::iter::once("tool").chain(args.iter().copied()))
            .unwrap_or_else(|e| panic!("parse {args:?}: {e}"))
            .cleanup
    }

    #[test]
    fn no_flag_turns_no_option_on() {
        let args = parse(&[]);

        assert!(!args.no_root);
        assert!(!args.dry_run);
        assert!(!args.worktrees);
    }

    #[test]
    fn each_flag_turns_its_own_option_on() {
        assert!(parse(&["--no-root"]).no_root);
        assert!(parse(&["--dry-run"]).dry_run);
        assert!(parse(&["--worktrees"]).worktrees);

        let all = parse(&["--no-root", "--dry-run", "--worktrees"]);
        assert!(all.no_root && all.dry_run && all.worktrees);
    }

    #[test]
    fn the_flag_list_is_the_list_that_clap_builds() {
        let command = Tool::command();
        let built: Vec<(String, String)> = command
            .get_arguments()
            .filter_map(|arg| {
                let long = arg.get_long()?;
                let help = arg.get_help()?;
                Some((format!("--{long}"), help.to_string()))
            })
            .collect();
        let listed: Vec<(String, String)> = FLAG_HELP
            .iter()
            .map(|(flag, help)| ((*flag).to_string(), (*help).to_string()))
            .collect();

        assert_eq!(built, listed);
    }

    /// A temporary directory that holds a `.git` directory, as the root of a
    /// main worktree does, and a subdirectory two levels below that root.
    ///
    /// [`crate::find_git_repo`] reads only the name of the entry, thus the
    /// fixture needs no `git`.
    struct Fixture {
        _dir: tempfile::TempDir,
        root: PathBuf,
        deep: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::Builder::new()
            .prefix("repowalker-start-dir-")
            .tempdir()
            .expect("create a temporary directory");
        let root = dir.path().join("repo");
        let deep = root.join("sub").join("deeper");
        fs::create_dir_all(root.join(".git")).expect("create repo/.git");
        fs::create_dir_all(&deep).expect("create repo/sub/deeper");
        Fixture {
            _dir: dir,
            root,
            deep,
        }
    }

    #[test]
    fn the_walk_starts_from_the_root_of_the_repository_above() {
        let fixture = fixture();

        assert_eq!(
            CleanupArgs::default().start_dir_at(&fixture.deep),
            StartDir::RepositoryRoot(fixture.root.clone())
        );
    }

    #[test]
    fn the_root_of_a_repository_is_its_own_start_directory() {
        let fixture = fixture();

        assert_eq!(
            CleanupArgs::default().start_dir_at(&fixture.root),
            StartDir::RepositoryRoot(fixture.root.clone())
        );
    }

    #[test]
    fn no_root_starts_from_the_current_directory_inside_a_repository() {
        let fixture = fixture();
        let args = CleanupArgs {
            no_root: true,
            ..CleanupArgs::default()
        };

        assert_eq!(
            args.start_dir_at(&fixture.deep),
            StartDir::CurrentDir(fixture.deep.clone())
        );
    }

    #[test]
    fn a_directory_that_no_repository_holds_is_its_own_start_directory() {
        let dir = tempfile::Builder::new()
            .prefix("repowalker-no-repo-")
            .tempdir()
            .expect("create a temporary directory");

        assert_eq!(
            CleanupArgs::default().start_dir_at(dir.path()),
            StartDir::CurrentDir(dir.path().to_path_buf())
        );
    }

    #[test]
    fn the_path_of_a_start_directory_is_the_path_it_holds() {
        let path = PathBuf::from("/some/where");

        assert_eq!(StartDir::RepositoryRoot(path.clone()).path(), path);
        assert_eq!(StartDir::CurrentDir(path.clone()).into_path(), path);
    }
}
