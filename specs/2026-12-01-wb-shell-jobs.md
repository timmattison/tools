# wb: the processes that a SIGSTOP takes from an interactive shell

Spike for issue #877. The tests ran on 2026-12-02. This file gives the skip
rule that wb uses, the evidence for the rule, and the steps to do the tests
again. The spike adds no code to the workspace.

## Summary

wb must not stop a process that an interactive shell with job control watches
as a job. The shell sees each stop of such a process, prints a stop notice, and
takes the terminal. A `SIGCONT` continues the process, but the terminal stays
with the shell. A stop of 10 ms was sufficient in 10 of 10 trials, thus no duty
cycle can avoid the reaction.

The shell watches only its own children, and a job-control shell puts each job
in a process group of its own. Thus wb skips a process when its parent is a
known shell and its process group differs from the process group of the parent.
A grandchild of the shell, for example a worker that a `node` job starts, is
safe to stop.

## The skip rule

wb reads `proc_pidinfo(PROC_PIDT_SHORTBSDINFO)` for the process `p` and for its
parent. wb skips `p` when this predicate is true:

```text
skip(p) =
       p.pbsi_status == SSTOP and wb did not stop p              -- clause A
    or parent(p) cannot be read                                  -- clause B
    or (   name(parent(p)) in SHELLS                             -- clause C
       and p.pbsi_pgid != parent(p).pbsi_pgid )

parent(p) = proc_pidinfo(p.pbsi_ppid, PROC_PIDT_SHORTBSDINFO)
name(q)   = q.pbsi_comm, up to the first NUL, at most MAXCOMLEN - 1 (15) bytes
SHELLS    = { zsh, bash, sh, dash, ksh, mksh, oksh, yash, fish, tcsh, csh,
              nu, pwsh, elvish }
```

wb does not stop a process that the predicate skips, in this period. wb reads
the predicate again in each period, because a process can change its parent
and its process group.

### Why the rule holds

