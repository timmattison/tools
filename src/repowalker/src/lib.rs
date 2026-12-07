use ignore::WalkBuilder;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use walkdir::{DirEntry, WalkDir};

#[cfg(feature = "cli")]
pub mod cleanup;

/// Walks the file system upward from the current directory for a `.git` entry.
///
/// This stays a file system walk on purpose, and a caller that wants git's own
/// answer calls [`find_repo_context`] instead.
///
/// The tools that read this result walk the path it names, and most of them
/// delete or rewrite files below it. Blindness to a detached git directory is
/// the safe answer for all of them. In that layout the work tree is `$HOME`, so
/// a walk that finds the repository hands them `$HOME` to work inside.
/// `gitnuke`, `repotidy`, `polish`, `reposize`, `goup` and `glo` stop when this
/// function answers `None`. `nodenuke`, `cdknuke`, `rr` and `nodeup` do not
/// stop. They fall back to the directory they run in and scan there, so their
/// safety comes from that scan root and not from the `None` itself.
pub fn find_git_repo() -> Option<PathBuf> {
    find_git_repo_at(&env::current_dir().ok()?, None)
}

/// Walks the file system upward from `dir` for a `.git` entry, as
/// [`find_git_repo`] does from the current directory.
///
/// This is the seam that the tests of the `cli` feature use. A test cannot
/// change the process directory without a race with each other test in the
/// binary.
///
/// `ceiling` lets a test stop the climb at its own temporary directory, so a
/// `.git` above `$TMPDIR` cannot change the result. It works as
/// `GIT_CEILING_DIRECTORIES` does for git: the climb always checks `dir`, and
/// it never moves up into `ceiling` or past it. A `ceiling` that is not an
/// ancestor of `dir` has no effect. Each production caller passes `None`.
fn find_git_repo_at(dir: &Path, ceiling: Option<&Path>) -> Option<PathBuf> {
    let mut current_dir = dir.to_path_buf();

    loop {
        if holds_git_entry(&current_dir) {
            return Some(current_dir);
        }

        if !current_dir.pop() {
            return None;
        }

        if ceiling == Some(current_dir.as_path()) {
            return None;
        }
    }
}

pub fn is_git_worktree(dir: &Path) -> bool {
    let git_path = dir.join(".git");

    if git_path.is_file() {
        if let Ok(content) = fs::read_to_string(&git_path) {
            return content.trim().starts_with("gitdir:");
        }
    }

    false
}

/// The name of the entry that git puts at the root of a checkout.
const GIT_ENTRY: &str = ".git";

/// Tells if `dir` holds a `.git` entry.
///
/// Git puts a `.git` directory at the root of a main worktree and a `.git` file
/// at the root of a linked worktree. So this function examines only the name,
/// and not the type of the entry. It follows a symbolic link, thus a link named
/// `.git` counts when its target exists.
///
/// [`child_repositories`] applies this test to each directory below the one it
/// reads. `cwt` also applies it to find the repository above a checkout.
pub fn holds_git_entry(dir: &Path) -> bool {
    dir.join(GIT_ENTRY).exists()
}

/// Finds the child repositories of `dir`.
///
/// A child repository is a directory one level below `dir` that holds a `.git`
/// entry, as [`holds_git_entry`] tells it. A main worktree and a linked worktree
/// are both children. A directory without a `.git` entry is not a child, and a
/// file is not a child.
///
/// The search does not go below the first level. A child of a child is not a
/// child of `dir`, and it is not in the result.
///
/// The result is sorted by path. When `dir` does not exist, or the function
/// cannot read it, the result is empty.
///
/// `cwt` and `nwt` both call this function, so the two tools use one definition
/// of a child. `cwt` lists the worktrees of each child with the worktrees of the
/// parent. `nwt` links each child into a new worktree of the parent.
pub fn child_repositories(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut children: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir() && holds_git_entry(path))
        .collect();
    children.sort();
    children
}

