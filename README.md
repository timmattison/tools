# Fun tools written by Tim Mattison

[![CI](https://github.com/timmattison/tools/actions/workflows/ci.yml/badge.svg)](https://github.com/timmattison/tools/actions/workflows/ci.yml)

I started this repo forever ago (2014!) to hold some tools I needed at the time. I converted the tools from ~~Golang~~
to Rust for fun, and that conversion is now complete: no Go is left in this repository.

> **In a hurry?** See [TLDR.md](./TLDR.md) for a one-line description of every tool.

## Shared Libraries

### repowalker
A shared Rust library for walking repository directories with intelligent filtering and gitignore support. Used by `goup`, `polish`, and `nodeup` to provide consistent repository traversal with support for:
- Git repository and worktree detection
- Respecting `.gitignore` files and other ignore patterns
- Skipping `node_modules` directories
- Configurable filtering options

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

## The tools

- [aa](src/aa/README.md) — Quickly prints your AWS caller identity as JSON, no pager.
- [aws2env](src/aws2env/README.md) — Converts AWS credentials/config into env-var exports (use with `eval $(aws2env)`).
- [beta](src/beta/README.md) — Records and replays terminal sessions; exports to HTML players or MP4/GIF.
- [bibibi](src/bibibi/README.md) — Finds the commit that caused a regression, with a test from a later commit.
- [bm](src/bm/README.md) — Bulk Move — recursively find and move files matching a pattern to a destination.
- [cctop](src/cctop/README.md) — Claude Code top — one row for each live Claude Code session with its state, and a macOS notification when a session needs you.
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
- [msgs](src/msgs/README.md) — A macOS desktop app to browse, search, and export iMessage conversations.
- [ng](src/ng/README.md) — Navel-Gaze — watches JS/TS files and re-runs `pnpm lint` (or `--typecheck`) on change.
- [nle](src/nle/README.md) — Non-Linear Editor — a Dioxus desktop editor for `beta` terminal recordings.
- [nodenuke](src/nodenuke/README.md) — Removes `node_modules` directories and lock files throughout a repo.
- [nodeup](src/nodeup/README.md) — Updates npm/pnpm/yarn packages across all `package.json` directories.
- [nwt](src/nwt/README.md) — New Worktree — creates a git worktree with a random Docker-style name, and links the child repositories of a container into it.
- [occ](src/occ/README.md) — Old Claude Code — lists running Claude Code sessions oldest release first, with pid, uptime, session id, and directory.
- [op-cache](src/op-cache/README.md) — 1Password credential cache wrapping `op read` to avoid repeated prompts/Touch ID; names the caller of each prompt in a notification and an audit trail.

### Not moved yet

These tools keep their long entries in this file until each one moves to `src/<tool>/README.md`.

- prcp
    - Copies files with a beautiful progress bar using Unicode block characters. Supports wildcards, multi-file copy,
      directory trees (`-R`), and move mode (`--rm`) that removes each source only after every copy of that source
      passed its Blake3 check. After the last copy, a final check reports each change that another program or person
      made to the source or the destination during the run. Press space to pause/resume, Ctrl+C to cancel.
    - To install: `cargo install --git https://github.com/timmattison/tools prcp`
- prgz
    - Similar to `prcp` but instead of copying a file it gzip compresses it. It draws the same one-line progress bar
      that `prcp` draws, and it closes with the sizes, the duration, and the rates, with the thousands separators of
      your locale (`LC_ALL`, then `LC_NUMERIC`, then `LANG`). It asks before it replaces an output file that's
      already there, the same way `prcp` does; `-y`/`--yes` skips the prompt. On Unix, Ctrl-C stops the run and
      removes the part of the file it wrote, unless that file was already there and the run replaced it, in which
      case the part-written file stays; a second Ctrl-C ends the run at once and leaves the part file behind either
      way.
    - To install: `cargo install --git https://github.com/timmattison/tools prgz`
- update-aws-credentials
    - Takes AWS credentials from your clipboard in the format provided by AWS SSO and writes it to
      your AWS config file. This is useful if you're using AWS SSO and you want to use the AWS CLI locally.
    - In a mosh-rs session, it reads the clipboard of your client computer through the `pbpaste` shim that the
      mosh-rs server puts on `PATH`. That read needs `MOSH_ALLOW_PASTE=1` on the client. When paste is off, the shim
      runs the next `pbpaste` on `PATH`, which is the `pbpaste` of the server.
    - To install: `cargo install --git https://github.com/timmattison/tools update-aws-credentials`
- sf (size of files)
    - Shows you the total size of files in the specified directories (and subdirectories) in a human-readable format. 
      Supports optional filtering by suffix (e.g. `--suffix .mkv`), prefix (e.g. `--prefix IMG_`), or substring 
      (e.g. `--substring G_00`). Without filters, it shows the total size of all files. Doesn't assume suffixes have 
      a period in front of them so you need to include that if you want it.
    - To install: `cargo install --git https://github.com/timmattison/tools sf`
- tc (token count)
    - Counts estimated tokens in files, similar to how `wc` counts words/lines/characters. Useful for estimating
      LLM API costs and checking if content fits within context windows. Supports multiple OpenAI tokenizer models
      (GPT-3.5-turbo, GPT-4, GPT-4o) and can read from stdin or multiple files. Shows counts with
      thousands separators for easy reading.
    - To install: `cargo install --git https://github.com/timmattison/tools tc`
- thermal-watch
    - Shows whether this Apple Silicon Mac decreases its clock under sustained load. macOS reports two different
      signals and only one of them answers the question: the thermal pressure level (`Nominal`, `Fair`, `Serious`,
      `Critical`) tells applications to do less work and stays `Nominal` through most real throttling, while the
      measured P-cluster frequency against the DVFS table of the chip is the ground truth. This tool samples both
      once a second, optionally makes its own full P-core load, and reports how far the clock decayed from its
      early peak. `--load` makes the load, `--duration` sets how long, up to 86400 seconds, and `--json` prints
      one object per sample and then one final object that carries the verdict.
      Needs `sudo`, because `powermetrics` does.
    - To install: `cargo install --git https://github.com/timmattison/tools thermal-watch`
- unescapeboard
    - Waits for text with `\\"` in it to be put on the clipboard and then unescapes one level of it.
    - In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
      reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
    - To install: `cargo install --git https://github.com/timmattison/tools unescapeboard`
- prhash
    - Hashes files with the requested hashing algorithm (MD5, SHA1, SHA256, SHA512, Blake3) and shows the progress
      in the console with a beautiful progress bar using Unicode block characters. Outputs results in shasum-compatible
      format. Good for hashing very large files. You must specify the algorithm with `-a/--algorithm`. Press space
      to pause/resume, Ctrl+C to cancel.
    - To install: `cargo install --git https://github.com/timmattison/tools prhash`
- subito
    - Subscribes to a list of topics on AWS IoT Core and prints out the messages it receives. This is useful for
      debugging and testing. I was going to call it `subiot` but `subito` actually means "immediately" in Italian and
      I thought that was cooler. Just run `subito topic1 topic2 topic3 ...` and you'll see the messages. It takes the
      credentials and the region from the ambient AWS configuration, the same chain the AWS CLI reads, and connects
      over a WebSocket it signs itself. The messages go to standard output and every other line goes to standard
      error, so `subito 'sensors/#' | jq` reads the messages and nothing else. It waits for the broker to answer
      each subscription, so a topic the policy denies says `Subscription refused` on standard error instead of
      staying silent. A payload that is not printable text prints as a hex dump, so a stray escape sequence cannot
      change your terminal. A topic goes through the printer on its own, under a stricter rule, because the tool
      prints a topic on a line of its own. A topic that holds a tab, a line feed or a carriage return also prints as
      a hex dump. A publisher therefore cannot write a whole message of its own with the topic. A connection that
      drops comes back, with a fresh signature and a wait that doubles up to thirty seconds. `Ctrl-C` stops the tool
      at once at every step of that cycle — while it reads credentials and signs a URL, while a session runs, and
      while it waits before the next attempt — and it sends a DISCONNECT for a session that is open, then exits 0.
        - `--qos <0|1|2>` sets the quality of service of each subscription. The default is 0.
        - `--endpoint <host>` names the AWS IoT data endpoint and skips the `DescribeEndpoint` call.
        - `--json` prints a payload that holds JSON with indentation.
    - To install: `cargo install --git https://github.com/timmattison/tools subito`
- portplz
    - Generates an unprivileged port number based on the name of the current directory, the git branch, and the current
      user. Mixing in the user lets two people run the same branch of the same repo at the same time without colliding.
      Because the user is mixed in, the derived port is *not* the same across machines by default — different
      deployments, instances, or VMs run the service under different uids and so land on different ports. To get a port
      that stays consistent across deployments and separate instances/VMs — say, for a service living behind a reverse
      proxy — set `PORTPLZ_UID` to the same fixed integer on each, which overrides the detected user and pins the port.
        - `-n/--name <NAME>` names one application apart from the others in the same repo, so a project that holds a
          site and an API gives each of them its own port: `portplz --name api` and `portplz --name tim.mattison.org`
          differ from each other and from the plain `portplz`. The name is a third component beside the repo and the
          branch and replaces neither, so the same name in two repos still gives two ports. Every port derived without
          a name keeps the value it has today. An empty name is refused, so `portplz -n "$APP"` with `APP` unset gives
          an error and not a different port.
    - To install: `cargo install --git https://github.com/timmattison/tools portplz`
- sirn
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
- uuidplz
    - Generates UUIDs. With no input it prints a random v4 UUID. Given a string or a file it seeds a name-based
      v5 (SHA-1) UUID, so the same input always produces the same UUID — handy for stable, reproducible IDs. The
      argument is auto-detected as a file when it names one (override with `--string`/`--file`), and piped stdin
      is hashed too (empty stdin falls back to random). The namespace defaults to the RFC 4122 URL namespace and
      can be overridden with `--namespace <uuid>`. The bare UUID goes to stdout (pipe-friendly); `-v/--verbose`
      explains the derivation on stderr. Examples: `uuidplz`, `uuidplz "my-key"`, `uuidplz config.json`,
      `cat data.bin | uuidplz`, `uuidplz --namespace 6ba7b810-9dad-11d1-80b4-00c04fd430c8 example.com`.
    - To install: `cargo install --git https://github.com/timmattison/tools uuidplz`
- tubeboard
    - Waits for text that looks like a YouTube video URL to be put on the clipboard and then extracts the video ID from
      it.
      I use this for deep linking videos to my Roku TVs through their APIs.
    - In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
      reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
    - To install: `cargo install --git https://github.com/timmattison/tools tubeboard`
- safeboard
    - Monitors clipboard for dangerous Unicode characters that could be used in copy-paste attacks. Detects invisible 
      characters like zero-width spaces, directional overrides, and private use area characters that attackers use to 
      hide malicious code or commands. Options include `--audible` for sound alerts and `--modify` to prepend a warning 
      to dangerous content. Includes a test script to verify functionality.
    - In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
      reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
    - To install: `cargo install --git https://github.com/timmattison/tools safeboard`
- spv (smart process viewer)
    - Smart process viewer with enhanced filtering and display. Find processes by PID (single or comma-separated),
      name pattern (case-insensitive substring), or regex. Add `--case-sensitive` to make the substring search
      respect case, and `--full` to search the whole command line the way `pgrep -f` does. Displays process info in
      a formatted table or raw output. Optionally shows working directories (`--cwd`), open files (`--lsof`),
      environment variables (`--env`), and network connections (`--net`). `--all` turns on every section. A value
      whose name reads like a credential is hidden, and `--show-secrets` prints it in full. A section that cannot be
      read says why, and a run that touches a process belonging to another user says that sudo is needed. Examples:
      `spv 77763`, `spv node`, `spv --regex 'node.*'`, `spv --cwd --lsof zsh`, `spv --all --full deploy.sh`.
    - A pattern of exactly one PID (`spv 77763`) prints a detail card instead of the table. The card shows the whole
      command line, the executable, the working directory, the start time with the elapsed time, and the chain of
      parents up to PID 1, each parent with its full command line. The table has one `Parent <pid>` row for each
      parent, nearest first, and a long command wraps inside its own row. No value is truncated: a long value wraps at
      the width of the terminal. `--raw` prints the card as `key: value` lines, with one `parent: <pid> <command>` line
      for each parent. A row that the kernel withholds says `(needs sudo)` for a process of another user. The other
      section flags add their sections under the card. A list of PIDs (`spv 77763,82313`) and a name pattern print
      the table, also when only one process matches.
    - This tool replaces `procinfo`, which was removed. `procinfo` did not work on macOS. A `procinfo` user meets
      three changes:
        - A search that matches nothing exits 1. `procinfo` exited 0.
        - The open files and network sections need `--lsof`, `--net`, or `--all`. `procinfo` printed both by default.
        - A name search reads the executable name. `procinfo` read the whole command line, and `--full` gives that
          reach back.
    - To install: `cargo install --git https://github.com/timmattison/tools spv`
- pk (process killer)
    - Process killer with dry-run mode and detailed feedback. Uses macOS's libproc API (same as Activity Monitor)
      to find processes that `ps` and `pkill` cannot see (like version-named XPC services). Shows what was killed,
      what failed with error messages, and warns if nothing matched. Supports dry-run (`-n`), regex matching (`-r`),
      exact name matching (`-e`), and signal selection (`-s` or `-9` for SIGKILL). Examples: `pk --dry-run 2.1.29`,
      `pk -9 zombie`, `pk --regex '2\.1\.\d+'`.
    - To install: `cargo install --git https://github.com/timmattison/tools pk`
- wifiqr
    - Generates QR codes for WiFi networks that, when scanned by a mobile device, allow the device to automatically
      connect to the WiFi network without manually entering credentials. Supports custom resolution, adding a logo
      in the center of the QR code, and adjusting the logo size.
    - To install: `cargo install --git https://github.com/timmattison/tools wifiqr`
- wu
    - Cross-platform tool to identify which processes have a file, directory, or device open. "Who's using" a file or
      path. Shows process name, PID, user, and access mode. Supports multiple paths and recursive directory scanning.
      Works on macOS (using lsof), Linux (using /proc), and Windows (using system APIs). Supports JSON output and verbose mode.
    - To install: `cargo install --git https://github.com/timmattison/tools wu`
- symfix
    - Recursively scans directories for broken symlinks and optionally repairs them. Can prepend a string to, or
      remove a prefix from, a broken symlink target. `--dry-run` prints every planned change and touches nothing.
      Useful after moving directories or restructuring a project.
    - To install: `cargo install --git https://github.com/timmattison/tools symfix`
- tvfind
    - Finds smart TVs on your network and reports vendor, model, room name and firmware version. Queries each host
      directly on the two ports TV firmware answers on — Roku ECP (8060) and Chromecast built-in (8008) — rather than
      relying on SSDP or mDNS, which access points routinely filter between radios. Filter to one brand with
      `--vendor tcl`. When nmap is installed it also cross-checks the ARP table against the OUI database to flag
      televisions that are powered off and therefore answering nothing.
    - To install: `cargo install --git https://github.com/timmattison/tools tvfind`
- wl
    - Shows which process is listening on a given port. Useful for identifying what program is using a specific port
      on your system. Supports verbose output to show detailed socket information.
    - Without root, `wl` sees only the processes that you own. Run it under `sudo` for a complete answer. When a run
      without root names no process, `wl` writes a note about this limit to standard error, unless the port is
      free.
    - `wl` gives one of these answers:
        - `PID: … Process: … Socket: …`, one line for each process that it sees on the port.
        - `Port <port> is in use, but no owning process is visible to the current user.` The kernel's list of
          listening sockets holds the port, and a process that `wl` cannot see owns it.
        - `No processes listening on port <port>`. A complete read of that list found no listener on the port.
        - `Cannot tell whether port <port> is in use`. `wl` reads that list on macOS and Linux only, so this is the
          answer on each other platform, and also when the read does not complete.
        - `Error getting listeners`, with exit status 1, when `wl` cannot list the processes at all.
    - To install: `cargo install --git https://github.com/timmattison/tools wl`
- wolly
    - Wake-on-LAN tool to remotely wake computers by sending magic packets. Features automatic subnet broadcast
      detection, sends multiple packets for reliability (default: 3), supports both WoL ports (7 and 9), and
      includes comprehensive troubleshooting hints. Supports multiple MAC address formats (colon-separated,
      dash-separated, or no separators). Perfect for reliably waking computers on your local network.
    - To install: `cargo install --git https://github.com/timmattison/tools wolly`
- repotidy
    - Runs `go mod tidy` in all directories containing go.mod files within a git repository. Automatically finds
      the repository root and cleans up Go module dependencies throughout the entire codebase.
    - To install: `cargo install --git https://github.com/timmattison/tools repotidy`
- reposize
    - Calculates and displays the total size of a git repository in human-readable format. Shows the total
      byte count with thousands separators based on your locale.
    - To install: `cargo install --git https://github.com/timmattison/tools reposize`
- polish
    - Polishes Rust dependencies in a git repository. Automatically finds all Cargo.toml files and
      updates dependencies. Supports `--latest` flag to use cargo-edit's `cargo upgrade` for latest
      versions (requires cargo-edit installed), otherwise uses standard `cargo update`.
    - To install: `cargo install --git https://github.com/timmattison/tools polish`
- runat
    - TUI tool to run commands at a specified time with a real-time countdown display. Supports various
      time formats including RFC3339, local time, and time-only (runs today or tomorrow). Shows
      current time, target time, and remaining time with styled output. Press Ctrl-C to cancel.
    - To install: `cargo install --git https://github.com/timmattison/tools runat`
- rr
    - Rust remover - runs `cargo clean` in all Rust projects to free disk space. Shows the size of each
      target directory before cleaning. Supports `--dry-run` to preview what would be cleaned and
      `--no-root` to start from current directory. Displays total space freed after completion.
    - To install: `cargo install --git https://github.com/timmattison/tools rr`
- rcc
    - Rust Cross Compiler helper - simplifies Rust cross-compilation by automatically determining target 
      architectures from uname output, managing Cross.toml configuration, and executing cross build commands. 
      Eliminates the complexity of setting up cross-compilation environments by handling target detection, 
      Docker image configuration, and build execution automatically.
    - To install: `cargo install --git https://github.com/timmattison/tools rcc`
- r2-bucket-cleaner
    - Lists and optionally clears all objects from a Cloudflare R2 bucket using the wrangler CLI. Features 
      parallel deletion with 10 concurrent operations, automatic pagination handling with the `--all` flag, 
      and progress tracking. Includes safety confirmation prompts and retry logic for reliability.
    - To install: `cargo install --git https://github.com/timmattison/tools r2-bucket-cleaner`
- seescc (sccache stats viewer)
  - Self-refreshing terminal viewer for [sccache](https://github.com/mozilla/sccache) statistics —
    no `viddy`/`watch` wrapper needed. Polls `sccache --show-stats --stats-format=json` on a timer
    (default 1s) and draws a compact, Rust-focused table with Unicode sparklines (`▁▂▃▄▅▆▇` —
    capped below the full block so adjacent rows never visually merge) showing recent activity per
    metric over a configurable history window (default 15m). Counters spark per-bucket deltas, hit
    rate sparks the windowed rate with each bar colored green or red by whether the rate rose or
    fell in that slice, and a mid-run `sccache --zero-stats` never draws a spurious spike. Quit
    with `q`, `Esc`, or Ctrl-C.
    `--one-shot` renders a single frame for scripting (implied when stdout is not a TTY);
    `--one-shot --format json` emits the selected metrics as a JSON object for `jq`. Configure via
    `~/.config/seescc/config.toml` (`--write-default-config` scaffolds an annotated one):
    `poll_interval`/`window` (durations like `500ms`, `1s`, `15m`, `1h`), `languages` (per-language
    metrics filtered to these; `[]` sums all), and `metrics` rows in display order with optional
    `label` and `spark`. Metric keys: per-language `cache_hits`, `cache_misses`, `cache_errors`,
    `hit_rate`; global `compile_requests`, `requests_executed`, `requests_not_cacheable`,
    `requests_not_compile`, `requests_unsupported_compiler`, `cache_writes`, `compilations`,
    `compile_fails`, `forced_recaches`, `cache_size`, `max_cache_size` (an unknown key errors with
    the full catalog). A transient poll failure shows an error banner and keeps the last good
    numbers on screen.
  - To install: `cargo install --git https://github.com/timmattison/tools seescc`
- tsm (terminal session manager)
  - Records every shell command you run via a precmd hook, writing JSONL session logs you can later
    search and replay. `tsm shell-init <shell>` emits the hook snippet to eval; `tsm record` is the
    per-command recorder invoked by the hook.
  - To install: `cargo install --git https://github.com/timmattison/tools tsm`
- vpn-tunnel
  - Generates Docker-based VPN tunnels using gluetun + ProtonVPN + WireGuard. Produces a ready-to-run
    `docker-compose.yml` plus helper scripts. Reads the `credential*` fields of a 1Password item
    through op-cache and picks the first WireGuard credential that no running tunnel holds. A
    regenerated directory keeps the credential that its `.env` names, unless a tunnel of another
    container name holds it. A directory whose `.env` names no credential, for example one generated
    before that line existed, keeps the credential whose key its own running tunnel holds.
    `generate` stops when docker cannot report the running tunnels.
    Supports per-city pinning or US-wide IP diversity and configurable container prefixes.
  - To install: `cargo install --git https://github.com/timmattison/tools vpn-tunnel`
- swt (subagent worktree)
  - Subagent worktree helper for parallel TDD. `swt create <name>` spins up an isolated worktree on a
    new branch and runs the green check *inside* it — a clean checkout of HEAD, so uncommitted parent
    state can't fake a pass — tearing the worktree and branch back down if it fails; `swt merge <path>`
    refuses unless both worktrees are clean and green, rebases if the parent advanced,
    fast-forward-merges, and cleans up. Concurrent merges are serialized via a `swt.lock` in the git
    directory *shared* by every worktree of the repo (`git rev-parse --git-common-dir`), so two merges
    launched from two different worktrees of one repo contend for the same lock. Drop an executable
    `.swt-check` at the parent repo root to override the default green check.
  - A SIGHUP, SIGINT, or SIGTERM removes what the run holds: the unverified worktree and its branch of
    `swt create`, or the merge lock of `swt merge`. The run then exits 128 + the signal (129, 130, or
    143). A closed terminal window, a dropped SSH session, or a killed tmux pane sends SIGHUP. A
    signal that arrives while `swt` holds nothing keeps its default action. If a signal arrives while
    `swt` removes the worktree and the branch of a red check, `swt` finishes both removals first. The
    run then exits 1 or ends by the signal. A signal that the parent set to ignore stays ignored, so
    `nohup swt merge <path> &` survives a closed terminal. A signal to the whole process group also
    stops the green check, and the run can then exit 1 in place of 128 + the signal. Nothing stays
    behind in that case either.
  - In a parent worktree on the branch `<branch>`, `swt create <name>` makes the branch
    `swt/<branch>/<name>-<token>` and the directory `<parent-worktree-name>--<name>-<token>.swt`
    beside the parent. One token keys both names, and `ls` shows each child next to its parent.
    `swt create` refuses a detached HEAD before it creates anything, because a detached HEAD has no
    branch to relate the child to.
  - `swt list` prints the child worktrees of the branch that is checked out where it runs. Each child
    is one line on stdout, sorted by path: the path, a tab, and the branch. The path can go directly
    to `swt merge`. A child whose directory is gone gets a third field, `prunable`. With no children,
    stdout is empty, a note goes to stderr, and the exit status is 0. On a detached HEAD, `swt list`
    exits 1 and says why. A failure also leaves stdout empty, for example on a detached HEAD, or
    when `swt` is not on the `PATH` of a hook. Thus a check must read the exit status before it
    reads stdout. This check gives 0 for children, 1 for no children, and 2 for a failure:
    `children="$(swt list)" || exit 2; [ -n "$children" ]`. `swt list` shows a child only when the
    parent in the branch of the child is equal to the current branch. A prefix is not sufficient:
    the children of `feat/foo` are not children of `feat`. Worktrees in the old format
    `swt/<name>-<token>` have no parent in their branch, so `swt list` does not show them.
  - A hook or a skill can find the child branches with plain git, without `swt`:

    ```sh
    git for-each-ref --format='%(refname:short)' "refs/heads/swt/$(git branch --show-current)/*"
    ```

    In `git for-each-ref`, `*` does not match `/`, so the pattern for `feat` leaves out the children
    of `feat/foo`. Do not use `git branch --list 'swt/feat/*'`, where `*` matches `/`. Do not get the
    branch from `git symbolic-ref --short HEAD`, which prints `heads/feat` when a tag `feat` exists.
    This command finds child branches, and `swt list` finds child worktrees.
  - To install: `cargo install --git https://github.com/timmattison/tools swt`
  - Upgrading from the old TypeScript version: it was installed by symlinking `swt/swt.ts` into your
    `PATH`. That file is gone, so the symlink now dangles — and depending on `PATH` order it can keep
    shadowing the installed binary. Remove it (`rm ~/.local/bin/swt`) and run the `cargo install` above.
- zth (zero the hero)
  - Recursively finds files that are larger than zero bytes and contain nothing but zero bytes, then
    prints their absolute paths - the wreckage a failed copy, a truncated restore, or a dying disk
    leaves behind. Each file is read only until its first non-zero byte, so a directory of ordinary
    files costs one read apiece no matter how large they are. The directory walk runs alongside the
    reads, so the progress bar's "discovered" count keeps climbing while files are already being
    scanned, and the estimate follows it. Errors are skipped in silence: unreadable files and
    directories, a path that does not exist, a file that vanishes mid-scan. Nothing but results ever
    reaches stdout, and nothing at all reaches stderr, so `zth /data > suspects.txt` just works.
  - Usage: `zth <PATH>`, `zth -j 32 /mnt/backups` (more readers for a network or spinning-rust
    volume; defaults to the machine's core count).
  - To install: `cargo install --git https://github.com/timmattison/tools zth`
- wn (what's next)
  - Walks a chain of GitHub issues in the order it is written — `wn "#277 → #278 ∥ #279 → #280"`
    — and names the first one that is still open. Prints one row for each issue in the chain,
    in order, with its state and its one-line title, then the command that starts the next one:
    `Start #278 next with 'si 278'`.
  - `si` is a shell function you supply — this repository ships none — and it is the default
    because it is the name the plans here are written with. Set `WN_START_COMMAND` to name a
    different one, and it goes in as it is written, whole command lines included:
    `export WN_START_COMMAND='gh issue develop'` makes the answer read
    `Start #278 next with 'gh issue develop 278'`. An empty value falls back to `si`.
  - An open pull request is work that exists already, so the answer names no start command for
    it, and none for the issue it closes. It tells the reader to finish the pull request instead,
    and it names the issue that pull request closes when the plan names one:
    `Finish PR #515 (closes #512) next: review it and merge it`. The summary of a plan writes the
    same step as `→ PR #515 (closes #512)  review it and merge it`, with its words in the column
    where the other streams write their start commands. A plan that says `#4 (in flight, PR #15)`
    thus sends the reader to review and merge `#15`, and not to start `#4` a second time. A step
    that names only the issue of an open pull request, such as `#512`, gets the same answer, in
    whichever stream it stands.
  - Every separator means the same thing: the issue on the left comes before the issue on the
    right. `→`, `->`, `∥`, `||`, `─`, `━`, `═`, a comma, and a semicolon all read as "then", so a
    chain pasted out of a plan works whichever way it was typed. The double bar is read as an
    arrow on purpose, because a chain handed to `wn` is a chain somebody decided to walk in order.
    The three horizontal strokes of the box-drawing block read as "then" because a picture of one
    line is a chain: a reader who draws `#1 ──→ #2` draws the tail of the arrow with a stroke, and
    without those strokes the run `──` reaches the chain reader as one token and earns a refusal.
    Quote the chain: a shell reads an unquoted `#` as the start of a comment.
  - The chain comes out of the first input that holds one: the argument, then standard input,
    then the system clipboard, then a run of `claude` that builds a plan. A chain almost always
    starts as text somebody copied out of a plan, an issue, or a comment, so `wn` alone answers
    the chain you just copied. A pipe still outranks the clipboard, because a pipe is explicit,
    and an empty pipe walks on to the clipboard — a run whose parent handed it `/dev/null` did
    not ask for an empty chain. Set `WN_NO_CLIPBOARD` to any value with a character in it to turn
    the clipboard off. An empty value leaves the clipboard on, because an exported but empty
    variable is a common accident. The clipboard is also the cache a run of `claude` writes its
    plan to, so a reader who turns the clipboard off turns that cache off with it: every bare
    `wn` then pays for a new run and keeps nothing.
  - In a mosh-rs session, the clipboard is the clipboard of your client computer. `wn` reads the
    chain through the `pbpaste` shim that the mosh-rs server puts on `PATH`, and it keeps a plan
    through the `pbcopy` shim. A read needs `MOSH_ALLOW_PASTE=1` on the client. When paste is
    off, the shim runs the next `pbpaste` on `PATH`, which is the `pbpaste` of the server.
  - One GraphQL query through `gh` answers every number of the chain, so a chain of six issues
    costs one round trip and one unit of the rate limit, and the credential is the one `gh`
    already holds. Each round of blockers that stand nowhere in the chain costs one query more, as
    the order check below says. Pull request numbers work too: merged counts as done, and closed
    without a merge counts as dropped. An issue closed as not planned or as a duplicate is marked
    `⊘` rather than `✓`, because the chain walked past it rather than through it.
  - Two things earn a note under the answer. A number the repository does not have is reported
    and never named as the next step, and the run exits `1` — a typo in a chain of six is
    otherwise invisible, because the other five still name a step to take. An issue that is
    closed after the next one is reported as done out of order, because the plan in your head is
    then wrong and nothing else would say so.
  - A plan of parallel work is a second shape of input, and it is not a change to the first one.
    The `plan-parallel-work` skill writes a plan as a set of streams, each with an `Order` field,
    and the streams run at the same time. `wn` reads the whole plan and names the step to take
    in every stream, under one summary that carries all of them. All three written forms work: the
    records a terminal prints, the Markdown table a file holds, and the box-drawn table the report
    arrives on the clipboard as. No flag says which shape the text is, because the shape of the
    text already does, so `pbpaste | wn` answers a plan the same way it answers a chain. A table
    ends at the first line that is not a row of it, so a whole report pastes in cleanly: the
    Housekeeping table under the streams is not more work to start.
  - One reader takes all three tables, under three rules. A line drawn out of `─ ━ ═ - = + : _`
    and the corners beside them carries no data, which deletes `┌─┬─┐`, `├─┼─┤`, `└─┴─┘`, the
    `+---+` of an ASCII table, and both dividers of a Markdown one — `| --- |` and the `|:--- |
    ---:|` that carries an alignment colon. A bar and a space stand in such a line as well, and
    they draw nothing, so the line holds three marks at the least: the empty row `|   |   |` is a
    row and never a rule, and a rule in its place would cut a row that wraps in two. A row splits
    on the bar and never on a column position, so an em dash or a Japanese character inside one
    cell shifts no cell after it. A row that wraps onto a second line joins the row above it, and
    three readings say which lines wrap. The `├─┼─┤` rules give the first one wherever they stand
    between two rows: a row opens under a rule and takes every line up to the next one. That
    reading asks nothing of the cells, so a wrap that falls in the middle of a chain — between a
    step and the annotation in parentheses that follows it, or between two steps — stays one row.
    A Markdown table gives the second: a body that opens with `| --- |` writes one row on each
    line, because one row of a Markdown table is one line. An empty `Order` cell there is a stream
    that names no chain, and `wn` names that stream rather than dropping it. A table that carries
    neither mark gives the third and is read by its `Order` cell: that cell is empty or it opens
    with an arrow, because a step of a chain never does. Reading the first cell would be simpler
    and wrong — a label wraps as readily as a chain. The header names the column count, so a row
    that splits into another one holds a bar nobody escaped, and `wn` prints that row and exits
    `2` rather than reading its `Notes` as a chain.
  - Two fields are read for numbers: `Order`, which is a chain, and `Waits for`, which is a set
    and stands below. `Stream`, `Zone`, and `Notes` are never read for numbers, and that rule is
    what makes the feature work: `Notes` is prose about code, and prose about code is full of
    numbers. `main.rs:1566-1650` is not `#1566` and `#1650`, and `265 lines apart in a 5113-line
    file` is not `#265` — though `#265` is a real issue of this repository, and in one plan it is
    the first step of another stream of that same plan. The digits alone cannot part a count of
    lines from the number of an issue. Only the field they stand in can.
  - A pull request and the issue it closes are one step, not two. `PR#344 (#341)` gets one row,
    and the row writes the pair the same way, so the reader sees which number is the work. A pull
    request alone writes `PR#344`, and an issue writes the bare `#344`. The state of that row is
    the state of the pull request, because the pull request is the work. `wn` asks GitHub about
    both numbers, and a pair whose two states disagree earns a note — a merged pull request whose
    issue is still open is a real condition, and nothing else reports it.
  - A plan writes that pair the other way round as well, and it writes prose beside it: `#4 (in
    flight, PR #15)` is the issue `#4` whose work is the pull request `#15`, and `#12 (human)` is
    one issue with a note about who does it. So a group in parentheses annotates the step to its
    left and never opens one. Inside a group, only a word carrying the `#` is a number, and a `PR`
    in front of one marks that number as the work — which is why `#4 (in flight, PR #15)` gives the
    row `PR#15 (#4)`, the same step `PR#344 (#341)` gives. Every other word is prose that `wn`
    drops, so `#4 (30-line window)` holds one number: the `30` carries no hash. That prose holds a
    parenthesis as readily as a word, so a group counts its depth and the parenthesis that brings
    the depth to zero is the one that closes it: `#4 (a note (see the docs)) → #7` is two steps,
    and `#4 (in flight (rebasing), PR #15)` still gives the row `PR#15 (#4)`. A group that never
    closes is refused, because where it ends is a guess — and a nested parenthesis closes the group
    it opened and no other, so `#4 (a (b) c` is refused as well.
  - One GraphQL query answers every number of the plan, as it does for one chain. A plan of seven
    streams and eighteen numbers costs one round trip and one unit of the rate limit, and a number
    that stands in two streams is asked about once and reported in both. Each round of blockers
    that stand nowhere in the plan costs one query more, as the order check below says. A stream
    that names a number the repository does not have keeps its row and its note, the other streams
    still answer, and the run exits `1`.
  - A fifth column carries the one edge a table of streams could not: one stream that waits for a
    step of another. `Waits for` stands beside `Stream`, `Order`, `Zone`, and `Notes`, it is
    matched with the case ignored as those four are, and the record form writes it as the field
    `Waits for:`.

    ```
    | Stream | Order | Waits for | Zone | Notes |
    |--------|-------|-----------|------|-------|
    | S0 — daemon leak | #96 | | crates/tsm (serve.rs) | Do first, solo. |
    | S1 — lifecycle | #91 | #96 | crates/tsm (kill.rs) | |
    | S2 — install | #89 → #94 | #96, #91 | crates/tsm (shell-init) | Same hotspot as S1. |
    | S3 — keymap | #86 | | packages/web | Disjoint. |
    ```

    A plan that wrote that edge in a callout above the table instead sends two of three readers at
    work that is blocked, and the answer is wrong in the one direction that costs a morning. The
    plan did not lie. The table carried no edge.
  - The cell holds steps, in the shape `Order` holds them: `#96` is one step, `#96, #91` is two,
    and `PR#344 (#341)` is one step that holds a pair. A separator inside the cell says nothing
    about order. `Order` is a chain and `Waits for` is a set, so `#96 → #91` and `#96, #91` mean
    the same thing — both numbers must finish before the stream starts. Reading the cell as a
    chain would claim an edge from `#96` to `#91` that the plan never wrote. A cell that names
    the issue of a pair some `Order` writes reaches that pair. `#341` in a cell reaches the step
    `PR#344 (#341)`, because the two numbers name one piece of work. One piece of work is one
    row, and a wait on the issue of a pair names no second thing to start.
  - Every step of the cell comes before the first step of the stream, and before that step alone,
    because the steps inside the stream keep the edges `Order` already gives them. The plan above
    thus draws `#96 → #91`, `#96 → #89`, `#91 → #89`, and `#89 → #94`. That is a graph, and it is
    the graph a picture draws, so a plan that carries such an edge answers the way a picture
    answers and earns no second report: one row for each step in a topological order, `→` on every
    ready step and `·` on a blocked one, `waits for #96, #91` on the row of `#89`, and one line
    for each step somebody can take now. The plan above names `#96` and `#86` while every issue is
    open, and it names `#91` and `#86` once `#96` is closed.
  - An empty cell is a stream nothing outside it blocks, and it is the common case. An absent
    column is a plan with no cross-stream edge at all, which is every plan written before this
    landed: such a plan still answers as one block for each stream under one summary, and
    nothing about it changed. A cell that names the first step of its own stream draws no edge
    either, because such an edge runs from a step to itself and says nothing. A cell that names
    the issue of that first step draws no edge for the same reason, because that issue names
    that same step.
  - Three things are refused. A cell whose text is not a step earns the message a bad `Order` cell
    earns, naming the stream and the text: `after the leak lands` names no issue, and the reason a
    stream waits is prose that belongs in `Notes`. An order that returns to itself is a cycle, so
    `wn` names the numbers that hold the knot and exits `2` without asking GitHub anything. Two
    streams that wait for each other are the common shape of one, and a cell that names a later
    step of its own stream is another: that cell says the step comes before the first step of the
    stream while `Order` says the opposite, and one half of a contradiction is no answer. A
    blocker the repository does not have keeps its row and its note, and the run exits `1`,
    because a blocker that is a typo is a stream that waits forever.
  - Every plan is held to what its own issues say comes first, because a person or a run of a
    model writes the plan and either can get the order wrong. The query asks for the body of
    every issue, and a body names a blocker in the shape the `to-issues` skill writes: a list item
    or a paragraph under a `Blocked by` or `Depends on` heading, or a block that starts with that
    label, as in `**Blocked by:** #12`. A heading is a block too, so `## Blocked by #12` names #12
    on the line of the heading. The URL of an issue or a pull request of the repository, as in
    `https://github.com/owner/name/issues/12`, names #12 the same way, and so does `owner/name#12`.
    Both forms ignore the case of the owner and the name, and either form of another repository
    names nothing. Only the numbers at the start of a block count, so `It can run beside #169.`
    under the heading blocks nothing. A paragraph after the list names nothing when words follow its
    numbers, because an author writes notes on a list after it. So `#79 also changes the view.`
    under the list blocks nothing. But `#79` alone, a paragraph with its own label, and a paragraph
    under a later heading still name their numbers. In a section that holds no list, `#79 also
    changes the view.` names #79. A phrase in the middle of a sentence counts
    for nothing either, because a line of a tracker such as `#12 (blocked by #11)` says what blocks
    another issue. A number struck through, as in `~~#21~~`, counts for nothing, because an author
    strikes a blocker through to take it back. A number inside an HTML comment, as in
    `<!-- - #31 -->`, counts for nothing, because GitHub does not show a comment and an issue
    template writes its examples in one.
  - A plan that puts an issue before its own blocker is refused, and the run exits `2`: `the order
    puts #170 before #168, but #170 says it is blocked by #168`. That is the plan that sent a
    reader to #170. A blocker the plan leaves out joins the answer instead, and the answer then
    reads the way a picture reads, with `waits for #168` on the row and the note `#170 waits for
    #168: the issue says so, and the order does not.` A blocker that stands nowhere in the plan
    costs one more query for each round of such blockers. Only an open issue names a blocker, and
    a finished blocker changes nothing, so work that is already done never refuses a plan. Any
    other blocker holds work back. An open one joins the answer with the blockers it names in
    turn, and a number the repository does not have joins it as a step that nobody can start,
    because nothing is known about it. A chain goes through the same check, so `wn "#170"` names #168 first. A blocker that
    the order holds only through finished work, or only in another stream, joins the answer the
    same way. Without that wait, the answer names the issue while its blocker is open. A plan of
    streams that names one number in two orders answers while no issue adds a wait to it and
    neither order puts an issue before its own blocker, and once an issue adds a wait, the answer
    must be a graph and a graph cannot hold that cycle, so the run exits `2` and names both: `the
    order returns to #1 and #2, and #5 waits for #6`.
  - A plan drawn as a picture is a third shape of input, and it says the one thing that no chain
    and no table says: two streams that join.

    ```
    #242 ──→ #247 ──┐
                    ├──→ #249  (gallery)
    #246 ──→ #248 ──┘
    ```

    That picture says four things. Do `#242` before `#247`. Do `#246` before `#248`. Do both
    `#247` and `#248` before `#249`. Work the top row and the bottom row at the same time, because
    nothing joins them until `#249`. A picture reads from left to right, always, and an arrowhead
    confirms that direction rather than sets it: a wire drawn with `──` alone says the same order
    as one drawn with `──→`.
  - The meaning of a picture is its geometry, so `wn` builds a grid of the text and walks it under
    four rules. A connector character is a wire, and it names the sides it touches: `─` touches
    left and right, `│` touches up and down, and `┐` touches left and down. Two wires that face
    each other are one net, so one net runs from the first stroke of `──→` to the point of the
    arrow. A net has ports on its left and ports on its right, and a port is the text that stands
    beyond a free end of the net. Every left port comes before every right port, so the net that
    joins the two rows above, with the left ports `#247` and `#248` and the right port `#249`,
    draws two edges. A port is a step and not a bare number, so `#249  (gallery)` is the step
    `#249` and `gallery` is prose, as it is in a plan.
  - The light set, the heavy set, and the double set all draw wires — `─ ━ ═`, `│ ┃ ║`, and every
    corner, tee, and cross beside them — and so do the ASCII spellings `-`, `|`, `+`, and `>`. An
    ASCII `-`, `|`, `+`, or `>` is a wire only when a neighbor on a side it touches draws a wire
    as well, and it draws no wire when the run it stands in ends at a letter. Prose holds all four
    of those characters, and a neighbor alone is too little: the two hyphens of `--hidden` stand
    beside each other, so a label such as `#249  (pass --hidden)` would run a wire through the
    prose of a port. `wn` reads the run and never the one character, so `a 30-line window` holds
    no wire, `(pass --hidden)` holds none, and `#1-->#2` holds one, because a digit and a `#` are
    no letters. A box-drawing character never stands inside a word, so it needs no such test.
  - The readers are tried in one order: the JSON document first, the record form and the table
    form of a plan second, the picture third, and the chain last. A picture claims the text
    when one of its nets joins two steps that stand on different lines. That rule is what keeps
    `#1 ──→ #2` a chain, because both of its steps stand on one line. It claims the text as
    well when two nets or more each join a step on their left to a step on their right, those
    nets do not all stand on one line, one of them holds a box-drawing character, and no net
    of the text reaches a step on one side and nothing on the other. That second rule is what
    reads `#242 ──→ #247` over `#246 ──→ #248` — two streams that never join — as two rows
    of work rather than as one, because every wire of such a picture stands on one line. Each
    of the three tests beside the count keeps a text the chain reader answers: the lines keep
    `#1 ──→ #2 ──→ #3` a chain, the box-drawing character keeps a page of prose out, and the net
    that reaches nothing on one side keeps a chain somebody wrapped out — `#1 ──→ #2 ──→` with
    `#3 ──→ #4` under it, where the trailing `──→` says the order runs on. The price is a chain
    wrapped after a box-drawn wire: `#1 ──→ #2,` with `#3 ──→ #4` under it reads as two streams.
    A line with no wire and no step is ignored, so the fence of a code block costs nothing, and a
    picture indented out of a Markdown list gives the edges a picture at column zero gives.
  - The answer names a state for every step. A step is ready when it is open and every step before
    it is finished, blocked when it is open and one step before it is not, and finished when it is
    done or dropped. `→` marks every ready step and `·` marks a blocked one, which is what those
    two marks already mean. Every ready step gets its own line — `Start #242 next with 'si 242'`
    and `Start #246 next with 'si 246'` — because two streams that join are two people who work at
    the same time, and an answer that names one step loses that. A blocked row names
    every step it waits for and never the first one alone: `waits for #247, #248`. That column
    takes its columns out of the window before the title does, because it is what the reader of a
    blocked row came for. The rows print in a topological order, and a tie goes to the step that
    stands first in the text, so each stream stays together.
  - A picture `wn` claims and cannot follow earns a refusal and never a guess, because a guess
    sends somebody to the wrong issue. A leftward arrowhead is refused, because a picture drawn
    from right to left says the opposite order. A diagonal wire is refused, because a diagonal
    touches no side of a cell and the rule that makes two wires one net cannot read it. A stroke
    draws such a wire only when a neighbor on one of its four sides draws a wire as well, so the
    slash of `#249 (src/gallery)` beside a wire is the prose of a label and costs nothing. A port
    whose text is not a step is refused and named back: `A ──→ #4` reports `A`, because a stream
    label beside a wire is a plan this form does not carry. A net that reaches a step on one side
    and nothing on the other is refused as well, because the other half of that order is what
    nobody can guess. A cycle is refused and its numbers are named, because a cycle has no
    step to start and an answer of "nothing is ready" hides the reason. A net with no port at all
    is dropped without a word, which is why the border of a box-drawn table costs nothing.
  - One GraphQL query answers every number of the picture, as it does for one chain and one plan,
    so a step that stands in two places is asked about once and reported in both. Each round of
    blockers that stand nowhere in the picture costs one query more, as the order check above
    says. The run exits `0` when the repository holds every number of the picture, `1` when the
    picture names a number the repository does not have, and `2` for a picture `wn` could not read
    and for a cycle. `wn` draws no graph back: the answer is the rows and what each row waits for,
    because a layout engine is a separate decision.
  - A plan written as JSON is a fifth shape of input, and it is the shape a program hands back.
    The four written forms were each written for a person to read, and three of them carry layout
    the reader has to undo — a column width, a border, a cell that wrapped onto a second line.
    Layout is lossy. A box table that left a terminal 100 columns wide and arrives in one 80
    columns wide has been re-wrapped by whatever pasted it, and a `Notes` cell that lost its
    second line costs nothing while an `Order` cell that lost its second line costs a step. A
    document carries no layout at all, so a program that writes a plan writes this one.

    ```json
    {
      "version": 1,
      "streams": [
        { "id": "S0", "name": "daemon leak", "order": [{ "issue": 96, "waitsFor": [] }] },
        { "id": "S1", "name": "lifecycle", "order": [
          { "issue": 91, "waitsFor": [96] },
          { "issue": 94, "pr": 102, "waitsFor": [] }
        ] }
      ]
    }
    ```
  - `wn` reads `streams` for the answer. The `order` array of a stream is a chain, so each step
    of it comes before the step after it. In one step, `issue` is the issue number, `pr` is the
    pull request that does the work of that issue — the same pair `PR#344 (#341)` writes, and it
    reaches the report as the row `PR#102 (#94)` — and `waitsFor` is the set of numbers that come
    before that step. `waitsFor` is the JSON spelling of the `Waits for` cell, and it reaches the
    same graph. A cell writes the pair as `PR#102 (#94)` and a `waitsFor` holds bare numbers, so
    a `waitsFor` that names the issue of a pair reaches that pair. One piece of work is one row
    in both readers, and a wait on the issue of a pair names no second thing to start. It stands
    on each step rather than on the stream, so a later step of a stream names its own blockers.
    `housekeeping` and `warnings` are read past: they stand in the document because the person
    who ran the skill wants them, and `wn` answers one question. The document above draws
    `#96 → #91` and `#91 → #94`, so it names `#96` while every issue is open and `#91` once `#96`
    is closed.
  - JSON is tried first, before the tables and before the chain. A text whose first character
    that is not a space is `{` is a JSON document, and nothing else `wn` reads starts that way, so
    the claim is decided on one character and never on a partial parse. A text that starts with
    `{` and does not parse is an error and never a walk on to the next reader: a document with one
    missing brace would otherwise reach the chain reader, which would answer `"version" is not an
    issue number`, and that message names the wrong problem.
  - A Markdown code fence around the document comes off before that character is read. A run of a
    model at a high level of effort writes the document it prints inside such a fence, and the
    reader paid for that run. The whole opening line comes off, because it carries the info string
    such as `json`, and a closing line of three backticks comes off after it. A fence that never
    closed keeps its body, because a run the deadline killed writes an opening fence and stops.
    The claim stays decided on one character: a fence is a wrapper this tool knows, and to take a
    known wrapper off a text is not to parse what stands inside it.
  - Three things are refused, and each of them exits `2`. A `version` that is not `1` stops the
    run and names the version it read beside the version `wn` knows, because a consumer that
    guesses at a schema it does not know answers with the wrong plan. A document that is not the
    schema — a missing `streams`, a stream with no `order`, a step with no `issue`, a number that
    is not a number, a `repo` not written as `owner/name` in ASCII letters, digits, `-`, `_` and
    `.`, with at most 39 characters in the owner and 100 in the name — names the path in the
    document, so `streams[1].order[0].issue` says where to look. A cycle names the numbers that
    hold the knot, as it does for a picture and for a `Waits for` column. A `waitsFor` that names
    a step of its own stream is refused by none of those: it is an edge `order` already carries.
  - An empty `streams` array is a plan with no work in it, and that is not an error. The answer
    reads `The plan holds no work. Nothing to start.` and the run exits `0`, and it asks GitHub
    nothing at all. Every other JSON plan earns the report a picture earns: one row for each step
    in the order of the work, `→` on every ready step and `·` on a blocked one, the work each
    blocked row waits for, and one line for each step somebody can take now. A JSON plan
    is a graph, a table with a `Waits for` column is the same graph, and one report answers both,
    because two reports of one question drift apart.
  - A run of `claude` is the fourth input, after the argument, standard input, and the clipboard.
    The reader who typed `wn` with an empty clipboard has a repository full of open issues and no
    plan, that plan is one `claude` run away, and `wn` already knows the repository — so `wn`
    builds it rather than stopping with `the clipboard is empty`. The order is still the order of
    how loudly each input was asked for, and a run that costs money and about a minute of waiting
    is the quietest of the four: it answers only when the other three did not.

    ```
    $ wn
    wn: no plan to read. Building one with claude…
    ⠹ plan-parallel-work: reading the backlog… 4m12s of 10m0s · Bash: Check wn CLI flags

    → #96  fix the daemon leak
    · #91  archive a killed session   waits for #96
    → #86  the keymap panel

    Start #96 next with 'si 96'
    Start #86 next with 'si 86'

    The plan is on the clipboard. Run wn --refresh to build a new one.
    ```
  - The run is `claude --print --output-format stream-json --verbose --allowed-tools …` with the
    prompt `/plan-parallel-work --json` on standard input, in the directory `wn` was run in, and
    `wn` reads the document out of the stream it writes. It looks for `claude` in `PATH`, then
    `~/.local/bin/claude`, then `~/.claude/local/claude`, then `/usr/local/bin/claude`, and the
    first one that answers `--version` is the one. It names the tools the skill needs rather than
    reaching for `--dangerously-skip-permissions`: a run under `--print` has no terminal to answer
    a permission prompt with, and a tool that reaches for the bypass on behalf of its reader has
    made a decision that is not its to make. The line that says a run is happening and the moving
    line under it both go to standard error, so a pipe still gets the document alone.
  - The moving line says two things a reader acts on, and one measured run is why. That run took 9
    minutes and 36 seconds against a deadline of 10 minutes, and for all of that time the line
    carried one constant — so a run that worked and a run that had died eight minutes earlier
    painted the same words, and the reader killed a run that worked or waited on a run that was
    gone. **How long the run waited, and how long it may**: `4m12s of 10m0s`, whole seconds, cut
    and never rounded, against the deadline `WN_PLAN_TIMEOUT` names. **Which tool the run just
    reached for**, with the words the run wrote for that reach: `Bash: Check wn CLI flags`. The
    braille frame is evidence of neither — a steady tick keeps it moving while the run holds one
    API call open, and that same measured run held one for 128 seconds. `--output-format
    stream-json` is what makes the second fact reachable: the run then writes one JSON object for
    each event, as the event happens, and `wn` reads them one line at a time on a thread of its
    own. The line is cut to the window it is painted in, so a long reach never wraps, and nothing
    is painted at all when standard error is not a terminal.
  - The clipboard is the cache. A second `wn` a minute later must not pay for a second run, so the
    document goes on the system clipboard and the next run reads it back through the clipboard
    input that already stands. No second cache, no second reader, and no file to go stale in a
    directory nobody looks in. **The run overwrites what is on the clipboard.** It happens only
    when every other input was empty, and the tool says so on the line under the answer. Three
    things follow, and all three are the right behavior: the plan lives exactly as long as the
    reader does not copy anything else, and a plan somebody threw away was cheap to rebuild; a
    plan on the clipboard is a plan the reader can paste, into an issue, into a comment, or into a
    second terminal; and `wn` never runs `claude` twice in a row by accident, because the document
    it wrote is the document the next run reads. A document that could not be read never reaches
    the clipboard, because a bad plan there is a bad plan every later run reads. A clipboard that
    could not be written earns a note and not a failure — the answer is right, and the one cost is
    that the next run builds a new plan. On X11 a clipboard belongs to the process that set it, so
    a machine there can lose the plan the moment `wn` exits, at that same cost. Holding `wn` open
    until another program takes the clipboard is the only other answer, and a `wn` that does not
    exit is worse than a plan that has to be built twice.
  - `wn --refresh` runs `claude` whatever the other inputs hold, and it replaces the clipboard with
    what comes back. It is the one way past a plan that is still on the clipboard and no longer
    true. A plan older than a day says its age under the answer — `This plan was built 3 days ago.
    Run wn --refresh to build a new one.` — because a plan is a claim about a backlog, a backlog
    moves, and that note is the only thing that would tell the reader. `wn` reads the `generated`
    field of the document for it, and a document that names no moment says nothing about its age.
  - A plan on the clipboard is for one repository. A JSON plan names that repository in `repo`,
    written as `owner/name`, and the `plan-parallel-work` skill writes it into every JSON plan.
    `wn` compares it with the repository of the run, which is the repository `--repo` names, or
    else the repository of the current directory. Letter case does not count, because GitHub
    names a repository without regard to it. When the two are not the same, `wn` stops before it
    asks GitHub about any issue and exits `2`:

    ```
    $ wn
    wn: the plan on the clipboard is for owner/a, and this run is for owner/b.
    CAUTION: wn --refresh REPLACES WHAT IS ON THE CLIPBOARD. WHAT IS ON IT NOW IS LOST.
    Run wn --refresh to build a new plan, or run wn --repo owner/a to answer the plan on the clipboard.
    ```

    Issue numbers repeat across repositories. When `wn` answers a stale plan against another
    repository, it names real issues of that repository. The rows show the wrong titles and the
    wrong states, and the start line sends the reader to an issue that is not in the plan. The
    message writes nothing out of the clipboard except the repository the plan names, because a
    clipboard holds a password as readily as it holds a plan.
  - Only a text from the clipboard gets that check. A plan the reader passes as an argument or on
    standard input is not refused, because the reader chose it on purpose and `wn --refresh` does
    not replace it. A plan this run built is not refused either, because a run that builds refuses
    a `--repo` for another repository before it runs `claude` (see the refusals below). A text
    that names no repository gets no check and answers as before: a chain, the records of a plan,
    a Markdown table, a box-drawn table, a picture, and a JSON document without `repo`. The run
    asks the skill for `--json`, so a plan `wn` built and kept names its repository in the usual
    case.
  - Set `WN_NO_CLAUDE` to any value with a character in it to turn the run off, which gives back
    the error a run with no chain printed before. An empty value leaves it on, because an exported
    but empty variable is a common accident. `WN_PLAN_TIMEOUT` names the seconds a run may take,
    and it is 1560 by default — twice the longest run anybody measured. Three runs at `xhigh` on
    this repository on 2026-09-05, over 57 open issues and 8 open pull requests, took 576, 624 and
    780 seconds. The first of the three ran at whatever level the machine picked, before the tool
    named one. **The spread of 25% between the last two, on one repository and one day, is why the
    deadline doubles the longest rather than adding a margin to it.** A deadline is a bound on a
    runaway run and never a target, and it stands on the dearest level a reader can ask for and
    never on the default one. The earlier 600 was set against no model at all, and it would have
    killed two of those three runs.
  - The run says what it cost, and a run that failed and printed an envelope says it as well,
    because such a run spent the money before it failed. One line follows it on standard error,
    where the moving line stood:
    `plan: $0.28 · claude-opus-5[1m], claude-haiku-4-5 at effort high · 32 in, 420 out, 94k cache
    read, 61k cache write · 1.3s`. The document still goes to standard output alone, so a reader
    who pipes that output gets the plan and nothing else. The numbers cover the subagents the skill
    dispatches: one measured run of a parent and a subagent on two different models carried both
    models in its `modelUsage`, and its `total_cost_usd` was the sum of the two to the last digit.
    The token counts come out of `modelUsage` for that same reason — the top-level `usage` of that
    run counted the last turn of the parent alone, 10 input tokens against the 30 the parent really
    read. The token counts and the seconds are cut and never rounded, so neither of them names more
    than the run reached. The dollars are rounded to the place they are written at, so the price is
    not a ceiling. A number the run leaves out costs its clause of the line and never the plan,
    because the plan is already paid for.
  - **The run names its own model and its own level of effort**, and neither is the machine's
    default. How long a plan takes and what it costs are properties of the model that builds it
    and of the level it works at, so a tool that named neither had neither property: the same
    command, on the same repository, on the same day, ran on one model on a machine configured
    for Opus and on another on a machine configured for Sonnet. Neither reader could predict the
    other's wait, and no deadline bounded a run whose speed nobody chose. `WN_PLAN_MODEL` names
    the model and it is `opus` by default — the alias and not an id, so the tool always asks for
    the newest model of that family: an id retires, and a build that named a retired one would
    refuse every run its reader had set no variable for. `WN_PLAN_EFFORT` names the level, one of
    `low`, `medium`, `high`, `xhigh` and `max`, and it is `low` by default, which a measurement
    picked rather than a guess: four runs on this repository, one at each level, gave four plans
    that all held — none put two issues that edit one file in parallel streams, and none
    scheduled a consumer before its producer — so the cheapest level won. It takes 184 seconds
    and $1.63 where `xhigh` takes 397 and $2.30, and it placed more of the backlog than any of
    the other three. The `xhigh` run also wrapped its document in a fenced code block, which
    JSON mode forbids. That run is what put the fence rule in: `wn` takes a Markdown fence off a
    text before it claims the text on the opening brace, so the document of the dearest run reads.
    The fence changes none of the numbers above, so `low` is still the default. A reader who wants
    the tool to think harder names the level. The doc comment beside the constant in
    `src/wn/src/build.rs` carries the four runs. The level is
    also the level the report names — the envelope
    carries no field that names one, so a report can only name the level the run asked for, and
    every run now asks for one.
  - These things refuse, and each exits `2`. A directory that is in no repository `gh` can name is
    refused before the run, not after it: the skill plans the repository of the directory `wn` was
    run in, and its gather script turns a `gh` or a `git` failure into a warning rather than a
    crash, so a run there would spend a minute and real money and would then answer that the plan
    holds no work. One cheap `gh repo view` refuses it first. That same call names the repository
    of the directory, and a run that builds refuses a `--repo` that names another repository,
    before it runs `claude`. The plan is always for the repository of the directory, and `wn` asks
    GitHub about the repository `--repo` names, so such a run would answer the numbers of one
    repository with the issues of the other. Letter case does not count. The message names both
    repositories and two repairs: run `wn` in a checkout of the `--repo` repository, or leave
    `--repo` out to plan and answer the repository of the directory. It names no `wn --refresh`,
    because that run builds for the directory as well. `wn --refresh` with `WN_NO_CLAUDE`
    set asks for two things at once — `--refresh` builds a plan by running `claude`, and the
    variable turns that run off — so the message names both and says to unset the variable. A
    `WN_PLAN_TIMEOUT` that names no number of seconds is refused and named back:
    `WN_PLAN_TIMEOUT=10m` is such a value, and so is `WN_PLAN_TIMEOUT=0`, because a zero is a
    confusing way to spell `WN_NO_CLAUDE`. A `WN_PLAN_TIMEOUT` that names more seconds than a run
    waits is refused as well, and the message names the cap of 31536000 seconds, which is one year:
    a longer value names no run a person starts, and the largest of them build a deadline the clock
    cannot hold. A machine with no `claude` earns a message naming the four paths it looked in and
    naming `WN_NO_CLAUDE` for a reader who wants no run at all. A run that outlives its deadline is
    killed and not left behind, because a `claude` nobody waits for keeps spending. The two pipes
    are read to their end before that wait is judged: `claude` writes the whole envelope and only
    then exits, and those two moments are not the same moment, so a run killed between them holds a
    finished plan in the pipe. A run that had finished one answers with it, and the deadline stands
    on standard error above the price. A run that had finished none is refused, the message names
    the seconds and `WN_PLAN_TIMEOUT`, and it quotes the end of what the run printed — a reader who
    paid for ten minutes must be able to tell a run that was working from a run that never started,
    and every run opens with the same event, so only the end of the stream says which of those two
    this run was. A `claude` with no account earns a message naming `claude login`. A run that
    fails for a reason only `claude` knows is named back with that reason, out of the envelope it
    printed: a failing run prints one as well, `claude` writes the sentence a reader can act on
    into it, and standard error carries a machine tag such as `[claude-code:unrecognized_model]`
    that names the fault without saying what to do about it. A run that printed no envelope is
    named back with the reason on whichever pipe carried it. A run that prints nothing at all is
    named back as a run of `claude`. A text the run printed that no reader can read is blamed on
    the run: the message reads `the run of claude printed a plan wn cannot read`, carries the
    reason of whichever reader refused the text, and quotes the first line of it. It names no
    clipboard, because the plan is on none. The reader typed that text nowhere and pasted it
    nowhere — `wn` ran `claude`, waited about a minute, and paid for the run — and a message about
    a backtick names neither the run nor the problem. The first line is what tells the reader the
    shape of what the run printed. A run that answers with something that is no JSON envelope is
    refused before that reader ever sees it, and the message names what the run printed: the fault
    is in the run and a refusal that named the plan would send the reader to look in the wrong
    place. A `WN_PLAN_EFFORT` that names none of the five levels is refused and named back, and the
    message names the five. A `WN_PLAN_MODEL` that opens with a dash is refused, because such a
    value is a flag: a variable that can put a flag on the command line of the run decides what the
    run may do, and that decision is yours and never this tool's. Both refusals stand before the
    run, so a mistake in either variable costs no money.
  - Usage: `wn "#277 → #278 ∥ #279"`, `wn` (reads the clipboard, and builds a plan when it holds
    none), `wn --refresh`, `wn -R timmattison/tools "#1 → #2"`, `pbpaste | wn` (a chain, a whole
    plan, a plan drawn as a picture, or a plan written as JSON),
    `WN_START_COMMAND='gh issue develop' wn "#277 → #278"`, `WN_NO_CLIPBOARD=1 wn`,
    `WN_NO_CLAUDE=1 wn`, `WN_PLAN_TIMEOUT=900 wn`, `WN_PLAN_EFFORT=high wn`,
    `WN_PLAN_MODEL=opus wn`
  - To install: `cargo install --git https://github.com/timmattison/tools wn`
- popstop (pop stop)
  - Keeps the default audio output device awake with a signal that is too small to hear, so USB
    speakers do not pop and do not lose the start of a sound. macOS stops the audio stream to an
    output device a few seconds after the last sound, and the next sound starts the stream again.
    On USB speakers that restart costs the first 200 ms to 500 ms of the sound, and the speakers
    make a pop. `popstop` holds one stream open, so the device never goes to sleep and never
    restarts. macOS only.
  - The signal is a constant offset at 2^-12 of full scale, which is about -72 dBFS, with a 50 ms
    ramp at the start and at the stop. The offset is at 0 Hz, which is outside the range of hearing
    at any level, and a sample-rate converter cannot remove it the way it removes a tone near the
    Nyquist frequency. The ramps remove the step that a start or a stop makes, because a step is a
    click, and a click is the failure that popstop exists to remove. The level is not zero, because
    a device can treat a stream of exact zeros as no signal.
  - **This Mac does not idle sleep while popstop runs**, and popstop says so at every start. The
    process holds no power assertion of its own. `coreaudiod` holds one for the open stream:
    `pmset -g assertions` names it `PreventUserIdleSystemSleep` with the device in the name, and it
    names popstop as the process it was created for. The display still sleeps, and a sleep from the
    Apple menu still works. That effect is the reason the foreground run is the default: a copy that
    holds a terminal is a copy that nobody forgets.
  - popstop follows the default output device. A change of the device moves the stream, and the
    power assertion follows it, with no restart. Measured on a Mac mini: 0.0% CPU over 66 s, and
    17.3 MB resident.
  - Only one copy runs for each user. The copy holds an exclusive lock on a file in
    `~/Library/Application Support/popstop/`, and it writes its PID, its mode, and its start time
    into that file. The kernel releases the lock when the process ends for any cause, `SIGKILL`
    included, so a crash leaves no lock to clean up by hand. A second start refuses with exit status
    3, names the copy that runs, and gives the command that stops it. `--stop` compares the start
    time of that PID before it sends a signal, so a PID that the system gave to another process
    never gets one.
  - Exit status: 0 success, 1 an error, 2 a usage error, 3 another copy runs, 4 `--status` with no
    copy. `--stop` gives 0 when no copy runs, so a stop is idempotent, and a script reads
    `--status` through its exit status and parses no text.
  - Usage: `popstop` (runs in the foreground until Ctrl-C, and stops when the terminal closes),
    `popstop --background` (starts a copy that has no terminal and returns only after that copy
    plays), `popstop --stop`, `popstop --status`. A background copy writes its output to
    `popstop.log` beside the lock file. Each copy that takes the lock empties that log, and a
    background start that another copy refused leaves the log of that copy as it is.
  - The idea comes from [eamq/mac-audio-keepalive](https://github.com/eamq/mac-audio-keepalive)
    (MIT), which solves the same problem with a clone, a shell script, and a `launchd` service.
    popstop is new code with the same purpose, and it installs with `cargo install`.
  - To install: `cargo install --git https://github.com/timmattison/tools popstop`

- ufa (UniFi API)
  - Drives a UniFi Network application through its Integration API, and the cloud consoles of an
    Ubiquiti account through the Site Manager API. It lists the sites, the devices, the clients,
    and the hotspot vouchers. It reports the statistics of one device or of every device at once,
    it restarts a device, and it power cycles a port. It authorizes and unauthorizes a guest, and
    it creates, shows, and deletes a voucher. `--output json` gives every command a
    machine-readable answer, and a table is the default.
  - The two APIs take two different keys. The controller key comes from **Settings -> Control
    Plane -> Integrations** on the controller itself. The Site Manager key comes from the API
    section of [unifi.ui.com](https://unifi.ui.com). `ufa config setup` finds a controller in
    1Password or on the local network, then writes the config file for you. A key can stay in
    1Password, because the config file holds an `op://` reference that `ufa` resolves through
    `op-cache`.
  - `--site-id` belongs to the command group and stands before the leaf subcommand:
    `ufa devices --site-id <SITE_ID> list`. Leave it out and `ufa` finds the site for you.
  - Usage: `ufa sites`, `ufa devices list`, `ufa devices stats --all`,
    `ufa clients list --output json`,
    `ufa vouchers create --name "Guest pass" --time-limit-minutes 1440 --count 5`,
    `ufa cloud hosts`, `ufa config setup`
  - To install: `cargo install --git https://github.com/timmattison/tools ufa`

- sidecar (data repositories beside a host repository)
  - Makes, clones, and links the private data repositories (sidecars) of a host repository. The host lists its sidecars in `sidecar.toml`.
  - `sidecar setup` clones each sidecar once and links it into the worktree. `sidecar setup --hook` never fails, for a post-checkout hook.
  - `sidecar add <name>` makes a private sidecar on GitHub, registers it, clones it, and links it.
  - `sidecar status` shows the state of each clone and link, and the sidecars that `sidecar.toml` does not name.
  - `sidecar path <name>` prints the path of a link, or stops with a message that names the fix.
  - `sidecar worktree <name> [<branch>]` points a link at a worktree of the sidecar for a branch.
  - `sidecar` never deletes a repository, a main clone, a worktree, a branch, or a change. It removes only its own scratch clones.
  - See [docs/sidecar.md](./docs/sidecar.md) for the pattern, the rules, and the setup of a host.
  - To install: `cargo install --git https://github.com/timmattison/tools sidecar`
- whyslow (why slow)
  - Takes one sample of 1 s and prints a short summary of the likely cause when a Mac is slow. It
    names which resource is short (CPU, memory, or both), and the groups of processes that use it.
  - Puts each process into one group and adds the CPU and the memory of each group. Many small
    processes, such as 176 Claude Code sessions, then count as one cause. It uses no language
    model. It supports macOS only. See below for the full entry.
  - To install: `cargo install --git https://github.com/timmattison/tools whyslow`
- portcul (portcullis)
  - Shows each process that listens on a port in a table in the terminal. Move with the arrow keys or `j`/`k`.
    Press `d` or Enter to send SIGTERM to the selected process after a confirmation, and press `r` to read the
    table again. The table refreshes each 2 s, and `--refresh <seconds>` changes the interval (0.1 s or more).
  - `portcul list [port]` prints one line for each process and address. `portcul kill <port>` sends SIGTERM to
    each process on the port after a confirmation, and `--yes` skips the confirmation. After the confirmation,
    `kill` reads the list again, and it sends nothing to a process that no longer listens on the port. `list`
    and `kill` exit with status 1 when no process listens on the port, and `kill` also exits with status 1 when a
    kill fails or a process no longer listens.
  - To install: `cargo install --git https://github.com/timmattison/tools portcul`
- workit
  - Builds a Cargo workspace manifest out of a directory tree. It walks the tree, finds every
    `Cargo.toml` that declares a package and no workspace of its own, and writes those directories
    into the `[workspace]` members list — rewriting the members of a manifest that is already there
    and leaving the rest of it alone, and naming on stderr every member the walk did not find
    before that rewrite drops it. The manifest lands beside the tree that was scanned, so
    `workit --path ~/code/other` writes `~/code/other/Cargo.toml` and never touches the directory
    the run was started from; `--output` names a file of its own instead. A member is written
    relative to the directory that holds the manifest, because that is the directory cargo resolves
    a member against, so `--output` decides what the members read. A package in that directory
    itself is written as `.`, which is what cargo calls it. Cargo holds a member only where
    that manifest sits above the member on the file system, and it refuses an absolute path and a
    `../` path alike, so `--output` has to name a file at or above the tree that was scanned. A run
    that meets a package the manifest directory does not hold refuses, names every such package,
    and writes nothing — it used to write those packages as absolute paths, and no checkout could
    load the manifest that came out, not even the one that wrote it. The one file left out of the members
    list is the manifest the run writes, because no workspace holds itself: a package at the
    search path is a member of a manifest that lands elsewhere. Two packages that share a name are
    refused rather than written, with the paths that hold each one, because a workspace cannot
    carry the same package name twice — the report is ordered by package name and by path, so two
    runs over one tree read the same. A directory named `target` or `node_modules` stays out of
    the walk, and so does a package inside a git worktree that lies *below* the search path, which
    is a second checkout of packages the repository already holds — where the search path itself
    sits is never matched, so a run from inside a worktree still finds every package under it, and
    a run that found packages and then filtered every one of them out says so and names
    `--include-worktrees`. A package under a nested repository of its own is not a second checkout
    and stays in, also when its git directory lies elsewhere, as after
    `git init --separate-git-dir`, and also when its `.git` file names no git directory, at
    which git itself stops. A package in a submodule goes with the checkout that holds the submodule: it
    stays in under the main checkout, and it is left out under a worktree below the search path. An exclusion names a whole directory below the search path, so
    `targets` and `node_modules_backup` stay in, and the search path itself is never matched
    against the list — `workit --path ~/code/target/myproj` searches that tree like any other. An
    entry it cannot use — a directory whose mode keeps it out, a `Cargo.toml` nobody can parse, a
    package that states no name — is named on stderr and skipped rather than ending the walk, and
    the number skipped is stated once at the end; the packages it did find are still the answer. A
    package with no name never reaches the members list, because cargo refuses a whole workspace
    that lists one — it used to be written in like any other, and the run reported a workspace cargo
    loads no part of. A run that skipped something and has no package left to list never answered
    the question it was asked, so that one fails instead of reporting an empty tree.
  - Usage: `workit`, `workit --path ~/code/tools` (writes `~/code/tools/Cargo.toml`),
    `workit --path packages --output Cargo.toml` (scans `packages/` and writes the manifest above
    it, so every member reads `packages/<name>`),
    `workit --dry-run` (prints the manifest it would write and touches nothing),
    `workit --exclude vendor`, `workit --include-worktrees`,
    `workit --no-default-excludes`.
  - To install: `cargo install --git https://github.com/timmattison/tools workit`


## prcp

Copy files with a beautiful progress bar: `prcp <source>... <destination>`

**Features:**
- Beautiful progress bar with Unicode block characters (█▉▊▋▌▍▎▏)
- Real-time throughput display with human-readable byte formatting
- Elapsed time, ETA, and completion percentage
- Pause/resume with spacebar
- Ctrl+C to cancel cleanly with proper terminal cleanup
- 16MB buffer size for efficient copying
- Preserves file permissions
- Wildcard/glob support (e.g., `prcp *.txt backup/`)
- Multi-file copy with overall progress tracking
- A final check after every copy and move. `prcp` walks the source and the destination again, and reports each
  change that it did not make: a file that appeared, changed, was removed, or was renamed while it ran (see below)
- Move mode with the `--rm` flag. `prcp` removes no source while it copies. After the last copy, it removes the
  originals of each source that passed every Blake3 check and the final check. A source stays whole, and the run
  exits with an error, when a file did not copy, a hash did not match, or the final check found a problem
- `--continue-on-error` to keep going if some files fail
- `-y` to skip confirmation prompts, also the question after the preview of a recursive run
- Directory trees with `-R`/`--recursive` (see below)

**Directories (`-R`, `--recursive`)**

`prcp -R src dest` copies a directory and everything in it. Each file goes through the same copy, progress bar, and
Blake3 check as a single file. The short form is `-R` only. In `prcp`, `-r` is `--rm`, so `cp -r` habits make a move,
not a copy.

- **Destination.** `prcp` decides every destination before the first copy, the same way as `cp -r`:
  - If `dest` is a directory, the tree goes to `dest/src/...`.
  - If `dest` does not exist, `dest` becomes the copy of `src`.
  - A slash at the end of `src` changes nothing. `rsync` and BSD `cp` read `src/` and `src/.` as "only the contents
    of `src`", but `prcp` copies the directory itself.
  - With more than one source, `dest` is always a directory. If it does not exist, `prcp` makes it.
- **Preview.** Before the first copy, `prcp` shows where each source lands, as an absolute path with the symlinks
  above it resolved. A directory source also shows if its landing directory is new or already exists, how many files
  it holds, and one example file. A source with a slash or a `/.` at its end gets a note. Then, when standard input is
  a terminal, `prcp` asks `Continue? (y/N)`. Only `y` starts the run. Any other answer stops it before any byte is
  written, and a move keeps every original. `-y` skips the question. A run with no terminal on standard input (a
  script, a pipe) shows the preview and starts. `-q` does not hide the preview. More than 20 sources show as one
  count after the first 20.

  ```text
  $ prcp -R photos/ /Volumes/Backup
  prcp will copy:
    photos/ -> /Volumes/Backup/photos/  (new directory, 1204 files)
      for example: photos/cover.jpg -> /Volumes/Backup/photos/cover.jpg
  Note: a '/' or a '/.' at the end of a source changes nothing.
        prcp copies the directory itself, not only its contents.
  Continue? (y/N):
  ```
- **Empty directories** are made at the destination.
- **Symlinks** in the tree are copied as symlinks with the same target, and `prcp` never follows them. Thus a link
  that points back up the tree cannot make the copy loop. A source that you name on the command line and that is a
  symlink to a directory is also copied as a symlink. A symlink to a file that you name is copied as a file, as before.
- **Special files** (FIFOs, sockets, devices) are not copied. `prcp` prints a warning for each one.
- **Metadata.** Files and directories keep their mode bits. Modification times and owners are not kept, the same as
  for a single file.
- **Refusals.** `prcp` refuses to copy a directory into itself, and to replace a file with a directory. It also refuses
  to copy a file or a link onto itself. This includes a destination that reaches its source through a symlink or a
  hard link. The error says `are the same file`, and the run stops before the first copy. If it cannot
  read a part of the tree, it stops before the first copy. With `--continue-on-error`, it copies the rest.
- **Without `-R`**, a directory source is an error that names `--recursive`. A glob that matches a directory, for
  example `prcp 'dir/*' dest/`, copies the files and prints a warning for each directory that it skips.

**The final check (every run)**

The Blake3 check proves each copy at the moment that `prcp` makes it. It cannot see a person or a program that works
in the source or the destination later in the run. Thus `prcp` takes a snapshot of the destination right before the
first copy, and after the last copy it checks the whole run again:

- It walks each source directory again. A file that appeared after the copy started was not copied. A file that left
  the source, or that changed after its copy, no longer matches its copy.
- It walks each destination directory again and compares it with the snapshot. A path that `prcp` did not write, and
  that was not there before, appeared during the run. A path from before that changed or left is also a change.
- It compares each file that it wrote with the stamp that it took right after the Blake3 check: the size, the
  modification time, and the identity of the file (the device and the inode number). A file that replaced the copy
  has another identity, also when its size and time are the same. Each link must keep its target, and each directory
  must still be the directory that `prcp` made.
- A file or a directory that left one path and appeared at another, with the same identity, was renamed or moved.
  The report names both paths. A whole tree that appeared, left, or moved is one line, at its top.
- A `.DS_Store` file has its own line. Finder writes that file into a folder when a person opens the folder.

When the check finds a change, the run exits with an error, and the report ends with a note that something outside
`prcp` made the change:

```text
$ prcp -R photos backup
...
prcp found problems with the copy of 'photos':
  'backup/photos/a.jpg' was renamed or moved to 'backup/photos/a-renamed.jpg' during the run
  'backup/photos/notes.txt' appeared at the destination during the run, and prcp did not make it
Something outside prcp changed the source or the destination while prcp ran.
Another program or a person made those changes, not prcp. Make sure that nothing else uses these paths, then run prcp again.
Error: The copy did not pass its final check: 1 source(s) have problems.
```

`prcp` also looks before it writes. When the copy gets to a destination path that somebody made, changed, or removed
after the snapshot, `prcp` does not ask to overwrite it and does not write over it. It stops with an error that names
the source and the destination. With `--continue-on-error`, it goes on with the next file, and the run fails at the
end.

A copy does not report a problem again that it already reported when it occurred: a failed copy, a skipped special
file, or a part of the source that it could not read. A file that `--skip-existing` kept is compared with the
snapshot too. When two sources of one run land on the same path, the later copy replaces the earlier one. `prcp` made
that change itself, so it is not a change from outside.

The check has these limits:

- A source that is a file or a link is checked at its own destination path only. `prcp a.txt ~/Downloads/` does not
  walk all of `~/Downloads`.
- An edit that keeps the size, the modification time, and the inode number of a file passes. Only a second Blake3
  read of every file finds it, and that read doubles the read time.
- A file system that gives no inode numbers (it reports 0), and every file system on Windows, is compared by size
  and modification time only. A file system that changes the inode number of a file that nobody touched makes the
  check report that file as changed. That false report costs a failed run, never a lost original.
- A change after the final check cannot be found.

**Moves (`--rm`)**

A move is a copy first. `prcp --rm` removes nothing until the last copy of the run is done and verified. Then, for
each source on the command line, it removes the originals only when all of these are true:

- Each file of that source copied and passed its Blake3 check.
- No file was skipped (`--skip-existing`, a declined prompt, or a special file).
- The final check (above) found no change in that source or at its destination.
- No later source of the same run replaced its copy at the destination.

If a check fails, that source keeps **all** of its originals, also the files that copied correctly. `prcp` lists the
files that caused the failure, and the run exits with an error. Other sources still move. `prcp` checks every source before it removes any, so the removal of one source never
changes the check of another. If the run stops early
(Ctrl+C, or an error without `--continue-on-error`), `prcp` removes no source at all. A directory is removed only when
it is empty, so a file that appears at the last moment also keeps its directory.

A move refuses, before the first copy, two sources that overlap. A source that is inside another source directory is
one case, and a source given twice is the other. `prcp` names both paths and the fix: give only the outer directory,
or give the source once. A `**` glob with `-R` can give such sources without you typing them. A copy (no `--rm`) does
not refuse them.

**Want a `prmv` shorthand?**

`prcp` installs nothing into your shell config. `prcp --rm` is the whole move
command, and a shorthand for it is yours to define:

```bash
alias prmv='prcp --rm'       # add this to your ~/.zshrc or ~/.bashrc
prmv file.txt destination/   # same as: prcp --rm file.txt destination/
```

Earlier versions of `prcp` had a `--shell-setup` flag that wrote that function
for you. The flag is gone. A `prmv` function it already wrote keeps working,
because `prcp --rm` is unchanged, and you can replace it with the alias above
whenever you like.

## prhash

Hash files with progress display: `prhash -a sha256 file1.txt file2.txt`

**Features:**
- Supports MD5, SHA1, SHA256, SHA512, and Blake3 algorithms
- Beautiful progress bar with Unicode block characters
- Outputs in shasum-compatible format
- Required algorithm selection (no default)
- Pause/resume with spacebar
- Ctrl+C to cancel cleanly with proper terminal cleanup
- Processes multiple files sequentially
- 16MB buffer size for efficient hashing

## update-aws-credentials

Just run `update-aws-credentials` and it will take the AWS credentials from your clipboard and write them to your AWS config file. If something goes wrong it'll let you know.

## sf (size of files)

Just run `sf --suffix .mkv` and you'll see the size of all of the `.mkv` files in the current directory and all
subdirectories. I use it to figure out how large my videos are in a certain directory before trying to move them around.

## tc (token count)

Count estimated tokens in files, similar to how `wc` counts words/lines/characters. Useful for estimating LLM API costs and checking if content fits within context windows.

### Basic Usage

```bash
tc file.txt                    # Count tokens in a single file
tc *.md                        # Count tokens in all markdown files
tc file1.txt file2.txt         # Count tokens across multiple files
echo "Hello world" | tc        # Count tokens from stdin
```

### Options

- `--model <MODEL>`: Tokenizer model to use (default: gpt-4)
  - Supported models: `gpt-3.5-turbo`, `gpt-4`, `gpt-4o`
- `--per-file`: Show token count for each file individually (useful with multiple files)
- `-h, --help`: Print help information
- `-V, --version`: Print version information

### Features

- **Multiple tokenizer models**: Support for GPT-3.5-turbo, GPT-4, and GPT-4o tokenizers
- **Stdin support**: Read from pipes or use `-` to read from stdin
- **Human-readable output**: Numbers formatted with thousands separators (e.g., `8,748 tokens`)
- **Per-file breakdown**: Optional detailed output showing token count for each file
- **Fast and efficient**: Built in Rust for performance

### Output Formats

**Single file:**
```bash
$ tc README.md
8,748 tokens  README.md
```

**Multiple files (total only):**
```bash
$ tc file1.txt file2.txt
12,345 tokens  total
```

**Multiple files with per-file breakdown:**
```bash
$ tc --per-file file1.txt file2.txt file3.txt
1,234 tokens  file1.txt
2,345 tokens  file2.txt
3,456 tokens  file3.txt
-------
7,035 tokens  total
```

**From stdin:**
```bash
$ echo "Hello world!" | tc
3 tokens

$ cat large-document.txt | tc --model gpt-3.5-turbo
45,678 tokens
```

### Examples

Count tokens in a single file with default model (GPT-4):
```bash
tc README.md
```

Count tokens using GPT-4o tokenizer:
```bash
tc --model gpt-4o documentation.md
```

Count tokens across multiple files and show breakdown:
```bash
tc --per-file src/*.rs
```

Estimate tokens before sending to an API:
```bash
cat prompt.txt context.txt | tc --model gpt-4o
```

Check if content fits in a context window:
```bash
tokens=$(tc --model gpt-4 large-file.txt | awk '{print $1}' | tr -d ',')
if [ $tokens -lt 8000 ]; then
  echo "Fits in 8K context window"
fi
```

### Use Cases

- **API Cost Estimation**: Calculate approximate costs before sending content to LLM APIs
- **Context Window Validation**: Verify content fits within model context limits
- **Content Planning**: Plan document chunking for RAG systems
- **Token Budgeting**: Track token usage across multiple files in a project
- **Development**: Quick token counts during prompt engineering

## wifiqr

Generate QR codes for WiFi networks that can be scanned by mobile devices to automatically connect to the network.

### Basic Usage

```
wifiqr -ssid MyWiFiNetwork -password MySecretPassword
```

This will generate a QR code image named `MyWiFiNetwork.png` in the current directory.

### Options

- `-ssid` (required): The WiFi network name (SSID)
- `-password` (required): The WiFi network password
- `-resolution` (optional): Resolution of the QR code image in pixels (default: 1024)
- `-logo` (optional): Path to an image file to use as a logo in the center of the QR code
- `-logo-size` (optional): Size of the logo as a percentage of the QR code (1-100, default: 10%)

### Examples

Generate a basic WiFi QR code:

```
wifiqr -ssid MyWiFiNetwork -password MySecretPassword
```

Generate a smaller QR code (512x512 pixels):

```
wifiqr -resolution 512 -ssid MyWiFiNetwork -password MySecretPassword
```

Generate a QR code with a logo in the center:

```
wifiqr -logo company_logo.png -ssid MyWiFiNetwork -password MySecretPassword
```

Generate a QR code with a larger logo (20% of QR code size):

```
wifiqr -logo company_logo.png -logo-size 20 -ssid MyWiFiNetwork -password MySecretPassword
```

When scanned with a smartphone camera, these QR codes will prompt the device to join the specified WiFi network
automatically.

## wu

Cross-platform tool to identify which processes have a file, directory, or device open. Shows process information including PID, name, user, and access mode. When given a directory, it recursively checks all files within that directory tree. Supports checking multiple paths in a single command.

### Basic Usage

```
wu /path/to/file
wu /path/to/directory      # Recursively checks all files in directory
wu /dev/disk0
wu file1.txt file2.txt     # Check multiple files
wu /dir1 /dir2 file.txt    # Mix of directories and files
```

### Options

- `--json` or `-j`: Output results in JSON format for scripting
- `--verbose` or `-v`: Show detailed information for each process

### Examples

Check which processes are using the current directory (recursively):

```
wu .
```

Check multiple paths at once:

```
wu /home/user/documents /var/log/myapp.log
```

Check a specific file with verbose output:

```
wu --verbose /Users/shared/document.txt
```

Get JSON output for scripting:

```
wu --json /tmp /var/tmp
```

### Platform Support

- **macOS**: Uses the `lsof` command with `+D` flag for recursive directory searches
- **Linux**: Directly reads from the `/proc` filesystem for optimal performance, recursively walking directories
- **Windows**: Uses system APIs and the sysinfo crate to enumerate process handles, with directory recursion

### Output Format

Default output shows a table with:
- **PID**: Process ID
- **NAME**: Process name
- **USER**: User running the process
- **ACCESS**: Type of access (read, write, directory, etc.)
- **FILE**: The specific file or directory being accessed

Verbose output groups processes by PID and shows all files each process has open, including file descriptors and detailed access modes.

## symfix

Recursively scans directories for broken symlinks and optionally repairs them by rewriting the symlink target.

A symlink holds its target as text, and the text says nothing about whether the target is there. A tree that moved, an
archive that unpacked somewhere else, or a checkout at a new prefix leaves links that name files which are not there.
`symfix` finds them, and repairs the ones you tell it how to repair.

### Basic Usage

```
symfix                                 # Scan the current directory for broken symlinks
symfix --dir /path/to/scan             # Scan a specific directory
symfix --prepend-to-fix ../            # Repair by prepending "../" to the target
symfix --remove-to-fix /old/path/      # Repair by removing the "/old/path/" prefix from the target
symfix --prepend-to-fix ../ --dry-run  # Print the plan and change nothing
```

### Options

- `-d, --dir <DIR>`: The directory to scan (default: the current directory)
- `--prepend-to-fix <STRING>`: Put this string in front of a broken symlink target
- `--remove-to-fix <STRING>`: Take this string off the front of a broken symlink target
- `-n, --dry-run`: Print every planned change and touch nothing
- `--skip <NAME>`: Do not enter a directory with this name. Repeatable
- `-v, --verbose`: Write the debug lines to standard error
- `-h, --help`: Print the help
- `-V, --version`: Print the version

**The single-dash spellings are gone.** The Go version of this tool accepted `-dir` and `--dir` for the same flag.
The Rust version reads `-dir` as the short flag `-d` carrying the value `ir`, and then refuses the directory that
follows. Every flag now needs two dashes, except the short forms in the list above.

### Examples

Find every broken symlink in the current directory:

```
symfix
```

Find every broken symlink in a specific directory:

```
symfix --dir ~/projects/my-website
```

Repair broken symlinks by prepending a string to the target:

```
symfix --prepend-to-fix ../
```

Repair broken symlinks by removing a prefix from the target:

```
symfix --remove-to-fix /old/path/prefix/
```

Scan a specific directory and repair by prepending:

```
symfix --dir ~/projects/my-website --prepend-to-fix ..
```

See what a repair would do, and change nothing:

```
symfix --prepend-to-fix ../ --dry-run
```

Leave out the directories that hold no source:

```
symfix --skip node_modules --skip .git
```

Scan a directory, repair by prepending, and print the debug lines:

```
symfix --dir ~/projects/my-website --prepend-to-fix .. --verbose
```

### How a repair works

`symfix` builds a new target, checks it, and writes it:

1. It builds the new target as text. `--prepend-to-fix` puts the string in front of the old target.
   `--remove-to-fix` takes the string off the front, and only when the old target starts with it and something is
   left after it.
2. It checks **the exact path the new link will resolve to**. A relative target resolves against the directory that
   holds the link. An absolute target resolves against the root.
3. It writes the new target **as it was built**. A relative target thus stays relative, and a tree you move again
   keeps working.

`--prepend-to-fix` is tried first. `--remove-to-fix` is tried only when the prepend did not repair the link.

The replacement is atomic. `symfix` makes the new link under a name of its own in the same directory and renames it
over the old one, so a run that is killed part way leaves either the old link or the new one, and never no link at all.

### What `symfix` will not repair

A link whose target cannot be resolved **for a reason that is not absence** is reported as an error and left alone.
A directory you cannot traverse and a loop of links that point at each other both land here. `symfix` does not
understand why such a link failed, so it cannot know that a rewrite would be an improvement, and rewriting one would
destroy a link that works for everybody who can read the directory.

A link whose whole target is the string `--remove-to-fix` names is left alone as well. That repair leaves no target
at all, and a link with no target names no file, so it repairs nothing. `symfix` refuses it because the write is the
end of the text: a symlink is the only place that holds its target, and a run that emptied one would take the name of
the missing file away from the user who has to go and find it.

## rcc

Rust Cross Compiler helper that eliminates the complexity of cross-compilation by automatically handling target detection, configuration management, and build execution. Perfect for developers who need to build Rust applications for different architectures without memorizing target triples or Docker image names.

### How it makes cross-compilation easier

**Before rcc:**
1. Install cross manually
2. Figure out the correct target triple (e.g., `aarch64-unknown-linux-gnu` vs `aarch64-unknown-linux-musl`)
3. Create Cross.toml with the right Docker image
4. Remember the exact cross build command syntax

**With rcc:**
1. Run `rcc --uname "$(ssh remote-host uname -a)"` 
2. rcc automatically detects the target, creates Cross.toml, and runs the build

### Basic Usage

```
rcc                                          # Use existing Cross.toml
rcc --target aarch64-unknown-linux-gnu      # Specify target directly
rcc --uname "Linux host 5.4.0 aarch64 GNU/Linux"  # Auto-detect from uname
rcc --release                                # Build in release mode
```

### Target Detection from uname

rcc can parse uname output to automatically determine the correct target triple:

```bash
# Get uname from remote host and let rcc figure out the target
ssh pi@raspberrypi.local uname -a
# "Linux raspberrypi 5.10.17-v8+ #1414 SMP PREEMPT Fri Apr 30 13:18:35 BST 2021 aarch64 GNU/Linux"

rcc --uname "Linux raspberrypi 5.10.17-v8+ #1414 SMP PREEMPT Fri Apr 30 13:18:35 BST 2021 aarch64 GNU/Linux"
# Automatically detects: aarch64-unknown-linux-gnu
```

**Supported architectures:**
- `aarch64` → `aarch64-unknown-linux-{gnu|musl}`
- `x86_64` → `x86_64-unknown-linux-{gnu|musl}`  
- `armv7l` → `armv7-unknown-linux-{gnu|musl}eabihf`
- `i686` → `i686-unknown-linux-{gnu|musl}`

**Libc detection:**
- Alpine Linux (contains "alpine") → `musl`
- All others → `gnu`

### Cross.toml Management

rcc automatically creates Cross.toml if it doesn't exist:

```toml
[target.aarch64-unknown-linux-gnu]
image = "ghcr.io/cross-rs/aarch64-unknown-linux-gnu:edge"
```

If Cross.toml exists:
- **Single target**: Uses that target automatically
- **Multiple targets**: Lists available targets and prompts for selection with `--target`

### Examples

Cross-compile for a Raspberry Pi:
```bash
rcc --uname "Linux raspberrypi 5.15.84-v8+ aarch64 GNU/Linux"
```

Cross-compile for Alpine Linux server:
```bash
rcc --uname "Linux alpine 5.15.74-0-lts x86_64 Alpine Linux"
# Auto-detects: x86_64-unknown-linux-musl
```

Build release version for specific target:
```bash
rcc --target aarch64-unknown-linux-gnu --release
```

### Prerequisites

rcc automatically checks for and guides installation of the `cross` tool:

```bash
cargo install cross --git https://github.com/cross-rs/cross
```

## wolly

Wake-on-LAN (WoL) tool to remotely wake computers by sending magic packets over the network. Supports various MAC address formats and custom network configurations.

### Basic Usage

```bash
wolly AA:BB:CC:DD:EE:FF
```

This sends 3 magic packets (for reliability) to wake the computer with the specified MAC address. wolly automatically detects your subnet broadcast address and uses it instead of the global broadcast for better results on local networks. Includes helpful troubleshooting hints if the device doesn't wake.

### Options

- `<MAC_ADDRESS>` (required unless using `--list-interfaces`): MAC address of the target computer. Supports multiple formats:
  - Colon-separated: `AA:BB:CC:DD:EE:FF`
  - Dash-separated: `AA-BB-CC-DD-EE-FF`
  - No separators: `AABBCCDDEEFF`
  - Case-insensitive: `aa:bb:cc:dd:ee:ff` or `Aa:Bb:Cc:Dd:Ee:Ff`
- `-p, --port <PORT>`: UDP port to send the magic packet to (default: 9)
- `-b, --broadcast <BROADCAST>`: Broadcast address to send the packet to. Default is `255.255.255.255`, but wolly automatically detects and uses your subnet broadcast address for better reliability
- `-i, --interface <INTERFACE>`: Network interface to use for sending the packet (e.g., en0, eth0). If not specified, uses the first available non-loopback interface
- `-c, --count <COUNT>`: Number of packets to send (default: 3). Sending multiple packets improves reliability
- `-d, --delay <DELAY>`: Delay between packets in milliseconds (default: 100ms)
- `--try-both-ports`: Try sending on both port 7 and port 9 for maximum compatibility (some devices use port 7)
- `--list-interfaces`: List all available network interfaces with their IP addresses and broadcast addresses, then exit
- `-v, --verbose`: Show detailed output including packet details and sending progress

### How it works

Wake-on-LAN works by sending a "magic packet" containing:
- 6 bytes of `0xFF` (255 in decimal)
- 16 repetitions of the target computer's MAC address (6 bytes each)
- Total packet size: 102 bytes

The packet is sent as a UDP broadcast, which allows it to reach computers even when their IP address is unknown.

### Examples

List available network interfaces with broadcast addresses:
```bash
wolly --list-interfaces
# Output: en8 - 192.168.0.118 (broadcast: 192.168.0.255)
```

Basic usage (sends 3 packets to auto-detected subnet broadcast):
```bash
wolly AA:BB:CC:DD:EE:FF
```

Wake a computer using a specific network interface:
```bash
wolly --interface en0 AA:BB:CC:DD:EE:FF
```

Try both standard WoL ports for maximum compatibility:
```bash
wolly --try-both-ports AA:BB:CC:DD:EE:FF
```

Send a single packet with custom port:
```bash
wolly --count 1 --port 7 AA:BB:CC:DD:EE:FF
```

Send 5 packets with 200ms delay between each:
```bash
wolly --count 5 --delay 200 AA:BB:CC:DD:EE:FF
```

Use global broadcast instead of subnet broadcast:
```bash
wolly --broadcast 255.255.255.255 AA:BB:CC:DD:EE:FF
```

Show verbose output with detailed packet information:
```bash
wolly --verbose AA:BB:CC:DD:EE:FF
```

Combine multiple options for maximum reliability:
```bash
wolly -v --try-both-ports --count 5 -i eth0 AA:BB:CC:DD:EE:FF
```

### Prerequisites

The target computer must:
- Have Wake-on-LAN enabled in BIOS/UEFI settings
- Have Wake-on-LAN enabled in the network adapter settings
- Be connected to power (even if turned off)
- Be connected to the network via Ethernet (most WiFi adapters don't support WoL)

### Finding your computer's MAC address

**macOS:**
```bash
ifconfig en0 | grep ether
```

**Linux:**
```bash
ip link show eth0
```

**Windows:**
```bash
ipconfig /all
```

### Troubleshooting

If your device doesn't wake up, try these steps in order:

#### 1. Verify Device Configuration
- **BIOS/UEFI Settings**: Ensure Wake-on-LAN is enabled
  - Look for options like "Wake on LAN", "Power on by PCI-E", or "PME Event Wake Up"
  - On some systems, this is under Power Management settings
- **Network Adapter Settings**:
  - Windows: Device Manager → Network Adapter → Properties → Advanced → Wake on Magic Packet (Enabled)
  - Linux: Check with `ethtool eth0` and look for "Wake-on" (should show 'g' for magic packet)
  - macOS: System Preferences → Energy Saver → Wake for network access

#### 2. Try Different Broadcast Addresses
wolly automatically uses your subnet broadcast (e.g., 192.168.0.255), but some networks require the global broadcast:

```bash
# Try global broadcast
wolly --broadcast 255.255.255.255 B0:4F:13:10:4A:FC

# Or try your specific subnet broadcast
wolly --broadcast 192.168.1.255 B0:4F:13:10:4A:FC
```

#### 3. Try Both Ports
Some devices listen on port 7 instead of the standard port 9:

```bash
wolly --try-both-ports B0:4F:13:10:4A:FC
```

#### 4. Send More Packets
Increase reliability by sending more packets:

```bash
wolly --count 10 B0:4F:13:10:4A:FC
```

#### 5. Check Network Configuration
- **Same Subnet**: Ensure both devices are on the same subnet/VLAN
- **Switch/Router Settings**: Some switches block broadcast packets or have port security
- **Firewall**: Check if firewall rules are blocking UDP broadcasts
- **Network Segmentation**: VLANs or network segmentation may block broadcasts

#### 6. Verify the MAC Address
Double-check you're using the correct MAC address:

```bash
# On the target computer (when it's on)
# macOS:
ifconfig | grep ether

# Linux:
ip link show

# Windows:
ipconfig /all
```

#### 7. Test Different Power States
- Try waking from **sleep/suspend** instead of full shutdown first
- Some motherboards only support WoL from certain power states (S3/S4/S5)
- Check if your device has an LED indicator for WoL (some network cards light up when receiving magic packets)

#### 8. Use Verbose Mode
See exactly what's being sent:

```bash
wolly -v --try-both-ports B0:4F:13:10:4A:FC
```

#### Common Issues

**Issue**: Device wakes from sleep but not from shutdown
- **Solution**: Check BIOS power management settings. Some systems need "Deep Sleep" or "ErP Ready" disabled

**Issue**: WoL works sometimes but not always
- **Solution**: Use `--count 5` to send multiple packets. Network congestion can drop packets

**Issue**: WoL doesn't work across subnets
- **Solution**: You need directed broadcasts or WoL forwarding configured on your router. For cross-subnet WoL, specify the broadcast address of the target subnet

**Issue**: WiFi device won't wake
- **Solution**: Most WiFi adapters don't support WoL. Connect via Ethernet

**Issue**: Device won't wake after long shutdown period
- **Solution**: Some systems lose WoL capability if unplugged. Ensure continuous power supply

## zth (zero the hero)

Recursively hunt down files that are larger than zero bytes and contain nothing but zero bytes, and print their absolute paths. Named for the relaxing Cannibal Corpse cover of Black Sabbath's "Zero the Hero".

Files full of nothing are the residue of something going wrong: an interrupted `dd`, a restore that allocated the file but never filled it, a network copy that dropped, a drive quietly returning zeroes on the way out. They look fine in `ls` — right name, right size — and only give themselves up when you read them.

### Basic Usage

```bash
zth /Volumes/Backup
zth /Volumes/Backup > suspects.txt
zth -j 32 /mnt/nas
```

### Options

- `-j`, `--jobs <N>`: How many files to read at once. Defaults to the machine's core count. Scanning waits on the storage device far more than on the CPU, so a network share or a spinning disk often does better well above the core count.
- `<PATH>`: The directory to scan recursively. A single file works too, in which case only that file is checked.

### How it reads

Each file is read only until its first non-zero byte, so an ordinary file costs a single read no matter how large it is — a 4 GB video is dismissed by its first few bytes. Only files that really are all zeroes get read to the end. Blocks are compared against a zero block with `memcmp`, which the CPU vectorizes, so the all-zero case runs at memory speed rather than byte-at-a-time.

That first read asks for 16 KiB, not a full buffer. Almost every file is disqualified by its very first byte, so the first read exists to reject rather than to consume, and pulling 256 KiB off the platter to look at one of them is waste in two directions — the transfer itself, and the page cache it evicts. Three hundred thousand files at a quarter-megabyte apiece flush the directory metadata the walk is still working through, which buys extra seeks in exchange for bytes nothing ever reads. Once a file survives the probe it is likely to be all zeroes, so every read after the first one goes full width and runs sequentially.

For the same reason, `zth` asks the kernel not to cache what it reads at all (`F_NOCACHE` on macOS, `posix_fadvise` on Linux). It reads every byte exactly once and never comes back, so a scan that filled the cache would only be competing with itself.

Sparse files are settled without being read. A file made entirely of a hole — a range the filesystem never allocated, which reads back as zeroes without any of it existing on disk — is exactly what an interrupted restore leaves behind, and it is routinely enormous. One `lseek` against metadata already in memory answers it, so a 64 GB sparse file costs the same as a 64-byte one. Filesystems that cannot answer the question are simply read the ordinary way.

Empty files are never reported, however they were made. A file with no bytes has no zero bytes either, and a directory full of `touch`ed placeholders is not what you are looking for.

### Spinning disks

Reading many small files at once helps on a hard drive, which surprises people who have been told that disks hate concurrency. That advice is about independent sequential streams thrashing the head against each other; this is the opposite workload. Command queuing lets the drive hold up to 32 outstanding reads and service them in whatever order costs the least head travel, so a single 7200 RPM spindle that manages roughly 75 random reads per second one-at-a-time will manage two to three times that with a full queue.

`-j 24` or so is the sweet spot for one spinning disk. Past about twice the drive's queue depth the extra workers just wait in line. Two things to know: a USB enclosure speaking the older mass-storage protocol instead of UASP has no queue at all and gains nothing from any of this, and a repeat run measures the page cache rather than the disk unless you clear it first.

### The progress bar

The directory walk and the reading run at the same time, which is what makes the estimate honest: discovery keeps turning up files while workers are already reading, so the bar shows the count discovered so far, the count still waiting, and a time estimate that re-derives itself as the denominator grows.

```
⠲ [███████████▍                    ] discovered 105,564 · remaining 71,628 · ETA 23s
```

It draws on stderr, so it stays out of the way of the results on stdout and disappears entirely when stderr is not a terminal. That is the split you want: `zth /Volumes/Backup > suspects.txt` still shows you the bar while the list fills up, and a run whose stderr goes to a pipe or a log file — a script, a cron job, CI — draws nothing at all.

### Errors

Every I/O error during the scan is skipped without a word: unreadable files, unreadable directories, a path that does not exist, a file that vanishes mid-scan. `zth` never writes a diagnostic to stderr — the progress bar has it to itself — and none of those failures touch the exit status, so a scan of a large tree you do not fully own produces a clean list rather than a screenful of permission complaints. The one thing that does fail the run is a failure to write the results themselves — a full disk swallowing half of `> suspects.txt`, say — because a truncated list must never be able to pass for a complete one. A reader that simply stops early is not that: `zth /data | head` still exits 0.

Symlinks are reported by neither name nor target — they are not followed, so a scan cannot escape the tree it was pointed at or report the same file twice through two paths.

### Examples

Find the damage on a backup drive and count it:
```bash
zth /Volumes/Backup | wc -l
```

Check a single suspicious file:
```bash
zth ~/Downloads/ubuntu.iso
```

Delete what turns up, after reading the list first:
```bash
zth /Volumes/Backup > suspects.txt
less suspects.txt
tr '\n' '\0' < suspects.txt | xargs -0 rm --
```

## wdid (what do i do)

Count which tools of this workspace you really use. `wdid` reads the whole shell history through atuin. It gives each tool a use count, the date of the first use and of the last use, and the way you ran it. It also lists the tools that you never used, and the tools that you stopped using.

`wdid defs` gives a second report: one row for each alias and each function of your shell. See [wdid defs: the aliases and the functions](#wdid-defs-the-aliases-and-the-functions).

`atuin stats` cannot answer this question. It ranks the first word of each command. A tool that you run through an alias (`wtm`), through a function (`wt`), after a pipe, or after `sudo` has no count under its own name. `wdid` parses each command line, finds each word in command position, and follows aliases and functions down to the tool.

### How it reads the history

`wdid` runs one command:

```bash
atuin search --filter-mode global --include-duplicates --print0 --timezone +0 \
  --format '{time}\t{exit}\t{host}\t{user}\t{command}' ''
```

It does not use `atuin history list`. That command obeys `filter_mode` of your atuin config, and a config with `filter_mode = "session"` gives one row. The search above always gives every row. The times are in UTC.

`wdid` reads the aliases and the functions from your interactive shell (`$SHELL`, zsh or bash). It starts `$SHELL -i -c` with a script that prints them between two unique markers, so text from your startup files does no damage. The shell has 30 seconds. `--no-shell` skips this step. zsh starts with a temporary `ZDOTDIR` that records the file of each alias, and your startup files run as before (see [The origin and my definitions](#the-origin-and-my-definitions)).

### What counts

- A tool name in command position: the first word of a command, a word after `|`, `&&`, `||`, `;` or `&`, a word in a subshell, a brace group, `if`, `for`, `while`, `until` or `case`, and a word in a `$(...)` or backtick substitution or in `<(...)`.
- A word that follows a wrapper: `sudo`, `doas`, `time`, `nice`, `nohup`, `env`, `command`, `exec`, `noglob`, `builtin`, `caffeinate`, `xargs`, `watch`, `timeout` and `gtimeout`. `wdid` skips the options of the wrapper and their arguments (`sudo -u root`, `env -u NAME`, `nice -n 10`), the assignments of `env` and `sudo` (`env FOO=1`), and the duration of `timeout`. `command -v tool` is a lookup and does not count. A wrapper that is not in this list makes a count too low, never too high.
- An alias, as the shell expands it. `wtm` with `alias wtm='wt --main'` counts for `wt`. A zsh global alias counts in every position, thus `ls PH` with `alias -g PH='| prhash'` counts for `prhash`. A zsh suffix alias counts for a command word with its suffix, thus `README.md` with `alias -s md=glow` counts for `glow`. The report shows the alias in the column `Through an alias or a function`, and it shows a suffix alias as `*.md`.
- A function, through its body, to any depth. A function that calls `cwt` gives `cwt` a use through that function. An autoloaded zsh function counts too, because `wdid` loads its body first with `autoload +X`, which runs nothing. A function whose name starts with `_` (a completion function) stays unloaded.
- A path in a `bin` directory. `~/.cargo/bin/prcp` is a use of `prcp`. A path anywhere else is not a use: each crate directory has the name of its tool, and zsh changes into a directory that you type alone, so `src/prcp` is a `cd`.
- `cargo run --bin <tool>` and `cargo run -p <tool>` count as a development run. The report shows them in the column `Dev runs`. They are not uses, and they do not change the first use or the last use. A path with a `target` directory (`./target/release/prcp`) is a development run as well.

### What does not count

- Quoted text. `git commit -m "fix prcp"` does not use `prcp`.
- A row with exit code 127. The shell did not find the command.
- A line that does not parse. `wdid` does not guess. The report counts these rows, and `wdid --unparsed` lists them, with the number of rows for each command. It also lists the functions whose body did not parse, and the alias lines that did not parse.
- Uses by scripts and by agents. atuin records only what you type in an interactive shell. A tool that a script runs for you has no count here.

### Basic Usage

```bash
wdid
wdid --json
wdid --since 2026-01-01
wdid --unparsed
wdid --repo ~/code/tools --no-shell
cd ~ && wdid   # the workspace that the installed wdid came from
wdid defs      # the aliases and the functions, in any directory
```

### Options

- `--repo <PATH>`: The cargo workspace to report on. The workspace must have a `Cargo.toml`. Without this option, `wdid` uses the git work tree of the current directory when that work tree has a `Cargo.toml`, else the workspace that the installed `wdid` came from. See [The workspace](#the-workspace).
- `--since <YYYY-MM-DD>`: Count only the rows from this date on. A row on this date counts. The report says how many rows it left out.
- `--json`: Print the whole report as one JSON document. It conflicts with `--unparsed`.
- `--unparsed`: Print the commands that `wdid` could not parse, one line for each (`<rows>`, a tab, the command), the functions that it could not parse, and the alias lines that it could not parse, one line for each. Print no report. In the `--json` document, `shell.unparsed_aliases` is a list of those alias lines.
- `--no-shell`: Do not start your shell. Aliases and functions then do not count.
- `--new-days <DAYS>`: A tool that never ran is new when it is younger than this. Defaults to 90.
- `--idle-days <DAYS>`: A tool is idle when its last use is older than this. Defaults to 180.
- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

These options are for the tools report. `wdid defs` has its own options (see [wdid defs](#wdid-defs-the-aliases-and-the-functions)).

The table fits `COLUMNS` when that variable is set, else the width of the terminal. An error prints `wdid: <reason>` on standard error and exits 1. A usage error exits 2.

### The workspace

`wdid` finds the cargo workspace to report on in this order:

1. `--repo <path>`. If the path is not a cargo workspace, `wdid` stops with an error.
2. The git work tree of the current directory, when its top has a `Cargo.toml`. In a worktree of a different cargo workspace, `wdid` reports on that workspace.
3. The workspace that the installed `wdid` came from. Thus `wdid` runs in any directory, for example `~`.
4. An error. It says why step 2 failed, it gives the reason that step 3 failed, and it names `--repo`.

For step 3, `wdid` reads the record of its own install in `.crates2.json`. `cargo install` keeps that file in its install root: `$CARGO_INSTALL_ROOT`, else `$CARGO_HOME`, else `~/.cargo`.

- A `git+` record comes from `cargo install --git`. It names the repository and the full commit: `wdid 0.1.0 (git+https://github.com/timmattison/tools#12baa4168146b6018d38dbe4f8cace7ed5b4081b)`. cargo keeps a checkout of that commit in `$CARGO_HOME/git/checkouts/<repository name>-<hash>/<short commit>`. The hash is internal to cargo, thus `wdid` looks in each directory under `checkouts` whose name starts with the repository name and `-`. It uses a checkout only when `git rev-parse HEAD` in that checkout gives the full commit of the record. The checkout holds the full history, thus the added dates of the tools are correct.
- A `path+file` record comes from `cargo install --path`. It names the crate directory. `wdid` uses the cargo workspace that holds that directory, as `cargo locate-project --workspace` gives it.

Step 3 fails when there is no record, when the record names another source (for example the registry), when no checkout of the commit exists, when the checkout is at a different commit, or when the crate directory of a `path+file` record no longer exists. `cargo cache --autoclean` removes the checkouts. To get the checkout back, install `wdid` again. Or name the workspace with `--repo`.

The report names the workspace and the step that found it. The text report ends with a line such as this one:

```text
Workspace: /Users/me/.cargo/git/checkouts/tools-dda63c64534664e9/12baa41 (the source of the installed wdid, commit 12baa41)
```

The `--json` document ends with a `workspace` block. `found_by` is `repo_flag`, `work_tree`, `installed_git`, or `installed_path`. An `installed_git` block also holds `url` and `commit`. An `installed_path` block also holds `crate_dir`.

```json
"workspace": {
  "root": "/Users/me/.cargo/git/checkouts/tools-dda63c64534664e9/12baa41",
  "found_by": "installed_git",
  "url": "https://github.com/timmattison/tools",
  "commit": "12baa4168146b6018d38dbe4f8cace7ed5b4081b"
}
```

### The three groups

After the table, `wdid` prints three groups, with one tool on each line:

- **Never used, old.** No use, and the tool was added `--new-days` days ago or more. A tool with an unknown age is old. These are the candidates to delete.
- **Never used, new.** No use, and the tool was added less than `--new-days` days ago. It has had no time yet. The group shows the date of each tool.
- **Idle.** The tool has uses, and the last use is older than `--idle-days` days. The group shows the uses and the date of the last use.

The date that a tool was added is the date of the oldest commit that touches its crate directory. A use before that date still counts, because the tool can have existed in another form before.

### The column `Notes`

- `not installed`: `cargo install --list` does not list the binary. A tool that is not installed has no uses for that reason.
- `<path> runs first`: another program with the same name comes first in `PATH`, so the tool does not run when you type its name. On one Mac, `/usr/bin/aa` (Apple Archive) comes before `~/.cargo/bin/aa`.
- `not on PATH`: the tool is installed, but no directory of `PATH` holds it.

`wdid` compares `PATH` with the directory where `cargo install` puts binaries. That directory is `$CARGO_INSTALL_ROOT/bin`, else `$CARGO_HOME/bin`, else `~/.cargo/bin`. `wdid` does not read `install.root` from the cargo config file.

### Example

An excerpt of a real run on 2026-10-14, against 347,212 rows of history:

```text
┌────────────────────────┬───────┬───────┬───────────────────────────────────────┬──────────┬────────────┬────────────┬────────────┬────────────────────────┐
│ Tool                   ┆  Uses ┆ Typed ┆ Through an alias or a function        ┆ Dev runs ┆ First use  ┆ Last use   ┆ Added      ┆ Notes                  │
╞════════════════════════╪═══════╪═══════╪═══════════════════════════════════════╪══════════╪════════════╪════════════╪════════════╪════════════════════════╡
│ cwt                    ┆ 7,003 ┆    32 ┆ wtm 3,068, wt 3,035, wtf 727, wtb 141 ┆        0 ┆ 2026-01-08 ┆ 2026-10-14 ┆ 2026-01-08 ┆                        │
│ gsw                    ┆ 4,073 ┆ 4,073 ┆                                       ┆        0 ┆ 2026-05-14 ┆ 2026-10-14 ┆ 2026-05-14 ┆                        │
│ nwt                    ┆ 2,094 ┆ 1,031 ┆ si 1,063                              ┆        0 ┆ 2025-12-17 ┆ 2026-10-14 ┆ 2025-12-17 ┆                        │
│ gitnuke                ┆ 1,710 ┆ 1,549 ┆ gitclean 161                          ┆        0 ┆ 2026-04-14 ┆ 2026-10-14 ┆ 2026-07-30 ┆                        │
│ ic                     ┆   363 ┆   363 ┆                                       ┆      225 ┆ 2025-06-01 ┆ 2026-10-09 ┆ 2025-06-01 ┆                        │
│ update-aws-credentials ┆   218 ┆   218 ┆                                       ┆        0 ┆ 2024-03-05 ┆ 2025-11-13 ┆ 2025-06-01 ┆                        │
│ aa                     ┆    26 ┆    26 ┆                                       ┆        0 ┆ 2025-09-17 ┆ 2026-07-30 ┆ 2025-09-17 ┆ /usr/bin/aa runs first │
│ goup                   ┆     0 ┆     0 ┆                                       ┆        0 ┆ -          ┆ -          ┆ 2025-08-26 ┆                        │
└────────────────────────┴───────┴───────┴───────────────────────────────────────┴──────────┴────────────┴────────────┴────────────┴────────────────────────┘

Never used, old (added 90 or more days ago):
  goup
  htmlboard
  sirn
Never used, new (added less than 90 days ago):
  faulte (added 2026-09-18)
  occ (added 2026-08-14)
Idle (no use in the last 180 days):
  update-aws-credentials (218 uses, last use 2025-11-13)
  repotidy (105 uses, last use 2025-05-15)

History: 347,212 rows. 4,385 not counted (exit 127). 13 did not parse (wdid --unparsed prints them).
Shell: 276 aliases, 1,267 functions (24 did not parse).
```

The excerpt leaves out rows of the table and entries of the groups. The run was before `wdid` named its workspace, thus it has no `Workspace:` line. `si` is a shell function that runs `nwt -b <branch>`, so each `si` is a use of `nwt`.

### wdid defs: the aliases and the functions

`wdid defs` reports on each alias and each function of your interactive shell. Use it to find the definitions that you use, the definitions that you can remove, and the definitions that you forgot. The tools report shows an alias or a function only through a tool of the workspace that it runs. `wdid defs` shows each of your definitions, also an alias that runs `git` and a definition with zero uses.

A definition that the shell runs without a typed name, for example a `precmd` hook or the function of a widget that a key starts, gets the state "runs without typing" with its reason. It does not show in "Never used, old" or "Never used, new". See [What runs without typing](#what-runs-without-typing).

The report ends with the duplicates and the shadows: aliases with the same value, an alias and a function that do the same thing, an alias that your startup files define more than one time, an alias that hides a function, and a definition that hides a program. Each finding gives the use count of each name, so that you can choose which name to keep. See [Duplicates and shadows](#duplicates-and-shadows).

Each definition gets its origin: the file that defined it. By default, the text report shows only your own definitions. A shell with oh-my-zsh has hundreds of aliases and functions from its plugins and its `lib` files, and those are not yours. `--all` shows each definition, and groups the others by the file that defined them.

Each of your definitions also gets its added date: the date of the oldest commit that adds it to its file. A definition that you added last week and did not use yet goes into "Never used, new". It does not go into "Never used, old" with the definitions that you forgot two years ago. See [The added date](#the-added-date).

`wdid defs` reads the history and the shell definitions as the tools report does. It needs no cargo workspace, and it starts no `cargo` process. It starts `git` only to read the history of the files that defined your definitions. Thus it runs in any directory.

```bash
wdid defs
wdid defs --all
wdid defs --json
wdid defs --since 2026-01-01 --idle-days 90
wdid defs --new-days 30
```

#### What counts

- A typed alias or a typed function. A zsh global alias counts in each word position where zsh expands it. A zsh suffix alias counts with its marker as its name (`*.md`).
- An alias at the start of the value of an alias. With `alias wtf='wt -f'` and `alias wt=cwt`, a typed `wtf` is a typed use of `wtf` and a use of `wt` through `wtf`.
- A function that a function calls, to any depth. With `myf() { helper "$@" }`, a typed `myf` is a typed use of `myf` and a use of `helper` through `myf`. The walk visits each function one time, thus a cycle stops.
- A function that an alias calls. With `alias g='myf --x'`, a typed `g` is a use of `myf` through `g`.

A use through other definitions names the definition that you typed. With `a` that calls `b` and `b` that calls `c`, a typed `a` gives `c` a use through `a`.

#### What does not count

- An alias in the body of a function. zsh and bash expand each alias in a function body when they read the definition. Thus the body that `wdid` gets holds the value of the alias, not its name, and the alias gets no use from the function.
- A name in quoted text, a row with exit code 127, and a line that does not parse, as in the tools report.
- A function whose name starts with `_`. The completion system makes these functions by the hundred, and nobody types them. Only `--all` shows them. A call through such a function still counts: with `f() { _helper }` and `_helper() { g }`, a typed `f` is a use of `g` through `f`.

#### What runs without typing

zsh and bash run some definitions when nobody types their names. The history has no row for these runs. Thus `wdid` asks the shell for each such start. Each definition that a start reaches gets the state "runs without typing" and its reasons. Such a definition does not show in "Never used, old", in "Never used, new", or in "Idle", whatever its uses. Its typed uses still count in the table.

The starts of zsh:

- **A hook function.** The functions `precmd`, `preexec`, `chpwd`, `periodic`, `zshaddhistory`, and `zshexit`, and each name in the arrays `precmd_functions` thru `zshexit_functions`. `add-zsh-hook` fills these arrays. The reason is the hook, for example `precmd hook`.
- **A trap function.** `TRAPINT`, `TRAPEXIT`, and each other `TRAP` name of a signal in `$signals`. The reason is the signal, for example `INT trap`. A function such as `TRAPPED` is not a trap, because `PED` is not a signal.
- **The handler of a command that zsh does not find**, `command_not_found_handler`. The reason is `command not found`.
- **The function of a widget that a key starts.** `zle -lL` gives the function of each widget, and `bindkey -M <keymap> -L` gives the keys of each keymap. The reason is the widget and its keys, for example `widget atuin-search, key ^R`. A key in two keymaps is one key. The space key shows as `" "`.
- **The function of a special widget**, which zle runs at an event of its own: `zle-line-init`, `zle-line-finish`, `zle-keymap-select`, `zle-isearch-exit`, `zle-isearch-update`, `zle-line-pre-redraw`, and `zle-history-line-set`. A widget that `add-zle-hook-widget` adds to one of them runs at the same event. The reason is the special widget, for example `widget zle-line-init`.

The starts of bash:

- **`PROMPT_COMMAND`**, a text or an array. The reason is `PROMPT_COMMAND`.
- **The code of a trap**, from `trap -p`. The reason is the signal without `SIG`, for example `EXIT trap`. `wdid` lists the traps before it removes the `DEBUG` trap for its own script.
- **The command of a `bind -x` key**, from `bind -X`. The reason is the key, for example `bind -x, key \C-x\C-r`. bash has `bind -X` from version 4.3 on. The bash of macOS is 3.2, thus it gives no key.

`wdid` reads the code of a bash start as a typed line. Each function and each alias that the code names runs, also a function that such an alias calls.

Each function that a start runs passes its reason to each function that it calls, to any depth. The reason then names the definition that the start runs, for example `precmd hook, through omz_termsupport_precmd`. The walk visits each function one time, thus a cycle stops. A function whose name starts with `_` passes its reason too, also when the report does not show it.

A widget function that no key starts gets the reason `widget, no key`. Only a typed `zle` call or `execute-named-cmd` starts it. Thus it keeps the state that its uses give, and it can show in "Never used, old" or in "Never used, new" with that reason.

`wdid` does not find these starts:

- A function in a prompt string, for example `$(git_prompt_info)` in `PROMPT` with `prompt_subst`.
- A zsh trap that `trap 'code' SIGNAL` sets. Only a `TRAP` function counts in zsh.
- The bash function `command_not_found_handle`.

The groups of a run with a `precmd` hook, its callee, a widget with a key, and a widget with no key:

```text
Never used, old (added 90 or more days ago):
  lonelyfn (function, widget, no key)
Never used, new (added less than 90 days ago): none
Idle (no use in the last 180 days): none
Runs without typing:
  precmd (function, precmd hook)
  prompt_helper (function, precmd hook, through precmd)
  searchfn (function, widget history-search, key ^R)
```

#### The origin and my definitions

The origin of an alias is `file:line`. The origin of a function is its file.

- **A zsh function.** zsh keeps the file of each function in `$functions_source`. A function from an `eval` gets the file that holds the `eval`. A function from `source <(…)` gets `/dev/fd/N` on macOS and `/proc/self/fd/N` on Linux. `wdid` loads each autoloaded function first, and a loaded function gets its file too. For a function whose name starts with `_`, `autoload -Ur` finds the file and loads no body.
- **A zsh alias.** zsh keeps no origin for an alias. Thus `wdid` starts zsh with `ZDOTDIR` set to a new temporary directory. The `.zshenv` of that directory defines a shell function named `alias`. For each definition, the function records the file and the line of the call (`$funcfiletrace`), and then it runs `builtin alias "$@"`. Then the file sets `ZDOTDIR` back to its value in your environment, or removes it when your environment has none, and it sources your real `.zshenv`. zsh then reads your other startup files from your real `ZDOTDIR`, also when your `.zshenv` changes `ZDOTDIR`. Before `wdid` lists the aliases, it removes the function. The temporary directory has a unique name, and `wdid` removes it after the run, also after an error or a timeout.
- **An alias from `builtin alias`.** This command goes around the function, thus its origin is unknown.
- **bash.** `shopt -s extdebug` and `declare -F` give the file of each function. bash keeps no origin for an alias, thus the origin of each bash alias is unknown.

An origin that is not an absolute path is unknown, for example `(eval)`, or `environment` for a bash function from the environment.

A definition is mine when its origin is unknown, when its file is under `$ZSH_CUSTOM`, or when its file is under `$HOME` and not under the oh-my-zsh directory (`$ZSH`). `wdid` reads `HOME`, `ZSH`, and `ZSH_CUSTOM` from the shell, after your startup files ran. Thus:

- A definition in `~/.zshrc`, in a file under `$HOME` that `~/.zshrc` sources, or in `$ZSH_CUSTOM` is mine.
- A definition that an `eval` in `~/.zshrc` makes is mine, for example a function from `eval "$(tsm shell-init)"`. Your file chose to run it.
- A definition with an unknown origin is mine, so that the default report never hides it. zsh itself defines the aliases `run-help` and `which-command`, which have no file.
- A definition from `$ZSH`, from `/usr/share/zsh`, from `/dev/fd` or `/proc/self/fd`, or from a different file outside `$HOME` is not mine. A definition from `source <(tsm shell-init)` is in `/dev/fd` on macOS and in `/proc/self/fd` on Linux, thus it is not mine.

#### The added date

The added date of a definition is the date of the oldest commit that adds a line that defines its name to its origin file. Only your definitions get an added date. Each other definition shows `unknown`.

`wdid` reads the history of each origin file one time, with its full diff (`git log --follow --patch`). It finds each added line that defines a name:

- An alias line starts with `alias`, then options such as `-g` and `-s`, then one or more `name=value` words. Each such word defines a name, thus `alias gs='git status' gd='git diff'` defines `gs` and `gd`. A word with no `=` defines nothing. The words end at the first operator or comment, thus `alias s1=x; s2=y` defines only `s1`. Blanks at the start of the line do not count. With `-s`, each name is a suffix alias (`*.md`). The quotes in a name do not count, thus `alias 'll=ls -l'` defines `ll`. The shell expands an unquoted brace list first, thus `alias -s {md,txt}=glow` defines `*.md` and `*.txt`. A name that holds an expansion, a glob, or a sequence such as `{1..3}` defines nothing. The value of a line that opens a quote and does not close it goes on to the next line, and the read closes the quote at the end of the line. Thus `alias a=1 b='x` defines `a` and `b`. When a different construct stays open, only the text up to the first `=` counts. Thus `alias x="$(date` defines `x`.
- A function line is `name()`, `name ()`, or `function name`. A line that starts with `alias` and defines no alias can still be a function line, thus `alias () {` defines the function `alias`.

An alias and a function with the same name each get the date of their own line. The three kinds of alias share their dates, thus an alias that becomes a global alias keeps its date. When the history adds a name two times, for example after a removal, the oldest commit gives the date. `--follow` reads the history through each rename of the file.

Each origin file gets the history of the first source that applies:

1. **yadm.** The file is under `$HOME`, and yadm tracks it. `yadm introspect repo` gives the git directory of yadm. `git` runs with that git directory and with `$HOME` as the work tree.
2. **A yadm alternate.** The file is under `$HOME`, yadm does not track it, and yadm tracks one or more files `<file>##<condition>`. For example, yadm renders `~/.zshrc` from `~/.zshrc##template.default`, and only the template is tracked. `wdid` reads the history of each tracked alternate, and the oldest date of a name wins. A template and its rendered file have different line numbers, thus `wdid` matches the text of each line, not its number.
3. **A git work tree.** `git` runs in the directory of the file and finds its repository there. When the file is a symbolic link, `git` runs in the directory of the file that the link names. Thus a `~/.zshrc` that links into a dotfiles repository gets the dates of that repository.

If `yadm` is not installed, or if it fails, `wdid` skips the first two sources. A file that no source tracks gives no added date, for example a file outside each repository or a definition from `/dev/fd`. Some definitions have no added date for a different reason:

- A definition with an unknown origin has no file.
- A definition that an `eval` makes has no line that defines it in its file.
- A definition that is not yours gets no added date.

The report shows `unknown` for each of them. When such a definition never ran, it goes into "Never used, old", so that it never looks new by mistake.

`wdid` starts one `git log` for each origin file of your definitions, not one for each definition. A file with two tracked yadm alternates costs one `git log` for each alternate. When an origin file is under `$HOME`, `wdid` also starts one `yadm introspect repo` and one `git ls-files` for the whole run. Each `git` process sheds the inherited git environment before `wdid` names its git directory. Thus a `GIT_DIR` that a git hook exports does not redirect the read.

#### The report

Three header lines start the report. The first line gives the history rows, the rows with exit code 127, and the rows that did not parse. The second line gives the shell, the number of aliases, and the number of functions. The third line gives the number of my definitions and the number of the others.

The table has one row for each of my definitions, the most used first:

- `Name`: the name. A suffix alias has its marker (`*.md`).
- `Kind`: `alias`, `global alias`, `suffix alias`, or `function`.
- `Uses`: the typed uses plus the uses through other definitions.
- `Typed`: the uses where you typed the name.
- `Through`: the definitions that gave the other uses, each with its count. When `COLUMNS` or the terminal gives a width, a cell longer than 30 columns wraps. With no width, the cell is one line.
- `First use` and `Last use`: the dates of the first and the last counted use.
- `Added`: the added date, or `unknown`. See [The added date](#the-added-date).
- `Origin`: the origin, with `~` for your home directory: `file:line` for an alias, the file for a function, or `-` when the origin is unknown.
- `Definition`: the value of an alias, or the first line of a function body. The cell is one line. When `COLUMNS` or the terminal gives a width, `wdid` cuts the cell to fit that width and ends it with `…`.

An alias and a function can have the same name. They are two rows.

With `--all`, the table of my definitions gets the heading `Mine` and a count. After it, the report has one table for each file that defined the others, in path order. The heading of each table is the file and its count of definitions, for example `~/.oh-my-zsh/plugins/git/git.plugin.zsh: 208 definitions`. The tables also hold the functions whose names start with `_`. Each completion function has a file of its own, thus a shell with the completion system gives one table for each completion function.

Four groups follow the tables:

- **Never used, old.** The definitions with zero uses whose added date is `--new-days` days ago or more, or unknown, each with its kind. These are the candidates to delete.
- **Never used, new.** The definitions with zero uses whose added date is less than `--new-days` days ago, each with its kind and its added date. They have had no time yet.
- **Idle.** The definitions whose last use is older than `--idle-days` days, each with its kind, its uses, and the date of its last use, but not a definition that runs without typing.
- **Runs without typing.** The definitions that the shell runs without a typed name, each with its kind and its reasons. `; ` divides two reasons. See [What runs without typing](#what-runs-without-typing).

A definition that runs without typing is in none of the first three groups. A widget function that no key starts ends its entry in "Never used, old", in "Never used, new", or in "Idle" with its reason, `widget, no key`.

Without `--all`, the four groups hold only my definitions. With `--all`, they hold each definition.

The group `Duplicates and shadows` ends the report. See [Duplicates and shadows](#duplicates-and-shadows).

#### Duplicates and shadows

Over time, a shell gets definitions that do the same thing as other definitions, and names that hide other names. Each entry of the group `Duplicates and shadows` is one finding. It gives each name of the finding with its kind, its origin, and its uses. `wdid` finds five kinds:

1. **Same expansion.** Two or more aliases have the same value, after `wdid` splits each value into words as the shell does. Thus `git  status` and `'git' status` are the same value as `git status`. A quoted word is not the expansion with the same text. For example, `echo '$HOME'` is not the same value as `echo $HOME`, and `ls '*.c'` is not the same value as `ls *.c`. A regular alias and a global alias are never in one finding. A suffix alias is never in a finding of this kind, because each suffix names different files.

   ```text
   Same expansion (git status): gs (alias, ~/.zshrc:3, 3 uses), gst (alias, ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1, 2 uses)
   ```

2. **An alias and a function that do the same thing.** The body of the function is one simple command whose last argument is `"$@"` or `"${@}"`. The other words of that command are the words of the value of the alias. A brace group around the command is the same command. A pipe, a list, or a redirect makes a different command.

   ```text
   Alias and function (git log): gl (alias, ~/.zshrc:7, 0 uses), glog (function, ~/.zshrc, 1 use)
   ```

   An entry of the first two kinds gives the shared words as the shell reads them. A word that needs quotes shows in single quotes, for example `echo 'x y'`. Thus the words `echo` and `x y` do not look like the words `echo`, `x`, and `y`. A control character shows as an escape such as `\n`, so that the entry stays on one line.

3. **Defined more than one time.** Your startup files define an alias name two or more times. The finding gives each `file:line` in order, and the last one is in effect. The wrapper function `alias` records each definition (see [The origin and my definitions](#the-origin-and-my-definitions)). Two definitions at the same `file:line` count one time, for example from a file that your startup files source two times. Each definition at an unknown place counts, because `wdid` cannot tell if two unknown places are one place. zsh keeps only the last definition of a function, and bash keeps no origin for an alias. Thus this kind covers zsh aliases only.

   ```text
   Defined 2 times: ll (alias, 4 uses) at ~/.oh-my-zsh/lib/directories.zsh:30, ~/.zshrc:12 (in effect)
   ```

4. **An alias hides a function.** An alias and a function have the same name. zsh expands the alias first in command position, thus a typed name never starts the function. An alias whose value starts with its own name is not a finding, because zsh does not expand that alias again: `alias y='y --color'` runs the function `y`.

   ```text
   Alias hides function: x (alias, ~/.zshrc:9, 0 uses), x (function, ~/.zshrc, 5 uses)
   ```

5. **A definition hides a program.** The name of an alias or a function is also the name of a program on the `PATH` of the shell. The shell finds the program after your startup files ran: zsh through `$commands`, bash through `type -P`. A name that is also a builtin of the shell is not a finding, because the builtin hides the program already. For example, macOS has `/usr/bin/cd`, and the builtin `cd` runs first. A wrapper is not a finding either:
   - an alias whose value starts with its own name, for example `ls='ls -G'`
   - an alias whose value runs its own name through `command`, for example `ls='command ls --color'`
   - a function whose body runs the program through `command <name>`, for example `grep() { command grep --color=auto "$@" }`

   ```text
   Hides a program (/bin/cat): cat (function, ~/.zshrc, 12 uses)
   ```

By default, the group shows only a finding that holds one or more of your definitions. For example, two aliases with the same value in an oh-my-zsh plugin show only with `--all`. A finding of the kind "Defined more than one time" is also yours when one of its places is in your files. An example is an alias of your `~/.zshrc` that a plugin defines again later. A function whose name starts with `_` takes part only with `--all`, as in the table. The `--json` document holds each finding in `findings`, also with no `--all`.

#### Options of wdid defs

- `--since <YYYY-MM-DD>`: Count only the rows from this date on. A row on this date counts.
- `--all`: Show each definition. The text report also shows the others, grouped by the file that defined them, and the functions whose names start with `_`. The group `Duplicates and shadows` shows each finding, also a finding that holds none of your definitions.
- `--json`: Print the report as one JSON document. `definitions` holds each definition, also the ones with zero uses and the ones that are not mine, and its `definition` is never cut. Each entry has `origin` and `mine`. `origin` holds `file` and `line`, or it is `null` when the origin is unknown. A function has no line, thus its `line` is `null`. `shell.mine` and `shell.others` give the two counts. Each entry has `added`, the added date, or `null` when it is unknown. Each entry has `reasons`, the text of each of its reasons as the text report writes it. The list is empty for most entries. `never_used_old`, `never_used_new`, `idle`, and `runs_without_typing` hold the name and the kind of each entry of the four groups, also the entries that are not mine. `new_days` gives the value of `--new-days`. `findings` holds each finding of [Duplicates and shadows](#duplicates-and-shadows), also a finding that holds none of your definitions. Each finding has `kind` (`same_expansion`, `alias_and_function`, `defined_more_than_once`, `alias_hides_function`, or `hides_program`), `mine`, and `definitions`, with the `name`, `kind`, `origin`, `uses`, and `mine` of each definition. The `mine` of a finding is true when one of its definitions or one of its places is yours, thus it can be true while the `mine` of its definition is false. `words` holds the shared words of the first two kinds. Each word is as the shell reads it, in single quotes when it needs them. `places` holds each place of `defined_more_than_once` (an origin, or `null` when it is unknown), and `program` holds the path of `hides_program`. A field that a kind does not use is an empty list or `null`. With `--all`, the document also holds the functions whose names start with `_`.
- `--new-days <DAYS>`: A definition that never ran is new when its added date is less than this many days ago. Defaults to 90, as in the tools report.
- `--idle-days <DAYS>`: A definition is idle when its last use is older than this. Defaults to 180.

The options of the tools report (`--repo`, `--no-shell`, `--unparsed`) do not apply. An option of the tools report before `defs` is a usage error, also `--new-days` and `--idle-days`. Give them after `defs`.

#### Example of wdid defs

A run on 2026-11-26 on a small history, with a stand-in of oh-my-zsh in `~/.oh-my-zsh`. Its git plugin defines `gst` and `gco`. zsh itself defines `run-help` and `which-command`. yadm tracks `~/.zshrc##template.default`, and a commit added the alias `fresh` to it on 2026-11-20.

```text
History: 14 rows. 1 not counted (exit 127). 0 did not parse.
Shell: /bin/zsh, 10 aliases, 3 functions (0 did not parse).
Definitions: 11 mine, 2 others (--all shows the others).

┌───────────────┬──────────────┬──────┬───────┬─────────┬────────────┬────────────┬────────────┬────────────┬─────────────────────────┐
│ Name          ┆ Kind         ┆ Uses ┆ Typed ┆ Through ┆ First use  ┆ Last use   ┆ Added      ┆ Origin     ┆ Definition              │
╞═══════════════╪══════════════╪══════╪═══════╪═════════╪════════════╪════════════╪════════════╪════════════╪═════════════════════════╡
│ wt            ┆ alias        ┆    4 ┆     1 ┆ wtf 3   ┆ 2026-11-23 ┆ 2026-11-25 ┆ 2024-02-10 ┆ ~/.zshrc:2 ┆ cwt                     │
│ gs            ┆ alias        ┆    3 ┆     3 ┆         ┆ 2026-11-20 ┆ 2026-11-22 ┆ 2024-02-10 ┆ ~/.zshrc:3 ┆ git status              │
│ wtf           ┆ alias        ┆    3 ┆     3 ┆         ┆ 2026-11-23 ┆ 2026-11-25 ┆ 2024-02-10 ┆ ~/.zshrc:4 ┆ wt -f                   │
│ *.md          ┆ suffix alias ┆    1 ┆     1 ┆         ┆ 2026-11-24 ┆ 2026-11-24 ┆ 2025-07-01 ┆ ~/.zshrc:5 ┆ glow                    │
│ G             ┆ global alias ┆    1 ┆     1 ┆         ┆ 2026-11-23 ┆ 2026-11-23 ┆ 2025-07-01 ┆ ~/.zshrc:6 ┆ | grep                  │
│ helper        ┆ function     ┆    1 ┆     0 ┆ myf 1   ┆ 2026-11-25 ┆ 2026-11-25 ┆ 2025-03-15 ┆ ~/.zshrc   ┆ echo "helping $1"       │
│ myf           ┆ function     ┆    1 ┆     1 ┆         ┆ 2026-11-25 ┆ 2026-11-25 ┆ 2025-03-15 ┆ ~/.zshrc   ┆ helper "$@"             │
│ oldfn         ┆ function     ┆    1 ┆     1 ┆         ┆ 2026-03-21 ┆ 2026-03-21 ┆ 2023-11-02 ┆ ~/.zshrc   ┆ tar czf backup.tgz "$@" │
│ fresh         ┆ alias        ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ 2026-11-20 ┆ ~/.zshrc:7 ┆ git switch -            │
│ run-help      ┆ alias        ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ unknown    ┆ -          ┆ man                     │
│ which-command ┆ alias        ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ unknown    ┆ -          ┆ whence                  │
└───────────────┴──────────────┴──────┴───────┴─────────┴────────────┴────────────┴────────────┴────────────┴─────────────────────────┘

Never used, old (added 90 or more days ago):
  run-help (alias)
  which-command (alias)
Never used, new (added less than 90 days ago):
  fresh (alias, added 2026-11-20)
Idle (no use in the last 180 days):
  oldfn (function, 1 use, last use 2026-03-21)
Runs without typing: none

Duplicates and shadows:
  Same expansion (git status): gs (alias, ~/.zshrc:3, 3 uses), gst (alias, ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1, 2 uses)
```

The same run with `--all` adds a table for the git plugin after the table of my definitions. The definitions of the plugin are not mine, thus their added date is `unknown`. This excerpt leaves out rows of the first table:

```text
Definitions: 11 mine, 2 others.

Mine: 11 definitions
┌───────────────┬──────────────┬──────┬───────┬─────────┬────────────┬────────────┬────────────┬────────────┬─────────────────────────┐
│ Name          ┆ Kind         ┆ Uses ┆ Typed ┆ Through ┆ First use  ┆ Last use   ┆ Added      ┆ Origin     ┆ Definition              │
╞═══════════════╪══════════════╪══════╪═══════╪═════════╪════════════╪════════════╪════════════╪════════════╪═════════════════════════╡
│ wt            ┆ alias        ┆    4 ┆     1 ┆ wtf 3   ┆ 2026-11-23 ┆ 2026-11-25 ┆ 2024-02-10 ┆ ~/.zshrc:2 ┆ cwt                     │
└───────────────┴──────────────┴──────┴───────┴─────────┴────────────┴────────────┴────────────┴────────────┴─────────────────────────┘

~/.oh-my-zsh/plugins/git/git.plugin.zsh: 2 definitions
┌──────┬───────┬──────┬───────┬─────────┬────────────┬────────────┬─────────┬───────────────────────────────────────────┬──────────────┐
│ Name ┆ Kind  ┆ Uses ┆ Typed ┆ Through ┆ First use  ┆ Last use   ┆ Added   ┆ Origin                                    ┆ Definition   │
╞══════╪═══════╪══════╪═══════╪═════════╪════════════╪════════════╪═════════╪═══════════════════════════════════════════╪══════════════╡
│ gst  ┆ alias ┆    2 ┆     2 ┆         ┆ 2026-11-26 ┆ 2026-11-26 ┆ unknown ┆ ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1 ┆ git status   │
│ gco  ┆ alias ┆    0 ┆     0 ┆         ┆ -          ┆ -          ┆ unknown ┆ ~/.oh-my-zsh/plugins/git/git.plugin.zsh:2 ┆ git checkout │
└──────┴───────┴──────┴───────┴─────────┴────────────┴────────────┴─────────┴───────────────────────────────────────────┴──────────────┘

Never used, old (added 90 or more days ago):
  gco (alias)
  run-help (alias)
  which-command (alias)
Never used, new (added less than 90 days ago):
  fresh (alias, added 2026-11-20)
Idle (no use in the last 180 days):
  oldfn (function, 1 use, last use 2026-03-21)
Runs without typing: none

Duplicates and shadows:
  Same expansion (git status): gs (alias, ~/.zshrc:3, 3 uses), gst (alias, ~/.oh-my-zsh/plugins/git/git.plugin.zsh:1, 2 uses)
```

One entry of the `--json` document:

```json
{
  "name": "wt",
  "kind": "alias",
  "definition": "cwt",
  "uses": 4,
  "typed": 1,
  "through": [{ "name": "wtf", "uses": 3 }],
  "first_use": "2026-11-23",
  "last_use": "2026-11-25",
  "added": "2024-02-10",
  "classification": "used",
  "origin": { "file": "/Users/me/.zshrc", "line": 2 },
  "mine": true,
  "reasons": []
}
```

`kind` is `alias`, `global_alias`, `suffix_alias`, or `function`. `classification` is `used`, `idle`, `never_used_old`, `never_used_new`, or `runs_without_typing`.

The one entry of `findings` in the same document:

```json
{
  "kind": "same_expansion",
  "mine": true,
  "definitions": [
    { "name": "gs", "kind": "alias", "origin": { "file": "/Users/me/.zshrc", "line": 3 }, "uses": 3, "mine": true },
    {
      "name": "gst",
      "kind": "alias",
      "origin": { "file": "/Users/me/.oh-my-zsh/plugins/git/git.plugin.zsh", "line": 1 },
      "uses": 2,
      "mine": false
    }
  ],
  "words": ["git", "status"],
  "places": [],
  "program": null
}
```

### Install

```bash
cargo install --git https://github.com/timmattison/tools wdid
```

## whyslow (why slow)

`whyslow` answers one question: why is this Mac slow? It takes one sample of 1 s, puts each process into a group, adds the CPU and the memory of each group, and prints a short summary of the likely cause. It uses no language model.

On 2026-11-15 at 13:17, the load average was 152 on 14 processors, and the CPU was 0% idle. The memory was full: 63 of 64 GiB used, 26 GiB in the compressor, and 3.9 of 5 GiB of swap in use. No row of `ps` or `top` showed the cause. These were the causes:

| Group | Processes | CPU | Memory |
| --- | --- | --- | --- |
| Claude Code sessions, 2 accounts | 176 | 288% | 24.2 GiB RSS |
| `clang` for the C++ code of DuckDB (`libduckdb-sys`), in 2 worktrees | 12 | 284% | 2.7 GiB RSS |
| `kernel_task`, for memory compression and swap | 1 | 245% | — |
| `WindowServer` | 1 | 75% | 3.0 GiB footprint |

It took about 10 commands to find them. Some facts mislead when a person reads them alone:

- Sorted by CPU, the list shows 12 `clang` rows at about 20% each. The 176 Claude Code rows, at about 1.6% each, are far down the list. But the sums of the two groups are about equal.
- The parent of each `clang` is the `sccache` server, and the parent of that server is `launchd`. Thus the ancestry does not lead to the build.
- The working directory of each `clang` is the crate source in `~/.cargo/registry`, not the worktree. Only the output path in the arguments (`-o <worktree>/target/...`) names the worktree.
- `top` names each Claude Code process `2.1.325`, the file name of its version. `ps` names it `claude`.
- RSS does not include compressed memory. For `WindowServer`, `ps` gave 94 MiB of RSS, and `top` gave 2,990 MiB of footprint.
- `memory_pressure` said "free percentage: 49%". At the same time, `top` said "91M unused".

`faulte` answers a different question: which processes make page faults. Its table has 25 rows or more, and the person must still find the cause in that table.

### Basic Usage

```bash
whyslow
whyslow --interval 5s
```

- `--interval <DURATION>`: The time between the two samples of the process table, for example `1s`, `5s`, or `2m`. A bare number is a number of seconds. Defaults to `1s`. Zero is refused, because a sample of no time measures nothing.
- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

`whyslow` has no `--shell-setup`. It needs nothing from the shell.

This is the output for the sample of 2026-11-15. It is the fixture of the tests of `render`, and it has 18 lines:

```
Likely cause: the CPU is full, and the memory is short.
CPU     0% idle, 44% system, load 152 on 14 processors
        High system time and short memory: likely compression and swap.
  Compilers and linkers        68 processes       322%
    prediction-markets-worktrees/issue-17         166%
    prediction-markets-worktrees/issue-36         118%
    1 more worktree                                38%
  Claude Code                 176 processes       290%   2 accounts
  WindowServer                  1 process          75%
  Kernel and short-lived processes                688%
Memory  pressure warning, 26.0 GiB compressed, swap 3.9 of 5.0 GiB in use
  Claude Code                 176 processes  ≥24.2 GiB   2 accounts
  wezterm-gui                   1 process      3.4 GiB
  Compilers and linkers        68 processes    2.7 GiB
    prediction-markets-worktrees/issue-17      1.5 GiB
    prediction-markets-worktrees/issue-36      0.8 GiB
    1 more worktree                            0.4 GiB
≥ counts the RSS of other accounts. Run with sudo for the footprint.
```

Each line has 80 columns or fewer. Each value ends at display column 54. A name that is too wide ends with `…`, and the cut is on a character boundary. The widths come from the display-width function of `termbar`, thus Japanese, emoji, and accented names stay aligned.

If no resource is short, `whyslow` prints two lines: the idle share and the pressure level, and then the tools for the other causes. For the disk, run `diskhog`. For the clock speed, run `thermal-watch`.

```
The CPU and the memory are not short: 85% idle, pressure normal.
For the disk, run diskhog. For the clock speed, run thermal-watch.
```

### The groups

Each process goes into exactly one group. The first rule that matches decides.

1. **Claude Code**: each process that `occ::classify` gives the role `Session`, `Unreadable`, or `Support`. The name does not count, because `top` gives the version (`2.1.325`) as the name.
2. **Compilers and linkers**: `clang`, `clang++`, `cc`, `c++`, `cc1`, `cc1plus`, `gcc`, `g++`, `ld`, `ld64`, `lld`, `ld.lld`, `rust-lld`, `rustc`, `clippy-driver`, `cargo`, `cargo-clippy`, `sccache`, `swift-frontend`, `swiftc`, `cmake`, `make`, `gmake`, `ninja`, and each name that starts with `build-script-`.
3. **Spotlight**: `mds`, `mds_stores`, `mdworker`, `mdworker_shared`, `corespotlightd`, and each name that starts with `spotlightknowledged`.
4. **Each other process** goes into a group of its name. The name is the last part of `argv[0]`, as the `comm` column of `ps` prints it. `whyslow` removes the `-` in front of a login shell (`-zsh`), so `-zsh` and `zsh` are one group. Thus 40 copies of an unknown tool add up, and a new cause shows.

The group of compilers divides by worktree. `whyslow` reads the arguments of each compiler process and takes the candidate paths in this order: the value of `-o`, the value of `--out-dir`, and then each other absolute path of the arguments from left to right. The program path (`argv[0]`) is not an argument, so it is not a candidate: the `sccache` server runs as `/opt/homebrew/bin/sccache`, and Homebrew keeps a git checkout at `/opt/homebrew`. A path after an `=` counts too, for example `dependency=/x`. A relative path is skipped, because `whyslow` never reads the working directory. For each candidate, `whyslow` looks for the nearest parent directory that holds `.git`. The first candidate that lies in a worktree gives the worktree. If a candidate lies in no worktree (for example a header path under `/Applications/Xcode.app`), `whyslow` tries the next candidate. A process with no such candidate goes into "no worktree". A worktree shows as the last two parts of its path.

### The sources

The measurements are from 2026-11-15, at a load of 81 to 96.

| Fact | Source | Reason |
| --- | --- | --- |
| CPU of each process | Two snapshots of `ps -A -ww` with `pid`, `uid`, `lstart`, `time`, `rss`, and `comm`, one interval apart. The CPU of a process is the change of `time`. | `ps` is setuid root, reads each account, and took 0.11 s. `top -l 2 -s 1` took 8.8 s. |
| The identity of a process | The PID and the start time (`lstart`) | A reused PID is a different process. |
| The arguments of a compiler | `proctree::ps_arguments`, which runs `ps -eo pid=,args=` | `proctree` is the shared reader of the process table. |
| Footprint of each process | `proc_pid_rusage` with `RUSAGE_INFO_V4`, field `ri_phys_footprint` | RSS does not include compressed memory (94 MiB of RSS against 2,990 MiB of footprint for `WindowServer`). If the kernel refuses a process (another account and no root), `whyslow` uses its RSS and marks its group with `≥`. A process that exits before the read of its footprint counts 0 bytes and gets no `≥`, because `sudo` does not help there. |
| CPU of the machine | `host_statistics` with `HOST_CPU_LOAD_INFO`, over the same interval | `ps` does not list `kernel_task`. `top` took 4.9 s for PID 0 alone. |
| Memory of the machine | `kern.memorystatus_vm_pressure_level` (1 normal, 2 warning, 4 critical), the compressor pages and the swapouts of `host_statistics64` over the interval, and `vm.swapusage` | These are the numbers of the kernel. The free percentage of `memory_pressure` is not used. |
| Load and processors | `getloadavg` and `hw.ncpu` | — |

`ps` runs with `LC_ALL=en_US.UTF-8` and `TZ=UTC`, not with `LC_ALL=C`. The C locale makes `ps` print each non-ASCII byte of a name as an escape (`é` is `M-CM-)`). In `en_US.UTF-8`, the name prints as UTF-8, and `lstart` is the same English text. `whyslow` does not run `top`, because one sample of `top -l 1` took 4.7 s.

### The verdict

All thresholds are named constants in `src/whyslow/src/verdict.rs`, and a test holds each one at the limit and one step on each side.

- The CPU is **full** if it is less than 10% idle over the interval, and **busy** if it is less than 40% idle.
- The memory is **short** if the pressure level is warning or critical, or if the interval had swapouts.
- The first line names the resources that are short. Each short resource then lists its 3 largest groups. A compiler group also lists its 2 largest worktrees, and then one line for the rest. The compiler group lists its worktrees in the memory block too. That is why the summary of 2026-11-15 has 18 lines.
- If the system time is 30% or more, and the memory is short, the CPU block says that the likely cause is memory compression and swap.
- The CPU that no group explains is the CPU of the machine minus the sum of the groups. If it is 100% (one processor) or more, the CPU block shows it as `Kernel and short-lived processes`. `ps` does not list `kernel_task`, and the kernel refuses `proc_pid_rusage` for PID 0 without root, so this CPU holds the kernel as well as the processes that start and stop between the two snapshots. On 2026-11-15, `kernel_task` alone used 245%.
- If no resource is short, the summary is the two lines above.

### Exit codes

- `0`: A summary was printed.
- `1`: The platform is not macOS. `whyslow` prints `whyslow supports macOS only.`
- `2`: A source failed, or its output failed a parser, or the CPU counters of the kernel did not move. `whyslow` prints `whyslow: <the reason>` on the error output and no summary, because a summary with a missing source can look like a quiet Mac. A bad `--interval` also gives 2, from the parser of the command line.

### Limits

- **macOS only.** The process table, the CPU ticks, and the footprint come from `ps` and from calls of macOS.
- **One sample.** The summary is what the Mac did in one interval. The numbers come from one Mac on one day, and the thresholds are a first choice.
- **`≥` and sudo.** Without root, the kernel refuses the footprint of each process of another account. `whyslow` then uses the RSS, which is a lower bound, and it marks the value with `≥`. Run with `sudo` to get the footprint.
- **The kernel line.** `kernel_task` has no row of its own. Its CPU is part of `Kernel and short-lived processes`.
- **The arguments have no boundaries.** `ps` prints the arguments of a process as one line of words with spaces between them. A path with a space in it is read as two words, so such a path can fail to find its worktree. The process then goes into the next candidate path, or into "no worktree".
- **Out of scope:** a language model, a live view and a history (issue #669 makes a live view for `faulte`), an action on a process (`faulte kill` stops old idle Claude Code sessions), disk I/O and the clock speed (the summary only names `diskhog` and `thermal-watch`), JSON output, and a platform other than macOS.

### Install

```bash
cargo install --git https://github.com/timmattison/tools whyslow
```