- **Clause C** is the result of the spike. Each process that made its parent
  shell react was in a process group that differs from the process group of
  the shell (cases 1, 2c, 2d, 4, 6a for bash, and `pnpm` in case 7). Case 6b
  for zsh is the one exception (see
  [Known false negatives](#known-false-negatives)). No grandchild of the shell
  made the shell react (cases 3, 4-seq, and `node` in case 7). But three
  children that clause C skips did not make the shell react (cases 2a, 2b,
  and 6a for zsh). They are [known false positives](#known-false-positives) 1
  and 2.
- A child in the process group of its parent shell is the child of a shell
  without job control: a script, `sh -c 'a; b'`, or a command substitution.
  zsh and bash without job control did not react to a stop of such a child
  (cases 4-seq, 6c, and case 6b for bash). Case 6b for zsh is the exception
  (see [Known false negatives](#known-false-negatives)).
- The name of the process changes to `node` at `exec`. A job-control shell and
  its child both call `setpgid` before the `exec`, thus a process that wb
  finds by its name has its final process group.
- **Clause A** keeps a stop that wb did not make. A process in `SSTOP` that wb
  did not stop got its stop from a person (Ctrl-Z) or from another program. A
  `SIGCONT` from wb undoes that stop.
- **Clause B** fails closed. A read of the parent fails when the parent exits
  between the two reads. At the next period, `p` has a new parent (usually
  `launchd`, pid 1), and the rule reads it.

### Data that the rule uses

- `pbsi_comm` is the name of the executable file, not `argv[0]`. A login
  shell with `argv[0]` `-zsh` has the name `zsh`. A shell with `argv[0]`
  `/bin/zsh` also has the name `zsh`.
- `pbsi_comm` holds at most 15 bytes and a NUL. An executable file with a
  name of 16 or 26 bytes shows the same first 15 bytes. Thus wb must compare
  the first 15 bytes of a name with `pbsi_comm`. wb must compare bytes, not
  characters, because the cut can split a multi-byte character.
- `/bin/sh` on macOS starts the shell that `/private/var/select/sh` names. On
  this Mac that shell is `bash`, thus `sh -c` shows the name `bash`.
- `pbsi_status` shows `SRUN` for a process that runs and for a process that
  sleeps. It shows `SSTOP` only for a stopped process.
- A normal user can read `PROC_PIDT_SHORTBSDINFO` for a process of root, for
  example `launchd`.
- `PROC_PIDT_SHORTBSDINFO` does not set `PROC_FLAG_SLEADER`, also for a
  session leader. `PROC_PIDTBSDINFO` sets it.

### Consequence for wb

wb cannot limit the leader of a job. If a person types `node build.js` at a
prompt, the rule skips that process, and wb does not limit it. wb can limit
the processes under the leader: `pnpm test` (the leader) starts `vitest` and
its workers as grandchildren of the shell. wb must tell the person which
processes it skipped, and why. Another possible way to lower the CPU use of a
skipped process is a lower priority (`setpriority`), which the shell does not
see. This spike did not do a test of that.

The issue assumes that `pnpm` is a `node` process. On this Mac, `pnpm` 12.5.1
is a standalone Mach-O binary with the name `pnpm`, thus `wb node` does not
match the runner (case 7). A `pnpm` that npm or corepack installs is a `node`
script. For that `pnpm`, the runner is a `node` process as in case 1a, and the
rule skips it.

## Known false positives

The rule skips the process, but the stop is safe.

1. **A stop of one process of a pipeline while another process of the job
   runs** (cases 2a and 2b). The shell does not take the terminal. But the
   skip is correct in practice: if the other process ends during the stop, the
   shell takes the terminal (case 2d). Also, zsh printed a stale
   `suspended (signal)` line for the stopped process when the job ended (case
   2a, 3 of 3 runs).
2. **A non-interactive zsh with job control on** (`zsh -c 'setopt monitor; …'`,
   case 6a). zsh puts the child in a new process group but does not react to
   its stop. A non-interactive bash with `set -m` is not a false positive: it
   ends the stopped child (case 6a).
3. **A child of a non-interactive shell that moves itself into a new process
   group or session** (for example with `setsid`). The shell does not react,
   but the rule skips the child. This spike did not do a test of this case.
   The predicate gives this result by its design.

## Known false negatives

The rule lets wb stop the process, but something reacts to the stop.

1. **An interactive zsh with job control off** (`unsetopt monitor`, case 6b).
   The job stays in the process group of the shell, thus clause C is false. At
   the stop, zsh stops its wait and prints a new prompt with no message. After
   the `SIGCONT`, the job and the shell share one process group and one
   terminal. bash with `set +m` does not react. Job control is on by default
   in each interactive shell on a terminal.
2. **A job-control shell with a name that is not in `SHELLS`.** Examples:
   `xonsh` runs as `python3.x`, a shell binary with a version in its name
   (`bash-5.3`), and a name of more than 15 bytes, which `pbsi_comm` cuts.
   The spike tested only zsh and bash. The other names in `SHELLS` come from
   the job-control design that each of these shells uses, not from a test.
3. **A pane process of tmux** (case 8). tmux sends `SIGCONT` to the process
   group of a stopped pane process within 100 ms. The stop does not hold, and
   tmux also continues the other processes of that group that wb stopped. This
   is not a break of the undo rule, because tmux only undoes the stop. But wb
   must expect a `SIGCONT` that it did not send. Zellij and `script` do not
   react.
4. **A process under a debugger.** A debugger gets the stop of a traced
   process. This spike did not do a test of this case. `pbsi_flags` holds
   `PROC_FLAG_TRACED`, thus a later issue can add that flag to the predicate.
5. **A pid that the system uses again.** If the parent exits and a new
   process gets its pid between the two reads, the rule reads the wrong
   parent. The next period reads the correct parent.

## Results

### Test setup

| Item | Version |
| --- | --- |
| macOS | 27.2 (Darwin 27.2.0, build 26B123) |
| zsh | 5.9 (`/bin/zsh`) |
| bash | 5.3.20 (`/opt/homebrew/bin/bash`) and 3.2.57 (`/bin/bash`) |
| node | 26.14.0 |
| tmux | 3.8 |
| Zellij | 0.46.1 |
| pnpm | 12.5.1 |

Each shell started with no startup file: `zsh -f -i` and
`bash --noprofile --norc -i`. Each shell had job control on, because it was
interactive on a terminal.

A driver script typed each command into the shell, and sent each signal from
outside the shell, as wb does. After each step, the driver recorded three
things:

- The rows of a probe that calls `proc_pidinfo(PROC_PIDT_SHORTBSDINFO)` for
  the shell and each process under it. The probe also prints the verdict of
  the rule.
- The foreground process group of the terminal (`e_tpgid` of
  `PROC_PIDTBSDINFO`). This document says that the shell **takes the
  terminal** when that value changes to the process group of the shell.
- The new lines on the screen of the shell.

The test process `job.js` prints one line each second, thus its output shows
whether it runs. It exits after 25 s.

### Cases 1 to 4

The results are from the plain pseudo-terminal. tmux and Zellij gave the same
results (see [Case 5](#case-5-tmux-and-zellij)). bash 3.2 gave the same
results as bash 5.3 in each case, except the counts of case 1d.

| Case | wb stops | zsh | bash | Rule |
| --- | --- | --- | --- | --- |
| 1a | The leader of a foreground job (`node job.js tick`) | Prints `zsh: suspended (signal)`. Takes the terminal. After the `SIGCONT`, the job runs and prints over the prompt. The terminal stays with the shell. `jobs -l` shows `running`. | Prints `[1]+ Stopped`. Takes the terminal. After the `SIGCONT`, the job runs and prints over the prompt. The terminal stays with the shell. `jobs -l` still shows `Suspended (signal)`. | SKIP |
| 1b | The leader of a background job (`node job.js tick &`) | Prints `[1] + suspended (signal)` at once. The terminal does not change. After the `SIGCONT`, `jobs -l` shows `running`. | Prints `[1]+ Stopped` at the next prompt. The terminal does not change. After the `SIGCONT`, `jobs -l` still shows `Suspended (signal)`. | SKIP |
| 1c, 1d, 1e | The leader of a foreground job, for a short time | See [Short stops](#short-stops). | See [Short stops](#short-stops). | SKIP |
| 2a | The first process of a foreground pipeline (`node a \| node b`) | No change while `node b` runs. When the job ended, zsh printed a stale `suspended (signal)` line for `node a` (3 of 3 runs). | No change while `node b` runs. When the job ended, bash printed `[1]+ Stopped` in 1 of 4 runs. | SKIP |
| 2b | The last process of the pipeline | No change. | No change. | SKIP |
| 2c | All processes of the pipeline | As 1a. `jobs -l` shows `running` for both. | As 1a. `jobs -l` still shows `Suspended (signal)`. | SKIP |
| 2d | The first process, then `node b` ends during the stop | Takes the terminal when `node b` ends. Prints `suspended (signal)`. | Takes the terminal when `node b` ends. Prints `[1]+ Stopped`. | SKIP |
| 3 | A grandchild: the worker that a `node` job starts | No change. The terminal stays with the job. | No change. The terminal stays with the job. | STOP |
| 4 | `node` under `zsh -c`, `bash -c`, or `sh -c` with one command | The `-c` shell replaces itself with `node` through `exec`. `node` is the child of the interactive shell. Result as 1a. | Same as for zsh. | SKIP |
| 4-seq | `node` under `zsh -c`, `bash -c`, or `sh -c` with `node …; echo AFTER` | No `exec`. The `-c` shell is the child, and `node` is a grandchild. No change. The `-c` shell runs `echo AFTER` after `node` ends, not at the stop. | Same as for zsh. | STOP |

In case 4, the job text of the shell shows the `-c` command (for example
`zsh: suspended (signal)  sh -c 'node job.js tick …'`), but the stopped
process is `node`.

### Short stops

A short stop does not avoid the reaction. A stop gives a stop status to the
parent only while the process stays stopped. Thus the shell sees a short stop
if its `waitpid` call occurs during the stop.

| Stop | zsh plain | zsh tmux | zsh Zellij | bash plain | bash tmux | bash Zellij | bash 3.2 plain |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 1d: one `SIGSTOP` with a `SIGCONT` at once (10 trials) | 0 of 10 | 0 of 10 | 0 of 10 | 1 of 10 | 4 of 10 | 4 of 10 | 2 of 10 |
| 1e: one stop of about 10 ms (10 trials) | 10 of 10 | 10 of 10 | 10 of 10 | 10 of 10 | 10 of 10 | 10 of 10 | 10 of 10 |
| 1c: 20 stops with no delay, after one stop with no delay | Took the terminal | Took the terminal | Took the terminal | No change | Took the terminal | Took the terminal | Took the terminal |
| 1c: 5 stops of 50 ms, when the 20 stops gave no change | - | - | - | Took the terminal | - | - | - |

The count of case 1d changes between runs. An earlier run of bash 5.3 in the
plain pseudo-terminal gave 4 of 10.

### Case 5: tmux and Zellij

The driver ran cases 1a to 4-seq for zsh and for bash in each environment.
The results in tmux and in Zellij were the same as in the plain
pseudo-terminal, in each case. Only the counts of case 1d changed (see
[Short stops](#short-stops)).

| Environment | Parent of the interactive shell | Size of the pseudo-terminal |
| --- | --- | --- |
| Plain: `script -q /dev/null`, then `stty rows 40 cols 120` | `script` | 40 rows, 120 columns |
| tmux 3.8, a private server (`tmux -L <unique>`) | the tmux server | 40 rows, 120 columns |
| Zellij 0.46.1, a new pane in the session of the run | the Zellij server | 49 rows, 55 columns (from the layout) |

The multiplexer is not in the path of a job. The shell is the parent of the
job, and the multiplexer is the parent of the shell. Case 8 shows the one
difference: a pane that runs `node` with no shell.

### More cases

These cases look for the false positives and the false negatives of the rule.
The interactive shell was zsh and then bash, in the plain pseudo-terminal.

| Case | wb stops | Result | Rule | Verdict |
| --- | --- | --- | --- | --- |
| 6a, zsh | `node` under `zsh -c 'setopt monitor; node …; echo AFTER'` | `node` is in a new process group. No change. | SKIP | False positive |
| 6a, bash | `node` under `bash -c 'set -m; node …; echo AFTER'` | `bash -c` runs `echo AFTER` at once and exits. At its exit, it sends `SIGTERM` to the stopped `node`, which ends. The signal log of `job.js` shows the `SIGTERM`. | SKIP | Correct |
| 6b, zsh | `node` typed at an interactive zsh with `unsetopt monitor` | zsh prints a new prompt at once, with no message. `jobs -l` shows the job `running`. The job runs in the process group of the shell. | STOP | False negative |
| 6b, bash | `node` typed at an interactive bash with `set +m` | No change. | STOP | Correct |
| 6c | `node` in `echo $(node …)` at the prompt | `node` is a child of the shell, in the process group of the shell. No change. | STOP | Correct |
| 7 | `pnpm run t`, where `t` is `node job.js tick` | `pnpm` (the name of the binary) is the leader. `node` is its child. A stop of `node` gives no change. A stop of `pnpm` gives the result of 1a. | `pnpm`: SKIP. `node`: STOP. | Correct |
| 8 | `node` as the command of a pane, with no shell | tmux sends `SIGCONT` within 100 ms, also to the other processes of the group. Zellij and `script` do not react. | STOP | See false negative 3 |

### Evidence excerpts

The rows come from the probe. `tpgid` is the foreground process group of the
terminal, and `rule` is the verdict of the rule.

Case 1a, zsh, plain pseudo-terminal:

```text
  >>> SIGSTOP 50192
  --- 1a after SIGSTOP of the foreground leader
    terminal owner: shell
    zsh    pid=49976  ppid=49972  pgid=49976  stat=SRUN   tpgid=49976  flags=CONTROLT rule=STOP
      node   pid=50192  ppid=49976  pgid=50192  stat=SSTOP  tpgid=49976  flags=CONTROLT rule=SKIP
    screen, new lines:
    | zsh: suspended (signal)  node job.js tick w49958a1
    | WB$
  >>> SIGCONT 50192
  --- 1a after SIGCONT
    terminal owner: shell
    zsh    pid=49976  ppid=49972  pgid=49976  stat=SRUN   tpgid=49976  flags=CONTROLT rule=STOP
      node   pid=50192  ppid=49976  pgid=50192  stat=SRUN   tpgid=49976  flags=CONTROLT rule=SKIP
    screen, new lines:
    | w49958a1 3
  --- jobs -l
    | [1]  + 50192 running    node job.js tick w49958a1
```

Case 1a, bash 5.3, plain pseudo-terminal:

```text
  --- 1a after SIGSTOP of the foreground leader
    terminal owner: shell
    bash   pid=98159  ppid=98157  pgid=98159  stat=SRUN   tpgid=98159  flags=CONTROLT rule=STOP
      node   pid=98364  ppid=98159  pgid=98364  stat=SSTOP  tpgid=98159  flags=CONTROLT rule=SKIP
    screen, new lines:
    | [1]+  Stopped                    node job.js tick w98151a1
    | WB$
  >>> SIGCONT 98364
  --- 1a after SIGCONT
    terminal owner: shell
  --- jobs -l
    | [1]+ 98364 Suspended (signal): 17     node job.js tick w98151a1
```

Case 3, bash 5.3, plain pseudo-terminal:

```text
  --- 3 after SIGSTOP of the grandchild
    terminal owner: job (pgrp 20580)
    bash   pid=98159  ppid=98157  pgid=98159  stat=SRUN   tpgid=20580  flags=CONTROLT rule=STOP
      node   pid=20580  ppid=98159  pgid=20580  stat=SRUN   tpgid=20580  flags=CONTROLT rule=SKIP
        node   pid=20657  ppid=20580  pgid=20580  stat=SSTOP  tpgid=20580  flags=CONTROLT rule=STOP
    screen, new lines:
```

Case 4-seq with `sh -c`, bash 5.3 in tmux. The `sh -c` process has the name
`bash`:

```text
  --- 4shseq after SIGSTOP of the node process
    terminal owner: job (pgrp 50981)
    bash   pid=97690  ppid=97689  pgid=97690  stat=SRUN   tpgid=50981  flags=CONTROLT rule=STOP
      bash   pid=50981  ppid=97690  pgid=50981  stat=SRUN   tpgid=50981  flags=CONTROLT rule=SKIP
        node   pid=50987  ppid=50981  pgid=50981  stat=SSTOP  tpgid=50981  flags=CONTROLT rule=STOP
    screen, new lines:
  >>> SIGCONT 50987
  ...
  >>> SIGTERM 50987 (node only)
  --- 4shseq after node ends: the -c shell runs its second command
    | sh: line 1: 50987 Terminated: 15          node job.js tick w976864shseq
    | AFTER-w976864shseq
```

Case 8, the command of the pane is `node`:

```text
tmux pane: node   pid=54858  ppid=54843  pgid=54858  stat=SRUN  parent: tmux
  >>> SIGSTOP 54858
  after ~100 ms: node   pid=54858  ppid=54843  pgid=54858  stat=SRUN
Zellij pane: node   pid=57278  ppid=42617  pgid=57278  stat=SRUN  parent: /opt/homebrew/bin/zellij
  >>> SIGSTOP 57278
  after ~1000 ms: node   pid=57278  ppid=42617  pgid=57278  stat=SSTOP
```

## Steps to reproduce

### By hand

Use two terminals. Type the commands of terminal A in an interactive `zsh` or
`bash`, in a directory that holds `job.js` from the
[appendix](#appendix-the-harness). Find each PID with
`pgrep -f 'job.js .* <tag>$'` in terminal B. Use a new tag in each case.

| Case | Terminal A | Terminal B | Look for |
| --- | --- | --- | --- |
| 1a | `node job.js tick a1` | `kill -STOP <pid>`, then `kill -CONT <pid>` | A stop notice and a prompt in A. After the `SIGCONT`, the ticks continue over the prompt. Type `jobs -l`. |
| 1b | `node job.js tick b1 &` | `kill -STOP <pid>`, then `kill -CONT <pid>` | A stop notice (bash: at the next Enter). `jobs -l` after the `SIGCONT`. |
| 1d | `node job.js tick d1` | `kill -STOP <pid>; kill -CONT <pid>` in one command line | A prompt in A, in some trials. |
| 1e | `node job.js tick e1` | `kill -STOP <pid>; sleep 0.01; kill -CONT <pid>` | A prompt in A. |
| 2a | `node job.js tick p1 \| node job.js cat p2` | `kill -STOP` the `p1` process | No prompt in A. |
| 2b | Same pipeline | `kill -STOP` the `p2` process | No prompt in A. |
| 2c | Same pipeline | `kill -STOP` both processes | A stop notice and a prompt in A. |
| 2d | Same pipeline | `kill -STOP` the `p1` process, then `kill -TERM` the `p2` process | A stop notice and a prompt when `p2` ends. |
| 3 | `node job.js spawn g3` | `kill -STOP` the `g3-worker` process | No prompt in A. The ticks stop. |
| 4 | `sh -c 'node job.js tick c4'` (and `zsh -c`, `bash -c`) | `ps -o pid,ppid,pgid,comm -p <pid>`, then `kill -STOP <pid>` | The parent of `node` is the shell of A. A stop notice and a prompt in A. |
| 4-seq | `sh -c 'node job.js tick s4; echo AFTER'` | `kill -STOP <pid>` of `node` | No prompt in A, and no `AFTER` until `node` ends. |
| 5 | Do cases 1 to 4 in a tmux pane and in a Zellij pane | Same as cases 1 to 4 | The same results. |
| 6b | zsh: `unsetopt monitor`. bash: `set +m`. Then `node job.js tick m6` | `kill -STOP <pid>` | zsh: a new prompt with no notice. bash: no change. |
| 8 | `tmux new-session 'node job.js tick t8'` | `kill -STOP <pid>`, then `ps -o stat= -p <pid>` | tmux continues the process: `ps` shows no `T`. |

To read the foreground process group of the terminal, use
`ps -o pid,pgid,tpgid,stat,comm -t <tty>` in terminal B. In the `stat`
column, `+` marks the processes of the foreground process group, and `T`
marks a stopped process.

### With the harness

The harness in the [appendix](#appendix-the-harness) runs each case and
prints the evidence. It sends each signal from outside the shell, as wb does.

1. Make an empty directory. Write each file of the appendix into it.
2. Compile the probe: `cc -O2 -o probe probe.c`.
3. Change `SHELL_CMD` in `drive.zsh` if bash 5 is not at
   `/opt/homebrew/bin/bash`.
4. Run cases 1 to 4 in the plain pseudo-terminal:
   `zsh -f drive.zsh plain zsh`, `zsh -f drive.zsh plain bash`, and
   `zsh -f drive.zsh plain bash32`.
5. Run case 5: `zsh -f drive.zsh tmux zsh` and `zsh -f drive.zsh tmux bash`.
   Then, in a shell inside a Zellij session, `zsh -f drive.zsh zellij zsh` and
   `zsh -f drive.zsh zellij bash`. The Zellij driver opens a pane with no
   focus and closes it at the end.
6. Run the cases 6a, 6b, 6c, and 7:
   `zsh -f drive.zsh plain zsh 6a-zsh 6a-bash 6b 6c 7` and
   `zsh -f drive.zsh plain bash 6a-zsh 6a-bash 6b 6c 7`.
7. Run case 8 inside a Zellij session: `zsh -f pane-direct.zsh` and
   `zsh -f pane-group.zsh`.

A full run of `drive.zsh` takes about 4 minutes. Each test process exits after
25 s, and each test shell exits after 300 s at an idle prompt (`TMOUT`).

The plain driver feeds `script` through `cat`, because `script` refuses a
FIFO as its standard input. On a FIFO, `tcgetattr` gives `EOPNOTSUPP`, not
`ENOTTY`.

## Appendix: the harness

### probe.c

```c
// probe: print the data that wb can read for each process of a subtree.
//
//   probe tree <root-pid>   one line for the root and for each descendant
//
// Each line gives the fields of one proc_pidinfo(PROC_PIDT_SHORTBSDINFO) call
// (pid, ppid, pgid, status, comm, flags), the foreground process group of the
// controlling terminal (e_tpgid, from PROC_PIDTBSDINFO, for the evidence only),
// and the verdict of the candidate skip rule:
//
//   SKIP when the parent is a known shell and the process group of the
//   process differs from the process group of the parent.
#include <libproc.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/proc_info.h>

static const char *SHELLS[] = {"zsh",  "bash", "sh",   "dash", "ksh",    "mksh",
                               "oksh", "yash", "fish", "tcsh", "csh",    "nu",
                               "pwsh", "elvish", NULL};

static int short_info(pid_t pid, struct proc_bsdshortinfo *out) {
    return proc_pidinfo(pid, PROC_PIDT_SHORTBSDINFO, 0, out, sizeof *out) == (int)sizeof *out;
}

static const char *status_name(uint32_t s) {
    switch (s) {
    case 1: return "SIDL";
    case 2: return "SRUN";
    case 3: return "SSLEEP";
    case 4: return "SSTOP";
    case 5: return "SZOMB";
    default: return "?";
    }
}

static int is_shell(const char *comm) {
    for (int i = 0; SHELLS[i]; i++)
        if (strcmp(comm, SHELLS[i]) == 0) return 1;
    return 0;
}

static const char *verdict(const struct proc_bsdshortinfo *p) {
    struct proc_bsdshortinfo parent;
    if (!short_info((pid_t)p->pbsi_ppid, &parent)) return "STOP(no-parent)";
    if (is_shell(parent.pbsi_comm) && p->pbsi_pgid != parent.pbsi_pgid) return "SKIP";
    return "STOP";
}

static int tpgid(pid_t pid) {
    struct proc_bsdinfo b;
    if (proc_pidinfo(pid, PROC_PIDTBSDINFO, 0, &b, sizeof b) != (int)sizeof b) return -1;
    return (int)b.e_tpgid;
}

static void print_row(const struct proc_bsdshortinfo *p, int depth) {
    printf("%*s%-6s pid=%-6u ppid=%-6u pgid=%-6u stat=%-6s tpgid=%-6d flags=%s rule=%s\n",
           depth * 2, "", p->pbsi_comm, p->pbsi_pid, p->pbsi_ppid, p->pbsi_pgid,
           status_name(p->pbsi_status), tpgid((pid_t)p->pbsi_pid),
           (p->pbsi_flags & PROC_FLAG_CONTROLT) ? "CONTROLT" : "-", verdict(p));
}

static struct proc_bsdshortinfo *all;
static int count;

static void walk(pid_t pid, int depth) {
    for (int i = 0; i < count; i++)
        if ((pid_t)all[i].pbsi_pid == pid) print_row(&all[i], depth);
    for (int i = 0; i < count; i++)
        if ((pid_t)all[i].pbsi_ppid == pid && (pid_t)all[i].pbsi_pid != pid)
            walk((pid_t)all[i].pbsi_pid, depth + 1);
}

int main(int argc, char **argv) {
    if (argc != 3 || strcmp(argv[1], "tree") != 0) {
        fprintf(stderr, "usage: probe tree <root-pid>\n");
        return 2;
    }
    int n = proc_listallpids(NULL, 0);
    if (n <= 0) return 1;
    pid_t *pids = calloc((size_t)n * 2, sizeof *pids);
    n = proc_listallpids(pids, n * 2 * (int)sizeof *pids);
    all = calloc((size_t)n, sizeof *all);
    for (int i = 0; i < n; i++)
        if (pids[i] > 0 && short_info(pids[i], &all[count])) count++;
    walk((pid_t)atoi(argv[2]), 0);
    return 0;
}
```

The probe does not apply clauses A and B of the rule. Its `STOP(no-parent)`
verdict is the case that clause B skips.

### job.js

```js
// job.js MODE TAG: a test process for the wb spike. It exits on its own after
// LIFE_MS, thus no test process outlives the harness.
//
//   tick   print "TAG N" each second
//   cat    copy standard input to standard output, with the prefix "TAG| "
//   spawn  fork one child "job.js tick TAG-worker" and wait for it
const { spawn } = require("node:child_process");

const LIFE_MS = 25_000;
const TICK_MS = 1_000;
const [mode, tag] = process.argv.slice(2);

setTimeout(() => process.exit(0), LIFE_MS);

// With WB_SIGLOG set, write each SIGHUP and SIGTERM to that file, then exit as
// the default action does. The spike uses this to find why a stopped process
// disappears.
if (process.env.WB_SIGLOG) {
  for (const [signal, code] of [["SIGHUP", 129], ["SIGTERM", 143]]) {
    process.on(signal, () => {
      require("node:fs").appendFileSync(process.env.WB_SIGLOG, `${tag} pid=${process.pid} ${signal}\n`);
      process.exit(code);
    });
  }
}

if (mode === "tick") {
  let n = 0;
  setInterval(() => process.stdout.write(`${tag} ${++n}\n`), TICK_MS);
} else if (mode === "cat") {
  process.stdin.on("data", (chunk) => process.stdout.write(`${tag}| ${chunk}`));
} else if (mode === "spawn") {
  const child = spawn(process.execPath, [__filename, "tick", `${tag}-worker`], {
    stdio: "inherit",
  });
  child.on("exit", () => process.exit(0));
} else {
  process.stderr.write(`job.js: unknown mode ${mode}\n`);
  process.exit(2);
}
```

### package.json

Case 7 uses this file.

```json
{ "name": "wb-spike", "private": true, "scripts": { "t": "node job.js tick" } }
```

### drive.zsh

```zsh
#!/bin/zsh -f
# drive.zsh ENV SHELL [SCENARIO...]
#
# Runs the cases of the wb spike against one interactive shell with job
# control, and prints the evidence. Each kill comes from this script, outside
# the shell, as wb sends it.
#
#   ENV:   plain  - the shell in a pty of `script`, sized 40x120 with stty
#          tmux   - the shell in a pane of a private tmux server, 40x120
#          zellij - the shell in a new pane of the current Zellij session
#   SHELL: zsh | bash (Homebrew bash 5) | bash32 (/bin/bash 3.2)
#
# Each test process exits on its own after 25 s (job.js), and each shell exits
# after 300 s at an idle prompt (TMOUT).
set -u
HERE=${0:A:h}
ENV=$1 SH=$2
shift 2
SCENARIOS=(1a 1b 1c 1d 1e 2a 2b 2c 2d 3 4zsh 4bash 4sh 4zsh-seq 4bash-seq 4sh-seq)
(( $# )) && SCENARIOS=("$@")
RUN=w$$
SIGLOG=$HERE/siglog.$RUN
SHELL_ENV=(env TMOUT=300 BASH_SILENCE_DEPRECATION_WARNING=1 WB_SIGLOG=$SIGLOG)

case $SH in
  zsh) SHELL_CMD=(/bin/zsh -f -i) SETUP="PS1='WB\$ '; unsetopt prompt_sp" ;;
  bash) SHELL_CMD=(/opt/homebrew/bin/bash --noprofile --norc -i) SETUP="PS1='WB\$ '" ;;
  bash32) SHELL_CMD=(/bin/bash --noprofile --norc -i) SETUP="PS1='WB\$ '" ;;
  *) print -u2 "unknown shell $SH"; exit 2 ;;
esac

# --- the three drivers: start, send text, press Enter, dump the screen, stop
case $ENV in
  plain)
    FIFO=$HERE/in.$RUN LOG=$HERE/out.$RUN.log
    mkfifo $FIFO
    # script refuses a FIFO as standard input (tcgetattr gives EOPNOTSUPP),
    # but it takes a pipe, thus cat copies the FIFO into a pipe.
    timeout 600 cat $FIFO | timeout 600 script -q /dev/null /bin/zsh -fc \
      "stty rows 40 cols 120; exec ${(j: :)${(@q)SHELL_ENV}} ${(j: :)${(@q)SHELL_CMD}}" \
      >$LOG 2>&1 &
    SCRIPT_PID=$!
    exec 3>$FIFO
    send() { print -rn -- "$1" >&3 }
    enter() { print -rn -- $'\r' >&3 }
    dump() { perl -pe 's/\e\[[0-9;?]*[ -\/]*[@-~]//g; s/\e[()][0-9A-Za-z]//g; s/\e[=>]//g; s/\a//g; s/\r//g' $LOG }
    stop_env() { exec 3>&-; kill $SCRIPT_PID 2>/dev/null; rm -f $FIFO }
    ;;
  tmux)
    TSOCK=wb-spike-$RUN
    tmux -L $TSOCK -f /dev/null new-session -d -x 120 -y 40 -s s \
      "${(j: :)${(@q)SHELL_ENV}} ${(j: :)${(@q)SHELL_CMD}}"
    send() { tmux -L $TSOCK send-keys -t s -l -- "$1" }
    enter() { tmux -L $TSOCK send-keys -t s Enter }
    dump() { tmux -L $TSOCK capture-pane -p -J -S - -t s }
    stop_env() { tmux -L $TSOCK kill-server 2>/dev/null }
    ;;
  zellij)
    PANE=$(zellij run --no-focus --near-current-pane --close-on-exit --name wb-spike-$SH -- \
      $SHELL_ENV $SHELL_CMD)
    send() { zellij action write-chars -p $PANE -- "$1" }
    enter() { zellij action write -p $PANE 13 }
    dump() { zellij action dump-screen -f -p $PANE }
    stop_env() { zellij action close-pane -p $PANE 2>/dev/null }
    ;;
  *) print -u2 "unknown env $ENV"; exit 2 ;;
esac

# --- helpers
MARK=0
screen_lines() { dump | sed -e :a -e '/^[[:space:]]*$/{$d;N;ba' -e '}' }
new_screen() {
  local text n
  text=$(screen_lines)
  n=$(print -r -- "$text" | wc -l | tr -d ' ')
  print -r -- "$text" | tail -n +$((MARK + 1)) | sed 's/^/    | /'
  MARK=$n
}
wait_for() { local i; for i in {1..80}; do eval "$1" && return 0; sleep 0.1; done; print "    (timeout: $1)"; return 1 }
# pids of the node processes of a tag, newest last
job_pids() { pgrep -f -- "^([^ ]*/)?node .*job\\.js [a-z]+ $1\$" | paste -sd " " - }
tree() { $HERE/probe tree $SHELL_PID }
shell_pgid() { tree | head -1 | sed -E 's/.* pgid=([0-9]+).*/\1/' }
fg_pgrp() { tree | head -1 | sed -E 's/.* tpgid=([0-9]+).*/\1/' }
prompt_active() { [[ $(fg_pgrp) == $(shell_pgid) ]] }
run_cmd() { send "$1"; enter }
observe() {
  print -r -- "  --- $1"
  print -r -- "    terminal owner: $(if prompt_active; then print shell; else print "job (pgrp $(fg_pgrp))"; fi)"
  tree | sed 's/^/    /'
  print -r -- "    screen, new lines:"
  new_screen
}
# end a case: show the job table if the shell holds the terminal, then remove
# the test processes and wait for the prompt
finish() {
  local tag=$1 p
  if prompt_active; then
    run_cmd "jobs -l"; sleep 0.5
    print -r -- "  --- jobs -l"; new_screen
  fi
  for p in $(pgrep -f -- "job\\.js [a-z]+ $tag"); do kill -CONT $p; kill -TERM $p; done 2>/dev/null
  wait_for prompt_active >/dev/null
  sleep 0.3; enter; sleep 0.5
  print -r -- "  --- cleanup"; new_screen
}
stop_tag() { kill -STOP ${=1}; print -r -- "  >>> SIGSTOP $1" }
cont_tag() { kill -CONT ${=1}; print -r -- "  >>> SIGCONT $1" }

# --- the cases
case_1a() {  # SIGSTOP of the leader of a foreground job
  local tag=${RUN}a1 p
  run_cmd "node job.js tick $tag"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "1a before"
  stop_tag $p; sleep 1; observe "1a after SIGSTOP of the foreground leader"
  cont_tag $p; sleep 1.5; observe "1a after SIGCONT"
  finish $tag
}
case_1b() {  # SIGSTOP of the leader of a background job
  local tag=${RUN}b1 p
  run_cmd "node job.js tick $tag &"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "1b before"
  stop_tag $p; sleep 1; observe "1b after SIGSTOP of the background leader, no key"
  enter; sleep 0.5; observe "1b after Enter"
  cont_tag $p; sleep 1.5; observe "1b after SIGCONT, no key"
  enter; sleep 0.5; observe "1b after Enter"
  finish $tag
}
case_1c() {  # short stops of a foreground leader, as wb makes them
  local tag=${RUN}c1 p i
  run_cmd "node job.js tick $tag"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "1c before"
  kill -STOP ${=p}; kill -CONT ${=p}
  print -r -- "  >>> 1 x (SIGSTOP; SIGCONT), no delay"
  sleep 1; observe "1c after 1 short stop with no delay"
  if ! prompt_active; then
    for i in {1..20}; do kill -STOP ${=p}; kill -CONT ${=p}; done
    print -r -- "  >>> 20 x (SIGSTOP; SIGCONT) at once, no delay"
    sleep 1; observe "1c after 20 short stops with no delay"
  fi
  if ! prompt_active; then
    for i in {1..5}; do kill -STOP ${=p}; sleep 0.05; kill -CONT ${=p}; sleep 0.05; done
    print -r -- "  >>> 5 x (SIGSTOP; 50 ms; SIGCONT; 50 ms)"
    sleep 1; observe "1c after 5 stops of 50 ms"
  fi
  finish $tag
}
case_1d() {  # 10 trials of one short stop: how often does the shell see it?
  local tag p trial seen=0
  for trial in {1..10}; do
    tag=${RUN}d${trial}x
    run_cmd "node job.js tick $tag"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 0.5; p=$(job_pids $tag)
    kill -STOP ${=p}; kill -CONT ${=p}
    sleep 0.5
    if prompt_active; then seen=$((seen + 1)); fi
    for q in ${=p}; do kill -TERM $q; done
    wait_for prompt_active >/dev/null; sleep 0.3
  done
  print -r -- "  --- 1d: the shell took the terminal in $seen of 10 trials of one (SIGSTOP; SIGCONT) with no delay"
  enter; sleep 0.5; new_screen >/dev/null
}
case_1e() {  # 10 trials of one stop of about 10 ms
  local tag p trial seen=0
  for trial in {1..10}; do
    tag=${RUN}e${trial}x
    run_cmd "node job.js tick $tag"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 0.5; p=$(job_pids $tag)
    kill -STOP ${=p}; sleep 0.01; kill -CONT ${=p}
    sleep 0.5
    if prompt_active; then seen=$((seen + 1)); fi
    for q in ${=p}; do kill -TERM $q; done
    wait_for prompt_active >/dev/null; sleep 0.3
  done
  print -r -- "  --- 1e: the shell took the terminal in $seen of 10 trials of one (SIGSTOP; sleep 0.01; SIGCONT)"
  enter; sleep 0.5; new_screen >/dev/null
}
pipeline() {  # $1 = case name, $2 = which: first|last|all
  local tag=${RUN}$1 pa pb
  run_cmd "node job.js tick ${tag}a | node job.js cat ${tag}b"
  wait_for "[[ -n \$(job_pids ${tag}a) && -n \$(job_pids ${tag}b) ]]"; sleep 1.5
  pa=$(job_pids ${tag}a) pb=$(job_pids ${tag}b)
  observe "$1 before"
  case $2 in
    first) stop_tag $pa ;;
    last) stop_tag $pb ;;
    all) stop_tag "$pa $pb" ;;
  esac
  sleep 1; observe "$1 after SIGSTOP of the $2 process of the pipeline"
  cont_tag "$pa $pb"; sleep 1.5; observe "$1 after SIGCONT"
  finish $tag
}
case_2a() { pipeline 2a first }
case_2b() { pipeline 2b last }
case_2c() { pipeline 2c all }
case_2d() {  # SIGSTOP of the first process, then the last process ends
  local tag=${RUN}2d pa pb
  run_cmd "node job.js tick ${tag}a | node job.js cat ${tag}b"
  wait_for "[[ -n \$(job_pids ${tag}a) && -n \$(job_pids ${tag}b) ]]"; sleep 1.5
  pa=$(job_pids ${tag}a) pb=$(job_pids ${tag}b)
  observe "2d before"
  stop_tag $pa; sleep 1; observe "2d after SIGSTOP of the first process of the pipeline"
  kill -TERM ${=pb}; print -r -- "  >>> SIGTERM $pb (the last process ends)"
  sleep 1; observe "2d after the last process ends, the first process still stopped"
  cont_tag $pa; sleep 1.5; observe "2d after SIGCONT of the first process"
  finish $tag
}
case_3() {  # SIGSTOP of a grandchild of the shell
  local tag=${RUN}g3 w
  run_cmd "node job.js spawn $tag"; wait_for "[[ -n \$(job_pids ${tag}-worker) ]]"; sleep 1.5
  w=$(job_pids ${tag}-worker)
  observe "3 before"
  stop_tag $w; sleep 1; observe "3 after SIGSTOP of the grandchild"
  cont_tag $w; sleep 1.5; observe "3 after SIGCONT"
  finish $tag
}
dash_c() {  # $1 = case name, $2 = shell, $3 = seq (a second command after node) or empty
  local tag=${RUN}$1 p body
  body="node job.js tick $tag"
  [[ -n $3 ]] && body="$body; echo AFTER-$tag"
  run_cmd "$2 -c '$body'"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "$1 before"
  stop_tag $p; sleep 1; observe "$1 after SIGSTOP of the node process"
  cont_tag $p; sleep 1.5; observe "$1 after SIGCONT"
  if [[ -n $3 ]]; then
    kill -TERM ${=p}; print -r -- "  >>> SIGTERM $p (node only)"
    sleep 1; observe "$1 after node ends: the -c shell runs its second command"
  fi
  finish $tag
}
case_4zsh() { dash_c 4zsh zsh "" }
case_4bash() { dash_c 4bash bash "" }
case_4sh() { dash_c 4sh sh "" }
case_4zsh-seq() { dash_c 4zshseq zsh seq }
case_4bash-seq() { dash_c 4bashseq bash seq }
case_4sh-seq() { dash_c 4shseq sh seq }
monitor_c() {  # $1 = case name, $2 = shell: a NON-interactive shell with job control on
  local tag=${RUN}$1 p on
  [[ $2 == zsh ]] && on="setopt monitor" || on="set -m"
  run_cmd "$2 -c '$on; node job.js tick $tag; echo AFTER-$tag'"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "$1 before"
  stop_tag $p; sleep 1; observe "$1 after SIGSTOP of the node process"
  print -r -- "    signal log: $(cat $SIGLOG 2>/dev/null | grep -F $tag || print none)"
  cont_tag $p; sleep 1.5; observe "$1 after SIGCONT"
  finish $tag
}
case_6a-zsh() { monitor_c 6azsh zsh }
case_6a-bash() { monitor_c 6abash bash }
case_6b() {  # the interactive shell with job control off
  local tag=${RUN}6b p off on
  if [[ $SH == zsh ]]; then off="unsetopt monitor" on="setopt monitor"; else off="set +m" on="set -m"; fi
  run_cmd "$off"; sleep 0.5
  run_cmd "node job.js tick $tag"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "6b before (job control off)"
  stop_tag $p; sleep 1; observe "6b after SIGSTOP of the node process"
  cont_tag $p; sleep 1.5; observe "6b after SIGCONT"
  run_cmd "jobs -l"; sleep 0.5; observe "6b after typing jobs -l"
  kill -TERM ${=p}; sleep 1
  wait_for "[[ -z \$(job_pids $tag) ]]" >/dev/null
  run_cmd "$on"; sleep 0.5
  print -r -- "  --- 6b cleanup"; new_screen
}
case_6c() {  # a command substitution at the prompt
  local tag=${RUN}6c p
  run_cmd "echo \$(node job.js tick $tag)"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5; p=$(job_pids $tag)
  observe "6c before"
  stop_tag $p; sleep 1; observe "6c after SIGSTOP of the node process"
  cont_tag $p; sleep 1.5; observe "6c after SIGCONT"
  finish $tag
}
case_7() {  # pnpm run: the runner is the job leader, the script is a grandchild
  local tag=${RUN}p7 p r
  run_cmd "pnpm run --silent t $tag"; wait_for "[[ -n \$(job_pids $tag) ]]"; sleep 1.5
  p=$(job_pids $tag) r=$(pgrep -f -- "pnpm.* t $tag\$" | paste -sd " " -)
  observe "7 before"
  stop_tag $p; sleep 1; observe "7 after SIGSTOP of the script (node, a grandchild)"
  cont_tag $p; sleep 1.5; observe "7 after SIGCONT"
  stop_tag $r; sleep 1; observe "7 after SIGSTOP of the runner (pnpm, the child)"
  cont_tag $r; sleep 1.5; observe "7 after SIGCONT"
  kill -TERM ${=r} 2>/dev/null
  finish $tag
}

# --- main
zshexit() { pkill -f -- "job\\.js [a-z]+ $RUN" 2>/dev/null; stop_env }
sleep 1
run_cmd "$SETUP; cd ${(q)HERE}; stty size; echo \"\$ZSH_VERSION\$BASH_VERSION\"; echo WBPID=\$\$"
wait_for "dump | grep -q 'WBPID=[0-9]'"
SHELL_PID=$(dump | grep -oE 'WBPID=[0-9]+' | tail -1 | cut -d= -f2)
if [[ -z $SHELL_PID ]]; then print -u2 "no shell pid"; dump >&2; exit 1; fi
print -r -- "=== env=$ENV shell=$SH shell-pid=$SHELL_PID parent: $(ps -o comm= -p $(ps -o ppid= -p $SHELL_PID))"
new_screen
for s in $SCENARIOS; do
  print -r -- ""
  print -r -- "=== case $s"
  case_$s
done
run_cmd "exit"; sleep 0.5
```

The cleanup uses the `zshexit` hook, not `TRAPEXIT`. In this script, zsh ran
`TRAPEXIT` also when a forked subshell of a pipe exited, and that call stopped
`script` in the middle of a run.

### pane-direct.zsh

```zsh
#!/bin/zsh -f
# pane-direct.zsh: a node process that a terminal program starts with no shell
# between them. Does the parent react to a SIGSTOP of its child?
set -u
HERE=${0:A:h}
RUN=d$$

row() { $HERE/probe tree $1 | head -1 | sed -E 's/ +tpgid=.*//' }
parent_of() { ps -o comm= -p $(ps -o ppid= -p $1 | tr -d ' ') }
watch_stop() {  # $1 = label, $2 = pid
  local i
  print -r -- "$1: $(row $2)  parent: $(parent_of $2)"
  kill -STOP $2
  print -r -- "  >>> SIGSTOP $2"
  for i in 1 2 5 10; do
    sleep 0.1
    print -r -- "  after ~$((i * 100)) ms: $(row $2)"
  done
  kill -CONT $2
  print -r -- "  >>> SIGCONT $2"
}

# tmux: the pane command is node
tmux -L wb-direct-$RUN -f /dev/null new-session -d -x 120 -y 40 "node $HERE/job.js tick ${RUN}t"
sleep 1.5
watch_stop "tmux pane" $(pgrep -f -- "^([^ ]*/)?node .*job\\.js tick ${RUN}t\$")
tmux -L wb-direct-$RUN kill-server

# Zellij: the pane command is node
pane=$(zellij run --no-focus --near-current-pane --close-on-exit --name wb-direct -- node $HERE/job.js tick ${RUN}z)
sleep 1.5
watch_stop "Zellij pane" $(pgrep -f -- "^([^ ]*/)?node .*job\\.js tick ${RUN}z\$")
zellij action close-pane -p $pane

# script: the pty command is node
timeout 60 script -q /dev/null node $HERE/job.js tick ${RUN}s </dev/null >/dev/null 2>&1 &
sleep 1.5
watch_stop "script pty" $(pgrep -f -- "^([^ ]*/)?node .*job\\.js tick ${RUN}s\$")
pkill -f -- "job\\.js tick ${RUN}"
```

### pane-group.zsh

```zsh
#!/bin/zsh -f
# pane-group.zsh: the pane process of tmux and its worker share one process
# group. Stop the worker first, then the pane process, and watch both.
set -u
HERE=${0:A:h}; RUN=g$$
row() { $HERE/probe tree $1 | head -1 | sed -E 's/ +tpgid=.*//' }
tmux -L wb-group-$RUN -f /dev/null new-session -d -x 120 -y 40 "node $HERE/job.js spawn ${RUN}"
sleep 1.5
leader=$(pgrep -f -- "^([^ ]*/)?node .*job\\.js spawn ${RUN}\$")
worker=$(pgrep -f -- "^([^ ]*/)?node .*job\\.js tick ${RUN}-worker\$")
kill -STOP $worker; print ">>> SIGSTOP worker $worker"; sleep 0.5
print "  worker: $(row $worker)"
kill -STOP $leader; print ">>> SIGSTOP pane process $leader"; sleep 0.5
print "  leader: $(row $leader)"
print "  worker: $(row $worker)"
kill -CONT $worker $leader 2>/dev/null
tmux -L wb-group-$RUN kill-server
```

Its output on 2026-12-02. The worker was stopped before the stop of the pane
process, and it runs after tmux continued the group:

```text
>>> SIGSTOP worker 62146
  worker: node   pid=62146  ppid=62108  pgid=62108  stat=SSTOP
>>> SIGSTOP pane process 62108
  leader: node   pid=62108  ppid=62106  pgid=62108  stat=SRUN
  worker: node   pid=62146  ppid=62108  pgid=62108  stat=SRUN
```