/// Finds the root of the main git repository, even when called from a worktree.
///
/// Unlike `find_git_repo()` which returns the current worktree directory if inside one,
/// this function always returns the path to the main repository (where `.git` is a directory,
/// not a file).
///
/// Uses `git rev-parse --git-common-dir` to find the common git directory, which points
/// to the main repository's `.git` directory for both worktrees and the main repo.
pub fn find_main_repo() -> Option<PathBuf> {
    let git_dir = find_git_repo()?;
    let git_path = git_dir.join(".git");

    if git_path.is_dir() {
        // Already in the main repo
        return Some(git_dir);
    }

    // We're in a worktree - use git to find the common directory
    let output = childenv::command("git")
        .args(["rev-parse", "--git-common-dir"])
        .current_dir(&git_dir)
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    // Output is like: /path/to/main-repo/.git (usually absolute, but can be relative)
    let common_dir = String::from_utf8(output.stdout).ok()?.trim().to_string();
    let common_path = PathBuf::from(&common_dir);

    // Handle both absolute and relative paths from git rev-parse.
    // In practice, --git-common-dir returns absolute paths from worktrees because the
    // worktree's .git file contains an absolute gitdir: reference. However, git doesn't
    // guarantee this, so we handle relative paths defensively by joining with git_dir.
    let common_path = if common_path.is_absolute() {
        common_path
    } else {
        git_dir.join(&common_path)
    };

    // The parent of the .git directory is the repo root
    common_path.parent().map(|p| p.to_path_buf())
}

/// What git says about the repository a directory belongs to.
///
/// Every field comes from git, so the answer holds for a layout no file system
/// walk can read. The one that matters is a detached git directory, which is
/// how `yadm` keeps a directory of dotfiles: the git directory is
/// `~/.local/share/yadm/repo.git`, the work tree is `$HOME`, and no `.git`
/// entry exists anywhere for a walk to find.
///
/// The work tree is deliberately absent from this interface. In that layout it
/// is `$HOME`, and a caller that walks and deletes must never receive it.
#[derive(Debug, Clone)]
pub struct RepoContext {
    checkout: PathBuf,
    main_worktree: PathBuf,
}

impl RepoContext {
    /// The root of the checkout the directory is in.
    ///
    /// This is the linked worktree when the directory is in one. Otherwise it
    /// is the main worktree, which git names as the git directory itself when
    /// the git directory is detached.
    pub fn checkout(&self) -> &Path {
        &self.checkout
    }

    /// The main worktree, as `git worktree list --porcelain` names it.
    ///
    /// Git builds that name from the common git directory with a trailing
    /// `/.git` removed. A detached git directory carries no such suffix, so the
    /// main worktree of a `yadm` repository is the git directory itself.
    pub fn main_worktree(&self) -> &Path {
        &self.main_worktree
    }
}

/// Asks git which repository the process's current directory belongs to.
///
/// Returns `None` when the directory is in no repository, or when git cannot
/// answer.
pub fn find_repo_context() -> Option<RepoContext> {
    find_repo_context_at(&env::current_dir().ok()?)
}

/// Asks git which repository `dir` belongs to.
///
/// This is the seam the tests use. A test cannot change the process directory
/// without racing every other test in the binary.
///
/// Returns `None` when `dir` is in no repository, or when git cannot answer.
pub fn find_repo_context_at(dir: &Path) -> Option<RepoContext> {
    // Two lines out, and never `--show-toplevel` beside them. A bare repository
    // has no work tree, so it fails that request and takes the whole command
    // down with it. This pair answers for a bare repository, and the answer is
    // that the two directories are the same one.
    let directories = git_stdout(dir, &["rev-parse", "--git-dir", "--git-common-dir"])?;
    let mut directories = directories.lines();
    let git_dir = resolve_against(dir, directories.next()?)?;
    let common_dir = resolve_against(dir, directories.next()?)?;

    // A linked worktree keeps a git directory of its own, under
    // `worktrees/<name>` of the common one. Every other directory - the main
    // worktree, the git directory itself, a bare repository - reports the same
    // directory twice.
    let in_a_linked_worktree = git_dir != common_dir;

    let main_worktree = PathBuf::from(
        git_stdout(dir, &["worktree", "list", "--porcelain"])?
            .lines()
            .find_map(|line| line.strip_prefix(WORKTREE_LINE_PREFIX))?,
    );

    let checkout = if in_a_linked_worktree {
        PathBuf::from(git_stdout(dir, &["rev-parse", "--show-toplevel"])?.trim())
    } else {
        main_worktree.clone()
    };

    Some(RepoContext {
        checkout,
        main_worktree,
    })
}

