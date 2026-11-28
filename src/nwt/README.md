# nwt (new worktree)

- New Worktree - Creates a new git worktree with a randomly generated Docker-style name
  (e.g., "absurd-rock", "zesty-penguin"). Supports config files (~/.nwt.toml), custom branch
  names, checking out existing refs, running commands after creation, and sparse worktrees
  without a heavy tracked directory (`--sparse-exclude`). Worktrees are created in a
  `{repo-name}-worktrees` directory alongside the repository. In a container repository,
  nwt links each child repository of the main worktree into the new worktree.
- To install: `cargo install --git https://github.com/timmattison/tools nwt`

Creates a new git worktree with a randomly generated Docker-style name (e.g., "absurd-rock", "zesty-penguin").

## Basic Usage

```bash
nwt                           # Create worktree with random name
nwt -b feature-branch         # Create with specific branch name
nwt -c main                   # Check out existing ref
nwt --run "pnpm install"      # Run command after creation
nwt --sparse-exclude assets   # Leave the tracked directory assets/ out
```

## Options

- `-b, --branch <NAME>`: Create worktree with specific branch name instead of random name. When no local branch of that name exists and the clone has a remote branch of that name, the new branch starts at the remote branch and tracks it. Run `git fetch` first (see Remote branches below)
- `--random-directory`: Use a random directory name even when `--branch` is given (by default the branch name doubles as the directory name)
- `-c, --checkout <REF>`: Check out an existing branch/tag/commit instead of creating a new branch
- `--run <COMMAND>`: Run a command in the new worktree after creation
- `--no-copy-env`: Skip copying untracked `.env` files from the main worktree into the new one
- `--no-link-children`: Do not link the child repositories of the main worktree into the new worktree. By default, nwt links each child that git ignores in the new worktree, as a symlink to the child in the main worktree. `link_children = false` in `~/.nwt.toml` turns the links off by default (see Child Repository Links below)
- `--no-bootstrap-hooks`: Skip the package-manager install that regenerates git hooks (see Hook Bootstrap below)
- `--sparse-exclude <DIR>`: Make the new worktree a sparse checkout without the tracked directory `<DIR>`, a path relative to the root of the repository. Use the flag one time for each directory. Only the new worktree is sparse, and `git sparse-checkout disable` in it writes the directories back. nwt refuses a `<DIR>` that git does not track as a directory at the ref, with exit code 15, before it makes anything (see Sparse worktrees below)
- `--shell-setup`: Install shell integration for auto-cd into new worktrees (conflicts with all other flags)
- `-q, --quiet`: Suppress non-error messages

## Config File

Create `~/.nwt.toml` to set defaults:

```toml
# Default branch name (optional)
branch = "feature"

# Or default ref to checkout (optional, conflicts with branch)
checkout = "main"

# Default command to run after creation
run = "pnpm install"

# Suppress output by default
quiet = false

# Copy untracked .env files into new worktrees (default true)
copy_env = true

# Link each child repository of the main worktree into new worktrees (default true)
link_children = true

# Run the package manager's install to regenerate git hooks (default true)
bootstrap_hooks = true
```

## Where worktrees go

By default, a new worktree lands in `{repo-name}-worktrees`, beside the main worktree of the repository. A repository at `~/code/tools` therefore gets `~/code/tools-worktrees`.

Some repositories keep the git directory apart from the work tree, which is what `yadm` does with a directory of dotfiles: the git directory is `~/.local/share/yadm/repo.git` and the work tree is `$HOME`. Git names the git directory itself as the main worktree of such a repository, so the default becomes `~/.local/share/yadm/repo.git-worktrees`, beside the git directory.

A repository states a different answer with the `nwt.worktreesDir` git configuration key:

```bash
git config nwt.worktreesDir '/data/worktrees'   # an absolute path
git config nwt.worktreesDir '~/worktrees'       # git expands the tilde
git config nwt.worktreesDir 'worktrees'         # relative to the main worktree
```

Three rules govern the value:

- Git expands a leading `~` or `~user` into a home directory, because nwt reads the key with `--type=path`. The quotation marks above keep the tilde for git, since a shell expands one that it sees. A git configuration value gets no shell expansion of its own.
- A **relative** value is relative to the **main worktree** of the repository, never to the directory you run `nwt` in. A repository therefore keeps its worktrees in one place, whichever of its worktrees you start from.
- An **empty** value names no directory, and git refuses a value it cannot read, such as the home directory of a user who does not exist. nwt prints an error naming the key, stops with exit code 12, and creates nothing. It never falls back to the default, because a silent fall back hides the mistake and puts the worktree somewhere you did not name.

