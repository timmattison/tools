# nodenuke

- Removes node_modules directories and lock files (pnpm-lock.yaml, package-lock.json) throughout a
  repository. Supports `--no-root` flag to start from current directory instead of git root,
  `--hidden` flag to include hidden directories in the search, and `--worktrees` flag to include
  git worktrees in the search.
- To install: `cargo install --git https://github.com/timmattison/tools nodenuke`