/// The prefix of the line that names a worktree in `git worktree list
/// --porcelain`. The first such line names the main worktree.
const WORKTREE_LINE_PREFIX: &str = "worktree ";

/// Read one path out of `git rev-parse` as the directory git ran in reads it.
///
/// Git mixes the two forms in one answer, and the mixture is the trap. Standing
/// in a subdirectory of a normal repository, `--git-dir` comes back absolute as
/// `/repo/.git` while `--git-common-dir` comes back relative as `../../.git`.
/// The two name one directory and read as two, which turns every subdirectory
/// of a main worktree into a linked worktree.
///
/// So a relative path joins the directory git ran in, and both paths resolve
/// before anything compares them.
fn resolve_against(dir: &Path, path: &str) -> Option<PathBuf> {
    let path = Path::new(path.trim());
    let path = if path.is_absolute() {
        path.to_path_buf()
    } else {
        dir.join(path)
    };

    fs::canonicalize(path).ok()
}

/// Run git in `dir` and hand back its standard output, or `None` when git
/// cannot be spawned or exits non-zero.
fn git_stdout(dir: &Path, args: &[&str]) -> Option<String> {
    let mut command = childenv::command("git");
    let output = command.args(args).current_dir(dir).output().ok()?;

    if !output.status.success() {
        return None;
    }

    String::from_utf8(output.stdout).ok()
}

pub struct RepoWalker {
    root: PathBuf,
    skip_node_modules: bool,
    skip_worktrees: bool,
    respect_gitignore: bool,
    include_hidden: bool,
}

