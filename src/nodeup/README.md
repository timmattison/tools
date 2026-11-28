# nodeup

- Updates npm/pnpm/yarn packages in all directories with package.json. Intelligently detects which
  package manager to use based on lock files. Supports `--latest` flag for major version updates,
  `--npm`/`--pnpm` to force a specific package manager, and `--no-root` to start from current directory.
- To install: `cargo install --git https://github.com/timmattison/tools nodeup`
