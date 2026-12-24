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

## workit audit

`workit audit <directory>...` reports each Cargo workspace below a directory that breaks a rule for small and
cacheable Rust builds. It reads `cargo metadata`, the manifests, the source of each binary, and the
pre-commit hook. It builds nothing, and it changes nothing.

```console
$ workit audit ~/code/crab
octo/crab (/home/me/code/crab)
 PACKAGE            FINDING               COUNT  DETAIL
 .husky/pre-commit  slow-pre-commit           1  cargo test
 Cargo.toml         debug-info-workspace      1  profile.dev.debug is not set
 claw               test-targets              2  cli, grip

Fixes:
 ...
```

### The findings

| Finding | What breaks the rule | What the count counts |
| --- | --- | --- |
| `debug-info-dependencies` | A dev build or a test build gives a dependency more than `line-tables-only` | The settings that cause it |
| `debug-info-workspace` | The same, for a crate of the workspace | The settings that cause it |
| `test-targets` | A package has more than one target of kind `test` | The targets |
| `bin-harness` | A binary has `test = true` and the harness of cargo, and no file of its module tree holds a test | The binaries |
| `unused-crate-type` | A library declares `staticlib` or `cdylib` | The crate types |
| `many-bins` | A package has more than one binary | The binaries |
| `build-script` | A package has a build script, and no heading below `## Recorded exceptions` of `docs/build-cache.md` names the package | The build scripts |
| `slow-pre-commit` | `.husky/pre-commit`, or a script that it starts, runs a subcommand of cargo that builds or runs the tests, the benchmarks or the whole workspace: `test`, `build`, `bench`, `nextest` or `llvm-cov`, also after `cargo hack` or `cargo miri` | The commands |
| `pre-commit-not-read` | The hook holds a script or a command that the audit cannot read | The reasons |
| `stale-allow` | An entry of `--allow` matches no finding | 1 |

The column `PACKAGE` holds the name of the package. For a finding about a file, it holds the path of the file
relative to the repository: the root manifest, a hook, a script, or a `package.json`.

A record in `docs/build-cache.md` is a level-3 heading below the level-2 heading `## Recorded exceptions`:

```markdown
### `<package>`: <reason>
```

The names before the colon are the packages of the record. The reason after the colon can hold code.

Not each finding is a fault. A plugin needs `cdylib`, and two programs with different privileges need two
binaries. Accept such a finding with `--allow`.

### The directories

The audit reports one table for each repository. The name of the repository is `owner/repo` of its remote
`origin`. If there is no such remote, the name is the name of the directory.

The walk does not read a linked worktree, a `target` or `node_modules` directory, a hidden directory, or a
directory that a `.gitignore` of a git repository excludes. It does not follow a symbolic link. A linked
worktree is a correct argument, and so is a symbolic link.

### The pre-commit hook

The audit follows each shell script and each script of a `package.json` that the hook starts. It does not ask
if a branch of the script runs. A script in a different language, for example TypeScript, gets the finding
`pre-commit-not-read`, and so does a script that the audit cannot find. A shell or an interpreter whose script
comes from a variable, for example `sh "$SCRIPT"`, gets the same finding.

The words after a shell function, a script, or the text of `sh -c` can be a command, for example in
`./scripts/with-env.sh pnpm check`. The audit reads these words only when the function, the script or the text
gives `"$@"`, `"$*"`, or the words from one of them on, for example `"${@:2}"`, to a program that can run them. A
program that only reads them, for example `echo`, `grep` or `git`, cannot. A different part of the words as the
name of a program, for example `"${@:1:1}"`, gives `pre-commit-not-read`. A package manager puts such words at
the end of the script. The command counts one time for each call, and the finding names the file with the call.

These words must be the end of the command, for example in `nice "$@"`. If the function, the script or the text
gives a different part of the command, the call gets `pre-commit-not-read`. This is true for `run cargo` with
`run() { "$@" test; }`, for `run web check` with `run() { pnpm --dir "$@"; }`, and for `"$@"` with a pipe or a
here-document. For `cargo run "$@"`, it is true only when the call gives a `--`. A fast hook with such a function
also gets this finding. Put the full command in the call, or accept the finding with `--allow`.

The audit follows `shift` and `shift 2`, and it does not read the words that they remove. When it does not know
if a `shift` runs, for example in a branch of `if` or after `&&`, the words after the function give
`pre-commit-not-read`. They do so also when `shift` can remove a word such as `$CMD` or `"${CMD[@]}"`, which is
not always one argument.

With no quotes around `$@` or `$*`, also in the text of `eval`, the shell reads the words again. A word that
holds a space or an operator, for example in `run "cargo test"`, then gives `pre-commit-not-read`.

For a package manager, the script is the first word that `package.json` has as a script. With no such word,
the audit reads the words as a program of a dependency, for example `pnpm tsx scripts/checks.ts`. The short
names of `npm test`, for example `npm t` and `npm it`, mean the script `test`. An option
that selects a different package gives `pre-commit-not-read`, also after the name of the script.