impl RepoWalker {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            skip_node_modules: true,
            skip_worktrees: true,
            respect_gitignore: true,
            include_hidden: false,
        }
    }

    pub fn skip_node_modules(mut self, skip: bool) -> Self {
        self.skip_node_modules = skip;
        self
    }

    pub fn skip_worktrees(mut self, skip: bool) -> Self {
        self.skip_worktrees = skip;
        self
    }

    pub fn respect_gitignore(mut self, respect: bool) -> Self {
        self.respect_gitignore = respect;
        self
    }

    pub fn include_hidden(mut self, include: bool) -> Self {
        self.include_hidden = include;
        self
    }

    pub fn walk_with_walkdir(&self) -> impl Iterator<Item = DirEntry> {
        let root = self.root.clone();
        let skip_node_modules = self.skip_node_modules;
        let skip_worktrees = self.skip_worktrees;

        WalkDir::new(&self.root)
            .into_iter()
            .filter_entry(move |e| {
                if skip_node_modules && e.file_name() == "node_modules" {
                    return false;
                }

                if skip_worktrees
                    && e.file_type().is_dir()
                    && is_git_worktree(e.path())
                    && e.path() != root
                {
                    println!("Skipping git worktree directory: {}", e.path().display());
                    return false;
                }

                true
            })
            .filter_map(|e| e.ok())
    }

    pub fn walk_with_ignore(&self) -> impl Iterator<Item = ignore::DirEntry> + '_ {
        let mut builder = WalkBuilder::new(&self.root);

        builder
            .git_ignore(self.respect_gitignore)
            .git_global(self.respect_gitignore)
            .git_exclude(self.respect_gitignore)
            .hidden(!self.include_hidden);

        if self.skip_node_modules {
            builder.filter_entry(move |entry| entry.file_name() != "node_modules");
        }

        if self.skip_worktrees {
            let root = self.root.clone();
            builder.filter_entry(move |entry| {
                if entry.file_type().is_some_and(|ft| ft.is_dir())
                    && is_git_worktree(entry.path())
                    && entry.path() != root
                {
                    println!(
                        "Skipping git worktree directory: {}",
                        entry.path().display()
                    );
                    return false;
                }
                true
            });
        }

        builder.build().filter_map(|e| e.ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitscratch::testing::{DetachedGitDirRepo, TestRepo};

    /// Resolve a path before an assertion reads it. Git hands back a resolved
    /// path, and a fixture lives under a temporary directory that macOS reaches
    /// through a symbolic link: `/var` resolves to `/private/var`.
    fn canonical(path: &Path) -> PathBuf {
        fs::canonicalize(path).unwrap_or_else(|e| panic!("canonicalize {}: {e}", path.display()))
    }

    /// Build a repository with one commit, so `git worktree list` has a HEAD to
    /// report and a later worktree has a commit to branch from.
    fn repo_with_one_commit() -> TestRepo {
        let repo = TestRepo::init();
        repo.commit_file("tracked.txt", "the file\n", "base");
        repo
    }

    #[test]
    fn a_nested_detached_git_directory_is_its_own_checkout() {
        let repo = DetachedGitDirRepo::nested();

        let context = find_repo_context_at(repo.git_dir()).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(repo.git_dir()));
        assert_eq!(
            canonical(context.main_worktree()),
            canonical(repo.git_dir())
        );
    }

    #[test]
    fn a_detached_git_directory_beside_its_work_tree_is_its_own_checkout() {
        let repo = DetachedGitDirRepo::beside();

        let context = find_repo_context_at(repo.git_dir()).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(repo.git_dir()));
        assert_eq!(
            canonical(context.main_worktree()),
            canonical(repo.git_dir())
        );
    }

    #[test]
    fn a_normal_repository_root_is_its_own_checkout() {
        let repo = repo_with_one_commit();

        let context = find_repo_context_at(repo.path()).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(repo.path()));
        assert_eq!(canonical(context.main_worktree()), canonical(repo.path()));
    }

    #[test]
    fn a_subdirectory_belongs_to_the_repository_above_it() {
        let repo = repo_with_one_commit();
        let deep = repo.path().join("sub").join("deeper");
        fs::create_dir_all(&deep).expect("create the subdirectory");

        let context = find_repo_context_at(&deep).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(repo.path()));
        assert_eq!(canonical(context.main_worktree()), canonical(repo.path()));
    }

    #[test]
    fn a_linked_worktree_of_a_nested_detached_repository_is_its_own_checkout() {
        let repo = DetachedGitDirRepo::nested();
        let worktree = repo.add_worktree(&repo.git_dir().join("wt-a"), "wt-a-branch");

        let context = find_repo_context_at(&worktree).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(&worktree));
        assert_eq!(
            canonical(context.main_worktree()),
            canonical(repo.git_dir())
        );
    }

    #[test]
    fn a_linked_worktree_of_a_beside_detached_repository_is_its_own_checkout() {
        let repo = DetachedGitDirRepo::beside();
        let worktree = repo.add_worktree(&repo.git_dir().join("wt-a"), "wt-a-branch");

        let context = find_repo_context_at(&worktree).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(&worktree));
        assert_eq!(
            canonical(context.main_worktree()),
            canonical(repo.git_dir())
        );
    }

    #[test]
    fn a_linked_worktree_of_a_normal_repository_is_its_own_checkout() {
        let repo = repo_with_one_commit();
        repo.branch("side");
        repo.checkout("main");
        let worktree = repo.add_worktree("side");

        let context = find_repo_context_at(&worktree).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(&worktree));
        assert_eq!(canonical(context.main_worktree()), canonical(repo.path()));
    }

    #[test]
    fn a_subdirectory_of_a_linked_worktree_belongs_to_that_worktree() {
        let repo = repo_with_one_commit();
        repo.branch("side");
        repo.checkout("main");
        let worktree = repo.add_worktree("side");
        let deep = worktree.join("sub").join("deeper");
        fs::create_dir_all(&deep).expect("create the subdirectory");

        let context = find_repo_context_at(&deep).expect("git knows this repository");

        assert_eq!(canonical(context.checkout()), canonical(&worktree));
        assert_eq!(canonical(context.main_worktree()), canonical(repo.path()));
    }

    #[test]
    fn the_current_directory_answers_the_same_as_a_directory_named_by_hand() {
        let here = env::current_dir().expect("read the current directory");
        let named = find_repo_context_at(&here).expect("the tests run inside a git repository");

        let current = find_repo_context().expect("the tests run inside a git repository");

        assert_eq!(current.checkout(), named.checkout());
        assert_eq!(current.main_worktree(), named.main_worktree());
    }

    #[test]
    fn a_directory_that_is_no_repository_has_no_context() {
        let dir = tempfile::TempDir::new().expect("create temp dir");

        assert!(find_repo_context_at(dir.path()).is_none());
    }

    /// The name of the entry that marks a checkout. The tests write it out, so
    /// a wrong name in the code under test makes them fail.
    const DOT_GIT: &str = ".git";

    /// Builds a container directory that holds each kind of entry the child
    /// rule must tell apart:
    ///
    /// - `alpha` holds a `.git` file, as a linked worktree does.
    /// - `beta` holds a `.git` directory, as a main worktree does.
    /// - `plain` is a directory without a `.git` entry.
    /// - `file.txt` is a file.
    /// - `alpha/grandchild` holds a `.git` directory. It is a child of a child.
    fn container() -> tempfile::TempDir {
        let dir = tempfile::TempDir::new().expect("create temp dir");
        let root = dir.path();

        fs::create_dir_all(root.join("beta").join(DOT_GIT)).expect("create beta/.git");
        fs::create_dir_all(root.join("alpha").join("grandchild").join(DOT_GIT))
            .expect("create alpha/grandchild/.git");
        fs::write(root.join("alpha").join(DOT_GIT), "gitdir: /nowhere\n")
            .expect("write alpha/.git");
        fs::create_dir_all(root.join("plain")).expect("create plain");
        fs::write(root.join("file.txt"), "not a directory\n").expect("write file.txt");

        dir
    }

    #[test]
    fn the_children_are_the_directories_one_level_down_that_hold_a_git_entry() {
        let dir = container();
        let root = dir.path();

        // `plain` and `file.txt` hold no `.git` entry. `alpha/grandchild` is a
        // child of a child. So only `alpha` and `beta` are children, in path
        // order.
        assert_eq!(
            child_repositories(root),
            vec![root.join("alpha"), root.join("beta")]
        );
    }

    #[test]
    fn a_directory_that_does_not_exist_has_no_children() {
        let dir = tempfile::TempDir::new().expect("create temp dir");

        assert!(child_repositories(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn a_git_directory_and_a_git_file_are_both_git_entries() {
        let dir = container();
        let root = dir.path();

        assert!(holds_git_entry(&root.join("alpha")), "a .git file counts");
        assert!(
            holds_git_entry(&root.join("beta")),
            "a .git directory counts"
        );
        assert!(
            !holds_git_entry(&root.join("plain")),
            "a directory without a .git entry does not count"
        );
    }

    #[test]
    fn test_find_git_repo() {
        let path = find_git_repo().expect("Tests should run within a git repository");
        assert!(path.join(".git").exists());
    }

    #[test]
    fn test_find_main_repo() {
        let path = find_main_repo().expect("Tests should run within a git repository");
        assert!(
            path.join(".git").is_dir(),
            "Main repo should have .git directory, not file"
        );
    }
}
