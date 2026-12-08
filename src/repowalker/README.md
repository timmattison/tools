# repowalker

A shared Rust library for walking repository directories with intelligent filtering and gitignore support.

## Features

- **Git repository detection**: Find the root of a git repository from any subdirectory
- **Git worktree detection**: Identify and optionally skip git worktree directories
- **Gitignore support**: Respect `.gitignore`, `.git/info/exclude`, and global git ignore files
- **Configurable filtering**: Skip node_modules, hidden files, and other patterns
- **Dual API**: Use either `walkdir` or `ignore` crate backends depending on your needs

## Usage

```rust
use repowalker::{find_git_repo, RepoWalker};

// Find the git repository root
let repo_root = find_git_repo().expect("Not in a git repository");

// Create a walker with default settings
let walker = RepoWalker::new(repo_root)
    .respect_gitignore(true)
    .skip_node_modules(true)
    .skip_worktrees(true);

// Walk using the ignore crate (respects gitignore)
for entry in walker.walk_with_ignore() {
    println!("Found: {}", entry.path().display());
}

// Or walk using walkdir (doesn't respect gitignore but simpler)
for entry in walker.walk_with_walkdir() {
    println!("Found: {}", entry.path().display());
}
```

## Child Repositories

A container repository keeps other repositories one level below it. Each of
these is a child repository. `child_repositories(dir)` finds them.

A child repository is a directory one level below `dir` that holds a `.git`
entry. The entry is a `.git` directory for a main worktree, or a `.git` file for
a linked worktree. `holds_git_entry(dir)` tells if a directory holds one. It
follows a symbolic link.

The search does not go below the first level. A child of a child is not a
child. The result is sorted by path. A directory that does not exist, or that
the function cannot read, has no children.

```rust
use repowalker::{child_repositories, holds_git_entry};
use std::path::Path;

let container = Path::new("/code/workspace");
if holds_git_entry(container) {
    for child in child_repositories(container) {
        println!("Child: {}", child.display());
    }
}
```

`cwt` and `nwt` both call these functions, so the two tools use one definition
of a child.

## Cleanup Options (feature `cli`)

The cleanup tools `rr`, `nodenuke` and `cdknuke` share one option set. Each
tool once kept its own copy of the options and of the code that finds the start
directory, and the copies drifted. The module `cleanup` holds the one copy.

Turn the feature `cli` on to get the module. The feature keeps `clap` out of the
other users of `repowalker`:

```toml
repowalker = { workspace = true, features = ["cli"] }
```

`CleanupArgs` is a `clap::Args` struct with three options. Each tool takes it
with `#[command(flatten)]`, thus each option has the same long name, the same
help text and the same behavior in each tool:

- `--no-root` starts from the current directory, and not from the root of the
  git repository.
- `--dry-run` names each path that a real run cleans, and changes nothing.
- `--worktrees` goes into the linked git worktrees below the start directory.

```rust
use clap::Parser;
use repowalker::cleanup::{CleanupArgs, StartDir, DRY_RUN_END, DRY_RUN_START};

#[derive(Parser)]
struct Cli {
    #[command(flatten)]
    cleanup: CleanupArgs,
}

let cli = Cli::parse();
let start_dir = cli.cleanup.start_dir()?;
if let StartDir::RepositoryRoot(root) = &start_dir {
    println!("Found git repository, changing to root: {}", root.display());
}
if cli.cleanup.dry_run {
    println!("{DRY_RUN_START}");
}
```

- `CleanupArgs::start_dir()` gives the directory where the walk starts. With
  `--no-root`, it is the current directory. Else it is the root of the git
  repository that holds the current directory, or the current directory when
  no repository holds it. The `StartDir` value tells which, and each tool
  prints its own lines.
- `DRY_RUN_START` and `DRY_RUN_END` are the first and the last line of a dry
  run. All three tools print them.
- `FLAG_HELP` lists each long flag with its help text. The help test of each
  tool reads it, and a unit test holds it equal to what `clap` builds.

`Removals` is the list of the paths that one run of `nodenuke` or `cdknuke`
removes. The tool walks first and adds each path that it finds, with
`add_directory` or `add_file`. Then `apply` removes each path, or, in a dry run,
prints one `Would remove: <path>` line for each path and removes nothing. A path
inside a listed directory is not added, because a real run removes it with that
directory. Thus a dry run, which walks into each directory that it does not
remove, names exactly the paths that a real run removes.

## Configuration Options

- `skip_node_modules(bool)`: Skip node_modules directories (default: true)
- `skip_worktrees(bool)`: Skip git worktree directories except the root (default: true)
- `respect_gitignore(bool)`: Respect gitignore files when using `walk_with_ignore()` (default: true)
- `include_hidden(bool)`: Include hidden files and directories (default: false)

## Used By

This library is used by several tools in this repository:
- `cwt`: Find the child repositories of a container, to list their worktrees
  with the worktrees of the container
- `nwt`: Find the child repositories of a container, to link them into each new
  worktree of the container
- `goup`: Update Go dependencies across a repository
- `polish`: Update Rust crate dependencies across a repository
- `nodeup`: Update Node.js dependencies across a repository
- `rr`, `nodenuke` and `cdknuke`: Walk a repository to clean it, with the
  shared options of the feature `cli`

## Dependencies

- `walkdir`: For basic directory traversal
- `ignore`: For gitignore-aware directory traversal
- `clap`: For `CleanupArgs`, only with the feature `cli`