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
- [wdid](src/wdid/README.md) — What do I do — counts which tools of this workspace the atuin history uses, and `wdid defs` does the same for each shell alias and function.

### Not moved yet

These tools keep their long entries in this file until each one moves to `src/<tool>/README.md`.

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
- whyslow (why slow)
  - Takes one sample of 1 s and prints a short summary of the likely cause when a Mac is slow. It
    names which resource is short (CPU, memory, or both), and the groups of processes that use it.
  - Puts each process into one group and adds the CPU and the memory of each group. Many small
    processes, such as 176 Claude Code sessions, then count as one cause. It uses no language
    model. It supports macOS only. See below for the full entry.
  - To install: `cargo install --git https://github.com/timmattison/tools whyslow`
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
