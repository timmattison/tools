# wb (Whoa, Buddy!)

- Holds the combined CPU use of all processes of one name to a limit, on macOS. `wb node -c 1`
  holds all `node` processes together to one core.
- This version has only the dry run: it finds the processes, measures their CPU use each second,
  and names each process that it never touches, with the reason. It sends no signal. Issue #879
  adds the limit.
- To install: `cargo install --git https://github.com/timmattison/tools wb`

Each change that `wb` makes must be one that `wb` can undo completely, and a user must always be
able to find what `wb` limits. Thus `wb` never touches some processes, and the dry run shows each
one of them.

## Basic Usage

```bash
wb node -c 1 --dry-run      # all node processes together, at most 1 core
wb node -p 150 --dry-run    # all node processes together, at most 150% (1.5 cores)
```

- `<NAME>`: The exact name of the processes, as `top` shows it. `ps -c` can show a different name,
  because it shows `argv[0]`. For example, `ps -c` shows `claude` for a Claude Code process, and
  `top` shows its version, `2.1.332`. `wb` compares bytes, not characters. A name of no bytes, or
  of more than 31 bytes, is a usage error, because macOS keeps at most 31 bytes of the name of a
  process.
- `-c`, `--cores <CORES>`: The limit in cores. `1` is one core, and `0.5` is half of one core.
- `-p`, `--percent <PERCENT>`: The limit in percent, as `top` counts it. `150` is 1.5 cores.
- `--dry-run`: Measure and show the CPU use, and send no signal. In this version, this flag is
  necessary.
- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

Exactly one of `-c` and `-p` is necessary. A value that is zero, negative, NaN, or infinite is a
usage error. A limit at or above the count of cores of the Mac gets a warning, because it has no
effect.

`wb` refuses to run as root. In this version, it limits only the processes of the user that runs
it.

`wb` has no `--shell-setup`. It needs nothing from the shell.

## Output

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

## The processes that wb never touches

These rules have no override. `wb` reads them again in each scan, because a process can change its
parent and its process group. When more than one rule applies, the report gives the first one.

| Rule | Reason in the report | Why |
| --- | --- | --- |
| pid 0 and pid 1 | `wb never touches pid 0 or pid 1` | They are the kernel and `launchd`. |
| `wb` itself | `this is wb itself` | — |
| Each ancestor of `wb` | `an ancestor of wb, and a stop of it can freeze the terminal of wb` | A stop of the shell that runs `wb` freezes the terminal that must stop `wb`. |
| A process of another user | `a process of another user` | The effective, the real, or the saved user ID is not the user of `wb`. |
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

- `0`: `--help` or `--version`, or the reader of the standard output stopped reading.
- `1`: The platform is not macOS (`wb supports only macOS.`), or a read of the kernel failed.
- `2`: A usage error, or root runs `wb`.

## Limits

- **macOS only.** The process list, the CPU time, and the job rule come from calls of the macOS
  kernel. On another platform, `--help` and `--version` work, and each other command prints that
  `wb` supports only macOS.
- **No limit yet.** This version sends no signal. Issue #879 adds the limit, and issue #883 adds
  root.
- **The leader of a job.** `wb` does not limit a process that a person types at the prompt of an
  interactive shell. It limits the processes under it.
- **A name of more than 31 bytes.** macOS keeps only the first 31 bytes of the name of a process.
  Give those 31 bytes.