The audit follows `cd`, `pushd` and subshells to find the `package.json` of a script. It reads a function in
the directory of each call, and it follows a `cd` in a function, in `eval`, and in a script after `.` or
`source`. After a `cd` in a branch of `if` or `case`, or in the body of a loop, the audit does not know the
directory. It takes each command before `&&` or `||` as successful, thus it does not see that a `cd` after it
does not run. It does not follow an assignment such as `d=web`. When the directory of a script comes from a variable, the audit gives
`pre-commit-not-read`, for example for `cd "$d" && pnpm test` or `pnpm --dir "$d" run check`. It does the
same after `cd -`, `popd`, or a `cd` to a directory that does not exist. The audit knows the value of
`$(git rev-parse --show-toplevel)`, of `$(dirname "$0")` or `${0%/*}`, and of `$PWD` or `$(pwd)`. It does not
know the value of a different expansion, for example a `cd` in a substitution. A path such as `"$root/web"`
is read when `web` exists. A path such as `"$root/.."` gives `pre-commit-not-read`.

A command whose name comes from a variable, for example `$RUNNER test`, gets `pre-commit-not-read`. The path,
the options and the toolchain of a `cargo` command can come from a variable. If no literal subcommand follows,
for example in `cargo "$@"`, the audit gives `pre-commit-not-read`.

The audit reads the shell text that a command runs: the text of `sh -c`, `eval` and `trap`, and a
here-document or a here-string that a shell reads. For each other program, the body of a here-document is text.
The audit then reads only its command substitutions, and none if the tag has a quote or a backslash. A new
shell has arguments of its own, thus the audit does not know the arguments of the function or of the script in
its text. For example, `sh -c "$*"` gives `pre-commit-not-read`. Single quotes in such a text do not hide a
variable, thus `sh -c "'$RUNNER' test"` gives it too.

These also get `pre-commit-not-read`:

- A script that the shell parser of the audit refuses, for example a script with `select`.
- A shell that reads its commands from a pipe or a file, for example `curl ... | sh` or `sh < checks`.
- Code of a different language in an argument (`-e`, `-p`, `-c`, `-m`, `--eval`, `--print`, or a group
  such as `-pe`).
- An interpreter of a different language that reads a pipe, a file or a here-document, and names no script.

A program that the audit does not know, for example `setsid` or `stdbuf`, can run the words after it. The audit
goes on from the first of these words that starts commands, or that is a script of the repository. A program
that only reads files, for example `shellcheck`, `git` or `grep`, stops this search. But a program other than
`echo`, `printf` or `grep` does not stop it directly before `cargo`, for example in `sudo -u git cargo test`.
After `cargo`, the search starts at the first `--`, for example in `cargo run -- ./scripts/checks.sh`. A word
before it can be the name of a crate, for example `cargo clippy -p node`, thus the audit does not see the script
in `cargo run ./scripts/checks.sh`.

The audit does not see a slow command that a program starts from its own config, for example `make`, `just` or
`lint-staged`. It sees a script behind an unknown program only when the script is there. It also does not see a command
behind such a program whose name comes from a variable, for example `setsid $RUNNER test`. It reads the body
of a loop one time, from the directory before the loop, thus it does not see a `cd` of the turn before.
When a function calls itself after a `shift`, the audit does not see a command that only this call runs. An
example is `run test pnpm check`, when `run` removes the `test`, calls itself, and then runs `"$@"`.
It reads the words of a function that calls itself in the directory of that call, also when the function runs
them in a different one, for example in `(cd web && "$@")`. When three functions or scripts call each other, the
audit can miss a command that the first one runs only through the other two.

### Accepted findings

`--allow <file>` reads a TOML list of accepted findings:

```toml
[[allow]]
repository = "octo/crab"
package = "claw-plugin"
finding = "unused-crate-type"
reason = "The host loads the plugin as a cdylib."
```

Each key is necessary, and two entries for the same finding are a usage error. An entry hides one finding of
one package, in each workspace of the repository. It does not hold the count, thus an entry for `many-bins`
also hides a binary that somebody adds later.

An entry that matches no finding is the finding `stale-allow`. If the run did not audit all of the repository
of an entry, the run gives a note, and the entry is not stale.

### The exit code

| Code | Meaning |
| --- | --- |
| 0 | No finding |
| 1 | A finding |
| 2 | A usage error, a directory with no Cargo workspace, a directory that holds members of a workspace but not its root manifest, or a file or a directory that the audit cannot read or parse |

A repository with a file or a directory that the audit cannot read is never "clean". This is also true for an
error for a directory above the repository, and for an error for a member of its workspace in a different
repository, for example a submodule. The error says what to do.

A directory can hold members of a workspace whose root manifest is above it. This is an error, also when the
directory holds a different workspace. Each such directory of the run gets its own error, which names the root.
Each repository with such a member is not complete.

A directory with no Cargo workspace is not an error when it is below a different directory of the run.

### JSON

`--json` prints one JSON document and nothing else:

```json
{
  "version": 1,
  "repositories": [
    {
      "repository": "octo/crab",
      "path": "/home/me/code/crab",
      "workspaces": ["Cargo.toml"],
      "complete": true,
      "accepted": 0,
      "findings": [
        {
          "manifest": "Cargo.toml",
          "package": "claw",
          "finding": "test-targets",
          "count": 2,
          "detail": "cli, grip"
        }
      ]
    }
  ],
  "notes": [],
  "errors": []
}
```

`complete` is `false` when the audit could not read a part of the repository or a member of its workspace, or
had an error for a directory in it or above it. `accepted` is the number of the findings that `--allow` removed. `manifest` is the root manifest of the workspace, and it is `null` for a
finding about the hook or about an entry of `--allow`.
