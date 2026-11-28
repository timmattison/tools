# install-bin

- Installs a locally built binary into `~/.local/bin` (or `--dest <dir>`) without tripping macOS's
  per-vnode code-signature cache: `cp` over an existing binary keeps the destination inode, so the
  kernel SIGKILLs every exec of the new bytes ("Killed", exit 137) even though `codesign -vv` passes.
  `install-bin` unlinks the destination first so the copy always lands on a fresh inode, then execs
  the installed binary once (`--verify-arg`, default `--version`) to prove the kernel accepts it,
  re-signing ad-hoc and retrying once on a SIGKILL. Usage: `install-bin target/release/mytool`.
- To install: `cargo install --git https://github.com/timmattison/tools install-bin`. Because it's
  a single binary with no runtime dependency, it can also install itself:
  `cargo build --release -p install-bin && ./target/release/install-bin ./target/release/install-bin`.
