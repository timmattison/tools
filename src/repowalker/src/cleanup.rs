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
//!
//! [`Removals`] is the list of the paths that one run of `nodenuke` or
//! `cdknuke` removes. A dry run and a real run read the same list, thus a dry
//! run names exactly the paths that a real run removes.

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use crate::find_git_repo_at;

/// The line that each cleanup tool prints at the start of a dry run.
pub const DRY_RUN_START: &str = "DRY RUN MODE - no files will be deleted";

/// The line that each cleanup tool prints at the end of a dry run.
pub const DRY_RUN_END: &str =
    "This was a dry run, and nothing changed. To make the changes, run again without --dry-run.";

/// The start of the line that a dry run prints for each path that a real run
/// removes. The tests of the tools read the paths back from these lines.
pub const WOULD_REMOVE: &str = "Would remove: ";

/// The start of the line that a real run prints before it removes a directory.
const REMOVING_DIRECTORY: &str = "Removing directory: ";

/// The start of the line that a real run prints before it removes a file.
const REMOVING_FILE: &str = "Removing file: ";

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
//
// `clap` reads the doc comment above as the description of each tool that
// flattens this struct. The two `None` values come after the doc comment in the
// code that `clap` generates, thus they clear that description again. The tool
// sets its own description after the flattened struct, so the tool keeps it.
#[derive(Debug, Clone, Default, clap::Args)]
#[command(about = None, long_about = None)]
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
        Ok(self.start_dir_at(&env::current_dir()?, None))
    }

    /// Finds the start directory for a process that runs in `dir`.
    ///
    /// This is the seam the tests use. A test cannot change the process
    /// directory without a race with each other test in the binary.
    ///
    /// `ceiling` stops the climb to the git root, as `find_git_repo_at`
    /// describes. A test passes its own temporary directory, so no `.git`
    /// above `$TMPDIR` changes the result. Production passes `None`.
    fn start_dir_at(&self, dir: &Path, ceiling: Option<&Path>) -> StartDir {
        if self.no_root {
            return StartDir::CurrentDir(dir.to_path_buf());
        }

        match find_git_repo_at(dir, ceiling) {
            Some(root) => StartDir::RepositoryRoot(root),
            None => StartDir::CurrentDir(dir.to_path_buf()),
        }
    }
}

/// The kind of a path in [`Removals`], which tells how a real run removes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Directory,
    File,
}

/// One path in [`Removals`].
#[derive(Debug)]
struct Removal {
    path: PathBuf,
    kind: Kind,
}

/// The paths that one run of a cleanup tool removes.
///
/// The tool walks first, and adds each path that it finds. Then
/// [`Removals::apply`] removes each path, or, in a dry run, names each path
/// and removes nothing. Both modes read this one list.
///
/// A real run that removed each path during the walk kept the walker out of
/// it. A dry run removes nothing, thus its walker goes into each directory and
/// finds the paths inside it. So the list adds no path that a listed directory
/// holds: a real run removes that path with the directory.
#[derive(Debug, Default)]
pub struct Removals {
    entries: Vec<Removal>,
}

impl Removals {
    /// An empty list.
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds the directory `path`, which a real run removes with all that it
    /// holds.
    ///
    /// Returns `false`, and adds nothing, when the list already holds `path`
    /// or a directory that holds it. A listed path that `path` holds leaves
    /// the list.
    pub fn add_directory(&mut self, path: &Path) -> bool {
        if self.covers(path) {
            return false;
        }

        self.entries.retain(|entry| !entry.path.starts_with(path));
        self.push(path, Kind::Directory);
        true
    }

    /// Adds the file `path`.
    ///
    /// Returns `false`, and adds nothing, when the list already holds `path`
    /// or a directory that holds it.
    pub fn add_file(&mut self, path: &Path) -> bool {
        if self.covers(path) {
            return false;
        }

        self.push(path, Kind::File);
        true
    }

