# sirn

- Serve It Right Now — a tiny, zero-config HTTP file server. Run `sirn <file>...` to serve each file at
  `/<basename>`, or `sirn` with no arguments to serve the current directory as a browsable tree. The listening
  port is derived automatically from the git repo root, branch, and current user (the same algorithm as `portplz`),
  so a given project always serves on a stable port and two users on one machine don't collide; override it with
  `-p/--port`. Binds `127.0.0.1` by default — use `--bind 0.0.0.0` to expose it on the LAN. Answers HTTP
  byte-range requests, so a served `<video>`/`<audio>` file seeks instead of re-downloading from the start.
- `sirn` does not try `<path>.html` when `<path>` does not exist, thus a static Next.js export (the `out`
  directory of `output: 'export'`) needs a server that does, for example
  `pnpm dlx serve out --listen tcp://127.0.0.1:3000`. Without `--listen`, `serve` binds every interface and puts
  the export on the LAN.
- To install: `cargo install --git https://github.com/timmattison/tools sirn`
