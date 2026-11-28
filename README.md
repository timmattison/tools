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
- htmlboard
    - Waits for HTML to be put on the clipboard and then pretty prints it and puts it back in the clipboard.
    - In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
      reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
    - To install: `cargo install --git https://github.com/timmattison/tools htmlboard`
- jsonboard
    - Waits for JSON to be put on the clipboard and then pretty prints it and puts it back in the clipboard.
    - In a mosh-rs session, it watches the clipboard of the server, not the clipboard of your client computer. It
      reads the clipboard each 500 ms, and the mosh-rs client allows only 5 pastes in each 10 seconds.
    - To install: `cargo install --git https://github.com/timmattison/tools jsonboard`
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
- hexfind
    - Searches for a hex string in a binary file and displays a hex dump with surrounding bytes. Shows the offset in
      both
      hex and decimal formats. Useful for analyzing binary files and finding specific patterns or signatures.
    - To install: `cargo install --git https://github.com/timmattison/tools hexfind`
- ic
    - A fast terminal image and video display utility, designed as a high-performance alternative to `imgcat`. Supports
      multiple image and video formats, resizing with aspect ratio preservation, and reading from files or stdin. Video support requires ffmpeg.
    - To install: `cargo install --git https://github.com/timmattison/tools ic`
    - `ic --emit-rgba 640x480 photo.jpg` prints the decoded pixels as JSON for a program that draws the picture itself.
      The [`ic-inline`](plugins/ic-inline/README.md) Claude Code plugin uses it to show pictures inline in the transcript:
      `/plugin install ic-inline --marketplace timmattison/tools`
    - `ic --diff before.png after.png` compares two images pixel by pixel and shows one picture of the differences.
      `--diff-mode` selects red boxes around each region, a red highlight on the first image (the default), or a mask.
      The `ic-inline` plugin shows the same picture in the transcript: `/ic diff before.png after.png` for you,
      and the tool `show_diff` for Claude.
- inscribe
    - Automatically generates clear and consistent git commit messages using Claude AI. Analyzes staged changes and creates
      conventional commit messages. Supports credential storage in system credential managers (Keychain on macOS, Credential
      Manager on Windows, Secret Service on Linux). **Note: Currently only tested on macOS.**
    - Usage: `inscribe` (requires staged changes), `inscribe -a` (stages all changes), `inscribe -d` (dry run),
      `inscribe --store-key` (save API key)
    - To install: `cargo install --git https://github.com/timmattison/tools inscribe`
- idear
    - IDEA Reaper. Cleans up orphaned .idea directories that remain when you delete a project directory before closing 
      JetBrains IDEs (IntelliJ IDEA, PyCharm, WebStorm, PhpStorm, RubyMine, CLion, DataGrip, GoLand, Rider, Android Studio). 
      These IDEs create .idea directories to store project metadata, but they can become orphaned and waste disk space if 
      you remove the project folder while the IDE is still open. This tool finds directories containing only a .idea 
      subdirectory and can safely remove them.
    - Usage examples:
      - `idear` - List directories containing only .idea
      - `idear --delete --dry-run` - Show what would be deleted
      - `idear --delete` - Delete directories after confirmation
      - `idear --delete --force` - Delete without confirmation
    - To install: `cargo install --git https://github.com/timmattison/tools idear`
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
- nodenuke
    - Removes node_modules directories and lock files (pnpm-lock.yaml, package-lock.json) throughout a
      repository. Supports `--no-root` flag to start from current directory instead of git root,
      `--hidden` flag to include hidden directories in the search, and `--worktrees` flag to include
      git worktrees in the search.
    - To install: `cargo install --git https://github.com/timmattison/tools nodenuke`
- nodeup
    - Updates npm/pnpm/yarn packages in all directories with package.json. Intelligently detects which
      package manager to use based on lock files. Supports `--latest` flag for major version updates,
      `--npm`/`--pnpm` to force a specific package manager, and `--no-root` to start from current directory.
    - To install: `cargo install --git https://github.com/timmattison/tools nodeup`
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
- nwt
  - New Worktree - Creates a new git worktree with a randomly generated Docker-style name
    (e.g., "absurd-rock", "zesty-penguin"). Supports config files (~/.nwt.toml), custom branch
    names, checking out existing refs, running commands after creation, and sparse worktrees
    without a heavy tracked directory (`--sparse-exclude`). Worktrees are created in a
    `{repo-name}-worktrees` directory alongside the repository. In a container repository,
    nwt links each child repository of the main worktree into the new worktree.
  - To install: `cargo install --git https://github.com/timmattison/tools nwt`
- ng (navel-gaze)
  - Watches JS/TS source files in the current directory and re-runs `pnpm lint` on change. Pass
    `-t` / `--typecheck` to run `pnpm typecheck` instead. Events are debounced (300ms), and common
    build/dependency directories (`node_modules`, `dist`, `.output`, `.git`, `.next`, `target`,
    `build`, `.turbo`, `.cache`) and `*.test.ts(x)` files are ignored. The screen is cleared and
    pass/fail status is printed in color before each run.
  - To install: `cargo install --git https://github.com/timmattison/tools ng`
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
- op-cache
  - 1Password credential cache with retry logic, atomic writes, and worktree support. Wraps `op read`
    so repeated calls don't re-hit 1Password (or trigger Touch ID) for every secret. Supports text and
    binary secrets, env-var overrides, cache invalidation, and includes worktree hooks for automatic
    setup. Its `list-fields` subcommand lists the fields of a 1Password item whose label matches a
    prefix, which is how `vpn-tunnel` finds the several WireGuard credentials that live on one item.
    Required by other tools in this repo (e.g. `vpn-tunnel`).
  - The 1Password prompt names only the application above the caller. In a zellij pane, it names
    "zellij", whichever of the sessions asked. Thus, before each run of `op`, op-cache names the
    caller itself. A cache hit and an `--env-var` override run no `op`, thus they do neither step.
    A failure of either step prints one warning on stderr and never stops the read. The stdout of
    op-cache does not change.
  - On macOS, op-cache shows a notification at the same time as the 1Password prompt:

    ```text
    op-cache → 1Password
    earth-science-d4 · earth-science
    op://Private/cloudflare-fastip-deploy/credential
    ```

    The subtitle is the Claude Code session and the zellij session. When both are absent, it is the
    name of the repo directory. A retry adds `(attempt 2 of 3)` to the title. Set
    `OP_CACHE_NOTIFY=0` to turn the notification off. macOS shows the notification under Script
    Editor, because `osascript` posts it as `com.apple.ScriptEditor2`. If no notification appears,
    allow notifications for Script Editor in System Settings → Notifications.
  - op-cache writes an audit trail to `$XDG_STATE_HOME/op-cache/audit.jsonl`. When
    `XDG_STATE_HOME` is unset, empty, or relative, the file is `~/.local/state/op-cache/audit.jsonl`.
    The audit trail has no switch. Each line is one JSON record, of one of two kinds:
    - `op_start`, before `op` runs: the time, the `request_id`, the attempt, the operation (`read`,
      `read-binary`, or `item-get` for `list-fields` and for the library function `field_labels`),
      the reference (`op://<vault>/<item>` for `field_labels`), the working directory, the cache
      file (empty for `field_labels`, which reads no cache), the zellij session and pane,
      `TERM_PROGRAM`, the Claude Code session, and the chain of ancestor processes (at most 32, each
      command line cut to 1024 bytes). The Claude Code
      session is the nearest ancestor that has a file `sessions/<pid>.json` in `$CLAUDE_CONFIG_DIR`,
      else in `~/.claude`. A file whose `startedAt` is earlier than the start of that ancestor is
      skipped, because that PID now belongs to a different process. The lookup then continues to the
      next ancestor.
    - `op_end`, after `op` returns, with the same `request_id`: the `outcome` (`ok`, `empty`,
      `failed`, or `spawn_error`), the `exit_code`, and the `duration_ms`. An `empty` outcome means
      `op` exited 0 but gave no value, and op-cache tries again as after a failure. An `empty` or a
      `failed` record holds the first 512 bytes of the stderr of `op`, in `op_stderr`. That text
      shows if the person denied or dismissed the prompt. A `spawn_error` record holds the reason
      in `error`.
  - The audit trail never holds a secret or the stdout of `op`. But a command line of an ancestor can
    hold a secret of a different program, thus the directory has mode 0700 and the file mode 0600.
    To see who asked recently:

    ```sh
    jq -c 'select(.event=="op_start") | {time, reference, claude: .claude.name, zellij_session}' ~/.local/state/op-cache/audit.jsonl | tail
    ```

  - To install: `cargo install --git https://github.com/timmattison/tools op-cache`
