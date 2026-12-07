# cdknuke

- Removes the `cdk.out` directories of AWS CDK projects throughout a repository. The walk ignores
  `.gitignore`, because a `cdk.out` is usually gitignored.
- Options:
  - `--no-root` starts from the current directory, and not from the root of the git repository.
  - `--dry-run` names each `cdk.out` that a real run removes, and removes nothing.
  - `--worktrees` also goes into the linked git worktrees below the start directory. Without it,
    `cdknuke` skips each linked worktree.
  - `--hidden` also goes into hidden directories.
- A run first makes the list of the directories to remove, and then removes each directory. A dry
  run prints the same list, one `Would remove: <path>` line for each directory. A `cdk.out` inside a
  listed `cdk.out` is not in the list, because the run removes it with the outer one.
- `rr`, `nodenuke` and `cdknuke` share `--no-root`, `--dry-run` and `--worktrees`. Each of the
  three options has the same help text and the same behavior in each tool, because each tool takes
  the one `CleanupArgs` of [`repowalker`](../repowalker/README.md).
- To install: `cargo install --git https://github.com/timmattison/tools cdknuke`
