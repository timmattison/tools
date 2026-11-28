# pk (process killer)

- Process killer with dry-run mode and detailed feedback. Uses macOS's libproc API (same as Activity Monitor)
  to find processes that `ps` and `pkill` cannot see (like version-named XPC services). Shows what was killed,
  what failed with error messages, and warns if nothing matched. Supports dry-run (`-n`), regex matching (`-r`),
  exact name matching (`-e`), and signal selection (`-s` or `-9` for SIGKILL). Examples: `pk --dry-run 2.1.29`,
  `pk -9 zombie`, `pk --regex '2\.1\.\d+'`.
- To install: `cargo install --git https://github.com/timmattison/tools pk`
