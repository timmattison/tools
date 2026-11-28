# kitchen-sync

- Installs every Rust binary from a git repository with a single command. Clones the repo, parses
  the workspace, finds every member that produces a binary, and runs `cargo install` for each.
  Useful for installing this entire toolbox at once.
- To install: `cargo install --git https://github.com/timmattison/tools kitchen-sync`
