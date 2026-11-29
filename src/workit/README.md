# workit

- Builds a Cargo workspace manifest out of a directory tree. It walks the tree, finds every
  `Cargo.toml` that declares a package and no workspace of its own, and writes those directories
  into the `[workspace]` members list — rewriting the members of a manifest that is already there
  and leaving the rest of it alone, and naming on stderr every member the walk did not find
  before that rewrite drops it. The manifest lands beside the tree that was scanned, so
  `workit --path ~/code/other` writes `~/code/other/Cargo.toml` and never touches the directory
  the run was started from; `--output` names a file of its own instead. A member is written
  relative to the directory that holds the manifest, because that is the directory cargo resolves
  a member against, so `--output` decides what the members read. A package in that directory
  itself is written as `.`, which is what cargo calls it. Cargo holds a member only where
  that manifest sits above the member on the file system, and it refuses an absolute path and a
  `../` path alike, so `--output` has to name a file at or above the tree that was scanned. A run
  that meets a package the manifest directory does not hold refuses, names every such package,
  and writes nothing — it used to write those packages as absolute paths, and no checkout could
  load the manifest that came out, not even the one that wrote it. The one file left out of the members
  list is the manifest the run writes, because no workspace holds itself: a package at the
  search path is a member of a manifest that lands elsewhere. Two packages that share a name are
  refused rather than written, with the paths that hold each one, because a workspace cannot
  carry the same package name twice — the report is ordered by package name and by path, so two
  runs over one tree read the same. A directory named `target` or `node_modules` stays out of
  the walk, and so does a package inside a git worktree that lies *below* the search path, which
  is a second checkout of packages the repository already holds — where the search path itself
  sits is never matched, so a run from inside a worktree still finds every package under it, and
  a run that found packages and then filtered every one of them out says so and names
  `--include-worktrees`. A package under a nested repository of its own is not a second checkout
  and stays in, also when its git directory lies elsewhere, as after
  `git init --separate-git-dir`, and also when its `.git` file names no git directory, at
  which git itself stops. A package in a submodule goes with the checkout that holds the submodule: it
  stays in under the main checkout, and it is left out under a worktree below the search path. An exclusion names a whole directory below the search path, so
  `targets` and `node_modules_backup` stay in, and the search path itself is never matched
  against the list — `workit --path ~/code/target/myproj` searches that tree like any other. An
  entry it cannot use — a directory whose mode keeps it out, a `Cargo.toml` nobody can parse, a
  package that states no name — is named on stderr and skipped rather than ending the walk, and
  the number skipped is stated once at the end; the packages it did find are still the answer. A
  package with no name never reaches the members list, because cargo refuses a whole workspace
  that lists one — it used to be written in like any other, and the run reported a workspace cargo
  loads no part of. A run that skipped something and has no package left to list never answered
  the question it was asked, so that one fails instead of reporting an empty tree.
- Usage: `workit`, `workit --path ~/code/tools` (writes `~/code/tools/Cargo.toml`),
  `workit --path packages --output Cargo.toml` (scans `packages/` and writes the manifest above
  it, so every member reads `packages/<name>`),
  `workit --dry-run` (prints the manifest it would write and touches nothing),
  `workit --exclude vendor`, `workit --include-worktrees`,
  `workit --no-default-excludes`.
- To install: `cargo install --git https://github.com/timmattison/tools workit`
