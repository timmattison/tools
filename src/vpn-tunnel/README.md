# vpn-tunnel

- Generates Docker-based VPN tunnels using gluetun + ProtonVPN + WireGuard. Produces a ready-to-run
  `docker-compose.yml` plus helper scripts. Reads the `credential*` fields of a 1Password item
  through op-cache and picks the first WireGuard credential that no running tunnel holds. A
  regenerated directory keeps the credential that its `.env` names, unless a tunnel of another
  container name holds it. A directory whose `.env` names no credential, for example one generated
  before that line existed, keeps the credential whose key its own running tunnel holds.
  `generate` stops when docker cannot report the running tunnels.
  Supports per-city pinning or US-wide IP diversity and configurable container prefixes.
- To install: `cargo install --git https://github.com/timmattison/tools vpn-tunnel`