nwt reads the key with `git config --get`, which reads every scope. The answer can therefore come from the repository's own configuration, from `~/.gitconfig`, or from the system configuration. The repository's own configuration is the place for it: it travels with the repository, and `yadm` already tracks that file.

## Remote branches

A run that makes a new branch first looks for a remote branch of that name. The name comes from `-b <name>`, from the shorthand `-b 33` (branch `issue-33`), or from `branch` in `~/.nwt.toml`. nwt finds it with the rules of `git checkout`. A remote holds the branch when a fetch refspec of that remote maps `refs/heads/<name>` to a ref that the clone holds. With the default refspec, that ref is `refs/remotes/<remote>/<name>`.

| Remotes that hold the branch | What nwt does |
|---|---|
| One | The new branch starts at that remote branch, and it tracks it |
| More than one, and `checkout.defaultRemote` names the remote of one of them | The new branch starts at the branch of that remote, and it tracks it |
| More than one, and `checkout.defaultRemote` picks none of them | nwt refuses with exit code 16, and it makes nothing |
| None | The new branch starts at `HEAD`, as before |

Thus after a fetch, `nwt -b 33` makes the worktree `issue-33` with the work of `origin/issue-33` in it. The branch has `origin/issue-33` as its upstream, so `git pull` and `git status` in the worktree use it with no more setup.

**The refusal.** When more than one remote holds the branch, nwt cannot know which one to track. It does not start at `HEAD` in silence, because a silent fall back hides the mistake. It names each candidate and the command that sets the key:

```text
Error: more than one remote holds the branch 'issue-33', and checkout.defaultRemote picks none of them:
  origin/issue-33
  upstream/issue-33
Name the remote to track, and run nwt again:
  git config checkout.defaultRemote <remote>
```

**Output.** Stdout holds only the path of the worktree. After a run that tracks a remote branch, nwt prints this line to stderr:

```text
Tracking origin/issue-33
```

Git writes its own report (`branch 'issue-33' set up to track 'origin/issue-33'.`) to stdout, and nwt keeps stdout for the path. So this line is the only report of the start point. `-q`/`--quiet` hides it.

**Fetch first.** nwt does not fetch. It reads only the remote branches that the clone already holds. Run `git fetch` first:

```bash
git fetch
nwt -b 33
```

A fetch needs the network, and it can stop to ask for credentials, so nwt leaves the fetch to you. A branch that the remote got after your last fetch is not in the clone, and the new branch then starts at `HEAD`.

**Sparse worktrees.** With `--sparse-exclude`, nwt checks each directory at the remote branch, because the files of the new worktree come from it (see Sparse worktrees below). A refusal names the remote branch, for example `origin/issue-33`.

**What stays the same.**

- When a local branch of that name exists, nwt does not look. It refuses with the error that it gave before, that the branch already exists, and it exits 7.
- The directory name does not change. `nwt -b issue-33` makes the directory `issue-33`.
- A run with a random name does no lookup, and `-c <ref>` does not change.

**Fetch refspec.** nwt reads the fetch refspecs of each remote from the git configuration, as `git checkout` does. With `+refs/heads/*:refs/remotes/mirror/heads/*`, nwt finds the branch at `refs/remotes/mirror/heads/issue-33`, and the `Tracking` line names it `mirror/heads/issue-33`. nwt names a ref outside `refs/remotes/` in full. When the name of a candidate in the refusal does not start with the name of its remote, the refusal adds the remote, so that you know what to give `checkout.defaultRemote`:

```text
  mirror/heads/issue-33 (remote origin)
```

A remote branch that no fetch refspec maps is stale, for example after `git remote set-branches`. nwt ignores it, as git does, and a remote without a fetch refspec gives no branch.

**Negative refspecs.** A negative refspec such as `^refs/heads/issue-33` keeps its remote from giving the branch, and the new branch then starts at `HEAD`. `git checkout` differs here: after a pattern refspec, it takes the stale `origin/issue-33` and sets no upstream. `git worktree add --track`, which nwt runs, refuses that ref, so nwt honors the negative refspec. For `-c <name>` with `--sparse-exclude`, nwt then finds no remote branch, and the run exits 7, where `-c <name>` without the flag takes the stale ref.

## Child Repository Links

