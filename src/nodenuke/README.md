# nodenuke

- Removes the `node_modules`, `.next`, `.open-next` and `.turbo` directories and the lock files
  (`pnpm-lock.yaml`, `package-lock.json`) throughout a repository.
- Options:
  - `--no-root` starts from the current directory, and not from the root of the git repository.
  - `--dry-run` names each path that a real run removes, and removes nothing.
  - `--worktrees` also goes into the linked git worktrees below the start directory. Without it,
    `nodenuke` skips each linked worktree.
  - `--hidden` also looks for lock files inside hidden directories. `nodenuke` always looks for the
    directories above inside hidden directories.
- A run first makes the list of the paths to remove, and then removes each path. A dry run prints
  the same list, one `Would remove: <path>` line for each path. A path inside a listed directory is
  not in the list, because the run removes it with that directory.
- `rr`, `nodenuke` and `cdknuke` share `--no-root`, `--dry-run` and `--worktrees`. Each of the
  three options has the same help text and the same behavior in each tool, because each tool takes
  the one `CleanupArgs` of [`repowalker`](../repowalker/README.md).
- To install: `cargo install --git https://github.com/timmattison/tools nodenuke`
