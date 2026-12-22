# wb (Whoa, Buddy!)

- Holds the combined CPU use of all processes of one name to a limit, on macOS. `wb node -c 1`
  holds all `node` processes together to one core. It stops and continues them with `SIGSTOP` and
  `SIGCONT`, and it resumes each one that it stopped when it exits. A guardian process resumes them
  also after a `SIGKILL` of `wb`.
- `--dry-run` finds the processes, measures their CPU use each second, and names each process
  that `wb` never touches, with the reason. It sends no signal.
- `--status` shows each limit that `wb` holds now, and each process that a run of `wb` left
  stopped.
- `--release` undoes each limit of `wb`. It stops each `wb` that runs, and it resumes each process
  that a `wb` that is gone left stopped.
- `wb` does not limit a system process: an Apple platform binary, a process of a system account, or
  a name on a protected list. `--allow-system` lifts that protection. See
  [System processes](#system-processes).
- `wb` runs as root too. Then it limits the processes of each user.
- To install: `cargo install --git https://github.com/timmattison/tools wb`

Each change that `wb` makes must be one that `wb` can undo completely, and a user must always be
able to find what `wb` limits. Thus `wb` never touches some processes, and the dry run shows each
one of them.

## Undo

`wb` undoes each stop in three layers. Each layer covers an end of `wb` that the layer before it
cannot see. A layer deletes the run file only when each resume succeeded. Else the run file stays.

1. **The exit of `wb`.** On Ctrl-C, `SIGTERM`, `SIGHUP`, `SIGQUIT`, and a panic, `wb` resumes each
   process that it stopped, and exits. See [How wb limits](#how-wb-limits). A hangup, a Ctrl-C, or a
   `SIGTERM` that the parent of `wb` set to ignore stays ignored. Thus `nohup wb node -c 1 &`
   continues to limit after its terminal closes.
2. **The guardian.** A `SIGKILL` (`kill -9`), a crash, or an abort of `wb` runs none of its exit
   code. Thus, before its first stop, `wb` starts a copy of itself as its guardian. The guardian
   waits on a pipe that only `wb` holds. When `wb` ends in any way, the kernel closes the pipe. The
   guardian then resumes each process that `wb` stopped, and exits. It
   prints what it did on the standard error of `wb`:

   ```
   wb: guardian: node: wb pid 4242 is gone: ORPHANED
   wb: guardian:   resumed pid 4250 (node)
   ```

   After a clean exit of `wb`, the run file is gone, and the guardian exits with no output.
3. **`wb --status` and `wb --release`.** `SIGKILL` and each signal that the guardian does not
   ignore end the guardian. If `wb` and its guardian both end before one of them resumes the
   processes, the processes stay stopped, and the run file stays. Two orders of events do this.
   The guardian ends first, and a `SIGKILL`, a crash, or an abort ends `wb` before `wb` starts a
   new guardian. Or `wb` ends first, and a `SIGKILL` ends the guardian before its release is
   complete. A kill by name, for example `killall -9 wb`, can end both, because the guardian has
   the name of `wb`. `wb --status` shows the run as `ORPHANED`, with its stopped processes.
   `wb --release node` resumes them, and the next limit run also resumes them at its start. See
   [Status](#status) and [Release](#release).

   If `wb` is not available, find each stopped process with `ps`:

   ```bash
   ps -A -o pid,stat,comm | awk '$2 ~ /^T/'
   ```

   A process that a person stopped with Ctrl-Z is in that list too. Resume only the processes of
   the name that `wb` limited.

The guardian is in a process group of its own, thus Ctrl-C and Ctrl-Z of the terminal reach `wb`
and not the guardian. The guardian also ignores `SIGINT`, `SIGTERM`, `SIGHUP`, `SIGQUIT`,
`SIGTSTP`, and `SIGTTOU`. `wb` never limits its guardian, also when the two have the name that
`wb` limits.

`wb` checks its guardian each second. If the guardian is gone, `wb` starts a new one and prints:

```
wb: the guardian pid 4243 is gone, thus wb started a new guardian, pid 4250.
```

If `wb` cannot start its guardian, it fails closed. For example, the user has too many processes,
or the executable file of `wb` is gone after an upgrade during the run. At its start, `wb` exits
`1` before it stops a process. During a run, it resumes each process that it stopped, and exits
`1`. If a resume failed, `wb` prints the `wb --release <NAME>` command that resumes the stopped
processes.

## Basic Usage

```bash
wb node -c 1                # all node processes together, at most 1 core
wb node -p 150              # all node processes together, at most 150% (1.5 cores)
wb node -c 1 --dry-run      # measure and show the CPU use, and send no signal
sudo wb node -c 1           # also the node processes of the other users
wb --status                 # show each limit of wb, and each process that it left stopped
wb --release                # undo each limit of wb
wb --release node           # undo only the limits of node
```

- `<NAME>`: The exact name of the processes, as `top` shows it. `ps -c` can show a different name,
  because it shows `argv[0]`. For example, `ps -c` shows `claude` for a Claude Code process, and
  `top` shows its version, `2.1.332`. `wb` compares bytes, not characters. A name of no bytes, or
  of more than 31 bytes, is a usage error, because macOS keeps at most 31 bytes of the name of a
  process.
- `-c`, `--cores <CORES>`: The limit in cores. `1` is one core, and `0.5` is half of one core.
- `-p`, `--percent <PERCENT>`: The limit in percent, as `top` counts it. `150` is 1.5 cores.
- `--dry-run`: Measure and show the CPU use, and send no signal.
- `--allow-system`: Let `wb` limit a system process. Without it, `wb` skips each Apple platform
  binary, each process of a system account, and each name on the protected list, and it refuses a
  name on that list. `--help` shows the list. See [System processes](#system-processes).
- `--status`: Show each limit of `wb`. It takes no other argument, and it needs no name and no
  limit. See [Status](#status).
- `--release [NAME]`: Undo each limit of `wb`, or only the limits of `NAME`. It takes no limit and
  no other flag. See [Release](#release). If the name starts with `-`, write `--` before it:
  `wb --release -- -name`.
- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

Except with `--status` and `--release`, a name and exactly one of `-c` and `-p` are necessary. A
value that is zero, negative, NaN, or infinite is a usage error. A limit at or above the count of
cores of the Mac gets a warning, because it has no effect.

A user can limit only the processes of that user. Root can limit the processes of each user. The
rules of [System processes](#system-processes) still apply to root, unless root gives
`--allow-system`. A run of root keeps its run file in a directory that each user can read (see
[Status](#status)).

`wb` has no `--shell-setup`. It needs nothing from the shell.

Ctrl-C, `SIGTERM`, `SIGHUP`, and `SIGQUIT` stop the limit. `wb` first resumes each process that
it stopped. A Ctrl-C, a `SIGTERM`, or a `SIGHUP` that the parent of `wb` set to ignore has no effect
(see [Undo](#undo)). Ctrl-Z resumes the processes, then stops `wb`. When `wb` continues (`fg`), the
limit continues.

## Output

A limit run writes each line on the standard error. Before its first scan, it writes the start
line:

```
wb: holds node to 1.00 cores (100%). Press Ctrl-C to stop wb and resume each process that it stopped.
```

If the parent of `wb` set Ctrl-C to ignore, for example for a job of a script, the start line names a
command in its place. For a run of root, the command starts with `sudo`:

```
wb: holds node to 1.00 cores (100%). Run `kill -QUIT 4242` to stop wb and resume each process that it stopped.
```

If the standard error is a terminal, the run writes one status line each second, in place of the
last one:

```
node: 3 processes, 0.98 cores (98%), limit 1.00 cores (100%), stopped 86% of the time, 1 skipped
```

- The status line gives the count of the members, the combined CPU use of the group in the last
  second in cores and in percent, the limit, the part of that second during which `wb` held the
  group stopped, and the count of the processes that the last scan skipped.
- The status line fits the width of the terminal. `wb` reads the width from `COLUMNS`, or else from
  the terminal, and it keeps the last column empty. A line that is too long ends in `…`.
- Each other line erases the status line first. The next second writes the status line again.
- If the standard error is not a terminal, for example a pipe or a file, the run writes no status
  line.

At its exit, the run writes what it undid:

```
wb: resumed 3 processes of node.
wb: no process that wb stopped is still stopped.
```

The first line gives the count of the processes that `wb` resumed at its exit. `wb` then reads the
state of each one from the process list. If a process is still stopped, `wb` names it in place of
the second line:

```
wb: pid 4250 (node) is still stopped. `kill -CONT 4250` resumes it.
```

A run of root names `sudo kill -CONT`. If `wb` cannot read the process list, it says so, and it
names a `ps` command that shows the state of each process.

When an error stops the limit, for example a failed write of the run file, the run writes the same
lines, and then the error.

The run also writes a line when it starts a new guardian (see [Undo](#undo)), and a line when it
skips a process for a rule of [System processes](#system-processes). It writes each warning and
each error on the standard error too. At its start, it also writes what it released (see
[The start of a limit run](#the-start-of-a-limit-run)).

Each second, the dry run prints one report. Ctrl-C stops it.

```
node: 2 processes, 1.98 cores (198%) over 1.01 s, limit 1.00 cores (100%)
  skipped pid 812 (node): a job of the interactive shell zsh (pid 800)
  skipped pid 977 (node): stopped when wb found it, and wb did not stop it
```

- The first line gives the count of the processes that `wb` limits, their combined CPU use over
  the window of the report in cores and in percent, the length of that window, and the limit.
- Each line after it gives one process that `wb` skipped in that window: its pid, its name, and
  the reason.

A window ends at the first scan after one second, thus it is a little longer than one second. A
loaded machine can stall `wb` and make a window longer. The cores times the length of the window
give the CPU time of the window.

The dry run also stops at its next report when its standard output has no reader, for example
after `wb node -c 1 --dry-run | head -3`.

## Status

Each limit run keeps a run file, so that a user can always find what `wb` limits. The dry run
sends no signal, thus it writes no run file.

- **Where.** `~/Library/Application Support/wb/runs/<wb pid>-<start time>.jsonl`. The start time is
  the start time of `wb` in microseconds since the Unix epoch. A run of root keeps its file in
  `/Library/Application Support/wb/runs/`, so that each user can find it. Each run file has mode
  `0644`, and each directory that `wb` makes for it has mode `0755`. Before `wb` gives a new file
  or a new directory that mode, only its owner can open it, whatever the umask is.
- **When.** `wb` creates the file before its first signal. Before it stops a process for the first
  time, it appends the pid, the start time, and the name of that process. When it skips a process
  for the first time, it appends the pid and the reason. A clean exit deletes the file after `wb`
  resumed each process. When the `wb` of a run is gone, its guardian releases the run. When the
  guardian is gone too, `wb --release` or the next limit run does this. If a process stays
  stopped, the file stays, and `wb --status` shows that process.
- **Format.** One JSON object on each line, and `wb` only appends. When many recorded processes
  are gone, `wb` rewrites the file through a temporary file and a rename.

`wb --status` reads each run file of the user and each run file of root, and asks the kernel which
recorded processes still exist. A recorded pid with a different start time is a different process,
thus `wb` never shows it.

```
node: limit 1.00 cores (100%), wb pid 4242 runs
  pid 4250 (node): stopped
  pid 4251 (node): running
  skipped pid 812 (node): a job of the interactive shell zsh (pid 800)
```

A run whose `wb` is gone is `ORPHANED`. `wb --status` then shows how many processes of the run
are still stopped, and the command that resumes them:

```
node: limit 1.00 cores (100%), wb pid 4242 is gone: ORPHANED
  pid 4250 (node): stopped
  pid 4251 (node): running
  pid 4252 (node): stopped
  2 processes of this run are still stopped. To resume them: wb --release node
```

A run of root shows `root wb pid` in place of `wb pid`, and its command starts with `sudo`:

```
node: limit 1.00 cores (100%), root wb pid 4242 is gone: ORPHANED
  pid 4250 (node): stopped
  1 process of this run is still stopped. To resume it: sudo wb --release node
```

The command puts the name in single quotes when the shell needs them. With no run file,
`wb --status` prints `wb limits nothing.` A run file that `wb` cannot read gives the line
`cannot read the run file <path>: <reason>`. If `wb` cannot list a directory of run files, it
prints `wb: cannot read the run files in <directory>: <reason>`, and exits `1`.

The exit code is `1` when an orphaned run has a stopped process, or when a run file is
unreadable. Else it is `0`.

## Release

`wb --release` undoes each limit that a run file names. `wb --release <NAME>` undoes only the
limits of that name, and it does not touch the runs of other names.

1. For each run whose `wb` still runs, `wb --release` sends `SIGTERM` to that `wb`. That `wb`
   resumes each process that it stopped, and it deletes its run file. `wb --release` waits at most
   5 s for these files.
2. Then, for each run whose `wb` is gone, `wb --release` sends `SIGCONT` to each recorded process
   that is stopped and that still has its recorded start time. A pid with a different start time is
   a different process, thus it gets no signal. Then `wb --release` deletes the run file.

If a process stays stopped, the run file stays, so that `wb --status` still shows that process.

If a `wb` still runs after the 5 s, `wb --release` shows its run as `NOT RELEASED`. It then sends no
more signals to that `wb` or to its processes. There are two usual causes:

- `kill -STOP` stopped the `wb`. It gets the `SIGTERM` only when it continues.
- The parent of the `wb` set `SIGTERM` to ignore. `kill -QUIT <pid>` stops such a `wb`, and it
  resumes its processes.

```
node: wb pid 4242 stopped, and it resumed its processes
node: wb pid 4300 is gone: ORPHANED
  resumed pid 4250 (node)
  resumed pid 4252 (node)
make: wb pid 4400 still runs after SIGTERM: NOT RELEASED
  pid 4410 (make): still stopped
```

- `stopped, and it resumed its processes`: the `wb` of the run ended after the `SIGTERM`.
- `ORPHANED`: the `wb` of the run was gone. A line `resumed pid <pid> (<name>)` gives each process
  that `wb --release` resumed. A line `pid <pid> (<name>): still stopped` gives each process that
  stays stopped, and the line after them names the run file that stays. A run with no stopped
  process gets the line `no process of this run was stopped`. When `wb --release` cannot read the
  process list, the run gets the line
  `cannot read the process list, thus wb keeps the run file <path>: <reason>`. The release then
  goes on with the next run.
- `NOT RELEASED`: the `wb` of the run still runs. A line `pid <pid> (<name>): still stopped` gives
  each of its processes that is stopped. When `wb --release` cannot read the process list, the run
  gets the line `cannot read the process list: <reason>`.

Only root can release a run of root. `wb --release` of a user sends no signal for such a run, and
the run file stays:

```
node: root wb pid 4242: NOT RELEASED, because only root can release it. To release it: sudo wb --release node
```

`sudo wb --release` releases the runs of root. It sends no signal for a run in the directory of
run files below the `HOME` that `sudo` keeps, because each process of the user can write a run file
there. Such a run gets the line below, and its run file stays:

```
mine: wb pid 5002: NOT RELEASED, because only its user can release it. To release it: wb --release mine
```

The lines of `sudo wb --release` show `root wb pid` for a run of root.

With no run file, `wb --release` prints `wb limits nothing.`, or `wb limits nothing named <NAME>.`
with a name. A run file that `wb` cannot read gives the line
`cannot read the run file <path>: <reason>`, and the file stays.

The exit code is `0` when no recorded process stays stopped and no run stays for the other owner.
It is `1` when a recorded process stays stopped, when a run file is unreadable, when
`wb --release` cannot delete a run file, when `wb --release` cannot read the process list, when
a run of root stays because a user ran `wb --release`, or when a run of a user stays because root
ran `wb --release`. A run whose `wb` still runs after the `SIGTERM` gives `0` when its
processes all run.

### The start of a limit run

Each limit run obeys two rules at its start, in this order:

1. **Orphaned runs.** The run releases each run whose `wb` is gone, of each name, as
   `wb --release` does. It never stops a `wb` that runs. It prints what it did on the standard
   error:

   ```
   wb: node: wb pid 4300 is gone: ORPHANED
   wb:   resumed pid 4250 (node)
   ```

2. **One run for each name.** If a `wb` that runs already limits the name, the new run deletes its
   own run file and exits `2`:

   ```
   wb: wb pid 4242 already limits node. To stop that limit: wb --release node
   ```

   The new run makes this check after it created its own run file. Thus, of two runs of one name
   that start at the same time, at least one refuses, and both can refuse. Two runs of one
   directory never limit one name.

A run of root obeys these two rules in the directory of root, and a run of a user obeys them in the
directory of that user. Each command that a run of root prints starts with `sudo`.

The dry run obeys neither rule. It sends no signal, another run never makes `wb` refuse it, and it
never blocks a limit run.

## The processes that wb never touches

These rules have no override, also not `--allow-system`. `wb` reads them again in each scan,
because a process can change its parent and its process group. When more than one rule applies,
the report gives the first one. The rules of [System processes](#system-processes) come after them.

| Rule | Reason in the report | Why |
| --- | --- | --- |
| pid 0 and pid 1 | `wb never touches pid 0 or pid 1` | They are the kernel and `launchd`. |
| `wb` itself | `this is wb itself` | — |
| The guardian of `wb` | `the guardian of wb` | `wb` starts one child, its guardian. A stopped guardian cannot resume the group after a `SIGKILL` of `wb`. |
| Each ancestor of `wb` | `an ancestor of wb, and a stop of it can freeze the terminal of wb` | A stop of the shell that runs `wb` freezes the terminal that must stop `wb`. |
| A process of another user, unless `wb` runs as root | `a process of another user` | The effective, the real, or the saved user ID is not the user of `wb`. A user cannot send a signal to it. |
| A stopped process | `stopped when wb found it, and wb did not stop it` | A person (Ctrl-Z) or another program stopped it. A `SIGCONT` from `wb` undoes that stop. |
| A process whose parent `wb` cannot read | `wb cannot read its parent` | The parent exited during the scan. The rule fails closed until the next scan. |
| A process in a job of an interactive shell | `a job of the interactive shell zsh (pid 800)` | The shell sees each stop of its job, prints a stop notice, and takes the terminal. |

A process is in a job of an interactive shell when its parent is a shell and its process group is
not the process group of the shell. The shells are `zsh`, `bash`, `sh`, `dash`, `ksh`, `mksh`,
`oksh`, `yash`, `fish`, `tcsh`, `csh`, `nu`, `pwsh`, and `elvish`. Thus `wb` cannot limit a
process that a person types at a prompt, but it can limit the processes under it. For example,
`pnpm test` starts `vitest` and its workers as grandchildren of the shell. The spike of issue #877
found this rule. See [specs/2026-12-01-wb-shell-jobs.md](../../specs/2026-12-01-wb-shell-jobs.md)
for the evidence, the known false positives, and the known false negatives.

## System processes

A stop of a system process can make the Mac stop responding. For example, root can limit the
`WindowServer` to 1%. Thus `wb` does not limit a system process, unless the user gives
`--allow-system`. Three rules protect the system, also when root runs `wb`. The report gives one
of four reasons, because the platform rule has a second reason for a code signature that `wb`
cannot read:

| Rule | Reason in the report |
| --- | --- |
| An Apple platform binary | `an Apple platform binary, which wb limits only with --allow-system` |
| A process whose code signature `wb` cannot read | `wb cannot read its code signature, thus wb limits it only with --allow-system` |
| A process of a system account | `a process of a system account (uid 88), which wb limits only with --allow-system` |
| A name on the protected list | `a system process on the protected list, which wb limits only with --allow-system` |

- **Apple platform binaries.** `csops(pid, CS_OPS_STATUS)` gives the flag `CS_PLATFORM_BINARY`
  without root. The programs of macOS have it, for example `/bin/sleep` and the `WindowServer`. A
  program that you install, for example Homebrew `node`, does not have it. If `wb` cannot read the
  flag, it skips the process, because the rule must fail closed.
- **System accounts.** One of the effective, the real, and the saved user ID of the process is below
  500. The report gives that user ID.
- **The protected list.** `kernel_task`, `launchd`, `WindowServer`, `WindowManager`, `loginwindow`,
  `Dock`, `Finder`, `SystemUIServer`, `ControlCenter`, `NotificationCenter`, `coreaudiod`, `mds`,
  `mds_stores`, `mdworker`, `opendirectoryd`, `securityd`, `trustd`, `configd`, `notifyd`,
  `distnoted`, `cfprefsd`, `logd`, `syslogd`, `powerd`, `hidd`, `bluetoothd`, `airportd`, and
  `sshd`. The list also protects these names if a future macOS signs them in a different way.
  `wb --help` shows the list too.

`wb <NAME>` for a name on the list exits `2` before it touches anything. The dry run does the same:

```
wb: WindowServer is a protected system process, thus wb does not limit it. To limit it anyway, give --allow-system. wb --help shows the protected list.
```

For a process that matches the name, the rules come after the rules of
[The processes that wb never touches](#the-processes-that-wb-never-touches). Thus, when a rule
applies that `--allow-system` cannot lift, the report gives that rule. The dry run gives the reason
in its report. The limit gives it on the standard error, one time for each process:

```
wb: skipped pid 4310 (sleep): an Apple platform binary, which wb limits only with --allow-system
```

The run file also gives the reason, and `wb --status` shows it.

`--allow-system` lifts only these three rules. With it, `wb` still never touches pid 0 and pid 1,
`wb` itself, its guardian, its ancestors, a stopped process, a process whose parent `wb` cannot
read, and a job of an interactive shell. A user still cannot limit a process of another user.

## How wb limits

`wb` does not give each of N processes 1/N of the limit, because an idle process then wastes its
share while the busy ones wait. `wb` keeps one CPU budget for the group:

- **The budget.** The budget fills at the rate of the limit. It holds at most 100 ms of the limit,
  so that a long idle time does not let a long burst through.
- **The scan.** Each 10 ms scan subtracts the CPU time that the group used since the last scan.
- **The stop.** When the budget is below zero, `wb` sends `SIGSTOP` to each member. A new member
  that `wb` finds while the group is stopped gets `SIGSTOP` at once.
- **The continue.** When the budget is at zero or above, `wb` sends `SIGCONT` to each process
  that it stopped. A member that ends leaves the group.

The group thus gets the limit on average, and its members share it. With 14 busy members and a
limit of 1 core, the group runs about 10 ms and stops about 130 ms.

- **Hands off.** `wb` sends `SIGCONT` only to a process that it stopped. If a member is stopped
  while the group runs, something else stopped it. `wb` then leaves that process alone until it
  runs again. Before each `SIGCONT`, `wb` makes sure that the pid still has the start time of the
  process that it stopped, thus a new process with a reused pid gets no signal.
- **A rule changes.** If a rule skips a process that `wb` holds stopped, for example because the
  process is now a job of an interactive shell, `wb` resumes it at once.
- **The exit.** On `SIGINT`, `SIGTERM`, `SIGHUP`, `SIGQUIT`, and a panic, `wb` sends `SIGCONT` to
  each process that it stopped, then exits. A `SIGINT`, a `SIGTERM`, or a `SIGHUP` that the parent
  of `wb` set to ignore stays ignored. After a `SIGKILL`, a crash, or an abort, the guardian sends
  each `SIGCONT` (see [Undo](#undo)). On `SIGTSTP` (Ctrl-Z), `wb` resumes the group, then
  stops itself with `SIGSTOP`. A process that refuses its `SIGCONT` stays held: `wb` tries it
  again after `fg` and at the exit, and the exit summary names it while it stays stopped. When
  `wb` continues after a stop, the limit continues with a full budget: the CPU time that the group
  used while `wb` was stopped is not a debt. `wb` sees the end of a stop in one of two ways: a
  `SIGCONT`, or a gap of more than 1 s between two scans. A debugger on macOS resumes a process
  with no `SIGCONT`, thus only the gap shows that stop.
- **The scheduling.** The control loop runs in the `QOS_CLASS_USER_INTERACTIVE` class, so that it
  keeps its rhythm of 10 ms on a busy machine.

## How wb measures

- **The scan.** Each 10 ms, `wb` lists all processes with `proc_listallpids`, and reads
  `PROC_PIDT_SHORTBSDINFO` for each one. A normal user can read it for each process. On
  2026-12-01, one scan of 1,765 processes took 0.37 ms.
- **The name.** The short name (`pbsi_comm`) holds at most 15 bytes. If the short name has fewer
  than 15 bytes, it is the whole name. If it has 15 bytes, the kernel can have cut a longer name,
  thus `wb` confirms the match with the long name (`pbi_name`, at most 31 bytes). The kernel
  refuses the long name of a process of another user. For such a process, `wb` uses the last part
  of the path of its executable file.
- **The CPU time.** `wb` reads `pti_total_user + pti_total_system` from `PROC_PIDTASKALLINFO`. The
  values are Mach ticks, thus `wb` converts them with `mach_timebase_info`.
- **The start of the count.** A process that started after `wb` counts all of its CPU time at its
  first scan, so that a short-lived process does not hide its start. A process that was there
  before `wb` counts from its first scan.
- **The identity.** `wb` keys each process on its pid and its start time, thus a reused pid is a
  new process.

## Exit codes

- `0`: `--help` or `--version`. `--status` found no orphaned run with a stopped process, and no
  unreadable run file. `--release` left no recorded process stopped, and kept no run for the other
  owner. The limit stopped on `SIGINT` (Ctrl-C), `SIGTERM`, `SIGHUP`, or `SIGQUIT`, and resumed
  each process that it stopped. Or the reader of the standard output of the dry run stopped
  reading.
- `1`: The platform is not macOS (`wb supports only macOS.`), or a read of the kernel failed. Or
  the kernel refused to resume a process that `wb` stopped: `wb` names each such pid. Or `wb`
  cannot create, write, or delete its run file. Or `wb` cannot start or check its guardian. Or the
  user has no home directory, thus the limit,
  `--status`, and `--release` cannot find the state directory. Or `--status` found an orphaned run
  with a stopped process, or a run file that it cannot read. Or `--release` left a recorded
  process stopped, found a run file that it cannot read, cannot delete a run file, or cannot read
  the process list. Or a user ran `--release` and a run of root stays, or root ran `--release`
  and a run of a user stays.
- `2`: A usage error. Or the name is on the protected list, and the user did not give
  `--allow-system`. Or a `wb` that runs already limits the name of a new limit run.

## Limits

- **macOS only.** The process list, the CPU time, and the job rule come from calls of the macOS
  kernel. On another platform, `--help` and `--version` work, and each other command prints that
  `wb` supports only macOS.
- **A `SIGKILL` of `wb` and of its guardian.** If `wb` and its guardian both end before one of
  them resumes the processes, the processes stay stopped until `wb --release` or the next limit
  run resumes them. Item 3 of [Undo](#undo) names the two orders of events that do this.
- **A stop of the guardian.** A guardian that `kill -STOP` or a debugger stopped does nothing
  until it continues. If `wb` ends in that time, the guardian resumes the group when it continues.
- **A stop after `wb` is gone.** The release of an orphaned run sends `SIGCONT` to each recorded
  process that is stopped. If a person stopped such a process after its `wb` was gone, for example
  with Ctrl-Z, the release continues it too.
- **A `SIGSTOP` of `wb`.** `wb` cannot catch a `SIGSTOP`, for example from a debugger or from
  `kill -STOP`, thus it cannot resume the group first. Until `wb` continues, each process that it
  stopped stays stopped, and each other member runs with no limit. When `wb` continues, the
  limit continues with a full budget. A debugger stop of 1 s or less ends with no `SIGCONT` and
  with no gap that `wb` can tell from a delay, thus the CPU time of the group in that stop is a
  debt.
- **A stop while `wb` holds a process.** A process has one stop state. If something else stops a
  process while `wb` holds it stopped, `wb` cannot see that stop, and its `SIGCONT` ends it.
- **A short-lived process.** `wb` reads the CPU time of each member at each scan. A process that
  ends between two scans uses CPU time that `wb` does not see. In the test runs of
  [the spike of issue #885](../../specs/2026-12-01-wb-short-lived-processes.md), the true use was
  at most 8% above the limit when `wb` held the group at the limit. A group that only starts and
  ends `node` got 9% above the limit. The error is at most the CPU that a member uses after the
  last scan, about 6 ms, divided by the CPU of each member.
- **A run of root and a run of a user.** A limit run looks for another run of its name only in its
  own directory of run files. Thus a run of root and a run of a user can limit one name at the same
  time. Each one resumes only the processes that it stopped.
- **The protected list and the short name.** The rule of the protected list reads only the short
  name of a process, which holds at most 15 bytes. Thus a name of more than 15 bytes whose first
  15 bytes are the first 15 bytes of `NotificationCenter` is protected too.
- **The leader of a job.** `wb` does not limit a process that a person types at the prompt of an
  interactive shell. It limits the processes under it.
- **A name of more than 31 bytes.** macOS keeps only the first 31 bytes of the name of a process.
  Give those 31 bytes.