Some repositories are containers. A container tracks the map of a workspace. Each real repository sits one level below it, and `.gitignore` keeps that repository out of the history of the container. Such a repository is a child repository, or a child. `cwt` calls a container and its children a [family](../cwt/README.md#families-of-repositories), with `keyboards/` as the example.

`git worktree add` writes only tracked files, so a new worktree of a container holds no child. Relative paths in the README of the container then point at nothing, and a script or an agent that reads a child finds nothing.

Thus after `git worktree add`, and before the `.env` copy, nwt links each child of the main worktree into the new worktree. Each link is a symbolic link:

```text
<new worktree>/<name> -> <main worktree>/<name>
```

The link gives the new worktree the one real checkout of each child. nwt makes no clone, no branch, and no remote. A branch then exists only in a repository that the work changes.

**Which entries are children.** A child is a directory one level below the main worktree that holds a `.git` entry. The entry is a `.git` directory, or the `.git` file of a linked worktree of another repository. `cwt` finds its candidates with the same rule. nwt then skips each worktree of this repository and each submodule, because neither is a child. `git worktree list` names those worktrees, and `git ls-files` names those submodules. These entries get no link and no line:

- A directory without a `.git` entry
- A file
- A child of a child
- A worktree of this repository. `nwt.worktreesDir` set to `.` (see [Where worktrees go](#where-worktrees-go)) puts each worktree one level below the main worktree, the new worktree too. Without this rule, the new worktree gets a link to itself, and a tool that follows links reads that loop without end.
- A submodule. It holds a `.git` file, but this repository tracks it, so this repository is not a container of it. `git worktree add` makes an empty directory for each submodule. Without this rule, each run in such a repository prints a line about a link that nwt never makes. The index of the main worktree holds each submodule as a gitlink (mode `160000`). A child that git ignores is not in the index, so it stays a child.

**When a child gets a link.** A link that git does not ignore shows as untracked in `git status`, and `git add -A` commits it into the container. So nwt asks git in the new worktree if git ignores `<name>`. The new worktree can hold a `.gitignore` that is different from the one in the main worktree, so nwt asks there. Git gives the same answer before the link exists. Thus nwt asks first, and it never makes a link that git does not ignore.

**The trailing slash.** A pattern with a trailing slash matches only a directory. Git sees a link as a file, also when the link points at a directory. Thus `vial/` ignores the child in the main worktree, but it does not ignore the link in the new worktree:

| Pattern in `.gitignore` | Ignores the child `vial` | Ignores the link `vial` |
|---|---|---|
| `vial/` | Yes | No |
| `/vial` | Yes | Yes |
| `vial` | Yes | Yes |

To link a child, write the pattern as `/<name>`. The warning below gives this fix.

**A path that is already there.** When the new worktree already holds something at `<name>`, nwt does not change it, and it asks git nothing. The new branch can track that path, or a `post-checkout` hook can make it. A broken link also counts. nwt prints one line. The line is not a warning, because nothing is wrong:

```text
Not linked: vial (the new worktree already holds this path)
```

**The target.** The target of each link is absolute. It is the main worktree that git names, joined with the name of the child. Thus nwt in a linked worktree links the children of the main worktree, and each link stays correct when that linked worktree goes away. Git keeps worktree paths absolute too, so a relative link gives no more safety.

A repository that keeps its git directory apart from the work tree (see [Where worktrees go](#where-worktrees-go)) gets no link. A bare repository gets no link either. Git names the git directory as the main worktree of each, and a git directory holds no child. nwt then links nothing and prints nothing.

**Output.** Stdout holds only the path of the worktree. nwt prints one line to stderr for each link, and a summary when it makes at least one link:

```text
Linked vial-qmk -> /Users/me/code/keyboards/vial-qmk
Linked zmk-config-corne -> /Users/me/code/keyboards/zmk-config-corne
Linked 2 child repositories from the main worktree
```

A repository without children gets no link and no line.

A child that gets no link gets a warning, and the other children still get their links. When the pattern for the child matches only a directory, the warning names that pattern, its file, and its line. When no pattern matches, the warning says so. Both warnings give the fix:

```text
Warning: not linked: vial (.gitignore:1 has 'vial/', which matches only a directory, and git sees a symlink as a file. Write '/vial' to link it)
Warning: not linked: vial (git does not ignore this path. Add '/vial' to .gitignore to link it)
```

When git gives no answer, the warning repeats the first line of the error of git, after `git check-ignore failed:`. When nwt cannot make the link, the warning gives the error of the operating system.

When git gives no list of the worktrees or of the submodules, nwt cannot tell a child from an entry that is not a child. nwt then makes no link, and it prints one warning that repeats the first line of the error of git, after `git worktree list failed:` or `git ls-files failed:`:

```text
Warning: no child linked, because nwt cannot tell which directories are children (git worktree list failed: fatal: not a git repository)
```

`-q`/`--quiet` removes the `Linked` lines, the summary, and the `Not linked:` lines. It does not remove a warning, because a warning names a defect in the repository.

**Removal.** `git worktree remove`, `git worktree remove --force`, and `rm -rf` of the worktree each delete the link only. The child and its files stay unchanged.

To turn the links off for one run, use `--no-link-children`. To turn them off by default, set `link_children = false` in `~/.nwt.toml`.

## Env File Copying

After creating the worktree, nwt copies untracked `.env` files from the main worktree into the new one, preserving their relative paths, so development settings that aren't committed to git are there immediately. Two patterns are copied: `.env` exactly, and anything starting with `.env.` (`.env.local`, `.env.development`, and so on). Nothing else is — `.envrc` (direnv) and `.environment` don't match the pattern, and any file tracked by git is skipped, since git already puts it in the new worktree.

A destination that already exists is never overwritten. nwt leaves it exactly as it found it and prints a line naming it:

```text
Kept existing: .env.local (already in the new worktree; not overwritten from main worktree)
```

This exists because a repo's `post-checkout` hook lives in the shared git directory, so it runs during `git worktree add` — before nwt's copy. A hook that generates a worktree-specific `.env` (a unique port, a unique database name, a freshly minted secret) would otherwise have its work replaced by the main worktree's version. The worktree's own hook knows more about that worktree than the main repo does, so nwt skips and says so.

The trade-off: nwt does not parse or merge `.env` files, so when the hook writes a `.env.local`, the main worktree's `.env.local` does not reach the new worktree at all. Keys that live only in the main worktree's copy — `DISABLE_AUTH`, a shared API key, whatever else you keep there — will be missing, and you have to copy them over by hand. The per-file `Kept existing:` line is there so that divergence is discoverable. A trailing summary reports both counts (`Copied N untracked .env files to new worktree` and `Kept N existing .env files already in the new worktree`); `-q`/`--quiet` suppresses the per-file lines and the summary alike.

On Unix, copied `.env` files are created at mode `0600` — owner read/write only — no matter what the source file's mode is. A `0644` `.env` in the main worktree therefore no longer propagates a world-readable secrets file into every worktree. The mode is applied when the file is created, so the copy is never briefly readable by anyone else. Windows has no equivalent mode; everything else behaves the same there.

Some repositories keep the git directory apart from the work tree, which the *Where worktrees go* section above describes. Git names the git directory itself as the main worktree of such a repository, and no work tree is below that path. nwt finds no `.env` file there and copies none. This is deliberate: the work tree of such a repository is your home directory, and the `.env` files there are not the new worktree's to take.

The copy does not go into a nested repository: a directory below the root of the main worktree that holds a `.git` entry. The `.env` files of a child belong to that child, and they reach the new worktree through the link (see [Child Repository Links](#child-repository-links)). This rule applies with `--no-link-children` too. A copy into a child makes a directory that holds only `.env` files, and such a directory is not a usable child.

Disable copying for a single invocation with `--no-copy-env`, or set `copy_env = false` in `~/.nwt.toml` to disable it by default.

## Hook Bootstrap

After creating the worktree, if `package.json` at the worktree root declares a `prepare` script (the husky convention), nwt runs the project's package manager install so git-hook managers regenerate their hooks directory. This matters because `core.hooksPath` often points at a gitignored, generated directory (e.g. `.husky/_`) that a freshly created worktree doesn't have — without the install, git finds no hooks directory and silently runs nothing, so every commit bypasses lint/typecheck/test gates. The package manager is chosen by the `packageManager` field, then a lockfile, then pnpm. Repos without a `prepare` script are unaffected — no install is run.

Disable the install for a single invocation with `--no-bootstrap-hooks`, or set `bootstrap_hooks = false` in `~/.nwt.toml` to disable it by default. When a `--run` command already invokes a package manager install (e.g. `--run "pnpm install"`), nwt skips its own bootstrap install so dependencies are installed once, not twice. As a safety net, nwt verifies the effective `core.hooksPath` directory actually exists and prints a loud warning if it doesn't — whether bootstrap was skipped, failed, or didn't apply — since that missing directory is the only signal that commits in the new worktree would otherwise be ungated. When you pass a `--run` command, this check runs *after* that command finishes, so a `--run` that installs hooks (e.g. `pnpm install`) can create the directory before the check looks — no false alarm.

## Sparse worktrees

`--sparse-exclude <DIR>` makes the new worktree a sparse checkout without the tracked directory `<DIR>`. Use the flag one time for each directory:

```bash
nwt -b issue-12 --sparse-exclude assets/video --sparse-exclude fixtures/large
```

`<DIR>` is relative to the root of the repository, and `heavy` and `heavy/` are the same directory. Each directory becomes the non-cone pattern `!/<DIR>/`, after the pattern `/*`. Thus `--sparse-exclude heavy` excludes only the top-level directory `heavy`. It does not exclude the file `heavy.txt` or the directory `src/heavy/`. nwt escapes the glob characters of each name, so the pattern matches the name literally. The flag has no `~/.nwt.toml` key, because a heavy directory belongs to one repository.

**Checks.** nwt checks each value before it makes anything. A refused value makes no directory and no branch.

| Value | Exit code |
|---|---|
| An absolute path, a path with a `..` component, an empty value, or a value with a control character | 15 |
| A path that is not a directory that git tracks at the ref the worktree checks out: a missing path, a file, or a directory that is only on disk | 15 |
| A value that passes the first row, when git cannot read the ref (for example, a `-c <ref>` that does not exist) | 7 |

The check reads the ref and not the disk, because the files of the new worktree come from the ref. For a `-c <branch>` that only a remote holds, git makes a local branch that tracks the remote branch. nwt then checks the remote branch that git picks: the branch of the one remote that holds it, or of the remote that `checkout.defaultRemote` names. For a `-b <name>` that tracks a remote branch, nwt checks the remote branch where the new branch starts. In both cases, nwt finds the remote branch through the fetch refspec of each remote (see Remote branches above).

**Scope.** Only the new worktree is sparse. Git keeps its sparse settings in `.git/worktrees/<name>/config.worktree` and `.git/worktrees/<name>/info/sparse-checkout`. The main worktree, the other worktrees, and later worktrees that nwt makes without the flag stay full.

There is one exception. When the **main** worktree is sparse, git copies its patterns into each new worktree, with the flag or without it. With the flag, `--sparse-exclude` replaces the copied patterns and does not add to them. A directory that only the main worktree excludes is then present in the new worktree. nwt runs `git worktree add` in the main worktree, so a sparse linked worktree never gives its patterns to a new worktree.

**One shared change.** The sparse checkout writes `extensions.worktreeConfig=true` into the shared `.git/config`. This setting does not make other worktrees sparse. It stays after you remove the worktree.

**The way back.** Run `git sparse-checkout disable` in the worktree. Git then writes the excluded directories.

**Output.** Stdout holds only the path of the worktree. After nwt makes the worktree, it prints this line to stderr:

```text
Excluded heavy/ (sparse checkout). Run 'git sparse-checkout disable' in the worktree to get it.
```

The `.env` copy does not take an untracked `.env` under an excluded directory, because a copy writes that directory into the worktree again. nwt prints this line for each such file:

```text
Skipped: heavy/.env (under excluded heavy/)
```

`-q`/`--quiet` hides both lines.

**The post-checkout hook.** `git worktree add --no-checkout` runs no hook. So nwt runs the `post-checkout` hook of the repository after it writes the files. The hook gets the arguments of a plain add: the null object id, the new `HEAD`, and `1`. It sees the sparse tree. It also sees `GIT_DIR` and `GIT_WORK_TREE` set, and a plain add sets neither.

**Git version.** `--sparse-exclude` needs git 2.36.0 or later. nwt runs the `post-checkout` hook with `git hook run`, and git 2.36.0 added that command. On an older git, nwt reports that the post-checkout hook failed and exits 7, though the repository has no hook.

**Failures.**

- A hook that fails keeps the worktree and the branch, and nwt exits 7, as after a plain add. The error names the exit status of the hook and the path of the worktree.
- When git cannot start the hook step, the worktree and the branch stay, and nwt exits 6.
- When `git sparse-checkout set`, `git read-tree -mu HEAD`, or `git rev-parse HEAD` fails, the worktree is broken. nwt removes the worktree, the branch that the run made, and the empty directories that the run made, and exits 7. When nwt cannot remove one of them, it names what is left and the command that removes it.

**Limits.**

- The flag saves disk space in the worktree only. All worktrees share one object store, so the blobs of the excluded directory stay in `.git`. Only a partial clone (`git clone --filter=blob:none`) keeps them out, and that applies to the whole clone.
- Commits and diffs still include the excluded directory. Git does not write it to disk, but it does not delete it from the branch.
- A build or a test that reads the excluded directory fails in that worktree.
- When an excluded directory holds a workspace package, the install of Hook Bootstrap can fail. nwt then warns and continues.

## Examples

Create a new worktree and install dependencies:
```bash
nwt --run "pnpm install"
```

Create a worktree from an existing branch:
```bash
nwt -c feature-branch
```

Create a worktree for issue 33 whose branch `issue-33` tracks `origin/issue-33`:
```bash
git fetch
nwt -b 33
```
