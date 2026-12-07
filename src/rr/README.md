# rr

- Rust remover - runs `cargo clean` in all Rust projects to free disk space. Shows the size of each
  target directory before it cleans the project, and the total space freed at the end. `rr` always
  goes into hidden directories.
- Options:
  - `--no-root` starts from the current directory, and not from the root of the git repository.
  - `--dry-run` names each project that a real run cleans, and cleans nothing.
  - `--worktrees` also goes into the linked git worktrees below the start directory. Without it,
    `rr` skips each linked worktree.
  - `--force` removes each `target` directory that `cargo clean` does not remove.
- `rr`, `nodenuke` and `cdknuke` share `--no-root`, `--dry-run` and `--worktrees`. Each of the
  three options has the same help text and the same behavior in each tool, because each tool takes
  the one `CleanupArgs` of [`repowalker`](../repowalker/README.md).
- To install: `cargo install --git https://github.com/timmattison/tools rr`
