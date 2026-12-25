# Fun tools written by Tim Mattison

[![CI](https://github.com/timmattison/tools/actions/workflows/ci.yml/badge.svg)](https://github.com/timmattison/tools/actions/workflows/ci.yml)

I started this repo forever ago (2014!) to hold some tools I needed at the time. I converted the tools from ~~Golang~~
to Rust for fun, and that conversion is now complete: no Go is left in this repository.

> **In a hurry?** See [The tools](#the-tools) for a one-line description of every tool.

## Shared Libraries

### repowalker
A shared Rust library for walking repository directories with intelligent filtering and gitignore support. Used by `goup`, `polish`, and `nodeup` to provide consistent repository traversal with support for:
- Git repository and worktree detection
- Respecting `.gitignore` files and other ignore patterns
- Skipping `node_modules` directories
- Configurable filtering options

Its feature `cli` gives the cleanup tools `rr`, `nodenuke` and `cdknuke` one option set. `CleanupArgs` holds `--no-root`, `--dry-run` and `--worktrees`, and finds the directory where the walk starts. `Removals` is the list of the paths that one run of `nodenuke` or `cdknuke` removes, thus a dry run names exactly the paths that a real run removes. The feature keeps `clap` out of the other users of `repowalker`.

See [src/repowalker/README.md](src/repowalker/README.md) for detailed documentation.

### filewalker
A shared Rust library for walking directories and files with filtering capabilities. Used by `sf` and `cf` to provide consistent file traversal with support for:
- Walking multiple directories with deduplication
- Filtering files by suffix, prefix, or substring
- Formatted output for counts and byte sizes
- Error handling for inaccessible files

### clipboardmon
A shared Rust library for monitoring and transforming clipboard content. Provides a framework for building clipboard monitoring tools with:
- Automatic clipboard polling and change detection
- Transformer trait for implementing content transformations
- Only processes relevant content based on custom rules
- Used as the foundation for clipboard transformation tools like `htmlboard`, `jsonboard`, and `unescapeboard`

### portplz-core
A shared Rust library that derives a deterministic, unprivileged TCP port for a project and a user. It gives:
- One entry point, `derive()`, which hides the SHA-256 hash, the `gix` discovery, and the detection of the user
- A port from the root name of the repository, the branch, and the user, or from a directory name and the user
- Different ports for two users of one machine, on one repository and one branch
- An optional name, which gives each application of one repository its own port
- An override of the user through `PORTPLZ_UID`, for the port of a teammate or a fixed port in a container or in CI

Used by `portplz`, which prints the port, and `sirn`, which serves on it.

See [src/portplz-core/README.md](src/portplz-core/README.md) for detailed documentation.

### gitscratch
A shared Rust library that replays a git operation, such as a rebase or a merge, in a scratch worktree, and changes
nothing real. It gives:
- Pinned settings for each replay: `rebase.updateRefs=false`, `rerere.enabled=false`, an empty hooks directory,
  `gc.auto=0`, no signing, and an editor that a halted rebase cannot hang on
- Exact path names: each read of a list of paths asks git for `-z`, and no read trims a name or decodes it with loss
- `Scratch` as the only entrance to a worktree, and a git runner that never leaves the crate
- Answers that cannot lie: no `Default` on `Conflicts`, no `Display` on the count newtypes, and a
  `Report::for_tool` that cannot render until `describing` gives it the action
- Pins that the arguments of a caller cannot undo: each argument comes after the subcommand, and each revision
  comes after `--end-of-options`
- A teardown that removes only its own worktree, and never runs `git worktree prune`
- A shared `testing` module (`write_executable`, `git_shim`, and fixture repositories), which about 30 crates of
  this workspace take as a dev-dependency

Used by `bibibi`, `grime`, `grind`, `grist` and `gsw`, which replay git operations through it.

See [src/gitscratch/README.md](src/gitscratch/README.md) for the full list of guarantees.

### runlimit
A shared Rust library that runs a child program with a time limit. It drains stdout and stderr on reader threads,
so a chatty child cannot fill a pipe. It kills and reaps a child that does not finish in time, so a hung child
cannot hang the caller. Used by `cwt`, `drun`, `gsw`, and `ha`.

### modtree
A shared Rust library that reads the module tree of a Rust target. It gives the files of the tree, and it says whether
the tree holds a test. It follows each `mod` item to the file that rustc reads for it, with `#[path]`. Used by
`workit audit` to find a test harness that no test needs, and by the guards of this repository.

See [src/modtree/README.md](src/modtree/README.md) for the rules.

### termvideo
A shared Rust library that makes an MP4 or a GIF of a terminal recording. It gives:
- One entry point, `export_video()`, which hides the fonts, the draw of each frame, the annotations, the chapters, and
  the pipe to FFmpeg
- A hook that gets each frame after its draw and before FFmpeg gets it, and that can draw on it
- The steps of the export as values, so that each tool writes its own report
- No FFmpeg process that stays after an export that fails

Used by `beta` and `nle`, which make their videos through it, and by `nle-plugins`, whose renderer plugins draw on its
frames.

### nle-plugins and nle-plugin-guest
The two sides of a plugin of `nle`, which is a filter, an analyzer, or a renderer. `nle-plugins` loads a plugin folder
and runs its WASM component in a sandbox, with limits for its work, its memory, and its time. `nle-plugin-guest` is
the crate that the author of a plugin uses.

See [src/nle-plugins/PLUGINS.md](src/nle-plugins/PLUGINS.md) for the author guide.

## The tools

- [aa](src/aa/README.md) — Quickly prints your AWS caller identity as JSON, no pager.
- [aws2env](src/aws2env/README.md) — Converts AWS credentials/config into env-var exports (use with `eval $(aws2env)`).
- [beta](src/beta/README.md) — Records and replays terminal sessions; exports to HTML players or MP4/GIF.
- [bibibi](src/bibibi/README.md) — Finds the commit that caused a regression, with a test from a later commit.
- [bm](src/bm/README.md) — Bulk Move — recursively find and move files matching a pattern to a destination.
- [cctop](src/cctop/README.md) — Claude Code top — one row for each live Claude Code session with its state, and a macOS notification when a session needs you.
- [ccviz](src/ccviz/README.md) — Claude Code visualizer — draws the Claude Code transcripts as a stream graph, a replay of the sessions of a project, or a 3D model of one year.
- [cdknuke](src/cdknuke/README.md) — Removes `cdk.out` directories from AWS CDK projects throughout a repo.
- [cdva](src/cdva/README.md) — cloc DVA — counts the lines of a tree the way `cloc` does, and reports the test code apart from the production code.
- [cf](src/cf/README.md) — Count Files — recursively counts files, with optional suffix/prefix/substring filters.
- [chf](src/chf/README.md) — ch find — finds a Claude Code session by the words in its messages, from any directory, and resumes it with `ch` or `che`.
- [clipboard-random](src/clipboard-random/README.md) — Generates random binary or Zalgo text data and copies it to the clipboard.
- [crap](src/crap/README.md) — Claude, Resume Anywhere Please — resumes a Claude Code session from its original directory, or with `--here` forks it where you stand.
- [cwt](src/cwt/README.md) — Change Worktree — navigate, cycle, or jump between the git worktrees of a repository and of the repositories inside it.
- [dirc](src/dirc/README.md) — Copies the current directory to the clipboard, or emits a `cd` from a clipboard path.
- [dirhash](src/dirhash/README.md) — SHA256 hash of a directory tree's contents to compare directories for equality.
- [diskhog](src/diskhog/README.md) — Live terminal UI of per-process disk I/O on macOS (IOPS with sudo).
- [drun](src/drun/README.md) — Docker run on the least busy host — runs a container on the Docker context with the most free memory and CPU, then finds it again.
- [faulte](src/faulte/README.md) — Fault rate — ranks every process of a Mac by the page faults it makes per second, with the swap traffic of the sample.
- [ff](src/ff/README.md) — Finds files by name across a whole machine, as `find / -iname` does, but does an interrupted system call again instead of abandoning the walk.
- [freeport](src/freeport/README.md) — Finds a free TCP port on localhost, cross-platform.
- [gitdiggin](src/gitdiggin/README.md) — Recursively searches git repos for commits containing a string (messages and diffs).
- [gitnuke](src/gitnuke/README.md) — Removes a git worktree and deletes its branch; `--force` is required for worktrees with submodules checked out or uncommitted changes.
- [gitrdun](src/gitrdun/README.md) — Shows your recent git commits across multiple repositories.
- [glance](src/glance/README.md) — A light macOS menu bar monitor — two small charts of the last 32 samples: the CPU time and the memory in use.
- [glo](src/glo/README.md) — Finds and displays large objects in git repositories.
- [goup](src/goup/README.md) — Updates Go dependencies across all `go.mod` files in a repo.
- [gr8](src/gr8/README.md) — Displays GitHub API rate limit info, color-coded, via the GitHub CLI.
- [grime](src/grime/README.md) — Git ReadIness for Merging Externally — reports whether merging a branch into HEAD would conflict and by how much, in a throwaway worktree.
- [grind](src/grind/README.md) — Git Rebase In aNother Dimension — reports whether rebasing HEAD onto a branch would conflict and by how much, in a throwaway worktree.
- [grist](src/grist/README.md) — Git Ranks Its Squash Trials — ranks the orders you could squash-merge a set of branches in, cheapest conflicts first.
- [gsw](src/gsw/README.md) — Git Status Watch — a compact status dashboard that watches on a TTY and renders once when piped.
- [ha](src/ha/README.md) — Hot actions — shows the GitHub Actions runs and merge queues of many repositories in one self-refreshing terminal view, with the list-price cost of each run.
- [hexfind](src/hexfind/README.md) — Searches for a hex string in a binary file and shows a hex dump with offsets.
- [htmlboard](src/htmlboard/README.md) — Pretty-prints HTML on the clipboard and puts it back.
- [ic](src/ic/README.md) — Fast terminal image/video display utility (an `imgcat` alternative; video needs ffmpeg), and `ic --diff` shows the differences between two images.
- [idear](src/idear/README.md) — IDEA Reaper — cleans up orphaned `.idea` directories left by JetBrains IDEs.
- [inscribe](src/inscribe/README.md) — Generates git commit messages from staged changes using Claude AI.
- [install-bin](src/install-bin/README.md) — Installs a locally built binary onto a fresh inode so macOS's signature cache can't SIGKILL it, then verifies it execs.
- [jsonboard](src/jsonboard/README.md) — Pretty-prints JSON on the clipboard and puts it back.
- [kitchen-sync](src/kitchen-sync/README.md) — Installs every Rust binary from a git repo with one command.
- [krt](src/krt/README.md) — Knights of the Round Trip — records the network path to a destination, hop by hop.
- [lg](src/lg/README.md) — Runs the max of all CPU load requests on the machine, not their sum, so parallel agents do not overload it.
- [msgs](src/msgs/README.md) — A macOS desktop app to browse, search, and export iMessage conversations.
- [ng](src/ng/README.md) — Navel-Gaze — watches JS/TS files and re-runs `pnpm lint` (or `--typecheck`) on change.
- [nle](src/nle/README.md) — Non-Linear Editor — a Dioxus desktop editor for `beta` terminal recordings.
- [nodenuke](src/nodenuke/README.md) — Removes `node_modules` directories and lock files throughout a repo.
- [nodeup](src/nodeup/README.md) — Updates npm/pnpm/yarn packages across all `package.json` directories.
- [nwt](src/nwt/README.md) — New Worktree — creates a git worktree with a random Docker-style name, and links the child repositories of a container into it.
- [occ](src/occ/README.md) — Old Claude Code — lists running Claude Code sessions oldest release first, with pid, uptime, session id, and directory.
- [op-cache](src/op-cache/README.md) — 1Password credential cache wrapping `op read` to avoid repeated prompts/Touch ID; names the caller of each prompt in a notification and an audit trail.
- [pk](src/pk/README.md) — Process Killer — kills processes (incl. ones `ps`/`pkill` can't see) with dry-run, regex, and signal options.
- [polish](src/polish/README.md) — Updates Rust dependencies across all `Cargo.toml` files in a repo.
- [popstop](src/popstop/README.md) — Keeps the default audio output awake with an inaudible signal, so USB speakers do not pop or cut the start of a sound.
- [portcul](src/portcul/README.md) — Shows the processes that listen on ports in an interactive table, and sends SIGTERM to the selected one after a confirmation.
- [portplz](src/portplz/README.md) — Generates a consistent unprivileged port number from directory name, git branch, and an optional `--name`.
- [prcp](src/prcp/README.md) — Copies files and directory trees (`-R`) with a Unicode progress bar; wildcards, multi-file, verified move mode, and a final check for changes by others.
- [prgz](src/prgz/README.md) — Like `prcp` but gzip-compresses the file, with the same one-line progress bar and a closing report.
- [prhash](src/prhash/README.md) — Hashes files (MD5/SHA1/SHA256/SHA512/Blake3) with a progress bar, shasum-compatible output.
- [r2-bucket-cleaner](src/r2-bucket-cleaner/README.md) — Lists and optionally clears all objects from a Cloudflare R2 bucket.
- [rcc](src/rcc/README.md) — Rust Cross Compiler — simplifies cross-compilation (target detection, `Cross.toml`, build).
- [reposize](src/reposize/README.md) — Calculates the total size of a git repository, human-readable.
- [repotidy](src/repotidy/README.md) — Runs `go mod tidy` in all `go.mod` directories within a git repo.
- [rr](src/rr/README.md) — Rust Remover — runs `cargo clean` across all Rust projects to free disk space.
- [runat](src/runat/README.md) — TUI to run a command at a specified time with a live countdown.
- [safeboard](src/safeboard/README.md) — Monitors the clipboard for dangerous/invisible Unicode used in copy-paste attacks.
- [seescc](src/seescc/README.md) — Self-refreshing terminal viewer for sccache statistics, with sparklines and a one-shot JSON mode.
- [sf](src/sf/README.md) — Size of Files — total size of files in directories, with optional suffix/prefix/substring filters.
- [sidecar](src/sidecar/README.md) — Makes, clones, and links the private data repositories (sidecars) of a host repository.
- [sirn](src/sirn/README.md) — Serve It Right Now — a zero-config HTTP file server; serves files or the current directory on a git-derived port.
- [spv](src/spv/README.md) — Smart Process Viewer — find and view processes by PID/name/regex, with optional cwd, open files, environment, and network connections.
- [subito](src/subito/README.md) — Subscribes to AWS IoT Core topics over a signed WebSocket and prints received messages, as text, indented JSON, or a hex dump.
- [swt](src/swt/README.md) — Subagent Worktree — isolated-worktree helper for parallel TDD (create/merge with green checks, list the children of a branch).
- [symfix](src/symfix/README.md) — Recursively finds broken symlinks and optionally repairs them, by prepending to or removing a prefix from the target, with a dry run.
- [tc](src/tc/README.md) — Token Count — counts estimated LLM tokens in files (multiple OpenAI tokenizers, stdin support).
- [thermal-watch](src/thermal-watch/README.md) — Shows whether an Apple Silicon Mac decreases its clock under sustained load, measuring the P-cluster frequency against the DVFS table of the chip.
- [tubeboard](src/tubeboard/README.md) — Extracts the video ID from a YouTube URL on the clipboard.
- [tvfind](src/tvfind/README.md) — Finds smart TVs on the local network, reports vendor, model, room name and firmware, and flags sets that are powered off.
- [ufa](src/ufa/README.md) — UniFi API — drives a UniFi Network controller through its Integration API and the cloud consoles of an Ubiquiti account through the Site Manager API.
- [unescapeboard](src/unescapeboard/README.md) — Unescapes one level of `\"`-style escaping in clipboard text.
- [update-aws-credentials](src/update-aws-credentials/README.md) — Writes AWS SSO clipboard credentials into your AWS config file.
- [uuidplz](src/uuidplz/README.md) — Prints a random v4 UUID, or a repeatable v5 UUID seeded from a string, a file's contents, or stdin.
- [vpn-tunnel](src/vpn-tunnel/README.md) — Generates Docker-based gluetun + ProtonVPN + WireGuard tunnels with helper scripts.
- [wb](src/wb/README.md) — Whoa, Buddy! — holds the combined CPU use of all processes of one name to a limit on macOS, and resumes them when it exits.
- [wdid](src/wdid/README.md) — What do I do — counts which tools of this workspace the atuin history uses, and `wdid defs` does the same for each shell alias and function.
- [whyslow](src/whyslow/README.md) — Why slow — one 1 s sample names the likely cause when a Mac is slow: which resource is short, and which groups of processes use it.
- [wifiqr](src/wifiqr/README.md) — Generates WiFi QR codes (with optional logo) for automatic device connection.
- [wl](src/wl/README.md) — Shows which process is listening on a given port, and says so when it cannot see the owner.
- [wn](src/wn/README.md) — What's next — walks a chain of GitHub issues, or each stream of a parallel-work plan, in order and names the first one still open.
- [wolly](src/wolly/README.md) — Wake-on-LAN tool that sends magic packets with auto subnet broadcast detection.
- [workit](src/workit/README.md) — Builds a Cargo workspace manifest from a directory tree, and audits each workspace of a tree against the build rules.
- [wu](src/wu/README.md) — Cross-platform "who's using" a file/directory/device (process name, PID, user, mode).
- [zth](src/zth/README.md) — Zero the Hero — recursively finds non-empty files that contain nothing but zero bytes.
