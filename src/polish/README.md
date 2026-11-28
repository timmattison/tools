# polish

- Polishes Rust dependencies in a git repository. Automatically finds all Cargo.toml files and
  updates dependencies. Supports `--latest` flag to use cargo-edit's `cargo upgrade` for latest
  versions (requires cargo-edit installed), otherwise uses standard `cargo update`.
- To install: `cargo install --git https://github.com/timmattison/tools polish`