    /// Tells if a real run already removes `path`: the list holds it, or holds
    /// a directory that holds it.
    ///
    /// [`Path::starts_with`] compares whole components, thus a listed
    /// `node_modules` does not cover a sibling named `node_modules2`. A file
    /// holds no path, thus a listed file covers only itself.
    fn covers(&self, path: &Path) -> bool {
        self.entries
            .iter()
            .any(|entry| path.starts_with(&entry.path))
    }

    fn push(&mut self, path: &Path, kind: Kind) {
        self.entries.push(Removal {
            path: path.to_path_buf(),
            kind,
        });
    }

    /// Tells if the list holds no path.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The listed paths, in the order that they were added.
    pub fn paths(&self) -> impl Iterator<Item = &Path> {
        self.entries.iter().map(|entry| entry.path.as_path())
    }

    /// Removes each listed path, or names each one in a dry run.
    ///
    /// A dry run writes one [`WOULD_REMOVE`] line for each path to `out`, and
    /// removes nothing. A real run writes one line for each path to `out`
    /// before it removes the path. When a removal fails, the run writes the
    /// failure to `err` and continues with the next path.
    ///
    /// # Errors
    ///
    /// Returns an error when a write to `out` or to `err` fails.
    pub fn apply(
        &self,
        dry_run: bool,
        out: &mut impl Write,
        err: &mut impl Write,
    ) -> io::Result<()> {
        for entry in &self.entries {
            let path = &entry.path;

            if dry_run {
                writeln!(out, "{WOULD_REMOVE}{}", path.display())?;
                continue;
            }

            let removed = match entry.kind {
                Kind::Directory => {
                    writeln!(out, "{REMOVING_DIRECTORY}{}", path.display())?;
                    fs::remove_dir_all(path)
                }
                Kind::File => {
                    writeln!(out, "{REMOVING_FILE}{}", path.display())?;
                    fs::remove_file(path)
                }
            };

            if let Err(e) = removed {
                writeln!(err, "Error removing {}: {e}", path.display())?;
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, Parser};
    use std::fs;

    // A tool that takes the shared options and nothing else.
    //
    // The comments on the test tools are not doc comments on purpose. `clap`
    // reads the doc comment of a `Parser` struct as the description of the
    // tool, and that description then hides the one that CleanupArgs gives.
    // The `Cli` struct of each cleanup tool has no doc comment, thus the test
    // tools have none either.
    #[derive(Parser)]
    struct Tool {
        #[command(flatten)]
        cleanup: CleanupArgs,
    }

    /// The description of [`DescribedTool`].
    const TOOL_ABOUT: &str = "Remove the build output of each project";

    // A tool with a description of its own, as each cleanup tool has.
    #[derive(Parser)]
    #[command(about = TOOL_ABOUT)]
    struct DescribedTool {
        #[command(flatten)]
        cleanup: CleanupArgs,
    }

    #[test]
    fn the_shared_options_keep_the_description_of_the_tool() {
        let command = DescribedTool::command();

        assert_eq!(
            command.get_about().map(ToString::to_string).as_deref(),
            Some(TOOL_ABOUT)
        );
        assert_eq!(
            command.get_long_about().map(ToString::to_string),
            None,
            "the doc comment of CleanupArgs must not become the long help of the tool"
        );
    }

    #[test]
    fn the_shared_options_give_no_description_to_a_tool_without_one() {
        let command = Tool::command();

        assert_eq!(command.get_about().map(ToString::to_string), None);
        assert_eq!(command.get_long_about().map(ToString::to_string), None);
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
        ceiling: PathBuf,
        root: PathBuf,
        deep: PathBuf,
    }

    fn fixture() -> Fixture {
        let dir = tempfile::Builder::new()
            .prefix("repowalker-start-dir-")
            .tempdir()
            .expect("create a temporary directory");
        let ceiling = dir.path().to_path_buf();
        let root = dir.path().join("repo");
        let deep = root.join("sub").join("deeper");
        fs::create_dir_all(root.join(".git")).expect("create repo/.git");
        fs::create_dir_all(&deep).expect("create repo/sub/deeper");
        Fixture {
            _dir: dir,
            ceiling,
            root,
            deep,
        }
    }

    #[test]
    fn the_walk_starts_from_the_root_of_the_repository_above() {
        let fixture = fixture();

        assert_eq!(
            CleanupArgs::default().start_dir_at(&fixture.deep, Some(&fixture.ceiling)),
            StartDir::RepositoryRoot(fixture.root.clone())
        );
    }

    #[test]
    fn the_root_of_a_repository_is_its_own_start_directory() {
        let fixture = fixture();

        assert_eq!(
            CleanupArgs::default().start_dir_at(&fixture.root, Some(&fixture.ceiling)),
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
            args.start_dir_at(&fixture.deep, Some(&fixture.ceiling)),
            StartDir::CurrentDir(fixture.deep.clone())
        );
    }

    #[test]
    fn a_directory_that_no_repository_holds_is_its_own_start_directory() {
        let dir = tempfile::Builder::new()
            .prefix("repowalker-no-repo-")
            .tempdir()
            .expect("create a temporary directory");
        // The climb starts below the ceiling. A ceiling equal to the start
        // directory has no effect, as `find_git_repo_at` describes.
        let work = dir.path().join("work");
        fs::create_dir(&work).expect("create work");

        assert_eq!(
            CleanupArgs::default().start_dir_at(&work, Some(dir.path())),
            StartDir::CurrentDir(work.clone())
        );
    }

    #[test]
    fn a_git_entry_above_the_ceiling_is_not_found() {
        let dir = tempfile::Builder::new()
            .prefix("repowalker-ceiling-")
            .tempdir()
            .expect("create a temporary directory");
        let outer = dir.path().join("outer");
        let ceiling = outer.join("ceiling");
        let work = ceiling.join("work");
        fs::create_dir_all(outer.join(".git")).expect("create outer/.git");
        fs::create_dir_all(&work).expect("create outer/ceiling/work");

        assert_eq!(
            CleanupArgs::default().start_dir_at(&work, Some(&ceiling)),
            StartDir::CurrentDir(work.clone())
        );
    }

    #[test]
    fn the_path_of_a_start_directory_is_the_path_it_holds() {
        let path = PathBuf::from("/some/where");

        assert_eq!(StartDir::RepositoryRoot(path.clone()).path(), path);
        assert_eq!(StartDir::CurrentDir(path.clone()).into_path(), path);
    }

    /// The listed paths of `removals`, as a list that an assertion can compare.
    fn listed(removals: &Removals) -> Vec<PathBuf> {
        removals.paths().map(Path::to_path_buf).collect()
    }

    #[test]
    fn a_path_inside_a_listed_directory_is_not_added() {
        let modules = Path::new("/repo/node_modules");
        let mut removals = Removals::new();

        assert!(removals.add_directory(modules));
        assert!(!removals.add_directory(&modules.join("dep").join("node_modules")));
        assert!(!removals.add_file(&modules.join("dep").join("package-lock.json")));
        assert_eq!(listed(&removals), vec![modules.to_path_buf()]);
    }

    #[test]
    fn a_listed_directory_takes_the_place_of_the_paths_it_holds() {
        let modules = Path::new("/repo/node_modules");
        let lock = Path::new("/repo/pnpm-lock.yaml");
        let mut removals = Removals::new();

        assert!(removals.add_file(lock));
        assert!(removals.add_directory(&modules.join("dep").join("node_modules")));
        assert!(removals.add_file(&modules.join("package-lock.json")));
        assert!(removals.add_directory(modules));
        assert_eq!(
            listed(&removals),
            vec![lock.to_path_buf(), modules.to_path_buf()]
        );
    }

    #[test]
    fn a_path_that_is_listed_is_not_added_again() {
        let modules = Path::new("/repo/node_modules");
        let lock = Path::new("/repo/pnpm-lock.yaml");
        let mut removals = Removals::new();

        assert!(removals.add_directory(modules));
        assert!(removals.add_file(lock));
        assert!(!removals.add_directory(modules));
        assert!(!removals.add_file(lock));
        assert_eq!(
            listed(&removals),
            vec![modules.to_path_buf(), lock.to_path_buf()]
        );
    }

    #[test]
    fn a_sibling_whose_name_starts_with_a_listed_name_is_added() {
        let modules = Path::new("/repo/node_modules");
        let sibling = Path::new("/repo/node_modules2/pnpm-lock.yaml");
        let mut removals = Removals::new();

        assert!(removals.add_directory(modules));
        assert!(removals.add_file(sibling));
        assert_eq!(
            listed(&removals),
            vec![modules.to_path_buf(), sibling.to_path_buf()]
        );
    }

    #[test]
    fn a_new_list_is_empty() {
        let mut removals = Removals::new();
        assert!(removals.is_empty());

        removals.add_file(Path::new("/repo/pnpm-lock.yaml"));
        assert!(!removals.is_empty());
    }

    /// A temporary tree with a directory to remove, a file inside that
    /// directory, a file to remove beside it, and a file that no run removes.
    struct Tree {
        dir: tempfile::TempDir,
        modules: PathBuf,
        inner: PathBuf,
        lock: PathBuf,
        keep: PathBuf,
    }

    fn tree() -> Tree {
        let dir = tempfile::Builder::new()
            .prefix("repowalker-removals-")
            .tempdir()
            .expect("create a temporary directory");
        let modules = dir.path().join("node_modules");
        let inner = modules.join("dep").join("package-lock.json");
        let lock = dir.path().join("pnpm-lock.yaml");
        let keep = dir.path().join("package.json");
        fs::create_dir_all(modules.join("dep")).expect("create node_modules/dep");
        for file in [&inner, &lock, &keep] {
            fs::write(file, "{}\n").unwrap_or_else(|e| panic!("write {}: {e}", file.display()));
        }
        Tree {
            dir,
            modules,
            inner,
            lock,
            keep,
        }
    }

    /// The list that a walk of [`tree`] makes: the directory, then the file
    /// beside it.
    fn removals_of(tree: &Tree) -> Removals {
        let mut removals = Removals::new();
        removals.add_directory(&tree.modules);
        removals.add_file(&tree.lock);
        removals
    }

    /// Applies `removals`, and gives back what the run wrote to `out` and to
    /// `err`.
    fn apply(removals: &Removals, dry_run: bool) -> (String, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        removals
            .apply(dry_run, &mut out, &mut err)
            .expect("a write to a Vec does not fail");
        (
            String::from_utf8(out).expect("the output is UTF-8"),
            String::from_utf8(err).expect("the errors are UTF-8"),
        )
    }

    #[test]
    fn a_dry_run_names_each_path_and_removes_nothing() {
        let tree = tree();

        let (out, err) = apply(&removals_of(&tree), true);

        assert_eq!(
            out,
            format!(
                "{WOULD_REMOVE}{}\n{WOULD_REMOVE}{}\n",
                tree.modules.display(),
                tree.lock.display()
            )
        );
        assert_eq!(err, "");
        for path in [&tree.modules, &tree.inner, &tree.lock, &tree.keep] {
            assert!(path.exists(), "{} must stay", path.display());
        }
    }

    #[test]
    fn a_real_run_removes_each_path_and_names_it() {
        let tree = tree();

        let (out, err) = apply(&removals_of(&tree), false);

        assert_eq!(
            out,
            format!(
                "{REMOVING_DIRECTORY}{}\n{REMOVING_FILE}{}\n",
                tree.modules.display(),
                tree.lock.display()
            )
        );
        assert_eq!(err, "");
        assert!(!tree.modules.exists(), "the directory is gone");
        assert!(!tree.lock.exists(), "the file is gone");
        assert!(tree.keep.exists(), "the file that is not listed stays");
    }

    #[test]
    fn a_real_run_continues_after_a_removal_that_fails() {
        let tree = tree();
        let missing = tree.dir.path().join("missing.json");
        let mut removals = Removals::new();
        removals.add_file(&missing);
        removals.add_file(&tree.lock);

        let (out, err) = apply(&removals, false);

        assert_eq!(out.lines().count(), 2, "one line for each path: {out}");
        assert!(
            err.contains(&missing.display().to_string()),
            "the failure names the path: {err}"
        );
        assert!(!tree.lock.exists(), "the run continues after the failure");
    }
}