- kitchen-sync
  - Installs every Rust binary from a git repository with a single command. Clones the repo, parses
    the workspace, finds every member that produces a binary, and runs `cargo install` for each.
    Useful for installing this entire toolbox at once.
  - To install: `cargo install --git https://github.com/timmattison/tools kitchen-sync`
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
- install-bin
  - Installs a locally built binary into `~/.local/bin` (or `--dest <dir>`) without tripping macOS's
    per-vnode code-signature cache: `cp` over an existing binary keeps the destination inode, so the
    kernel SIGKILLs every exec of the new bytes ("Killed", exit 137) even though `codesign -vv` passes.
    `install-bin` unlinks the destination first so the copy always lands on a fresh inode, then execs
    the installed binary once (`--verify-arg`, default `--version`) to prove the kernel accepts it,
    re-signing ad-hoc and retrying once on a SIGKILL. Usage: `install-bin target/release/mytool`.
  - To install: `cargo install --git https://github.com/timmattison/tools install-bin`. Because it's
    a single binary with no runtime dependency, it can also install itself:
    `cargo build --release -p install-bin && ./target/release/install-bin ./target/release/install-bin`.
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
- krt (Knights of the Round Trip)
  - Records the network path to a destination, hop by hop. `krt` accepts one destination and the
    flags of the probe. The flags set the round period, the range of the TTL, the protocol, the
    multipath mode, and the address family.
  - The `replay` command reads a file that an earlier run wrote, and it takes no destination and no
    flag of a probe. `--run` picks which run in that file to read, and the last run of the file is
    the default. A recorded file holds one JSON record on each line. A file that holds more than
    one run names the run of the table on standard error, so standard output stays the table alone.
  - The `hunt` command looks for the longest path it can find. It draws random addresses, traces
    a pool of them at once, scores each path, and draws another address each time one of them
    stops. **One round is one destination that answered.**
    A destination that answered nothing costs no round, so the hunt keeps drawing until it holds
    the paths that the user asked for. Most of the address space answers nothing, and a hunt that
    counted every draw spent itself on addresses that measured no path at all. The draw never runs
    out, so `--max-targets` is what stops a hunt that finds fewer answers than it wants: the hunt
    gives up after that many destinations, answered or not.
  - The pool is what makes a hunt fast. A destination that answers nothing costs the whole
    `--target-timeout`, and most of the address space answers nothing, so a hunt that waited out
    one such destination before it drew the next spent nearly all of its time on nothing at all.
    `--concurrency` names the size of the pool, and it holds 8 by default, which is the default
    `--rounds`: a plain `krt hunt` therefore starts every destination it needs at once. The pool
    stays full until the rounds the hunt wants answer, and it never shrinks to the rounds that are
    left, because the tail of such a hunt would run one destination at a time. The destinations
    that stood when the last round answered finish and count, so a hunt can hold a few more rounds
    than it asked for and the counts line can read `10/8 reached`. Each of those rounds is a
    measurement the hunt already paid for.
  - Every destination of the pool probes in a lane of its own. Two tracers of one lane carry one
    probe identifier and one source port, so each would read the answers of the other and a hop of
    one destination would land in the path of another. One process holds 32 lanes, which is the
    ceiling of `--concurrency`, and `krt` refuses a larger pool and names that ceiling. A pool of
    32 sends about a thousand probes in the period of one round, which is a load that a link
    feels, so raise the number against a link that can take it.
  - A pool costs the nearest hops some answers. Every destination of the pool probes the same
    first hop at the same moment, so a home gateway that rate-limits its ICMP replies answers a
    few of those probes and drops the rest. The row of that hop then shows loss, or shows `???`.
    The paths and the round-trip times of the far hops stand: a measured hunt of a pool of 8 found
    the same four destinations at the same path lengths as the same hunt of one destination at a
    time, in a sixth of the wall time. Lower `--concurrency` to measure the first hops of a path,
    and raise it to find paths sooner.
  - The hunt then prints one table of four rows: the shortest path, the longest path, the fastest
    path, and the slowest path. One destination can hold more than one row. Each row carries the
    address with its name, the length of the path, whether the destination answered, the mean
    round-trip time and the loss of the last hop that answered, the number of TTLs inside the path
    that answered nothing, and the run that recorded the trace, so `krt replay <FILE> --run <ID>`
    prints the whole path. The table gains a `Mine` column when a row of it carries a mine, and
    that column holds the address of the first hit that started the mine which drew the row. A
    row of an independent draw holds `-` there, and a table of no mined row draws no such column.
    Under the table stand the rounds against the rounds the hunt wanted, the destinations it
    started against the ones it could start, the number of partial paths, and the wall time, as in
    `8/8 reached   17/128 targets   9 partial   192s`. The two ratios tell a hunt that held every
    round it wanted from one that gave up on its targets, and the targets
    count is the one that the last line of the indicator held. `Ctrl-C` stops the hunt and still
    prints the summary of the rounds that finished. A fault that stops the hunt — a write that the
    file refuses, a tracer that does not start, a tracer that dies — prints that same summary, and
    it then names the reason on standard error. A destination that the fault cut short takes no row
    of that table and no round, as a destination that `Ctrl-C` cut short takes none, and both still
    count against the targets, because the hunt started both. The three counts of such a hunt
    therefore do not add up: `5/8 reached   13/128 targets   0 partial` is a hunt that held 8
    destinations when `Ctrl-C` stopped it, and none of those 8 took a score. The counts line of a
    hunt that mined gains three fields, between the partial count and the wall time: the mines the
    hunt started, the addresses those mines probed, and the hops they added, as in
    `2/8 reached   14/128 targets   1 partial   3 mines   11 mined   +2 hops   192s`. The hops
    added is the longest mined path over the longest independent one, of the paths that the table
    ranks. A mined path that the table drops adds no hop, so the length that the number names
    stands in a row that the reader can find. The number is a difference, so it needs both of its
    terms: a table that ranks no independent path adds no hop, and neither does one that ranks no
    mined path. The reached count and the partial count each read the independent destinations
    alone. The counts of a hunt that no `Ctrl-C` and no fault cut short therefore add up: the
    reached, the partial, and the mined together are the destinations the hunt started.
  - A hunt shows what it is doing while it runs. A hunt whose standard output is a terminal draws
    one status line, which redraws in place: a spinner that turns on every sweep of the pool, a
    bar of the hunt, the rounds it holds of the rounds it wants, the address it started last with
    the number of the destinations that stand beside it, the destinations it started of the ones it
    may start, and the time the hunt took. `203.0.113.7 +7` is a hunt that holds eight
    destinations. The bar reads whichever of the two bounds the hunt stands closer to, because the
    hunt stops on the first one it meets. The stop of the hunt takes the line back, so the summary
    prints on a clean line. A terminal too narrow for every field drops the targets first, then the
    time, then the address, and it never cuts a field in the middle. A hunt whose standard output
    is a pipe or a file writes one whole line for each destination it finished, with no control
    text, because a file keeps every byte it takes. The line of a mined destination carries
    `mine <address>` between the answer and the wall time, so a reader who counts the answers of
    the lines sees why the count runs past the ratio beside them.
  - The draw of a hunt is of ip version 4 alone, because the space of ip version 6 is far too
    sparse for a random address to reach a host. It rejects every address that no packet routes
    to — the private blocks, the loopback block, the documentation blocks, the multicast block,
    and the rest of the special-purpose registry — and it rejects every address it already
    visited.
  - A destination that answered gives a **reached** path, whose length is the TTL that the
    destination answered at. A destination that answered nothing gives a **partial** path, whose
    length is the highest TTL that any hop answered at. The table ranks the reached paths, and it
    counts the partial ones under the table. `--include-partial` lets a partial path compete for
    every row of the table, and the row of such a path says `partial`. It changes what the table
    ranks and never what a round costs: a round is a destination that answered, under that flag as
    under every other one.
  - `--mine` mines the address space near the longest path the hunt measured. After the hunt
    measures a path that is the longest one it measured so far, it probes a few addresses near
    that destination, to find whether a neighbor gives a longer path. The first result of a hunt
    is the longest path it measured, so it starts a mine too. A result that ties the record starts
    none, and a new record replaces the mine that stands, so one mine runs at a time. Without the
    flag a hunt draws independent addresses alone.
  - The mode is block mining and not hill climbing. BGP carries prefixes and not addresses, so
    every address inside one announced /24 takes the same path to the border of that network. The
    landscape is a plateau with cliffs and not a hill, so a walk toward a longer neighbor finds
    the same number again and again, and it then falls off an edge into an unrelated network. The
    near space gives two other things. A partial path becomes a reached path, because a neighbor
    of an address that answered answers far more often. Different hosts of one network also sit at
    different depths behind the same border router. Count on 0 to 2 hops inside one /24, and 0 to
    4 across one /16, against a global spread of roughly 8 to 30 hops. A mine that added no hop is
    the expected result.
  - A mine draws at /24 granularity, and it never walks address by address. It probes up to
    `--mine-per-prefix` addresses of the /24 that holds the first hit. It then draws a sibling /24
    at random inside the block that `--mine-prefix` names, and it probes that one the same way.
    Inside a /24 it avoids `.0`, `.255`, and `.1`, because a gateway at `.1` stands at the border
    of the network, which is the shallowest point of it. It rejects every address the hunt already
    visited, and every address that no packet routes to, as the draw of the hunt does. The
    addresses of a mine count against `--mine-depth` and not against `--rounds`: a hunt of
    `--rounds 64 --mine-depth 8` traces 64 independent destinations, and at most 8 more for each
    mine it starts. Mined addresses do count against `--max-targets`. The defaults are small on
    purpose, because probes that concentrate on one network read as a horizontal scan, which trips
    an intrusion detection system and earns an abuse complaint to the ISP of the user. `krt`
    refuses any of the four bound flags without `--mine`, because such a line names a number that
    no mine reads. The resolved configuration prints a `mine` row that reads `on` or `off`, and a
    hunt that mines prints a `mine depth` row, a `mine prefix` row (as a block length, `/16`), a
    `mine per prefix` row, and a `mine delay` row under it.
  - Each destination of a hunt writes one run into one file, with the records that a normal run
    writes. Every destination writes one, the mined ones as well as the independent ones, so the
    file holds every path the hunt measured and not the four that the table ranks. The `run`
    record of each destination carries the identifier of the hunt, so a reader groups the runs of
    one hunt, and `replay` folds any one of them with no change. The `run` record of a mined
    destination also carries a `mine` field, which holds the address of the first hit whose mine
    drew it. A run of an independent draw carries no such field, and neither does a run that no
    hunt made. A reader thus tells the two apart, finds the path that each mine measured, and
    counts the hops that the mines added, long after the hunt printed its summary. The hunt holds
    many destinations at once, so the records of two of them stand between each other in the file.
    The records of one destination stay in order, which is what `replay` folds. A fault that stops
    the hunt closes every destination that stood at that moment: each of those runs takes an `end`
    record whose reason is an error. Every run of the file therefore holds the record that closes
    it, and a reader tells a hunt that a fault stopped from a file that stops in the middle. A
    write that the file refuses fails those records too, because a file that takes no record takes
    none of theirs either.
  - `krt hunt` takes these flags, and the seven flags of a trace that still apply: `--output`,
    `--interval`, `--first-ttl`, `--max-ttl`, `--protocol`, `--no-dns`, and `--source`. Every flag
    stands behind the command, because a flag in front of it reads `hunt` as the destination.
    | Flag | Default | Meaning |
    | ---- | ------- | ------- |
    | `--rounds <N>` | `8` | Stop after this many destinations answer. A destination that answers nothing costs no round. |
    | `--max-targets <N>` | `128` | Give up after tracing this many destinations, answered or not. The draw of a hunt never runs out, so this is what stops a hunt that finds fewer answers than it wants. `krt` refuses a cap below the `--rounds` of the same line, because such a hunt gives up before it can hold the rounds it wants. |
    | `--concurrency <N>` | `8` | Trace this many destinations at one moment. A larger pool finds the paths sooner and sends more probes at once. One process holds 32 lanes, so `krt` refuses a larger number and names that ceiling. |
    | `--probes-per-round <N>` | `3` | The number of probe rounds that each destination takes. One probe round is one sweep of the TTLs. |
    | `--target-timeout <DUR>` | `10s` | The longest that one destination takes, whether it answers or not. `krt` refuses a hunt whose probe rounds run past this time, because such a hunt cuts every destination short of its last round. The last round lands past the time of the rounds, so this time must hold one probe round more than `--probes-per-round` asks for: 3 rounds at an interval of `1s` need more than `4s`. |
    | `--seed <N>` | the clock | The seed of the draw. A hunt of one seed visits the same addresses in the same order, for one build of `krt`. The resolved configuration prints the seed of every hunt. |
    | `--include-partial` | off | Let a partial path compete for a row of the table. |
    | `--mine` | off | Mine the address space near the longest path found so far. |
    | `--mine-depth <N>` | `8` | The number of addresses that one mine probes. |
    | `--mine-prefix <BITS>` | `16` | The length of the block that one mine stays inside. `krt` refuses a value outside 8 through 24: a shorter block is most of the address space, and a longer one holds no whole /24. |
    | `--mine-per-prefix <N>` | `2` | The number of addresses that one mine probes of any one /24. |
    | `--mine-delay <DUR>` | `2s` | The wait between two addresses of one mine. |
  - Every flag of a trace takes a default. `krt replay <FILE>` takes `--run <ID>` alone, which
    picks the run of the file to fold, and the last run of the file is the default there. The
    flags of a trace are:
    | Flag | Default | Meaning |
    | ---- | ------- | ------- |
    | `-o`, `--output <FILE>` | derived | The path of the recorded file. It overrides the derived name. |
    | `-i`, `--interval <DUR>` | `1s` | The round period. It takes `500ms`, `1s`, or `2m`. |
    | `--first-ttl <N>` | `1` | The first TTL that a round probes. |
    | `--max-ttl <N>` | `30` | The last TTL that a round probes. |
    | `--protocol <P>` | `icmp` | `icmp`, `udp`, or `tcp`. |
    | `--multipath <M>` | `classic` | `classic`, `paris`, or `dublin`. UDP only. |
    | `-4`, `-6` | the resolver decides | Force the address family. |
    | `--no-dns` | off | Skip every reverse lookup, and show the addresses alone. |
    | `--source <IP>` | discovered | Name the source of the derived filename, and skip the lookup of the public address. |
    | `--headless` | off | Draw no table and take no key. Print one status line each minute. |
    | `--graphics` | off | Draw the `Recent` column of the live table as an image of the whole history. It needs a terminal that names itself and draws images. |
    | `--duration <DUR>` | none | Stop the run after this much time. |
    | `--rounds <N>` | none | Stop the run after this many rounds. One round is one sweep of the TTLs. |
    | `-V`, `--version` | | Print the version, the git hash, and whether the build was clean. |
    | `-h`, `--help` | | Print the usage. |
  - The interval sets what a run costs on disk. A round writes one record for each hop. The
    round period and the length of the path together set the growth of the file. The default is
    `1s`, which is the default of `mtr` too. A run that must last for days takes a longer
    interval, because a loss rate and a standard deviation each need samples. `krt` rotates no
    file and compresses none, so a long run at `1s` needs the disk that this table names:
    | `--interval` | Samples per hop per minute | File growth, 20-hop path |
    | ------------ | -------------------------- | ------------------------ |
    | `1s` | 60 | ~85 MB per day |
    | `5s` | 12 | ~17 MB per day |
    | `30s` | 2 | ~3 MB per day |
  - A run probes every hop once per round and appends one record for each round to the file. The
    file opens in append mode, so one source and one destination keep one file across many runs,
    and the `run` field separates the runs inside it. The run flushes after every record, so a
    `kill -9` loses at most one round.
  - Two runs of one destination from one machine share one file, and one record is one append.
    Each run takes the exclusive lock of the file for the length of one record, at every size of
    a record and under every setting of a run, so no record of one run lands inside a record of
    the other. A run waits 5 seconds at the most for the lock. A run that waits past that bound
    stops and names the file, and no run writes a record without the lock. A write that fails part
    way, on a full disk or a device that goes away, gives its bytes back before it releases the
    lock, so the file holds every byte of a record or no byte of it. Such a fault costs the record
    that met it and no other record, and it leaves no half record for the other run to append onto.
  - The default name of the file is `SOURCE-DESTINATION.jsonl` in the working directory, and
    `--output` overrides it. `krt` finds SOURCE in three steps, and the first step that gives an
    address wins. `--source` names the address, and it asks nothing and opens nothing. A run that
    names no source asks a public address service once at startup, with a limit of 3 seconds on the
    request and 3 seconds on the answer, so the run waits 6 seconds at the most. The host follows
    the IP version of the trace: `https://api.ipify.org` for IP version 4 and
    `https://api6.ipify.org` for IP version 6, and an answer of the other family counts as no
    answer. A run that reads no address there takes the address of the local interface that reaches
    the destination, and it prints one warning line that says why. The last step opens a socket and
    sends no packet, so a captive network and an air-gapped network both still record.
  - The default name therefore carries the public address of the machine, and a file you share
    carries it too. `--source` avoids the lookup, and `--output` avoids the name.
  - `--rounds` stops the run after that many rounds, and `--duration` stops it after that much
    time. Each of the two writes the record that closes the run, whatever screen that run shows. On
    macOS and Linux, Ctrl-C also stops the run at once and writes that record. A run that draws the
    live table takes Ctrl-C as a key, and a run that draws no table takes it as a signal. On
    Windows, the live table is what reads that key, and a Windows run that draws no table stops at
    a limit of the command line alone.
  - A run resolves the name of each address it sees through the system resolver of the platform.
    The file takes one `name` record for each name, and one record for each address at most,
    however many rounds that address answers in. An address that resolves to no name keeps its raw
    address, and the file holds no record for it. A lookup holds up no round, and a run waits after
    its last round for the names that its lookups have not given yet. That wait ends the moment
    that every lookup settles, and its ceiling is the timeout of the system resolver, which is 5
    seconds. A destination of a `krt hunt` waits the same way. That wait holds up no other
    destination of the pool, and each of them records its rounds while the wait stands. It does
    hold its own lane, so the hunt starts the destination that follows it one wait later.
    `--no-dns` skips every lookup, so the file then holds no `name` record and the `run`
    record says `"dns":false`.
  - A run draws the live table of the path when standard output is a terminal and `--headless` is
    off. Every other run prints one status line at its first round, and one more each minute: a run
    of `--headless`, a run whose output goes to a pipe or to a file, and a run under a `nohup`, a
    `launchd` job, or a `systemd` unit. Such a run holds no terminal, and no key of it reaches
    `krt`. A table there writes one whole frame into that pipe or that file for each round, and one
    line each minute says what the run is doing and leaves that file readable.
  - The live table is the table of `krt replay` below. It holds the same head, the same columns,
    the same marks, and the same rule for a terminal too narrow for every column. It takes the width
    and the height of the terminal at the start of the run, and a window that changes size while the
    run stands leaves the frame at the size it started with. A frame taller than that window keeps
    its head, its column header, the mark of the pause, and the list of the keys. The rows of the
    path take the lines that those leave, first hop first, and one line under the last row of them
    counts the rows that went out of the frame, as in `+12 rows`. Page Down and Page Up scroll the
    rows of the path by one page, and the head and the footer stay where they stand. While rows are
    above the window, one line above the first row counts them in the same form, so the TTL of each
    row tells which side each count is on. One page is the rows that the frame shows, less one, so
    one row stays on the screen across each move, and Page Up goes back to the page that Page Down
    left. The scroll stops at the first hop and at the last full window. A run that measures no
    terminal draws every line of the frame, and a frame that fits its window does not scroll. The
    scroll also needs three lines that the head, the column header, the mark of the pause, and the
    list of the keys leave free. Thus a short window can scroll while `?` hides the list, and not
    while `?` shows it. The table folds every round that arrives and draws the frame of that fold,
    so the count of the rounds in its head is the count that the table folded, and the size in that
    same head is the size the recorded file holds at that draw. The first frame draws at the moment
    the run takes the terminal, in front of the first round. It counts no round, and its head
    already names the destination, the address, the source, the period, and the recorded file, so a
    run of `--interval 2m` says that it started and holds no empty screen for those two minutes.
  - These keys drive the live table. `q` and Ctrl-C stop the run, write the record that closes it,
    give the terminal back, and exit with success. `p` holds the table where it stands, and a
    second press lets it move again. A held table holds the display alone: the file still takes
    every round, and the table still folds every round into its numbers, so the frame that follows
    the pause holds every round of that pause. `n` shows the names of the hosts, and a second press
    shows the raw addresses. `r` empties the table and counts its rounds from zero, and it touches
    neither the recorded file nor the count of the rounds that the closing record carries. After
    `r`, the frame shows the first hop again. Page Up and Page Down scroll the rows of the path one
    page, and they also act while `p` holds the table. `n` and `?` keep the scroll. `?` shows the list of
    the keys under the table, and a second press hides it.
  - Ctrl-C reaches the live table as a key and not as a signal. The table holds the terminal in raw
    mode, which clears `ISIG`, so the terminal sends the byte to `krt` and the process takes no
    `SIGINT`. A run that draws no table keeps the signal handler of the platform.
  - The terminal always comes back. The live table draws on the alternate screen, and a guard gives
    the terminal back on every way out of the run: the key that stopped it, a write that failed
    (exit code 3), a tracer that died (exit code 4), and a panic that nobody asked for. A panic
    hook gives the terminal back ahead of the message of the panic, so that message lands on the
    screen the reader keeps. The line that closes the run prints there too, under the lines that
    stood in the terminal before the run. A destination that resolves to no address (exit code 1)
    and a platform that withholds the privilege of a raw socket (exit code 2) both print before the
    run takes the terminal at all.
  - `krt replay` prints one table of the path. The head names the destination, the address it
    resolved to, the source, the count of the rounds, the period of one round, and the recorded
    file with its size. Under it stands one row for each TTL, with the columns `TTL`, `Host`,
    `Loss%`, `Sent`, `Last`, `Min`, `Avg`, `Max`, `StDev`, and `Recent`. The `Recent` column draws
    the last probes of the TTL, one mark for each of them: a bar (`▁▂▃▄▅▆▇`) for a round-trip time,
    at its place on the scale of the window, and a `╳` for a probe that no hop answered. The bars
    stop below the full block, so a gap stands between the graph of one row and the graph of the row
    above it. An address row draws the answers of its own router alone, because a probe reaches a
    TTL and not a router.
  - `--graphics` draws the `Recent` column of a live run as an image. The column is nine terminal
    columns wide, so the block elements show nine of the sixty samples that the fold of a hop keeps.
    One character cell holds ten pixels or more across, and an image of the same nine columns
    therefore draws every one of those sixty samples. The scale is the scale of the block elements,
    read over the whole history: the smallest sample stands at the floor of the cell and the largest
    fills it. A bar is teal, and it reads on a light terminal and on a dark one, because an image
    carries its own pixels and cannot take the foreground of the terminal the way a glyph does. A
    probe that no hop answered draws a dotted red column, and the dots are what tell a loss from a
    slow answer. The background is transparent, so the terminal shows through the cell.
  - The flag is off by default, and it draws an image only when the run holds a terminal, that
    terminal names itself as one that reads an inline-image protocol (Kitty, iTerm2, or Sixel), and
    that terminal reports a pixel size. The name is what the terminal has to give, and not the
    protocol alone: no terminal answers a question about the sequences it reads, so `krt` names the
    terminal from the environment variables that the terminal set. A terminal that set none of them
    carries no name, and the protocol such a terminal would get is a guess. xterm, GNOME Terminal
    and Konsole all arrive that way. A run that misses any one of the four draws the block elements,
    because two pictures of one hop is what the table must never show, an image at a guessed size
    stands over the wrong cells, and an image in a protocol that the terminal does not read stands
    on the screen as base64 text. A row that draws an image draws no block element, and the heading
    of the column stays. `krt replay`, a headless run, a pipe, and a file each draw the block
    elements, whatever the flag says.
  - The marks of the table each say one thing. A `★` behind a host marks the row that answered from
    the destination, and a run that never reached the destination holds no such row. A `(+N)` behind
    a host says that more than one router answered at that TTL. The host of the row names the first
    router, and one address row then stands under the row of the TTL for each router that the table
    tracks, the named one included. A TTL that answered from more routers than the table tracks adds
    one last address row, whose host is the word `others`, and that row holds the answers of every
    router behind the bound. N is the count of the address rows of the TTL, minus one, so a `(+1)`
    stands above two address rows. The first address row opens with a `├` and the last one closes
    with a `└`. An address row holds the share of the answers of its TTL that the row took, and a
    `▹` behind that percentage says that it is a share and not a loss. A `???` in the Host column is
    a TTL that never answered. A `╳` in the `Recent` column is a probe that no hop answered, and a
    live run under a terminal draws it red. `krt` honors `NO_COLOR`: a reader who sets that variable
    to any value gets the table with no color at all. A run that prints no color — a headless run, a
    pipe, a file, a run under `NO_COLOR`, and every replay — still shows the mark, because the mark
    is no bar of a time. The red is the one color the tool prints, so `krt` needs no flag of its own
    for it.
  - The table takes the width of the terminal, and the `Host` column absorbs the change. A terminal
    too narrow for every column drops columns, first dropped first: `Recent`, `StDev`, `Max`, `Min`,
    `Last`, `Sent`, `Loss%`. The `TTL`, the `Host`, and the `Avg` never drop. A replay whose output
    goes to a pipe or to a file prints the whole table, because such a run has no terminal to ask. A
    replay under a terminal that carries no window prints the whole table too, because such a
    terminal reports a width of zero, and zero columns measure no window.
  - The head of the frame runs past no window. A window that holds no whole head takes the fields
    that are left onto the lines under it, one whole field at a time, and every line after the first
    one starts under the first field. The break falls between two fields and never inside one,
    because a field names itself and half a field names nothing. One field alone can still be wider
    than the window — you name the recorded file, and a name of any length is a name — and such a
    field loses its tail.
  - A host too wide for the `Host` column loses the tail of its name, and it keeps its `★` and its
    `(+N)`. A name with its address fills that column of a run that resolves names, and the two
    marks say what no other column of the row says.
  - macOS sends the probes without privileges. Linux needs `CAP_NET_RAW`, and Windows needs an
    elevated prompt. A platform that needs privileges and does not hold them prints the remedy and
    stops, and `krt` never falls back to a degraded trace without saying so.
  - Two runs of one machine each record the path that it probed. macOS hands the ICMP answers of
    one process to the socket of every other process that reads that protocol, so each run there
    reads every answer the machine took. Each run therefore marks its own probes and drops every
    answer that carries another mark. An ICMP probe carries the identifier of the process that sent
    it. A UDP probe leaves from a source port of that process, of the range 33535 through 49151,
    which stands above the destination ports a traceroute probes and under the ports that the
    machine hands out on its own. A TCP probe varies its source port already. So a second `krt` in
    a second window costs the first one nothing, and neither of the two records a hop of the other.
  - `krt` takes its tracer from [`trippy-core`](https://trippy.rs) and its resolver from
    [`trippy-dns`](https://trippy.rs), and both of them are Apache-2.0. This repository is MIT.
    Apache-2.0 is permissive, and it imposes no copyleft on a binary that links it, so the two
    licenses stand together in one binary. `krt` writes no ICMP plumbing of its own: the
    tracer sends the probes, and `krt` owns the schema, the filename, the fold, and the table.
  - Usage: `krt example.com`, `krt example.com --rounds 3`, `krt example.com --duration 1h`,
    `krt example.com --interval 500ms --protocol udp --multipath paris`,
    `krt replay trace.jsonl`, `krt replay trace.jsonl --run 2026-08-19T12:00:00.000Z`,
    `krt hunt`, `krt hunt --rounds 16 --max-targets 256 --concurrency 16`
  - To install: `cargo install --git https://github.com/timmattison/tools krt`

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

## nwt (new worktree)

Creates a new git worktree with a randomly generated Docker-style name (e.g., "absurd-rock", "zesty-penguin").

### Basic Usage

```bash
nwt                           # Create worktree with random name
nwt -b feature-branch         # Create with specific branch name
nwt -c main                   # Check out existing ref
nwt --run "pnpm install"      # Run command after creation
nwt --sparse-exclude assets   # Leave the tracked directory assets/ out
```

### Options

- `-b, --branch <NAME>`: Create worktree with specific branch name instead of random name. When no local branch of that name exists and the clone has a remote branch of that name, the new branch starts at the remote branch and tracks it. Run `git fetch` first (see Remote branches below)
- `--random-directory`: Use a random directory name even when `--branch` is given (by default the branch name doubles as the directory name)
- `-c, --checkout <REF>`: Check out an existing branch/tag/commit instead of creating a new branch
- `--run <COMMAND>`: Run a command in the new worktree after creation
- `--no-copy-env`: Skip copying untracked `.env` files from the main worktree into the new one
- `--no-link-children`: Do not link the child repositories of the main worktree into the new worktree. By default, nwt links each child that git ignores in the new worktree, as a symlink to the child in the main worktree. `link_children = false` in `~/.nwt.toml` turns the links off by default (see Child Repository Links below)
- `--no-bootstrap-hooks`: Skip the package-manager install that regenerates git hooks (see Hook Bootstrap below)
- `--sparse-exclude <DIR>`: Make the new worktree a sparse checkout without the tracked directory `<DIR>`, a path relative to the root of the repository. Use the flag one time for each directory. Only the new worktree is sparse, and `git sparse-checkout disable` in it writes the directories back. nwt refuses a `<DIR>` that git does not track as a directory at the ref, with exit code 15, before it makes anything (see Sparse worktrees below)
- `--shell-setup`: Install shell integration for auto-cd into new worktrees (conflicts with all other flags)
- `-q, --quiet`: Suppress non-error messages

### Config File

Create `~/.nwt.toml` to set defaults:

```toml
# Default branch name (optional)
branch = "feature"

# Or default ref to checkout (optional, conflicts with branch)
checkout = "main"

# Default command to run after creation
run = "pnpm install"

# Suppress output by default
quiet = false

# Copy untracked .env files into new worktrees (default true)
copy_env = true

# Link each child repository of the main worktree into new worktrees (default true)
link_children = true

# Run the package manager's install to regenerate git hooks (default true)
bootstrap_hooks = true
```

### Where worktrees go

By default, a new worktree lands in `{repo-name}-worktrees`, beside the main worktree of the repository. A repository at `~/code/tools` therefore gets `~/code/tools-worktrees`.

Some repositories keep the git directory apart from the work tree, which is what `yadm` does with a directory of dotfiles: the git directory is `~/.local/share/yadm/repo.git` and the work tree is `$HOME`. Git names the git directory itself as the main worktree of such a repository, so the default becomes `~/.local/share/yadm/repo.git-worktrees`, beside the git directory.

A repository states a different answer with the `nwt.worktreesDir` git configuration key:

```bash
git config nwt.worktreesDir '/data/worktrees'   # an absolute path
git config nwt.worktreesDir '~/worktrees'       # git expands the tilde
git config nwt.worktreesDir 'worktrees'         # relative to the main worktree
```

Three rules govern the value:

- Git expands a leading `~` or `~user` into a home directory, because nwt reads the key with `--type=path`. The quotation marks above keep the tilde for git, since a shell expands one that it sees. A git configuration value gets no shell expansion of its own.
- A **relative** value is relative to the **main worktree** of the repository, never to the directory you run `nwt` in. A repository therefore keeps its worktrees in one place, whichever of its worktrees you start from.
- An **empty** value names no directory, and git refuses a value it cannot read, such as the home directory of a user who does not exist. nwt prints an error naming the key, stops with exit code 12, and creates nothing. It never falls back to the default, because a silent fall back hides the mistake and puts the worktree somewhere you did not name.

nwt reads the key with `git config --get`, which reads every scope. The answer can therefore come from the repository's own configuration, from `~/.gitconfig`, or from the system configuration. The repository's own configuration is the place for it: it travels with the repository, and `yadm` already tracks that file.

### Remote branches

A run that makes a new branch first looks for a remote branch of that name. The name comes from `-b <name>`, from the shorthand `-b 33` (branch `issue-33`), or from `branch` in `~/.nwt.toml`. nwt finds it with the rules of `git checkout`. A remote holds the branch when a fetch refspec of that remote maps `refs/heads/<name>` to a ref that the clone holds. With the default refspec, that ref is `refs/remotes/<remote>/<name>`.

| Remotes that hold the branch | What nwt does |
|---|---|
| One | The new branch starts at that remote branch, and it tracks it |
| More than one, and `checkout.defaultRemote` names the remote of one of them | The new branch starts at the branch of that remote, and it tracks it |
| More than one, and `checkout.defaultRemote` picks none of them | nwt refuses with exit code 16, and it makes nothing |
| None | The new branch starts at `HEAD`, as before |

Thus after a fetch, `nwt -b 33` makes the worktree `issue-33` with the work of `origin/issue-33` in it. The branch has `origin/issue-33` as its upstream, so `git pull` and `git status` in the worktree use it with no more setup.

**The refusal.** When more than one remote holds the branch, nwt cannot know which one to track. It does not start at `HEAD` in silence, because a silent fall back hides the mistake. It names each candidate and the command that sets the key:

```text
Error: more than one remote holds the branch 'issue-33', and checkout.defaultRemote picks none of them:
  origin/issue-33
  upstream/issue-33
Name the remote to track, and run nwt again:
  git config checkout.defaultRemote <remote>
```

**Output.** Stdout holds only the path of the worktree. After a run that tracks a remote branch, nwt prints this line to stderr:

```text
Tracking origin/issue-33
```

Git writes its own report (`branch 'issue-33' set up to track 'origin/issue-33'.`) to stdout, and nwt keeps stdout for the path. So this line is the only report of the start point. `-q`/`--quiet` hides it.

**Fetch first.** nwt does not fetch. It reads only the remote branches that the clone already holds. Run `git fetch` first:

```bash
git fetch
nwt -b 33
```

A fetch needs the network, and it can stop to ask for credentials, so nwt leaves the fetch to you. A branch that the remote got after your last fetch is not in the clone, and the new branch then starts at `HEAD`.

**Sparse worktrees.** With `--sparse-exclude`, nwt checks each directory at the remote branch, because the files of the new worktree come from it (see Sparse worktrees below). A refusal names the remote branch, for example `origin/issue-33`.

**What stays the same.**

- When a local branch of that name exists, nwt does not look. It refuses with the error that it gave before, that the branch already exists, and it exits 7.
- The directory name does not change. `nwt -b issue-33` makes the directory `issue-33`.
- A run with a random name does no lookup, and `-c <ref>` does not change.

**Fetch refspec.** nwt reads the fetch refspecs of each remote from the git configuration, as `git checkout` does. With `+refs/heads/*:refs/remotes/mirror/heads/*`, nwt finds the branch at `refs/remotes/mirror/heads/issue-33`, and the `Tracking` line names it `mirror/heads/issue-33`. nwt names a ref outside `refs/remotes/` in full. When the name of a candidate in the refusal does not start with the name of its remote, the refusal adds the remote, so that you know what to give `checkout.defaultRemote`:

```text
  mirror/heads/issue-33 (remote origin)
```

A remote branch that no fetch refspec maps is stale, for example after `git remote set-branches`. nwt ignores it, as git does, and a remote without a fetch refspec gives no branch.

**Negative refspecs.** A negative refspec such as `^refs/heads/issue-33` keeps its remote from giving the branch, and the new branch then starts at `HEAD`. `git checkout` differs here: after a pattern refspec, it takes the stale `origin/issue-33` and sets no upstream. `git worktree add --track`, which nwt runs, refuses that ref, so nwt honors the negative refspec. For `-c <name>` with `--sparse-exclude`, nwt then finds no remote branch, and the run exits 7, where `-c <name>` without the flag takes the stale ref.

### Child Repository Links

Some repositories are containers. A container tracks the map of a workspace. Each real repository sits one level below it, and `.gitignore` keeps that repository out of the history of the container. Such a repository is a child repository, or a child. `cwt` calls a container and its children a [family](src/cwt/README.md#families-of-repositories), with `keyboards/` as the example.

`git worktree add` writes only tracked files, so a new worktree of a container holds no child. Relative paths in the README of the container then point at nothing, and a script or an agent that reads a child finds nothing.

Thus after `git worktree add`, and before the `.env` copy, nwt links each child of the main worktree into the new worktree. Each link is a symbolic link:

```text
<new worktree>/<name> -> <main worktree>/<name>
```

The link gives the new worktree the one real checkout of each child. nwt makes no clone, no branch, and no remote. A branch then exists only in a repository that the work changes.

**Which entries are children.** A child is a directory one level below the main worktree that holds a `.git` entry. The entry is a `.git` directory, or the `.git` file of a linked worktree of another repository. `cwt` finds its candidates with the same rule. nwt then skips each worktree of this repository and each submodule, because neither is a child. `git worktree list` names those worktrees, and `git ls-files` names those submodules. These entries get no link and no line:

- A directory without a `.git` entry
- A file
- A child of a child
- A worktree of this repository. `nwt.worktreesDir` set to `.` (see [Where worktrees go](#where-worktrees-go)) puts each worktree one level below the main worktree, the new worktree too. Without this rule, the new worktree gets a link to itself, and a tool that follows links reads that loop without end.
- A submodule. It holds a `.git` file, but this repository tracks it, so this repository is not a container of it. `git worktree add` makes an empty directory for each submodule. Without this rule, each run in such a repository prints a line about a link that nwt never makes. The index of the main worktree holds each submodule as a gitlink (mode `160000`). A child that git ignores is not in the index, so it stays a child.

**When a child gets a link.** A link that git does not ignore shows as untracked in `git status`, and `git add -A` commits it into the container. So nwt asks git in the new worktree if git ignores `<name>`. The new worktree can hold a `.gitignore` that is different from the one in the main worktree, so nwt asks there. Git gives the same answer before the link exists. Thus nwt asks first, and it never makes a link that git does not ignore.

**The trailing slash.** A pattern with a trailing slash matches only a directory. Git sees a link as a file, also when the link points at a directory. Thus `vial/` ignores the child in the main worktree, but it does not ignore the link in the new worktree:

| Pattern in `.gitignore` | Ignores the child `vial` | Ignores the link `vial` |
|---|---|---|
| `vial/` | Yes | No |
| `/vial` | Yes | Yes |
| `vial` | Yes | Yes |

To link a child, write the pattern as `/<name>`. The warning below gives this fix.

**A path that is already there.** When the new worktree already holds something at `<name>`, nwt does not change it, and it asks git nothing. The new branch can track that path, or a `post-checkout` hook can make it. A broken link also counts. nwt prints one line. The line is not a warning, because nothing is wrong:

```text
Not linked: vial (the new worktree already holds this path)
```

**The target.** The target of each link is absolute. It is the main worktree that git names, joined with the name of the child. Thus nwt in a linked worktree links the children of the main worktree, and each link stays correct when that linked worktree goes away. Git keeps worktree paths absolute too, so a relative link gives no more safety.

A repository that keeps its git directory apart from the work tree (see [Where worktrees go](#where-worktrees-go)) gets no link. A bare repository gets no link either. Git names the git directory as the main worktree of each, and a git directory holds no child. nwt then links nothing and prints nothing.

**Output.** Stdout holds only the path of the worktree. nwt prints one line to stderr for each link, and a summary when it makes at least one link:

```text
Linked vial-qmk -> /Users/me/code/keyboards/vial-qmk
Linked zmk-config-corne -> /Users/me/code/keyboards/zmk-config-corne
Linked 2 child repositories from the main worktree
```

A repository without children gets no link and no line.

A child that gets no link gets a warning, and the other children still get their links. When the pattern for the child matches only a directory, the warning names that pattern, its file, and its line. When no pattern matches, the warning says so. Both warnings give the fix:

```text
Warning: not linked: vial (.gitignore:1 has 'vial/', which matches only a directory, and git sees a symlink as a file. Write '/vial' to link it)
Warning: not linked: vial (git does not ignore this path. Add '/vial' to .gitignore to link it)
```

When git gives no answer, the warning repeats the first line of the error of git, after `git check-ignore failed:`. When nwt cannot make the link, the warning gives the error of the operating system.

When git gives no list of the worktrees or of the submodules, nwt cannot tell a child from an entry that is not a child. nwt then makes no link, and it prints one warning that repeats the first line of the error of git, after `git worktree list failed:` or `git ls-files failed:`:

```text
Warning: no child linked, because nwt cannot tell which directories are children (git worktree list failed: fatal: not a git repository)
```

`-q`/`--quiet` removes the `Linked` lines, the summary, and the `Not linked:` lines. It does not remove a warning, because a warning names a defect in the repository.

**Removal.** `git worktree remove`, `git worktree remove --force`, and `rm -rf` of the worktree each delete the link only. The child and its files stay unchanged.

To turn the links off for one run, use `--no-link-children`. To turn them off by default, set `link_children = false` in `~/.nwt.toml`.

### Env File Copying

After creating the worktree, nwt copies untracked `.env` files from the main worktree into the new one, preserving their relative paths, so development settings that aren't committed to git are there immediately. Two patterns are copied: `.env` exactly, and anything starting with `.env.` (`.env.local`, `.env.development`, and so on). Nothing else is — `.envrc` (direnv) and `.environment` don't match the pattern, and any file tracked by git is skipped, since git already puts it in the new worktree.

A destination that already exists is never overwritten. nwt leaves it exactly as it found it and prints a line naming it:

```text
Kept existing: .env.local (already in the new worktree; not overwritten from main worktree)
```

This exists because a repo's `post-checkout` hook lives in the shared git directory, so it runs during `git worktree add` — before nwt's copy. A hook that generates a worktree-specific `.env` (a unique port, a unique database name, a freshly minted secret) would otherwise have its work replaced by the main worktree's version. The worktree's own hook knows more about that worktree than the main repo does, so nwt skips and says so.

The trade-off: nwt does not parse or merge `.env` files, so when the hook writes a `.env.local`, the main worktree's `.env.local` does not reach the new worktree at all. Keys that live only in the main worktree's copy — `DISABLE_AUTH`, a shared API key, whatever else you keep there — will be missing, and you have to copy them over by hand. The per-file `Kept existing:` line is there so that divergence is discoverable. A trailing summary reports both counts (`Copied N untracked .env files to new worktree` and `Kept N existing .env files already in the new worktree`); `-q`/`--quiet` suppresses the per-file lines and the summary alike.

On Unix, copied `.env` files are created at mode `0600` — owner read/write only — no matter what the source file's mode is. A `0644` `.env` in the main worktree therefore no longer propagates a world-readable secrets file into every worktree. The mode is applied when the file is created, so the copy is never briefly readable by anyone else. Windows has no equivalent mode; everything else behaves the same there.

Some repositories keep the git directory apart from the work tree, which the *Where worktrees go* section above describes. Git names the git directory itself as the main worktree of such a repository, and no work tree is below that path. nwt finds no `.env` file there and copies none. This is deliberate: the work tree of such a repository is your home directory, and the `.env` files there are not the new worktree's to take.

The copy does not go into a nested repository: a directory below the root of the main worktree that holds a `.git` entry. The `.env` files of a child belong to that child, and they reach the new worktree through the link (see [Child Repository Links](#child-repository-links)). This rule applies with `--no-link-children` too. A copy into a child makes a directory that holds only `.env` files, and such a directory is not a usable child.

Disable copying for a single invocation with `--no-copy-env`, or set `copy_env = false` in `~/.nwt.toml` to disable it by default.

### Hook Bootstrap

After creating the worktree, if `package.json` at the worktree root declares a `prepare` script (the husky convention), nwt runs the project's package manager install so git-hook managers regenerate their hooks directory. This matters because `core.hooksPath` often points at a gitignored, generated directory (e.g. `.husky/_`) that a freshly created worktree doesn't have — without the install, git finds no hooks directory and silently runs nothing, so every commit bypasses lint/typecheck/test gates. The package manager is chosen by the `packageManager` field, then a lockfile, then pnpm. Repos without a `prepare` script are unaffected — no install is run.

Disable the install for a single invocation with `--no-bootstrap-hooks`, or set `bootstrap_hooks = false` in `~/.nwt.toml` to disable it by default. When a `--run` command already invokes a package manager install (e.g. `--run "pnpm install"`), nwt skips its own bootstrap install so dependencies are installed once, not twice. As a safety net, nwt verifies the effective `core.hooksPath` directory actually exists and prints a loud warning if it doesn't — whether bootstrap was skipped, failed, or didn't apply — since that missing directory is the only signal that commits in the new worktree would otherwise be ungated. When you pass a `--run` command, this check runs *after* that command finishes, so a `--run` that installs hooks (e.g. `pnpm install`) can create the directory before the check looks — no false alarm.

### Sparse worktrees

`--sparse-exclude <DIR>` makes the new worktree a sparse checkout without the tracked directory `<DIR>`. Use the flag one time for each directory:

```bash
nwt -b issue-12 --sparse-exclude assets/video --sparse-exclude fixtures/large
```

`<DIR>` is relative to the root of the repository, and `heavy` and `heavy/` are the same directory. Each directory becomes the non-cone pattern `!/<DIR>/`, after the pattern `/*`. Thus `--sparse-exclude heavy` excludes only the top-level directory `heavy`. It does not exclude the file `heavy.txt` or the directory `src/heavy/`. nwt escapes the glob characters of each name, so the pattern matches the name literally. The flag has no `~/.nwt.toml` key, because a heavy directory belongs to one repository.

**Checks.** nwt checks each value before it makes anything. A refused value makes no directory and no branch.

| Value | Exit code |
|---|---|
| An absolute path, a path with a `..` component, an empty value, or a value with a control character | 15 |
| A path that is not a directory that git tracks at the ref the worktree checks out: a missing path, a file, or a directory that is only on disk | 15 |
| A value that passes the first row, when git cannot read the ref (for example, a `-c <ref>` that does not exist) | 7 |

The check reads the ref and not the disk, because the files of the new worktree come from the ref. For a `-c <branch>` that only a remote holds, git makes a local branch that tracks the remote branch. nwt then checks the remote branch that git picks: the branch of the one remote that holds it, or of the remote that `checkout.defaultRemote` names. For a `-b <name>` that tracks a remote branch, nwt checks the remote branch where the new branch starts. In both cases, nwt finds the remote branch through the fetch refspec of each remote (see Remote branches above).

**Scope.** Only the new worktree is sparse. Git keeps its sparse settings in `.git/worktrees/<name>/config.worktree` and `.git/worktrees/<name>/info/sparse-checkout`. The main worktree, the other worktrees, and later worktrees that nwt makes without the flag stay full.

There is one exception. When the **main** worktree is sparse, git copies its patterns into each new worktree, with the flag or without it. With the flag, `--sparse-exclude` replaces the copied patterns and does not add to them. A directory that only the main worktree excludes is then present in the new worktree. nwt runs `git worktree add` in the main worktree, so a sparse linked worktree never gives its patterns to a new worktree.

**One shared change.** The sparse checkout writes `extensions.worktreeConfig=true` into the shared `.git/config`. This setting does not make other worktrees sparse. It stays after you remove the worktree.

**The way back.** Run `git sparse-checkout disable` in the worktree. Git then writes the excluded directories.

**Output.** Stdout holds only the path of the worktree. After nwt makes the worktree, it prints this line to stderr:

```text
Excluded heavy/ (sparse checkout). Run 'git sparse-checkout disable' in the worktree to get it.
```

The `.env` copy does not take an untracked `.env` under an excluded directory, because a copy writes that directory into the worktree again. nwt prints this line for each such file:

```text
Skipped: heavy/.env (under excluded heavy/)
```

`-q`/`--quiet` hides both lines.

**The post-checkout hook.** `git worktree add --no-checkout` runs no hook. So nwt runs the `post-checkout` hook of the repository after it writes the files. The hook gets the arguments of a plain add: the null object id, the new `HEAD`, and `1`. It sees the sparse tree. It also sees `GIT_DIR` and `GIT_WORK_TREE` set, and a plain add sets neither.

**Git version.** `--sparse-exclude` needs git 2.36.0 or later. nwt runs the `post-checkout` hook with `git hook run`, and git 2.36.0 added that command. On an older git, nwt reports that the post-checkout hook failed and exits 7, though the repository has no hook.

**Failures.**

- A hook that fails keeps the worktree and the branch, and nwt exits 7, as after a plain add. The error names the exit status of the hook and the path of the worktree.
- When git cannot start the hook step, the worktree and the branch stay, and nwt exits 6.
- When `git sparse-checkout set`, `git read-tree -mu HEAD`, or `git rev-parse HEAD` fails, the worktree is broken. nwt removes the worktree, the branch that the run made, and the empty directories that the run made, and exits 7. When nwt cannot remove one of them, it names what is left and the command that removes it.

**Limits.**

- The flag saves disk space in the worktree only. All worktrees share one object store, so the blobs of the excluded directory stay in `.git`. Only a partial clone (`git clone --filter=blob:none`) keeps them out, and that applies to the whole clone.
- Commits and diffs still include the excluded directory. Git does not write it to disk, but it does not delete it from the branch.
- A build or a test that reads the excluded directory fails in that worktree.
- When an excluded directory holds a workspace package, the install of Hook Bootstrap can fail. nwt then warns and continues.

### Examples

Create a new worktree and install dependencies:
```bash
nwt --run "pnpm install"
```

Create a worktree from an existing branch:
```bash
nwt -c feature-branch
```

Create a worktree for issue 33 whose branch `issue-33` tracks `origin/issue-33`:
```bash
git fetch
nwt -b 33
```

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

## occ (old Claude Code)

List the Claude Code sessions running on this machine, oldest release first, with the process id, the release, how long the session has been open, the session id, and the working directory.

A Claude Code session keeps running the release it started on. Upgrades land in the background and change nothing for a session already open, so a machine that upgrades often accumulates sessions spread across many releases. Left alone they are easy to miss: a session opened six weeks ago looks exactly like one opened this morning, and a terminal tab or a detached multiplexer pane can hold one for months. `occ` puts the oldest ones at the top, which is where the ones worth closing are.

### Basic Usage

```bash
occ
```

### Options

- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

### How it reads the release

Each Claude Code release installs as a single executable named for its version, such as `~/.local/share/claude/versions/2.1.232`. macOS records the basename of the executed file as the process accounting name, so a running session reports its own release through the kernel, and `occ` reads it there.

Nothing else on the machine answers the question correctly. The executable path of a running session resolves through the `claude` launcher, which is a link to whichever release is installed *now* — read the release from that path and a session running a four-month-old release is reported as running today's. The accounting name is recorded when the process starts and never changes afterwards, so it also survives an upgrade that deletes the old release file. A session running a release that no longer exists on disk is exactly the session this tool exists to find, and it is still named correctly.

### How it identifies the session

A live session writes `~/.claude/sessions/<pid>.json` and keeps it current. The record names the session, so `occ` reads the answer rather than working it out. `claude agents --json` prints these same records. `occ` reads the files instead, because that command costs a subprocess on every run and drops the `version` field, which is the one fact this tool exists to report.

A record is believed only when it is about the process asking. The file is named for a process identifier, and an identifier is reused once the process holding it dies, so a file can outlive the session it describes. Two checks reject such a file: the identifier recorded inside it must be the one asked about, and the recorded start must agree with the process's own start. Measured across 119 live sessions, a session registered itself between one and nine seconds after its process started, and `occ` allows two minutes.

A session that wrote no record is left blank and counted in the footer. Seven of 126 sessions on the machine this was built against had no record. A blank is the whole answer there, because the alternative was measured: reconstructing the link from the transcripts under `~/.claude/projects` — by working directory, release, and creation time — named the wrong session for 25 of those 126 and refused to name 70 more. Printing one session's id against another session's process is the worst failure available here, because nothing in the output would say it had happened.

### What it leaves out, and says so

- **Support processes.** The background daemon, pty hosts, and spares run the same executable but are not sessions. They are counted in the footer, not listed.
- **Spawned tools.** A tool a session starts, such as a search, can still be holding the Claude Code executable at the moment the process table is sampled. It reports its own name in `argv[0]`, which is how `occ` tells it apart from a session.
- **Other accounts' sessions.** They appear in the process table but give up no arguments, no working directory, and no start time without privileges `occ` does not ask for. They are counted in the footer. Reporting a clean machine while sixty unreadable sessions run on it would be worse than saying they cannot be read.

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

## msgs (iMessage browser)

Browse, search, and export your iMessage conversations. `msgs` is a desktop app for macOS, made with Tauri v2. It reads `~/Library/Messages/chat.db` read-only, and it never writes to it.

- **Conversations.** The left panel lists the conversations, newest first. The arrow keys move the selection, and Enter opens the conversation.
- **Messages.** The right panel shows the messages of the conversation as chat bubbles. Older messages load when you scroll up. An attachment shows as a line with its name and size.
- **Search.** The search box finds the text of all messages. At each start, `msgs` makes a full-text index of the message text in memory, in the background, and the search box shows the progress. A search that you type during the build waits for it, and runs when the index is ready. Click a result to open its conversation at that message and highlight it.
- **Export.** Click **Export Selection**, click the first and the last message of a range, then click **Export JSON**. `msgs` writes `messages.json` and an `attachments/` folder to the location that you choose. Each attachment file gets the name `<attachment id>-<file name>`, and `messages.json` gives that path in `exported_file`.

The search index lives in memory only. `msgs` writes no copy of the message text to disk. Thus each start makes the index again, and search waits for that build. An older `msgs` kept the index in `~/Library/Application Support/msgs/text-cache.db`, outside the protection that macOS gives to `~/Library/Messages`. At each start, `msgs` deletes that file.

`msgs --version` prints the version and does not start the app.

### Requirements

- macOS, with Messages set up.
- Full Disk Access for the app, or for the terminal that starts it: System Settings > Privacy & Security > Full Disk Access. If the access is missing, `msgs` shows these steps.
- Node.js, pnpm, and the Tauri CLI (`cargo install tauri-cli`).

### Run it in development

```bash
src/msgs/scripts/dev.ts
```

The script installs the frontend dependencies, gets a free port from `portplz`, and starts the app on that port. Tauri starts Vite on the same port through `beforeDevCommand`, and the script does not change `tauri.conf.json`. A plain `cargo tauri dev` from the root of the repository starts Vite on port 1420. It does not install the frontend dependencies, thus run `pnpm --dir src/msgs/frontend install` before it.

### Build it

Run these commands from the root of the repository. The build does not install the frontend dependencies, thus the first command installs them:

```bash
pnpm --dir src/msgs/frontend install
cargo tauri build --no-bundle   # the binary is target/release/msgs
```

## nle (non-linear editor)

A desktop application for the terminal recordings that `beta` writes. It opens
a `.json` or `.json.gz` recording, makes an edit project of it, shows its
metadata, shows its clips on a timeline, plays the edited recording in its
preview pane, and exports the edited recording. The window can add, edit, and
remove the chapter markers and the annotations of the project, and the
timeline shows them.

The preview pane draws the terminal of the edited recording at the playhead.
Drag the playhead control under **Timeline** to go to a time. **Play** plays
the recording from the playhead, and the same button then says **Pause**.
**Stop** stops playback and goes back to the start. Playback stops at the end,
and **Play** at the end starts again from the beginning. The readout shows the
time of the playhead and the duration of the edited recording. The **Theme**
menu selects one of the palettes of `beta export --theme`: Auto, Dracula,
Monokai, Solarized Dark, or Solarized Light. The terminal grows or shrinks to
fit the pane, and each edit shows in the preview at once. A new recording opens
stopped, at time zero.

The timeline shows the clips of the project on their tracks, in project time:
the times before the filters change them. Each clip is a block with the title
of its recording, and the lines in the block show how many events each part of
the clip holds. The ruler above the tracks shows the time, and its labels
adapt to the zoom. A dashed line marks the start of a clip whose terminal size
differs from the size of the clip before it, with the new size as its label.
A blue line marks the time of each chapter, with its label on the ruler. A
yellow bar at the bottom of the tracks marks the time of each annotation, with
the first line of its text that is not blank. The list shows the same label.

- Click **−** or **+** to zoom out or in, or click the tracks and press `-` or
  `+`.
- Hold Cmd or Ctrl and turn the wheel to zoom at the pointer.
- Scroll horizontally, or hold Shift and turn the wheel, to move along the
  timeline.
- Click **Fit**, or press `0`, to show the whole project. A new recording opens
  with the whole project in view.

The playhead control above the tracks is in the time of the edited recording,
after the filters. Thus a filter that changes the speed moves the playhead
away from the time of the ruler.

The speed panel under the metadata changes the speed of a region. Type the
start and the end of the region in seconds and a speed, then click
**Apply Speed**. A speed of 2 plays the region twice as fast, and 0.5 plays it
at half speed. Each later event moves by the change in the length of the
region, also when the region holds no event, for example a silent build step.
Each region gets a row with a **Remove** button, and different regions can have
different speeds. The times of a new region are on the timeline after the
speed changes and fast-forwards that you applied before it.

The fast-forward panel under the speed panel compresses a region that holds a
long burst of command output, for example a build, an install, or a test run.
Type the start and the end of the region in seconds, then click one of three
buttons:

- **Skip to End** jumps straight to the final state of the region. Each event
  of the region moves to the start of the region, and the region gets no
  length.
- **Accelerate** plays the region at the speed in **Speed (Accelerate)**, which
  is 20 at first. The speed must be above 1. To slow a region, use the speed
  panel.
- **Summarize** keeps the first and the last lines of the output of the region
  (**First lines** and **Last lines**, 3 each at first), with a `...` line in
  place of the lines between them. The time of the dropped lines goes away. A
  summary also drops each terminal change that the dropped lines hold, for
  example a color or a cursor movement. Thus it suits line-oriented output,
  such as a build log, and not a full-screen application. A summary after a
  screen filter, for example `viewport`, on the same part of the timeline
  fails, because the screen filter writes no line feed. The banner gives the
  reason. A speed change, a fast-forward, or a redaction between them moves
  that part with its events. A filter between them that removes or adds events
  in its region, for example backspace removal, or that answers its events in a
  different order, makes the failure cover the whole region of that filter. In the `filters` list of the project file, put
  the summary before the screen filter.

A button reads only the fields that its mode uses. Each fast-forward gets a row
with a **Remove** button. The panel does not find a burst of output itself, so
you give the region by its times.

Under the two panels, the properties panel shows the duration of the edited
recording. Each panel refuses a change after which the recording does not
render, and it shows the reason in the banner.

The redaction panel under the duration finds text on the whole timeline and
replaces it, for example to remove API keys, tokens, hostnames, or user names
from a recording. **Find** takes an exact text, a regular expression, or a
preset: email addresses, IP addresses, AWS keys, tokens, or hostnames.
**Replace with** takes asterisks or blocks (`█`), one for each terminal column
of the match, or a text. **Events** selects the output events, or the output
and the input events. Then click **Apply Redaction**. Each redaction gets a row
with a **Remove** button.

A redaction does not change the time of an event, and it knows escape
sequences:

- A match can cross events and escape sequences, because the terminal can
  split a word across writes, or color part of it.
- An escape sequence never changes, and a search never matches inside one. A
  search for `31` does not change the color code `ESC [ 31 m`.
- The text of an OSC sequence, for example a window title, is searched, but a
  match never crosses from the visible text into an OSC sequence. The text
  starts after the number of the sequence and its `;`, thus a search for `0`
  does not change the title sequence `ESC ] 0 ;`. Image data (DCS and APC
  strings) is not searched. The clipboard data of OSC 52 is not searched
  either, because it is base64, and a text search cannot read it.
- The iTerm2 sequence OSC 1337 holds a command `Key=value`. The value is
  searched, thus a redaction of a user name also changes the host and the
  directory that the shell integration writes as `RemoteHost=user@host` and
  `CurrentDir=/Users/user`. The key is not searched. The base64 value of a
  key such as `File` (an image) or `SetUserVar` is not searched.
- A mask keeps the control characters of a match, for example a line feed, so
  the layout of the screen stays the same.
- In a regular expression, a capture group named `redact` replaces only its
  own text. The AWS key preset uses it to keep the name of a key visible, and
  the token preset uses it to keep the word `Bearer`.

The timeline does not show where the redactions are yet (issue #818).

The color scheme panel under the redaction panel plays the recording in the
colors of another theme. Pick a **Target theme** and the options, then click
**Apply Color Scheme**. Leave both times empty for the whole timeline, or type
the start and the end of a range in seconds. Each color scheme gets a row with
a **Remove** button. See [The color scheme filter](#the-color-scheme-filter)
for the options.

**Undo** and **Redo** in the menu bar take back the last edit of the project
and apply it again, for example a speed change, a redaction, or the removal of
a row. The keys are Cmd+Z and Cmd+Shift+Z on macOS, and Ctrl+Z and
Ctrl+Shift+Z on Linux and Windows. The tooltip of each button names its keys.
A button is disabled when the editor has nothing to undo or to redo. After each
step, the preview, the timeline, and the panels show the project at once. While
a text field has the focus, the keys undo and redo the typing in the field, and
the project does not change. A new recording opens with an empty history.

The application is one Rust crate on Dioxus 0.7, with the desktop (webview)
renderer. Its components call the Rust code directly, and the open project is
Dioxus state, thus no IPC layer and no frontend package exist.

The editing engine of the crate has five parts:

- **Edit project** (`EditProject`): clips of source recordings, placed on the
  tracks of the timeline, the filters that apply to the result, the chapter
  markers, and the annotations. An edit
  never changes a source recording. A project saves to JSON, plain or gzip, and
  loads back. A save writes each source recording once, also when several clips
  cut it.
- **Filter pipeline** (`FilterRegistry`): a filter is a pure function,
  registered by kind. The filters of a project run in order, each on the whole
  timeline or on a range of it. An event filter,
  `Fn(&[Event], &FilterOptions) -> Vec<Event>`, gets the events of its region,
  and the later events move by the change in the time of its last event. An
  in-place filter (`register_in_place`) also gets the length of its region and
  whether anything comes after it. It rewrites its region and moves nothing. A
  span filter (`register_span`) also gets the length of its region and answers
  a new length, and the later events move by the change in the length. A span
  filter also gets the events before and after its region, whether a screen
  filter at an earlier step rewrote part of its region, and the size of the
  terminal: the size of the clip that starts first, or 80 by 24 in
  `FilterRegistry::run`. A cut filter (`register_cut`) gets the events of its
  region and the same events and size as a span filter. It marks each event
  to keep or to remove. The pipeline removes the marked events and their time,
  and the later events move earlier by that time. A screen filter
  (`register_screen`) gets the same view as an in-place filter, the size of
  the screen, and the events before its region. It rewrites its region, moves
  nothing, and on the region `All` it can change the size of the screen. A
  later span filter or cut filter gets that size, and the rendered recording
  has the size that the last screen filter gives. `FilterRegistry::run` has no
  header, so a screen filter fails there.
  `filters::registry()` holds the filters that ship. The cursor filter and the
  color scheme filter are in-place filters, the backspace removal filter is a
  cut filter, the viewport filter is a screen filter, and each other one is a
  span filter:
  - `cursor` (`visibility`, `shape`, `blink`, `color`, issue #168): sets how
    the cursor looks. [The cursor filter](#the-cursor-filter) below gives its
    options.
  - `color-scheme` (`theme`, `swap`, `cube`, `grayscale`, `truecolor`, issue
    #166): plays its region in the colors of another theme.
    [The color scheme filter](#the-color-scheme-filter) below gives its
    options.
  - `time-dilation` (`speed`, issue #153): plays its region faster or slower.
  - `fast-forward` (`mode`, `speed`, `head`, `tail`, issue #162): compresses a
    region of command output. The `mode` is `skip-to-end`, `accelerate`, or
    `summary`. The fast-forward panel above adds it.
  - `redaction` (`find`, `replace`, `input`, issue #156): replaces text in the
    data of the events and keeps each time. The paragraphs on the redaction
    panel above give its rules.
  - `typing-speed` (`chars_per_second`, `pause`, `jitter`, issue #155): plays
    each burst of typing at one rate. The paragraph on this filter below gives
    its rules.
  - `pause-removal` (`threshold`, `max_pause`, issue #154): each gap between two
    events that is longer than `threshold` becomes `max_pause` long.
  - `pause-insertion` (`at`, `duration`, issue #154): each event at or after
    `at` moves later by `duration`, and so do the events after a range and the
    end of the timeline. An `at` past the end of the region by more than a
    microsecond is an error.
  - `auto-trim` (`leading`, `trailing`, both on when not set, issue #154):
    removes the time before the first input event and the time after the last
    output event.
  - `backspace-removal` (no options, issue #152): removes each typo, the erase
    key after it, their output, and their time.
    [The backspace removal filter](#the-backspace-removal-filter) below gives
    its rules.
  - `viewport` (`rows`, `columns`, `hide_rows`, `hide_columns`, issue #165):
    crops the screen and hides rows and columns.
    [The viewport filter](#the-viewport-filter) below gives its options.

  The filters of issue #154 parse their options as a Rust type, so the render
  refuses a missing option, a value of the wrong type, and a key that the
  filter does not know. The window cannot add them yet. Issue #804 adds the
  click on the timeline that places a pause. Issues #157 to #161, #163 to #165,
  and #167 add more filters.

  The two in-place filters read the escape sequences with one reader, and one
  splicer (`filters/splice.rs`) puts each rewritten sequence back into the
  event where it ends.
- **Render**: the registry flattens a project into one `beta` recording. The
  chapter markers go into the `chapters` list of the recording, and the
  annotations go into its `annotations` list.
- **Edits and history** (`Editor`): each change of a project is an `Edit`. The
  editor refuses an edit that breaks a rule of the project, and it keeps an
  undo and redo history. The Undo and Redo controls of the window step
  through that history.
- **Preview** (`preview::Preview`): replays the events of the rendered
  recording through the terminal emulator of `termstate`, which the video
  export of `beta` also uses. On the way it keeps snapshots of the terminal,
  about one for each second of the recording, so a seek replays only from the
  nearest snapshot and not from time zero. The number of snapshots has a
  limit that depends on the size of the grid.

The typing speed filter plays each burst of typing at one rate. Its option
`chars_per_second` sets the rate, and each input event counts as one
character. A gap between two keys that is longer than `pause` (2 s when the
option is missing) keeps its length, and so does the gap after a key that
holds a line end. Thus each hesitation inside a command goes away, and each
pause between two commands stays. An output keeps its delay after the key
before it, so the echo of a key follows the key. When the gap to the next key
becomes shorter, the delay becomes shorter by the same ratio. The option
`jitter` (0 when missing, and below 1) changes each interval by up to that
fraction, so the typing does not look mechanical. Each render gives the same
times. The window cannot add the filter to a project yet.

### Chapters

The properties panel holds a chapter panel. To add a chapter, type its time and
its label, then click **Add Chapter**. The time can be seconds (`83.5`),
`M:SS` (`1:23.5`), or `H:MM:SS` (`1:02:03.5`). **Edit** puts a chapter back in
the form, and **Remove** deletes it. When an undo or a redo removes or changes
the chapter in the form, the form is empty again and shows **Add Chapter**. If a
redo returns the same chapter before you type in the form or click another
**Edit**, the form shows that edit again. The search field shows only the
chapters whose label holds the search text, with no attention to case.

The list shows the chapters in time order. A chapter after the end of the
timeline gets the note `after the end`. Each change is an edit, thus undo and
redo include it, and the project file keeps the chapters.

When `nle` opens a recording, each chapter of the recording becomes a marker.
Thus a render with no filter keeps the chapters of the recording. A chapter
time below zero stops the open, and the banner gives the time. A chapter label
that is empty or holds only white space also stops the open, and the banner
gives the number of the chapter in the recording.

The time of a chapter is on the timeline before the filters. The render moves
each chapter with the events around it. Thus a filter that changes the timing,
for example a speed change, keeps the chapter on the same content. A speed
change scales a chapter also in a region with no event, for example a silent
build step. The backspace removal filter moves a chapter earlier by the time of
the typos before it, and a chapter inside a removed typo moves to the place of
the typo. The cursor filter moves no chapter. A chapter after the end of the
rendered recording is not in it.

`beta export web` shows the chapters of a rendered recording as markers on the
progress bar. A click on a marker moves the player to that chapter.
`beta export video` writes them into an MP4 as chapters. The timeline
shows a marker at the time of each chapter, with its label. A click on a marker
that moves the playhead to its chapter waits for the playhead on the timeline
(issue #820). The chapter panel does not read or move the
playhead. The playhead is a time of the edited recording, but the time of a
chapter is before the filters.

### Annotations

An annotation is text that a player shows over or beside the terminal for a
time, for example "This flag enables verbose output". The properties panel
holds an annotation panel. To add an annotation, type its start, its duration,
and its text, then click **Add Annotation**. The start and the duration take
the same forms as the time of a chapter. **Edit** puts an annotation back in
the form, and **Remove** deletes it. Each change is an edit, thus undo and redo
include it, and the project file keeps the annotations.

The form also sets the look of the annotation:

- **Position**: **Above** or **Below** puts the text in a band above or below
  the terminal. **Overlay** puts the top-left corner of the box on the cell at
  **Row** and **Column**. Row 0 is the top row, and column 0 is the left column.
- **Background** and **Text color**: the colors of the box and of its text.
- **Font scale**: the size of the text, as a multiple of the size of the
  terminal text, from 0.25 to 4.
- **Corner radius**: the radius of the corners of the box, in units of the size
  of the text, from 0 (square corners) to 2.
- **Transition**: **Instant** shows and hides the text at once. **Fade** fades
  it in over the **Fade time** after the start, and out over the same time
  before the end.

The buttons **Callout box** and **Subtitle bar** set the look of the form, and
keep its start, its duration, and its text. A callout box is dark text in a
yellow box with round corners, over row 1 and column 2. A subtitle bar is white
text on black in the band below the terminal, at 1.25 times the size of the
terminal text. Both fade over 0.25 s.

The list shows the annotations in the order of their start, with the place of
each one. An annotation that starts at the end of the timeline or later gets the
note `after the end`, because the render drops it.

When `nle` opens a recording, each annotation of the recording becomes an
annotation of the project. A start or a duration below zero stops the open, and
the banner gives the time. An empty text, a duration of 0, a color that is not
`#rrggbb`, or a style value outside its range also stops the open, and the
banner gives the reason.

The start of an annotation is on the timeline before the filters. The render
moves its start and its end with the events around them, as it moves a chapter.
Thus a speed change of 2 makes an annotation half as long. An annotation that
starts at or after the end of the rendered recording is not in it. An
annotation that continues after the end stops at the end. An annotation whose
whole time a filter removed is not in the rendered recording.

`beta export web` shows the annotations of a rendered recording. `beta export
video`, `beta play`, and the preview pane of `nle` do not draw them yet.

### The cursor filter

The `cursor` filter sets how the cursor looks in the rendered recording. It
rewrites the escape sequences that set the cursor in the output events. Thus
`beta play` and the web export of `beta` show the result as a terminal shows
it. The video export of `beta` draws only a block cursor, shown or hidden, thus
it shows the visibility but not the shape, the blink, or the color.

The window has no control for filters yet. A project file names the filter in
its `filters` list:

```json
{
  "kind": "cursor",
  "region": "All",
  "options": { "visibility": "smart", "shape": "bar", "blink": false, "color": "#ffcc00" }
}
```

| Option | Values | What it does |
|---|---|---|
| `visibility` | `honor` (the default), `always-visible`, `always-hidden`, `smart` | `honor` obeys the DECTCEM sequences (`CSI ? 25 h` and `CSI ? 25 l`) of the recording. `always-visible` and `always-hidden` drop them and set the cursor. `smart` obeys the recording, but hides the cursor during a burst of output. |
| `burst_gap` | seconds, above zero, 0.1 by default | For `smart` only. A burst is two or more output events, each less than `burst_gap` after the one before it, with no input event between them. Thus the echo of typed keys is not a burst. |
| `shape` | `block`, `underline`, `bar` | Sets the shape through DECSCUSR (`CSI Ps SP q`). The blink of the recording stays, unless `blink` is set. |
| `blink` | `true`, `false` | Sets the blink through DECSCUSR, and drops mode 12 of the recording. The shape of the recording stays, unless `shape` is set. |
| `color` | `#rrggbb` | Sets the color through OSC 12, and drops each cursor color of the recording: OSC 12, OSC 112, and the cursor slot of an OSC 10 or 11 list. |

An option that the options do not name obeys the recording. An unknown key or
value fails the render, and the message names it.

On a range, the filter sets the cursor at the start of the range, and it sets
the state of the recording back at the end. The filter sees only its range,
thus it takes the state before the range to be the default of a terminal: a
visible cursor, DECSCUSR 0, and the default color. After a reset of the
terminal (RIS or DECSTR) in the recording, the filter sets the cursor again.

### The color scheme filter

The `color-scheme` filter plays a recording in the colors of another theme.
For example, it plays a recording made in Dracula in the colors of Solarized
Light. It rewrites the SGR color parameters in the output events, and it sets
the default foreground and background of the theme through OSC 10 and OSC 11.
The events keep their times. Thus the preview, `beta play`, and the web and
video exports of `beta` show the colors of the theme, with each `--theme`.

The color scheme panel adds the filter. A project file names it in its
`filters` list:

```json
{
  "kind": "color-scheme",
  "region": "All",
  "options": { "theme": "solarized-light", "swap": false, "cube": "nearest", "grayscale": "invert", "truecolor": "invert-lightness" }
}
```

| Option | Values | What it does |
|---|---|---|
| `theme` | `auto`, `dracula`, `monokai`, `solarized-dark`, `solarized-light` | Necessary. The 16 base colors (`30`-`37`, `40`-`47`, `90`-`97`, `100`-`107`, and `38;5;n`, `48;5;n`, `58;5;n` with n below 16) become the 24-bit colors of this theme. The default foreground and background become the colors of this theme. These are the palettes of `beta export --theme`. |
| `swap` | `true`, `false` (the default) | `true` swaps the default foreground and the default background of the theme. The panel calls it **Default colors**. |
| `cube` | `keep` (the default), `nearest` | For the 6x6x6 cube, the indexes 16 to 231. `nearest` gives the nearest of the 16 colors of the theme, by the distance in RGB. |
| `grayscale` | `keep` (the default), `invert` | For the grayscale ramp, the indexes 232 to 255. `invert` swaps the ends of the ramp, thus 232 becomes 255. Use it for a change between a dark and a light theme. |
| `truecolor` | `keep` (the default), `invert-lightness` | For a 24-bit color. `invert-lightness` changes the lightness L of the color to 1 - L, and it keeps the hue and the saturation. Use it for a change between a dark and a light theme. |

An unknown key or value fails the render, and the message names it. The filter
also reads the colon form of a color (`38:2::r:g:b`), and it writes each new
color in the semicolon form, which the emulator of `termstate` reads. It drops
each default color that the recording sets: OSC 10, OSC 11, OSC 110, OSC 111,
and the default-color values of an OSC 10 or 11 list. After a reset of the
terminal (RIS) in the recording, it sets the default colors of the theme
again.

At the end of a range that does not reach the end of the timeline, the filter
writes OSC 110, then the default foreground that the recording set, then OSC
111, then the default background that the recording set, and then the SGR
colors that the recording set inside the range. A soft reset of the terminal
(DECSTR) in the range clears those SGR colors, and it keeps the default colors.
Thus the text after the range has the colors of the recording. The filter sees
only its range, thus a color that the recording set before the start of the
range stays as the recording wrote it, until the next SGR in the range. The
filter does not read OSC 4. A terminal that shows bold text in the bright colors
does not do so for a converted base color, because that color is a 24-bit
color.

### The viewport filter

The `viewport` filter crops the screen and hides rows and columns, for example
the status bar of a multiplexer or an empty part of a wide terminal. It runs the
terminal emulator of `termstate` over the recording, and it writes the visible
cells again as escape sequences. Thus `beta play`, each export of `beta`, and
the preview show the crop, and none of them changes. The colors go out as the
recording gave them (a base color, a color of the 256-color palette, or a 24-bit
color), thus the `--theme` of an export still applies.

A project file names the filter in its `filters` list:

```json
{
  "kind": "viewport",
  "region": "All",
  "options": { "rows": { "start": 1, "end": 24 }, "columns": { "start": 0, "end": 80 }, "hide_rows": [12] }
}
```

| Option | Values | What it does |
|---|---|---|
| `rows` | `{ "start": n, "end": m }` | Shows only the rows from `start` up to, and not including, `end`. The count starts at 0. All rows show when it is missing. |
| `columns` | `{ "start": n, "end": m }` | The same for the columns. |
| `hide_rows` | a list of row numbers | Hides these rows of the full screen, also when they are not next to each other. |
| `hide_columns` | a list of column numbers | The same for the columns. |

On the region `All`, the rendered recording gets the size of the visible cells:
a hidden row or column goes out, and the cells after it move up or left. On a
range, the size stays, each cell keeps its place, and each cell that is not
visible is blank during the range. At the end of the range, the filter writes
the full screen again, and it sets the scrolling region, the autowrap mode, the
pen, the saved cursor, a pending wrap, the character set, and the cursor back to
the state of the recording.

A wide character, for example 日, covers two cells. If a crop, a hidden column,
or the mask cuts it in half, the visible half shows as a space. A character of
no width, for example a combining mark, does not show in the output.

An unknown key fails the render. A crop that does not start before its end, a
crop or a hidden number that is not on the screen, and options that leave no
row or no column visible also fail the render, and the message names the
option. A screen larger than 500 by 500 fails too. When every row and every
column is visible, the filter changes nothing.

The output shows the screen as `termstate` models it, which is the model of the
video export of `beta`. A sequence that `termstate` does not model, for example
the insert mode or a second screen buffer for mode 1049, thus has no effect in
the output. The filter keeps the OSC sequences (the title, the
palette, the default colors, and the cursor color), DECSCUSR, mode 12, and BEL.
The design is in `specs/2026-11-27-nle-viewport-filter-design.md`. A zoom into a
region over time cannot go into escape sequences, thus it waits for the export
of edited recordings (issue #158).

### The backspace removal filter

The `backspace-removal` filter removes the typing errors of a recording. It
removes a typed key, the key that erased it, and the output of both, so the
recording shows the text that the typist meant. It also removes their time, so
no pause shows where the error was. For example, `h`, `r`, Backspace, `e`
becomes `h`, `e`, and the `e` comes at the time of the `r`.

The filter removes keys only when the screen proves that the removal changes
nothing that a viewer sees after it. The filter keeps a model of the screen,
the emulator of the `termstate` crate. It compares the screen after the erase
with the screen before the typed key. It compares each cell, the cursor, and the
other state of the emulator, for example the pen and the visibility of the
cursor. Thus output that writes backspaces with no erase key before it stays,
for example a progress bar. A full-screen program in which Backspace does a
different thing also stays, because its screen does not come back.

| Key | Data | What goes |
|---|---|---|
| Backspace | DEL (`\x7f`) or BS (`\x08`) | The newest typed key, the Backspace, and their output. |
| Ctrl+W | `\x17` | The typed keys that the erase removed from the screen, the Ctrl+W, and their output. |
| Ctrl+U | `\x15` | The same as for Ctrl+W. |

An erase key that has output and changes nothing on the screen goes with that
output, for example a Backspace at the start of a line that rings the bell. An
erase key that no typed key explains and that has no output before the next key
stays, because over a slow link its echo can come after the next key. A key
that is not a typed character or an erase key ends the line that the filter
follows: for example Enter, Tab, an arrow, or a paste. An erase after such a
key does not remove a typed key before it.

The filter takes no option. A project file names it in its `filters` list:

```json
{ "kind": "backspace-removal", "region": "All", "options": {} }
```

On a range, the filter replays the output before the range into its screen, so
it compares the screens that the viewer sees. The events after the range move
earlier by the removed time. When the first event after the range is output,
the end of the range cuts the output of the last key of the range. That key
stays, because the filter cannot see all of its output.

The limits:

- The comparison is as exact as the emulator. The emulator does not model each
  sequence, for example the insert mode or a second screen buffer for mode
  1049. Thus a typo near such output usually stays.
- At a prompt that echoes nothing, more than one typed key leaves the screen as
  a Ctrl+W or a Ctrl+U leaves it. The filter cannot tell how many keys the
  erase removed, so it keeps them all.
- Type-ahead over a slow link can put the echo of a key after the next key.
  The filter then removes a key and keeps its echo. The screen at the end is
  correct, but the viewer sees one moment that the typist did not type. Two
  cases are known:
  - At a prompt that echoes nothing, a typed key and a Backspace with no output
    go together. Double type-ahead gives the same order of events, and then
    their echoes stay: the typo shows with no key.
  - Under single type-ahead, the output after a Backspace can be unrelated
    output that changes nothing on the screen, for example a bell. The
    Backspace then goes with that output, and its late echo stays. Thus an
    earlier typed character goes with no Backspace.
- The filter keeps a copy of the screen for each typed key of a line: at most
  256 copies, and at most 4,194,304 cells for all copies. A line of more typed
  keys keeps its oldest keys. A terminal of more than 1,048,576 cells fails the
  render.

### Export

The export bar in the menu bar writes the edited recording. The editor first
renders the project into one `beta` recording, with each filter, clip, and time
change applied. Then it writes that recording in the format that you pick:

| Format | File | How |
| ------ | ---- | --- |
| Beta recording | `.json` or `.json.gz` | The editor writes it. `beta play` plays it, and the editor opens it again. |
| Web page | `.html` | `beta export web`, with a theme and an option to compress the embedded recording. |
| MP4 video or GIF | `.mp4` or `.gif` | `beta export video`, with a theme, the frame rate (FPS), the resolution (`WIDTHxHEIGHT`), and an option to optimize for the web. An empty field leaves the value to `beta`. |

To export:

1. Open a recording.
2. Select the format and the settings in the export bar.
3. Click **Export**, then select the file in the save dialog.

The save dialog offers `<name>-edited` with the ending of the format, in the
folder of the recording. If the file name that you type has a different
ending, the editor replaces it with the ending of the format. If the file that
you select is a symbolic link, the export writes the file that the link points
to, and keeps the link. That file must have the same ending as the link, so a
link `out.mp4` to `real.gif` is refused.

Open Recording and Export are disabled while a dialog, a load, or an export
runs. Thus a new recording cannot open during an export, and an export cannot
start during an open.

For a web page or a video, the editor writes the rendered recording to a
temporary file and runs `beta export` on it. The editor deletes the temporary
file when `beta` stops. During a video export, the bar shows the frame count
that `beta` reports (`Processed frame N / M`). When the export ends, the bar
shows the path of the file. If the export fails, the error banner shows the
reason.

In code, `Editor::export` does the render and the export, and reports each
stage through an `ExportProgress` callback. `Editor::save_recording` writes the
rendered recording only.

The crate also has functions that list the recordings in a directory, and
export a recording file through the `beta` CLI as a video or a web player.

The export runs `beta` with the PATH of the app, then
`$CARGO_HOME/bin`, `~/.cargo/bin`, `/opt/homebrew/bin`, and `/usr/local/bin`.
A macOS app that starts from Finder or the Dock gets only the system PATH.
`beta` runs `ffmpeg` through the same PATH.

To run it from a checkout, install the Dioxus CLI (`cargo install dioxus-cli`)
and `portplz`, then run:

```bash
./src/nle/scripts/dev.ts
```

The script asks `portplz` for a free port. Then it starts
`dx serve --desktop --port <port>` in `src/nle`.

To build the desktop application, run `dx bundle --desktop` from `src/nle`.
On macOS, the app (`Nle.app`) and a disk image go to
`target/dx/nle/bundle/macos/macos/`.
