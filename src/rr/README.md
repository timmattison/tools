# rr

- Rust remover - runs `cargo clean` in all Rust projects to free disk space. Shows the size of each
  target directory before cleaning. Supports `--dry-run` to preview what would be cleaned and
  `--no-root` to start from current directory. Displays total space freed after completion.
- To install: `cargo install --git https://github.com/timmattison/tools rr`
