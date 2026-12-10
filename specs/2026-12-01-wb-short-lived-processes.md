# wb: the CPU of short-lived processes that wb misses

Spike for issue #885. The runs occurred on 2026-12-10, on a Mac with an Apple
M4 Pro. This file gives:

- the count and the lifetimes of the processes of real test runs
- the true CPU use of the group, against the limit and against the use that wb
  measured
- the CPU use of wb itself
- the decision about issue #886

The spike adds no code to the workspace. Its scripts are in the
[appendix](#appendix-the-harness).

## Summary

- **Issue #886 is not necessary.** When wb held the group at its limit, the
  true use was at most 1.08 times the limit in a vitest run, and at most 1.01
  times the limit in a jest run. Issue #885 makes the fix necessary above 1.10
  times the limit.
- **A vitest run starts many short node processes. A jest run does not.** The
  vitest run of `@megarepo/review-tools` started 3,101 node processes in
  260 s. The tests started 3,046 of them, with a median life of 151 ms. The
  jest run of `langchain-core` started 8 node processes with no wb, and 9 under
  wb. Each one lived for the whole run.
- **wb loses about 3 to 7 ms of CPU for each member that ends while wb limits
  the group.** The error is thus the count of members that end each second,
  times that loss. In the vitest run under the limit, 7.2 members ended each
  second.
- **The error has a bound.** Under a limit, members end at most as fast as the
  limit lets them use their CPU. Thus the error is at most the loss for each
  member, divided by the CPU of each member. A node process uses at least
  61 ms of CPU on this Mac. A synthetic group that only started and ended node
  used 1.085 to 1.094 times the limit over the whole run. That is 1.09 to 1.11
  times the use that wb measured.
- **wb itself uses about 6 million instructions for each scan.** With 1,400
  processes on the Mac, that is 7% of one core at 3.8 GHz, and about 20% of one
  core when macOS runs wb at 1.7 GHz. In the vitest run, wb used more CPU (31 s)
  than it missed (7 to 21 s).

## How wb misses CPU

wb reads the CPU time of each member at each scan, each 10 ms (`SCAN_PERIOD` in
`src/wb/src/scan.rs`). The meter in `src/wb/src/meter.rs` adds the difference
since the last scan. A process that started after wb counts all of its CPU
time at its first scan, thus a short process does not hide its start.

A process that ends takes with it the CPU time that it used after the last
scan. wb cannot read a zombie: `proc_pidinfo(PROC_PIDTASKALLINFO)` fails for a
zombie, and only `proc_pid_rusage` gives its final CPU time. A process that
starts and ends between two scans also takes all of its CPU time with it.

- **With no limit**, the loss is the CPU that the process used after the last
  scan. On average, that is the CPU of half a scan period.
- **Under the limit**, the group runs in bursts. At a scan, wb sends `SIGCONT`,
  and the group runs until the next scan. When the budget is below zero at that
  scan, wb sends `SIGSTOP`. A process that ends in a burst thus takes all the
  CPU of its last burst with it. The exit is at a uniform time `t` in the
  burst, thus the mean loss is the CPU of 5 ms. The grid of the scanner of this
  spike is a 10 ms scan that is not aligned with the bursts. It sees the
  smaller loss `min(u, t)`, with a mean of 3.3 ms. The loss under the limit is
  thus about 1.5 times what the grid shows.

The error of the group is thus:

```text
error = (members that end each second) × (loss for each member) / limit
```

Under a limit, the group uses at most the limit. Thus members end at most
`limit / (CPU of each member)` times each second, and the error is at most
`(loss for each member) / (CPU of each member)`. The loss does not depend on
the limit, thus this bound holds at each limit.

## The group of the spike

Decision D-885-1 asked for a group that holds only the test run. The spike
thus limits `wbnode`, a hard link of the node binary of Homebrew
(`/opt/homebrew/Cellar/node/26.14.0_2/bin/node`). Each process of the link has
the name `wbnode`. Node gives the link as `process.execPath`. Thus each child
that node starts with `process.execPath` is also a `wbnode`, for example the
forks of vitest, the workers of jest, and each script that a test starts. The
binary loads `libnode.147.dylib` through `@loader_path/../lib`, thus a hard
link of that library goes into `lib/` beside `bin/`.

The `wbnode` group differs from the `node` group of `wb node -c 1` in two ways:

1. The `node` group also holds each other node process of the user. On this
   Mac, these were two idle node processes of another worktree. A user who
   starts the tests with `pnpm test` also adds `pnpm`, which is a node script.
   These processes live long, thus wb counts all of their CPU. They share the
   budget with the tests, and they add no loss.
2. A test that starts `node` by name, for example `spawn('node', …)` or a
   script with `#!/usr/bin/env node`, adds a member only to the `node` group.
   The vitest run started no process with the name `node`, thus its `wbnode`
   group held each node process of the run.

The loss for each member that ends is the same in both groups. For a run that
starts no process with the name `node`, such as this vitest run, the error of
the `node` group is thus at most the error of the `wbnode` group. A run that
starts `node` by name has members that end only in the `node` group, thus that
group can have the larger error. The bound in
[How wb misses CPU](#how-wb-misses-cpu) covers the `node` group in each case,
because a node process uses at least 61 ms of CPU, whatever its name.

## Method

| Item | Version |
| --- | --- |
| Mac | Apple M4 Pro, 14 cores (10 performance, 4 efficiency), 64 GB |
| macOS | 27.2 (Darwin 27.2.0, build 26B123) |
| Load | About 1,400 processes. Background daemons (Backblaze, Spotlight, `cloudd`) kept the load average between 7 and 37 |
| wb | 0.1.0 (`f50abcd`, clean), `cargo build --release` |
| node | 26.14.0 (Homebrew) |
| vitest | `megarepo` at `755b7c85a5`, a clone in `/tmp`. `typescript/packages/review-tools`, vitest 4.1.11, the pool `forks`, at most 8 workers |
| jest | `langchainjs` at `06f4de8a37`. `langchain-core`, jest 29.7.0 with `@swc/jest` 0.2.29, the flags of its `test` script (`--maxWorkers=50%`, which is 7) and `--ci` |

Each run had three parts:

- **`spike-scan`** starts the command. Each 1 ms, it walks the tree of the
  command, and reads each process with `proc_pidinfo(PROC_PIDTASKALLINFO)`,
  the same counters as wb. When that read fails, `proc_pid_rusage` reads the
  zombie. That read gives the final CPU time and the exact lifetime
  (`ri_proc_exit_abstime` − `ri_proc_start_abstime`). Each 10th scan also keeps
  the CPU time of each process, thus the record shows what a 10 ms scan saw
  last. `spike-scan` runs at the QoS class `USER_INTERACTIVE`, as wb does. Its
  mean period was 1.00 to 1.02 ms.
- **`/usr/bin/time -l`** runs the test command under `spike-scan`. It gives the
  user time and the system time of all reaped children.
- **wb** ran in each run "under wb" as `wb wbnode -c 1`. It ran under `script`
  with `COLUMNS=250`, thus it wrote its status line each second, and under
  `/usr/bin/time -l`, which gives its own CPU. `--state-dir` kept its run file
  out of the ledger of the user, and `--exit-after 3600` gave it a bound.

The analysis uses these values:

- **The use that wb measured** is the sum of the cores of the status lines.
  Each window is a little longer than 1 s, thus the sum is up to 1% low. Each
  ratio below gives the range for a window of 1.00 s to 1.01 s.
- **The true CPU of the group** has three values. The low value is the sum of
  the final CPU time of each member that the scanner read. The high value is
  the total of `time -l`, minus the CPU of each named process that is not a
  member, and minus the CPU of each process with no name.
  The best value adds two parts to the low value:
  - for each member with no zombie read, the mean tail of the zombie reads of
    its name
  - a share of the CPU that the scanner did not see
- **A member** is a `wbnode` that clause C of the skip rule of wb does not
  skip. 6 `wbnode` processes of the vitest run were children of `bash` in
  another process group, thus they are not members.

Two traps changed the method:

- `/usr/bin/time` of macOS 27.2 gives a wrong real time after its child gets
  `SIGSTOP` and `SIGCONT`. For a process that used 2.00 s of CPU in about 3 s,
  with five stops, it gave `0.52 real`. The user time and the system time stay
  correct. The wall time thus comes from the clock of `spike-scan`, which reaps
  `/usr/bin/time`.
- `spike-scan` itself used 0.26 cores in the vitest runs, and 0.4 cores in the
  jest runs. It is not a member, but it adds load to the Mac.

## Results

### The processes of each run (criterion 1)

The lifetimes are p10 / p50 / p90 / max. The CPU is user time and system time
together.

**vitest, no wb.** 259.9 s. 54 test files, 2,252 tests, each one passed.

| Processes | Count | Lifetime | CPU |
| --- | --- | --- | --- |
| `wbnode`: the runner | 1 | 259.9 s | 2.1 s |
| `wbnode`: children of the runner | 54 | 192.9 ms / 3.9 s / 59.7 s / 259.5 s | 33.2 s |
| `wbnode`: started by the tests | 3,046 | 91.7 ms / 151.3 ms / 363.5 ms / 7.1 s | 409.5 s |
| `wbnode`: spawn transients | 1,718 | 0.1 ms / 1.1 ms / 3.7 ms / 9.9 ms | 0.0 s |
| `git` | 33,572 | 4.0 ms / 11.4 ms / 39.3 ms / 5.0 s | 241.2 s |
| no name | 4,992 | 0.1 ms / 0.5 ms / 2.2 ms / 16.2 ms | 0.1 s |
| `bash` | 341 | 5.1 ms / 23.2 ms / 267.7 ms / 10.4 s | 1.1 s |
| each other program | 371 | 1.9 ms / 9.4 ms / 125.3 ms / 10.4 s | 1.5 s |

**vitest, under wb.** 427.5 s. 10 of the 2,252 tests failed (see
[Observations](#observations-outside-the-question)).

| Processes | Count | Lifetime | CPU |
| --- | --- | --- | --- |
| `wbnode`: the runner | 1 | 427.5 s | 2.0 s |
| `wbnode`: children of the runner | 54 | 1.3 s / 12.2 s / 165.0 s / 427.3 s | 29.9 s |
| `wbnode`: started by the tests | 3,017 | 91.5 ms / 599.7 ms / 1.1 s / 20.8 s | 369.9 s |
| `wbnode`: spawn transients | 364 | 0.1 ms / 0.1 ms / 0.9 ms / 7.6 ms | 0.0 s |
| `git` | 33,582 | 3.9 ms / 6.5 ms / 16.6 ms / 5.0 s | 197.0 s |
| no name | 1,583 | 0.1 ms / 0.1 ms / 0.4 ms / 6.5 ms | 0.0 s |
| `bash` | 782 | 3.7 ms / 6.6 ms / 46.7 ms / 9.0 s | 2.4 s |
| each other program | 818 | 1.9 ms / 8.2 ms / 16.9 ms / 20.1 s | 2.2 s |

**jest.** 53 suites, 426 tests. The same 2 tests of
`src/runnables/tests/runnable.test.ts` failed in each run, because this copy of
`langchainjs` is older than node 26.

| Run | Processes | Count | Lifetime | CPU |
| --- | --- | --- | --- | --- |
| no wb, 17.6 s | `wbnode`: the runner | 1 | 17.5 s | 0.5 s |
| no wb, 17.6 s | `wbnode`: children of the runner | 7 | 17.0 s each | 15.9 s |
| under wb, 21.2 s | `wbnode`: the runner | 1 | 21.1 s | 0.4 s |
| under wb, 21.2 s | `wbnode`: children of the runner | 8 | 20.8 s each | 13.8 s |

- The children of the vitest runner are its forks: one for each of the 54 test
  files. The tests started the other `wbnode` processes with
  `process.execPath`.
- The jest runner had 7 children with no wb, which `--maxWorkers=50%` gives
  on 14 cores. Under wb, it had 8. Each of the 8 lived for the whole run, thus
  none of them replaced a child that ended. The spike did not find the cause
  of the eighth child.
- A spawn transient is a child between `posix_spawn` and the end of its
  `exec`. It still has the name of its parent, and it lives less than 10 ms.
  The transients used 5 ms of CPU together. Most of them became `git`.
- A process with no name is a process that only a zombie read saw, because
  macOS gives no name for a zombie. These processes lived at most 16.2 ms, and
  they used 0.1 s together.
- Under the limit, the processes that the tests started lived 4 times longer
  (median 600 ms against 151 ms), because wb held them stopped. Their count did
  not change much: 3,017 against 3,046.
- **The programs that are not node.** In the vitest run with no wb, `git` used
  241.2 s of the 706.7 s of the run (34%). Each other program that is not node
  used 2.7 s together. No `esbuild` ran, because vitest 4.1 with vite 8 does its
  transforms in process. The jest run started no program that is not node.

### True use, the limit, and the use that wb measured (criterion 2)

| Run | Wall | True CPU of the group (low / best / high) | wb measured | True / measured | True use over the run | Use that wb measured in the windows where it stopped the group |
| --- | --- | --- | --- | --- | --- | --- |
| vitest under wb | 427.5 s | 400.8 / 403.4 / 411.5 s | 390.1 s | 1.02 to 1.05 (best 1.02 to 1.03) | 0.94 to 0.96 cores | 1.000 cores, in 279 of 426 windows |
| jest under wb | 21.2 s | 14.2 s | 14.1 s | 1.00 to 1.01 | 0.67 cores | 0.992 cores, in 14 of 23 windows |

- **In the windows where wb stopped the group, wb held its measured use at the
  limit.** No measurement gives the true use in those windows alone, because
  the spike did not map the exit of each member onto the windows of wb. Two
  values bound it:
  - **At most 1.08 times the limit for vitest, and 1.01 for jest.** This bound
    puts all the CPU that wb missed in the run into those windows: up to 21.3 s
    in 279 windows for vitest, and 0.16 s in 14 windows for jest. It needs no
    assumption about when the members ended. With the best value of the true
    CPU, the bound for vitest is 1.05.
  - **1.02 to 1.05 times the limit for vitest, and 0.99 to 1.00 for jest,** if
    members ended and lost CPU at the same rate in those windows as over the
    whole run. These values apply the ratio of true to measured of the whole
    run to the use that wb measured in those windows.
- With no wb, the vitest group used 1.74 cores (the best value, 451.8 s in
  259.9 s), thus its use was above the limit of 1 core. Over the whole run
  under wb, the true use was below the limit, because the group often waited
  for `git` children, which are not members.
- With no wb, the jest group used 0.94 cores, thus wb stopped it in only 14
  windows. The jest members end only at the end of the run, thus jest has
  almost no loss. Its ratio is inside the error of the method.
- In the vitest run under wb, 3,065 members ended in 427.5 s, which is 7.2 each
  second. These are the 54 children of the runner and the 3,017 processes that
  the tests started, less the 6 that are not members. The loss for each was
  2.2 to 7.0 ms, with a best value of 3.1 to 4.3 ms. The 10 ms grid of the
  scanner saw 1.50% of the member CPU after the last grid read. With the
  factor 1.5 of the burst model, that is 2.3%. The best measured value is 2.4%
  to 3.4%.

### Worst case: a group that only starts node

`storm.js` starts 8 loops. Each loop starts `wbnode -e 0`, waits for it, and
starts the next one. With no wb, 2,429 such processes ran in 20.3 s, each with
a median life of 62.9 ms and 61 ms of CPU.

| Run | Members that ended | CPU of each | True / measured | True use over the run | Loss for each member |
| --- | --- | --- | --- | --- | --- |
| under wb | 696 in 40.7 s | 62 ms | 1.09 to 1.11 | 1.085 to 1.094 cores | 5.2 to 6.3 ms |
| under wb with `--allow-system` | 499 in 41.0 s | 85 ms | 1.07 to 1.09 | 1.057 to 1.065 cores | 5.7 to 7.1 ms |

- The loss for each member is near 6 ms, at the top of the range of the vitest
  run. It is the CPU of the last burst of each process.
- The relative error is that loss divided by the CPU of each member: 6 ms of
  61 ms is 10%. That is the bound for node processes on this Mac.
- In the first run, wb skipped 63 spawn transients for the rule of the code
  signature (see [Observations](#observations-outside-the-question)).
  `--allow-system` lifts that rule. The loss for each member did not decrease,
  thus those skips add no loss that this spike can measure. With
  `--allow-system`, each process used more CPU (85 ms against 62 ms). The spike
  did not find the cause.

### The CPU use of wb itself (criterion 2)

| Run | Wall | User + system | Of one core | Clock | Instructions for each scan |
| --- | --- | --- | --- | --- | --- |
| no member, 3 runs | 20.0 s each | 3.84 to 4.15 s | 19.2% to 20.7% | 1.65 to 1.89 GHz | 5.9 million |
| vitest under wb | 429.6 s | 31.0 s | 7.2% | 3.80 GHz | 6.1 million |
| jest under wb | 23.2 s | 2.8 s | 12.1% | 2.51 GHz | 6.1 million |
| storm under wb | 42.7 s | 3.9 s | 9.0% | 3.30 GHz | 6.3 million |
| storm under wb with `--allow-system` | 43.0 s | 4.1 s | 9.6% | 2.75 GHz | 6.2 million |

- The work of each scan does not change: about 6 million instructions, and 70%
  of the CPU time is system time. Each scan reads each of the 1,400 processes
  of the Mac.
- The CPU time changes with the clock of the core. When the Mac has little
  work for wb, macOS runs wb at a low clock, and the same scan costs 3 times
  more CPU time.
- wb thus costs 0.07 to 0.21 cores on this Mac. In the vitest run, wb used
  31.0 s, and it missed 7 to 21 s.

## Decision: issue #886 is not necessary

Issue #885 makes issue #886 necessary when the true use is more than 10% above
the limit.

- In the real test runs, the true use in the windows where wb held the group
  at the limit was at most 8% above the limit for vitest, and at most 1% above
  the limit for jest. If members ended at the same rate in those windows as
  over the whole run, it was 2% to 5% above the limit for vitest. Over the
  whole runs, the true use was below the limit.
- Only a group that does nothing but start node gets near 10%. Its true use
  was 1.085 to 1.094 times the limit, which is 8.5% to 9.4% above the limit.
  Against the use that wb measured, the ratio was 1.09 to 1.11, but the
  threshold is against the limit. The bound in
  [How wb misses CPU](#how-wb-misses-cpu) shows that a group of node processes
  cannot get much higher, at any limit.
- In the vitest run, the CPU that wb missed was smaller than the CPU of wb
  itself.

If a later workload gets above the threshold, a fix must recover the CPU of the
last burst of each member that ends. Issue #885 gives one design: the parent of
a member gets the CPU time of a reaped child in `ri_child_user_time` and
`ri_child_system_time` (`RUSAGE_INFO_V2` or later). This spike read
`proc_pid_rusage` with `RUSAGE_INFO_V4` on this Mac, also for a zombie, but it
did not do a test of the child times.

## Observations outside the question

1. In the vitest run, wb wrote 249 lines `wb: skipped pid N (wbnode): wb
   cannot read its code signature, thus wb limits it only with --allow-system`
   and 34 lines `wb: skipped pid N (wbnode): an Apple platform binary, which wb
   limits only with --allow-system`. Each line is about a spawn transient. The
   lines give the user no information, and they can hide a real skip.
2. `/usr/bin/time` gives a wrong real time after its child gets `SIGSTOP` and
   `SIGCONT` (see [Method](#method)). A person who does a check of wb with
   `/usr/bin/time` gets a wrong use.
3. Under the limit, 10 vitest tests failed, in `tools/pane-state.test.ts` and
   `tools/review-loop-pane-state.test.ts`. These tests measure time, and they
   passed with no limit.

## Steps to reproduce

1. On a Mac, make the directory `/tmp/wb-spike-885`. Write each file of the
   [appendix](#appendix-the-harness) into it.
2. Build wb at the commit of the spike:

   ```bash
   W=/tmp/wb-spike-885
   git clone https://github.com/timmattison/tools $W/tools
   git -C $W/tools checkout f50abcd7e
   (cd $W/tools && CARGO_TARGET_DIR=$W/target cargo build --release --locked -p wb)
   ```

3. Make the hard links. The links and the node binary must be on the same
   volume.

   ```bash
   N=$(dirname "$(dirname "$(realpath "$(command -v node)")")")
   mkdir -p $W/bin $W/lib
   ln $N/bin/node $W/bin/wbnode
   ln $N/lib/libnode.*.dylib $W/lib/
   $W/bin/wbnode -p process.execPath
   ```

4. Compile the scanner: `clang -O2 -Wall -Wextra -o $W/spike-scan $W/spike-scan.c`.
5. Clone the megarepo into `$W/megarepo` at `755b7c85a5`. If the source is on
   another volume, give `--no-hardlinks` to `git clone`. Then install the
   packages of `review-tools`:

   ```bash
   cd $W/megarepo
   pnpm install --prefer-offline --frozen-lockfile --filter "@megarepo/review-tools..."
   ```

6. Clone `langchainjs` into `$W/langchainjs` at `06f4de8a37`. Its lock file
   gives jest 29.7.0 and `@swc/jest` 0.2.29. The copy of the spike was at that
   commit, with local changes to `examples/package.json` and `yarn.lock`. The
   repository holds its own Yarn 3.5.1, thus no global `yarn` is necessary.
   Install the packages of `langchain-core`, then point `JEST_DIR` in `run.zsh`
   at the copy:

   ```bash
   git clone https://github.com/langchain-ai/langchainjs $W/langchainjs
   git -C $W/langchainjs checkout 06f4de8a37
   (cd $W/langchainjs && node .yarn/releases/yarn-3.5.1.cjs workspaces focus @langchain/core)
   sed -i '' "s|^JEST_DIR=.*|JEST_DIR=$W/langchainjs/langchain-core|" $W/run.zsh
   ```

7. Run each case. All of the cases take about 20 minutes. wb limits only the
   processes with the name `wbnode`, and each wb ends by itself after its
   `--exit-after`.

   ```bash
   zsh -f $W/run.zsh idle vitest-base vitest-limit jest-warm jest-base \
     jest-limit storm-base storm-limit storm-allow
   ```

   The table of the CPU use of wb gives 3 idle runs. Each idle run writes over
   `runs/idle.wb.log`, thus keep the file before each of the 2 more runs:

   ```bash
   for i in 1 2; do
     mv $W/runs/idle.wb.log $W/runs/idle-$i.wb.log
     zsh -f $W/run.zsh idle
   done
   ```

8. Analyze each case with node 22.18 or later. Give the `.wb.log` file only for
   a case under wb. An idle run has no scanner record. The end of its
   `.wb.log` holds the output of `/usr/bin/time -l` for wb: the CPU time, the
   `instructions retired`, and the `cycles elapsed`.

   ```bash
   cd $W/runs
   node ../analyze.ts vitest-limit.tsv vitest-limit.err wbnode vitest-limit.wb.log
   node ../categories.ts vitest-limit.tsv
   ```

## Appendix: the harness

The files are the harness of the spike, not code of the workspace. Each one
works from `/tmp/wb-spike-885`.

### spike-scan.c

The scanner. It starts the command, and reads the tree of the command each 1 ms.

```c
// spike-scan: the temporary scanner of the spike of issue #885 (wb).
//
// Starts a command, and reads each process of the tree of that command each
// PERIOD microseconds, until the command ends. It reads the same counters as
// wb: proc_pidinfo(PROC_PIDTASKALLINFO), pti_total_user + pti_total_system.
// Each GRID-th scan also keeps the CPU time of the process, so that the
// result shows what a scanner of GRID * PERIOD microseconds saw last.
//
// Usage: spike-scan <out.tsv> <period_us> <grid> -- <command> [args...]
//
// The TSV has one row for each process (pid, start time). The summary goes to
// the standard error, with the prefix "spike-scan:".

#include <errno.h>
#include <libproc.h>
#include <mach/mach_time.h>
#include <pthread.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/proc_info.h>
#include <sys/resource.h>
#include <sys/time.h>
#include <sys/wait.h>
#include <time.h>
#include <unistd.h>

#define MAX_PID 100000
#define MAX_KIDS 4096
#define MAX_QUEUE 16384

typedef struct {
  int pid;
  int ppid;
  int pgid;
  char comm[MAXCOMLEN + 1];
  char name[2 * MAXCOMLEN + 1];
  uint64_t start_us;
  uint64_t first_seen_us;
  uint64_t last_seen_us;
  uint64_t cpu_first_ns;
  uint64_t cpu_last_ns;
  int64_t cpu_grid_ns;   // -1: no grid scan read the process
  int64_t zombie_cpu_ns; // -1: no scan read the process as a zombie
  int64_t zombie_life_us; // -1: no zombie read. Else the exact lifetime.
  uint64_t zombie_start_abs; // ri_proc_start_abstime of the zombie read
  uint64_t samples;
} rec_t;

static rec_t *recs;
static size_t nrecs;
static size_t caprecs;
static size_t latest[MAX_PID]; // index + 1 of the last record of a pid
static mach_timebase_info_data_t timebase;
static int queue[MAX_QUEUE];
static int queue_parent[MAX_QUEUE];
static int kids[MAX_KIDS];
static uint64_t queue_overflows;

static uint64_t ticks_ns(uint64_t ticks) {
  return ticks * timebase.numer / timebase.denom;
}

static uint64_t wall_us(void) {
  struct timeval tv;
  gettimeofday(&tv, NULL);
  return (uint64_t)tv.tv_sec * 1000000u + (uint64_t)tv.tv_usec;
}

static uint64_t mono_ns(void) { return clock_gettime_nsec_np(CLOCK_UPTIME_RAW); }

static rec_t *new_rec(int pid) {
  if (nrecs == caprecs) {
    caprecs = caprecs ? caprecs * 2 : 4096;
    recs = realloc(recs, caprecs * sizeof *recs);
    if (!recs) {
      perror("spike-scan: realloc");
      exit(70);
    }
  }
  rec_t *r = &recs[nrecs++];
  memset(r, 0, sizeof *r);
  r->pid = pid;
  r->cpu_grid_ns = -1;
  r->zombie_cpu_ns = -1;
  r->zombie_life_us = -1;
  latest[pid] = nrecs;
  return r;
}

static void read_one(int pid, int parent, int grid) {
  if (pid <= 0 || pid >= MAX_PID) {
    return;
  }
  uint64_t now = wall_us();
  struct proc_taskallinfo info;
  int n = proc_pidinfo(pid, PROC_PIDTASKALLINFO, 0, &info, sizeof info);
  if (n == (int)sizeof info) {
    uint64_t start = (uint64_t)info.pbsd.pbi_start_tvsec * 1000000u +
                     (uint64_t)info.pbsd.pbi_start_tvusec;
    uint64_t cpu = ticks_ns(info.ptinfo.pti_total_user + info.ptinfo.pti_total_system);
    rec_t *r = latest[pid] ? &recs[latest[pid] - 1] : NULL;
    if (!r || r->start_us != start) {
      r = new_rec(pid);
      r->start_us = start;
      r->first_seen_us = now;
      r->cpu_first_ns = cpu;
    }
    // The name changes at exec. Keep the last one.
    memcpy(r->comm, info.pbsd.pbi_comm, MAXCOMLEN);
    memcpy(r->name, info.pbsd.pbi_name, 2 * MAXCOMLEN);
    r->ppid = (int)info.pbsd.pbi_ppid;
    r->pgid = (int)info.pbsd.pbi_pgid;
    r->last_seen_us = now;
    if (cpu > r->cpu_last_ns) {
      r->cpu_last_ns = cpu;
    }
    r->samples++;
    if (grid) {
      r->cpu_grid_ns = (int64_t)r->cpu_last_ns;
    }
    return;
  }
  // No task: the process ended. A zombie still gives its final use.
  struct rusage_info_v4 ru;
  if (proc_pid_rusage(pid, RUSAGE_INFO_V4, (rusage_info_t *)&ru) == 0 &&
      ru.ri_proc_exit_abstime != 0) {
    rec_t *r = latest[pid] ? &recs[latest[pid] - 1] : NULL;
    if (r && r->zombie_cpu_ns >= 0 && r->zombie_start_abs != ru.ri_proc_start_abstime) {
      r = NULL; // a zombie of an older process of the same pid
    }
    // A pid is not reused while its zombie exists. A record that was alive
    // less than 1 s ago is thus this process.
    if (r && r->zombie_cpu_ns < 0 && now - r->last_seen_us > 1000000u) {
      r = NULL;
    }
    if (!r) {
      uint64_t age_ns = ticks_ns(mach_absolute_time() - ru.ri_proc_start_abstime);
      r = new_rec(pid);
      r->ppid = parent;
      r->start_us = now - age_ns / 1000u;
      r->first_seen_us = now;
      r->last_seen_us = now;
      strcpy(r->comm, "?");
      strcpy(r->name, "?");
    }
    r->zombie_start_abs = ru.ri_proc_start_abstime;
    r->zombie_cpu_ns = (int64_t)ticks_ns(ru.ri_user_time + ru.ri_system_time);
    r->zombie_life_us =
        (int64_t)(ticks_ns(ru.ri_proc_exit_abstime - ru.ri_proc_start_abstime) / 1000u);
  }
}

static void scan(int root, int grid) {
  size_t head = 0;
  size_t tail = 0;
  queue_parent[tail] = 0;
  queue[tail++] = root;
  while (head < tail) {
    int parent = queue_parent[head];
    int pid = queue[head++];
    read_one(pid, parent, grid);
    int bytes = proc_listpids(PROC_PPID_ONLY, (uint32_t)pid, kids, sizeof kids);
    int count = bytes > 0 ? bytes / (int)sizeof(int) : 0;
    for (int i = 0; i < count; i++) {
      if (kids[i] <= 0) {
        continue;
      }
      if (tail == MAX_QUEUE) {
        queue_overflows++;
        break;
      }
      queue_parent[tail] = pid;
      queue[tail++] = kids[i];
    }
  }
}

int main(int argc, char **argv) {
  if (argc < 6 || strcmp(argv[4], "--") != 0) {
    fprintf(stderr, "usage: spike-scan <out.tsv> <period_us> <grid> -- <command> [args...]\n");
    return 64;
  }
  const char *out = argv[1];
  long period_us = strtol(argv[2], NULL, 10);
  long grid_every = strtol(argv[3], NULL, 10);
  if (period_us <= 0 || grid_every <= 0) {
    fprintf(stderr, "spike-scan: the period and the grid must be positive\n");
    return 64;
  }
  mach_timebase_info(&timebase);
  // wb runs its loop at this QoS class too, to keep it on time on a busy Mac.
  pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0);

  pid_t child = fork();
  if (child < 0) {
    perror("spike-scan: fork");
    return 71;
  }
  if (child == 0) {
    execvp(argv[5], &argv[5]);
    perror("spike-scan: exec");
    _exit(127);
  }

  uint64_t period_ns = (uint64_t)period_us * 1000u;
  uint64_t started = mono_ns();
  uint64_t next = started;
  uint64_t last_scan = 0;
  uint64_t max_gap = 0;
  uint64_t late = 0;
  uint64_t scans = 0;
  int status = 0;
  for (;;) {
    pid_t w = waitpid(child, &status, WNOHANG);
    if (w == child) {
      break;
    }
    uint64_t t0 = mono_ns();
    if (last_scan && t0 - last_scan > max_gap) {
      max_gap = t0 - last_scan;
    }
    if (last_scan && t0 - last_scan > 2 * period_ns) {
      late++;
    }
    last_scan = t0;
    scan(child, scans % (uint64_t)grid_every == 0);
    scans++;
    next += period_ns;
    uint64_t t1 = mono_ns();
    if (next > t1) {
      uint64_t wait = next - t1;
      struct timespec ts = {(time_t)(wait / 1000000000u), (long)(wait % 1000000000u)};
      while (nanosleep(&ts, &ts) == -1 && errno == EINTR) {
      }
    } else {
      next = t1;
    }
  }
  uint64_t elapsed = mono_ns() - started;

  FILE *f = fopen(out, "w");
  if (!f) {
    perror("spike-scan: fopen");
    return 73;
  }
  fprintf(f, "pid\tppid\tpgid\tcomm\tname\tstart_us\tfirst_seen_us\tlast_seen_us\tcpu_first_ns\t"
             "cpu_last_ns\tcpu_grid_ns\tzombie_cpu_ns\tzombie_life_us\tsamples\n");
  for (size_t i = 0; i < nrecs; i++) {
    rec_t *r = &recs[i];
    fprintf(f, "%d\t%d\t%d\t%s\t%s\t%llu\t%llu\t%llu\t%llu\t%llu\t%lld\t%lld\t%lld\t%llu\n", r->pid,
            r->ppid, r->pgid, r->comm, r->name, (unsigned long long)r->start_us,
            (unsigned long long)r->first_seen_us, (unsigned long long)r->last_seen_us,
            (unsigned long long)r->cpu_first_ns, (unsigned long long)r->cpu_last_ns,
            (long long)r->cpu_grid_ns, (long long)r->zombie_cpu_ns, (long long)r->zombie_life_us,
            (unsigned long long)r->samples);
  }
  fclose(f);

  struct rusage self;
  getrusage(RUSAGE_SELF, &self);
  double self_cpu = (double)self.ru_utime.tv_sec + self.ru_utime.tv_usec / 1e6 +
                    (double)self.ru_stime.tv_sec + self.ru_stime.tv_usec / 1e6;
  fprintf(stderr,
          "spike-scan: scans=%llu elapsed_s=%.3f mean_period_us=%.1f max_gap_us=%.1f "
          "late_scans=%llu records=%zu queue_overflows=%llu self_cpu_s=%.3f\n",
          (unsigned long long)scans, elapsed / 1e9, scans ? elapsed / 1e3 / scans : 0.0,
          max_gap / 1e3, (unsigned long long)late, nrecs, (unsigned long long)queue_overflows,
          self_cpu);
  if (WIFEXITED(status)) {
    return WEXITSTATUS(status);
  }
  return 128 + WTERMSIG(status);
}
```

### run.zsh

The runs on the Mac.

```zsh
#!/bin/zsh -f
# The runs of the spike of issue #885 (wb) on the Mac. Temporary.
#
# Usage: zsh -f run.zsh <case>...
#   idle          wb wbnode -c 1 for 20 s with no member
#   vitest-base   the vitest run of review-tools, with no wb
#   vitest-limit  the same run, while wb wbnode -c 1 runs
#   jest-warm     one jest run of langchain-core, to fill the transform cache
#   jest-base     the jest run of langchain-core, with no wb
#   jest-limit    the same run, while wb wbnode -c 1 runs
#   storm-base    8 loops that start and end wbnode -e 0, for 20 s, with no wb
#   storm-limit   the same loops for 40 s, while wb wbnode -c 1 runs
#   storm-allow   the same as storm-limit, with wb --allow-system
#
# Each wb runs with --exit-after, thus it ends by itself also when this script
# dies, and it then resumes each process that it stopped.
set -u
W=/tmp/wb-spike-885
WB=$W/target/release/wb
WBNODE=$W/bin/wbnode
R=$W/runs
VITEST_DIR=$W/megarepo/typescript/packages/review-tools
JEST_DIR=$HOME/code/langchainjs/langchain-core
WB_BOUND_S=3600
mkdir -p $R $W/state

vitest_cmd=($WBNODE node_modules/vitest/vitest.mjs run)
jest_cmd=($WBNODE ../node_modules/jest/bin/jest.js '--testPathIgnorePatterns=\.int\.test.ts'
  --testTimeout 30000 --maxWorkers=50% --ci --cacheDirectory=$W/jest-cache)

note() { print -r -- "== $1 $(date '+%H:%M:%S') load $(sysctl -n vm.loadavg)" }

# start_wb <tag> <seconds>: starts wb wbnode -c 1 on a pseudo-terminal, under
# /usr/bin/time -l. Sets WB_SCRIPT_PID and WB_PID.
start_wb() {
  script -q $R/$1.wb.log /usr/bin/time -l env COLUMNS=250 \
    $WB wbnode -c 1 --exit-after $2 --state-dir $W/state ${=WB_EXTRA:-} < /dev/null &
  WB_SCRIPT_PID=$!
  sleep 2
  local time_pid=$(pgrep -P $WB_SCRIPT_PID)
  WB_PID=$(pgrep -P $time_pid -x wb)
  print -r -- "wb pid $WB_PID (time $time_pid, script $WB_SCRIPT_PID)"
}

stop_wb() {
  kill -INT $WB_PID
  wait $WB_SCRIPT_PID
}

# measure <tag> <dir> <mode> <command...>: runs the command under spike-scan and
# /usr/bin/time -l. With the mode limit, wb runs during the command.
measure() {
  local tag=$1 dir=$2 mode=$3
  shift 3
  cd $dir || return 1
  note "$tag start"
  [[ $mode == limit ]] && start_wb $tag $WB_BOUND_S
  $W/spike-scan $R/$tag.tsv 1000 10 -- /usr/bin/time -l "$@" > $R/$tag.out 2> $R/$tag.err
  print -r -- "exit=$?"
  [[ $mode == limit ]] && stop_wb
  note "$tag end"
  grep -E 'Test Files|Tests:|Tests |Test Suites' $R/$tag.out | tail -3
}

for c in "$@"; do
  case $c in
    idle)
      note "idle start"
      start_wb idle 20
      wait $WB_SCRIPT_PID
      note "idle end"
      ;;
    vitest-base) measure vitest-base $VITEST_DIR base $vitest_cmd ;;
    vitest-limit) measure vitest-limit $VITEST_DIR limit $vitest_cmd ;;
    jest-warm)
      cd $JEST_DIR && NODE_OPTIONS=--experimental-vm-modules $jest_cmd > $R/jest-warm.out 2>&1
      print -r -- "jest-warm exit=$?"
      ;;
    jest-base) NODE_OPTIONS=--experimental-vm-modules measure jest-base $JEST_DIR base $jest_cmd ;;
    jest-limit) NODE_OPTIONS=--experimental-vm-modules measure jest-limit $JEST_DIR limit $jest_cmd ;;
    storm-base) measure storm-base $W base $WBNODE $W/storm.js 8 20 ;;
    storm-limit) measure storm-limit $W limit $WBNODE $W/storm.js 8 40 ;;
    storm-allow) WB_EXTRA=--allow-system measure storm-allow $W limit $WBNODE $W/storm.js 8 40 ;;
    *) print -r -- "unknown case $c"; exit 64 ;;
  esac
done
```

### storm.js

The worst case: 8 loops that start and end node.

```js
// Temporary (spike of issue #885): a worst case for wb. Each process only
// starts node and exits, thus each process ends soon after its start.
// Usage: node storm.js <parallel> <seconds>
const { spawn, spawnSync } = require('node:child_process')
const [parallel, seconds, mode] = process.argv.slice(2)
if (mode === 'loop') {
  const end = Date.now() + Number(seconds) * 1000
  let count = 0
  while (Date.now() < end) {
    spawnSync(process.execPath, ['-e', '0'])
    count++
  }
  console.log(`loop ${process.pid}: ${count} processes`)
} else {
  for (let i = 0; i < Number(parallel); i++) {
    spawn(process.execPath, [__filename, parallel, seconds, 'loop'], { stdio: 'inherit' })
  }
}
```

### analyze.ts

The analysis of one run. It runs on node 22.18 or later, with no package.

```ts
// The analysis of one run of the spike of issue #885 (wb). Temporary: it is not
// part of any workspace.
//
// Usage: node analyze.ts <scan.tsv> <time.err> <group-name> [wb.log]
//
// - scan.tsv: the records of spike-scan (one row for each process).
// - time.err: the standard error of `/usr/bin/time -l` and of spike-scan.
// - group-name: the name that wb limits, for example `wbnode`.
// - wb.log: the terminal output of `/usr/bin/time -l wb <group-name> -c 1`,
//   through `script`.

import { readFileSync } from 'node:fs'

type Row = {
  readonly pid: number
  readonly ppid: number
  readonly pgid: number
  readonly name: string
  readonly startUs: number
  readonly lastSeenUs: number
  readonly cpuLastNs: number
  readonly cpuGridNs: number
  readonly zombieCpuNs: number
  readonly zombieLifeUs: number
}

const NS_PER_MS = 1e6
const NS_PER_S = 1e9
const US_PER_MS = 1e3
const SCANNER_NAMES = new Set(['spike-scan', 'time'])
/** The shells of clause C of the skip rule of wb (`src/wb/src/rules.rs`). */
const SHELLS = new Set([
  'zsh', 'bash', 'sh', 'dash', 'ksh', 'mksh', 'oksh', 'yash', 'fish', 'tcsh', 'csh', 'nu', 'pwsh', 'elvish',
])
const UNNAMED = '?'

function readRows(path: string): readonly Row[] {
  const [header, ...lines] = readFileSync(path, 'utf8').trimEnd().split('\n')
  const columns = (header ?? '').split('\t')
  const at = (fields: readonly string[], column: string, fallback?: string): string => {
    const value = fields[columns.indexOf(column)]
    if (value === undefined) {
      if (fallback !== undefined) {
        return fallback
      }
      throw new Error(`${path}: the column ${column} is missing`)
    }
    return value
  }
  return lines.map((line) => {
    const fields = line.split('\t')
    return {
      pid: Number(at(fields, 'pid')),
      ppid: Number(at(fields, 'ppid')),
      pgid: Number(at(fields, 'pgid', '-1')),
      name: at(fields, 'name') || at(fields, 'comm'),
      startUs: Number(at(fields, 'start_us')),
      lastSeenUs: Number(at(fields, 'last_seen_us')),
      cpuLastNs: Number(at(fields, 'cpu_last_ns')),
      cpuGridNs: Number(at(fields, 'cpu_grid_ns')),
      zombieCpuNs: Number(at(fields, 'zombie_cpu_ns')),
      zombieLifeUs: Number(at(fields, 'zombie_life_us', '-1')),
    }
  })
}

/** The best estimate of the final CPU time: the zombie read, else the last read. */
function finalCpuNs(row: Row): number {
  return row.zombieCpuNs >= 0 ? Math.max(row.zombieCpuNs, row.cpuLastNs) : row.cpuLastNs
}

/** The exact lifetime from the zombie read, else the time of the last read. */
function lifetimeMs(row: Row): number {
  return row.zombieLifeUs >= 0
    ? row.zombieLifeUs / US_PER_MS
    : Math.max(0, row.lastSeenUs - row.startUs) / US_PER_MS
}

function quantile(sorted: readonly number[], q: number): number {
  const index = Math.min(sorted.length - 1, Math.max(0, Math.round(q * (sorted.length - 1))))
  return sorted[index] ?? Number.NaN
}

function fmt(value: number, digits = 1): string {
  return Number.isFinite(value) ? value.toFixed(digits) : '-'
}

const BUCKETS: readonly (readonly [string, number])[] = [
  ['<10ms', 10],
  ['10-100ms', 100],
  ['0.1-1s', 1000],
  ['1-10s', 10000],
  ['>=10s', Number.POSITIVE_INFINITY],
]

function bucketCounts(lifetimes: readonly number[]): string {
  const counts = BUCKETS.map(() => 0)
  for (const lifetime of lifetimes) {
    const index = BUCKETS.findIndex(([, limit]) => lifetime < limit)
    counts[index] = (counts[index] ?? 0) + 1
  }
  return BUCKETS.map(([label], index) => `${label}=${counts[index] ?? 0}`).join(' ')
}

function sumCpuS(rows: readonly Row[]): number {
  return rows.reduce((sum, row) => sum + finalCpuNs(row), 0) / NS_PER_S
}

type TimeResult = { readonly real: number; readonly user: number; readonly sys: number }

function parseTime(text: string, source: string): TimeResult {
  // The last line: the test output can hold other lines of /usr/bin/time.
  const match = [...text.matchAll(/([\d.]+) real\s+([\d.]+) user\s+([\d.]+) sys/g)].at(-1)
  if (!match) {
    throw new Error(`${source}: no line of /usr/bin/time`)
  }
  return { real: Number(match[1]), user: Number(match[2]), sys: Number(match[3]) }
}

type Status = { readonly processes: number; readonly cores: number; readonly stopped: number }

function parseStatuses(text: string, group: string): readonly Status[] {
  const pattern = new RegExp(
    `${group}: (\\d+) process(?:es)?, ([\\d.]+) cores \\(\\d+%\\), limit [\\d.]+ cores \\(\\d+%\\), stopped (\\d+)% of the time`,
  )
  const statuses: Status[] = []
  for (const piece of text.split(/[\r\n]+/)) {
    const match = pattern.exec(piece)
    if (match) {
      statuses.push({ processes: Number(match[1]), cores: Number(match[2]), stopped: Number(match[3]) })
    }
  }
  return statuses
}

const [scanPath, timePath, group, wbLogPath] = process.argv.slice(2)
if (!scanPath || !timePath || !group) {
  console.error('usage: node analyze.ts <scan.tsv> <time.err> <group-name> [wb.log]')
  process.exit(64)
}

const rows = readRows(scanPath).filter((row) => !SCANNER_NAMES.has(row.name))
const timeText = readFileSync(timePath, 'utf8')
// /usr/bin/time of macOS 27.2 gives a wrong real time after its child gets
// SIGSTOP and SIGCONT. Its user and system times stay correct. The wall time
// thus comes from the clock of spike-scan, which reaps /usr/bin/time.
const timeLine = parseTime(timeText, timePath)
const elapsedMatch = /spike-scan: .*elapsed_s=([\d.]+)/.exec(timeText)
if (!elapsedMatch) {
  throw new Error(`${timePath}: no elapsed_s of spike-scan`)
}
const time: TimeResult = { ...timeLine, real: Number(elapsedMatch[1]) }
const trueCpuS = time.user + time.sys

console.log(`run: ${scanPath}`)
console.log(`  ${/spike-scan: .*/.exec(timeText)?.[0] ?? '(no spike-scan line)'}`)
console.log(
  `  time -l: real=${fmt(time.real, 2)} s user=${fmt(time.user, 2)} s sys=${fmt(time.sys, 2)} s ` +
    `cpu=${fmt(trueCpuS, 2)} s -> ${fmt(trueCpuS / time.real, 3)} cores over the run`,
)

const byName = new Map<string, Row[]>()
for (const row of rows) {
  byName.set(row.name, [...(byName.get(row.name) ?? []), row])
}
const scannedCpuS = sumCpuS(rows)
console.log(
  `  processes=${rows.length} names=${byName.size} scanned_cpu=${fmt(scannedCpuS, 2)} s ` +
    `(${fmt((100 * scannedCpuS) / trueCpuS)}% of time -l)`,
)
console.log('  name               count  life_ms:min    p10    p50    p90      max   cpu_s  cpu%  buckets')
const sortedNames = [...byName.entries()].sort((a, b) => sumCpuS(b[1]) - sumCpuS(a[1]))
for (const [name, list] of sortedNames.slice(0, 12)) {
  const lifetimes = list.map(lifetimeMs).sort((a, b) => a - b)
  const cpuS = sumCpuS(list)
  console.log(
    `  ${name.padEnd(18)} ${String(list.length).padStart(5)} ${fmt(quantile(lifetimes, 0)).padStart(11)} ` +
      `${fmt(quantile(lifetimes, 0.1)).padStart(6)} ${fmt(quantile(lifetimes, 0.5)).padStart(6)} ` +
      `${fmt(quantile(lifetimes, 0.9)).padStart(6)} ${fmt(quantile(lifetimes, 1)).padStart(8)} ` +
      `${fmt(cpuS, 2).padStart(7)} ${fmt((100 * cpuS) / scannedCpuS).padStart(5)}  ${bucketCounts(lifetimes)}`,
  )
}

// The group: each process of the name that clause C of wb does not skip.
const alive = new Map<number, Row[]>()
for (const row of rows) {
  alive.set(row.pid, [...(alive.get(row.pid) ?? []), row])
}
const parentOf = (row: Row): Row | undefined =>
  (alive.get(row.ppid) ?? []).filter((p) => p.startUs <= row.startUs).at(-1)
const skipped = (row: Row): boolean => {
  const parent = parentOf(row)
  return parent !== undefined && SHELLS.has(parent.name) && parent.pgid !== row.pgid
}
const named = byName.get(group) ?? []
const members = named.filter((row) => !skipped(row))
const skippedRows = named.filter(skipped)
const memberCpuS = sumCpuS(members)
const unnamed = byName.get(UNNAMED) ?? []
const unnamedCpuS = sumCpuS(unnamed)
const roots = members.filter((row) => parentOf(row)?.name !== group)
const workers = members.filter((row) => parentOf(row)?.name === group && roots.some((r) => r.pid === row.ppid))
const others = members.filter((row) => !roots.includes(row) && !workers.includes(row))
const describe = (label: string, list: readonly Row[]): string => {
  const lifetimes = list.map(lifetimeMs).sort((a, b) => a - b)
  return (
    `${label}=${list.length} (p50 ${fmt(quantile(lifetimes, 0.5))} ms, ` +
    `p90 ${fmt(quantile(lifetimes, 0.9))} ms, cpu ${fmt(sumCpuS(list), 2)} s)`
  )
}
console.log(
  `  group ${group}: members=${members.length} cpu=${fmt(memberCpuS, 2)} s, ` +
    `skipped by clause C=${skippedRows.length} cpu=${fmt(sumCpuS(skippedRows), 2)} s`,
)
console.log(
  `    ${describe('runner', roots)}, ${describe('children of the runner', workers)}, ` +
    `${describe('deeper', others)}`,
)

// What a scanner of 10 ms saw last: the CPU after the last grid read of each
// member, and all CPU of a member that no grid read saw.
const unseen = members.filter((row) => row.cpuGridNs < 0)
const unseenNs = unseen.reduce((sum, row) => sum + finalCpuNs(row), 0)
const tailNs = members
  .filter((row) => row.cpuGridNs >= 0)
  .reduce((sum, row) => sum + Math.max(0, finalCpuNs(row) - row.cpuGridNs), 0)
const zombies = members.filter((row) => row.zombieCpuNs >= 0).length
console.log(
  `    10 ms grid: tail after the last grid read=${fmt(tailNs / NS_PER_MS)} ms, ` +
    `members no grid read saw=${unseen.length} with ${fmt(unseenNs / NS_PER_MS)} ms, ` +
    `missed=${fmt((100 * (tailNs + unseenNs)) / (memberCpuS * NS_PER_S), 2)}% of the member cpu, ` +
    `zombie reads=${zombies}/${members.length}`,
)
console.log(
  `    processes that only a zombie read saw (no name)=${unnamed.length} cpu=${fmt(unnamedCpuS * 1e3, 1)} ms`,
)
// The mean tail after the last 1 ms read, from the zombie reads of each name.
const meanTailNs = new Map<string, number>()
for (const [name, list] of byName) {
  const caught = list.filter((row) => row.zombieCpuNs >= 0)
  const tail = caught.reduce((sum, row) => sum + Math.max(0, row.zombieCpuNs - row.cpuLastNs), 0)
  meanTailNs.set(name, caught.length > 0 ? tail / caught.length : 0)
}
const imputedNs = (row: Row): number =>
  row.zombieCpuNs >= 0 ? finalCpuNs(row) : row.cpuLastNs + (meanTailNs.get(row.name) ?? 0)
const imputedS = (list: readonly Row[]): number =>
  list.reduce((sum, row) => sum + imputedNs(row), 0) / NS_PER_S
const imputedAllS = imputedS(rows)
const imputedMembersS = imputedS(members)
console.log(
  `    imputed tails: all=${fmt(imputedAllS, 2)} s (${fmt((100 * imputedAllS) / trueCpuS)}% of time -l), ` +
    `members=${fmt(imputedMembersS, 2)} s; mean tail of a ${group}=${fmt((meanTailNs.get(group) ?? 0) / NS_PER_MS, 3)} ms, ` +
    `of a git=${fmt((meanTailNs.get('git') ?? 0) / NS_PER_MS, 3)} ms`,
)
const groupLowS = memberCpuS
const groupBestS = imputedMembersS + Math.max(0, trueCpuS - imputedAllS) * (imputedMembersS / imputedAllS)
console.log(
  `    true group cpu: low=${fmt(groupLowS, 2)} s (the member reads), best=${fmt(groupBestS, 2)} s ` +
    `(imputed tails, and the rest of time -l by share)`,
)
const otherCpuS = scannedCpuS - memberCpuS - unnamedCpuS
const groupTrueCpuS = trueCpuS - otherCpuS - unnamedCpuS
console.log(
  `    true group use = (time -l cpu - other processes ${fmt(otherCpuS, 2)} s - unnamed ${fmt(unnamedCpuS, 2)} s) / real` +
    ` = ${fmt(groupTrueCpuS, 2)} s / ${fmt(time.real, 2)} s = ${fmt(groupTrueCpuS / time.real, 3)} cores` +
    ` (with the unnamed: ${fmt((groupTrueCpuS + unnamedCpuS) / time.real, 3)})`,
)

if (wbLogPath) {
  // The status line goes to a terminal: split on CR, LF, and each escape.
  const wbText = readFileSync(wbLogPath, 'latin1').replace(/\x1b\[[0-9;?]*[A-Za-z]/g, '\n')
  const statuses = parseStatuses(wbText, group)
  const measuredCpuS = statuses.reduce((sum, status) => sum + status.cores, 0)
  const busy = statuses.filter((status) => status.processes > 0)
  const meanStopped = busy.reduce((sum, status) => sum + status.stopped, 0) / busy.length
  console.log(
    `    wb: status lines=${statuses.length} (with members ${busy.length}), measured cpu=${fmt(measuredCpuS, 2)} s ` +
      `-> ${fmt(measuredCpuS / time.real, 3)} cores over the test run; ` +
      `stopped ${fmt(meanStopped)}% of the time in the busy lines; max members=${Math.max(0, ...statuses.map((s) => s.processes))}`,
  )
  const binding = statuses.filter((status) => status.stopped > 0)
  console.log(
    `    windows where wb stopped the group=${binding.length}: mean measured use ` +
      `${fmt(binding.reduce((s, x) => s + x.cores, 0) / binding.length, 3)} cores, ` +
      `max ${fmt(Math.max(...binding.map((x) => x.cores)), 2)}`,
  )
  console.log(
    `    true/measured: low=${fmt(groupLowS / measuredCpuS, 3)} best=${fmt(groupBestS / measuredCpuS, 3)} ` +
      `high=${fmt(groupTrueCpuS / measuredCpuS, 3)}; true use over the run: low=${fmt(groupLowS / time.real, 3)} ` +
      `best=${fmt(groupBestS / time.real, 3)} high=${fmt(groupTrueCpuS / time.real, 3)} cores`,
  )
  const wbTime = parseTime(wbText, wbLogPath)
  console.log(
    `    wb itself: real=${fmt(wbTime.real, 2)} s user=${fmt(wbTime.user, 2)} s sys=${fmt(wbTime.sys, 2)} s ` +
      `-> ${fmt((100 * (wbTime.user + wbTime.sys)) / wbTime.real, 2)}% of one core`,
  )
  for (const line of wbText.split(/[\r\n]+/).filter((l) => /^wb: (resumed|no process|pid)/.test(l))) {
    console.log(`    ${line}`)
  }
}
```

### categories.ts

The categories of the processes of one run, for the tables of criterion 1.

```ts
// Temporary (spike of issue #885): the categories of the processes of one run.
import { readFileSync } from 'node:fs'
const path = process.argv[2]!
const [header, ...lines] = readFileSync(path, 'utf8').trimEnd().split('\n')
const cols = header!.split('\t')
type R = Record<string, string>
const rows: R[] = lines.map((l) => Object.fromEntries(l.split('\t').map((v, i) => [cols[i]!, v])))
const n = (r: R, k: string) => Number(r[k])
const life = (r: R) => (n(r, 'zombie_life_us') >= 0 ? n(r, 'zombie_life_us') : n(r, 'last_seen_us') - n(r, 'start_us')) / 1e3
const cpu = (r: R) => Math.max(n(r, 'zombie_cpu_ns'), n(r, 'cpu_last_ns')) / 1e9
const byPid = new Map<string, R[]>()
for (const r of rows) byPid.set(r.pid!, [...(byPid.get(r.pid!) ?? []), r])
const parent = (r: R) => (byPid.get(r.ppid!) ?? []).filter((p) => n(p, 'start_us') <= n(r, 'start_us')).at(-1)
const runner = rows.filter((r) => r.name === 'wbnode' && parent(r)?.name === 'time')
const workers = rows.filter((r) => r.name === 'wbnode' && runner.includes(parent(r)!))
const rest = rows.filter((r) => r.name === 'wbnode' && !runner.includes(r) && !workers.includes(r))
const started = rest.filter((r) => life(r) >= 10)
const transient = rest.filter((r) => life(r) < 10)
const q = (xs: number[], p: number) => xs[Math.min(xs.length - 1, Math.round(p * (xs.length - 1)))]!
const show = (label: string, list: R[]) => {
  const ls = list.map(life).sort((a, b) => a - b)
  const c = list.reduce((s, r) => s + cpu(r), 0)
  const f = (x: number) => (x >= 1000 ? `${(x / 1000).toFixed(1)} s` : `${x.toFixed(1)} ms`)
  console.log(`| ${label} | ${list.length.toLocaleString('en-US')} | ${list.length ? `${f(q(ls, 0.1))} / ${f(q(ls, 0.5))} / ${f(q(ls, 0.9))} / ${f(q(ls, 1))}` : '-'} | ${c.toFixed(1)} s |`)
}
console.log(`${path}`)
show('`wbnode`: the runner', runner)
show('`wbnode`: children of the runner', workers)
show('`wbnode`: started by the tests', started)
show('`wbnode`: spawn transients (< 10 ms)', transient)
const names = new Map<string, R[]>()
for (const r of rows.filter((r) => r.name !== 'wbnode' && r.name !== 'time' && r.name !== 'spike-scan')) names.set(r.name!, [...(names.get(r.name!) ?? []), r])
const sorted = [...names].sort((a, b) => b[1].length - a[1].length)
for (const [name, list] of sorted.slice(0, 3)) show(name === '?' ? 'no name (only a zombie read saw it)' : `\`${name}\``, list)
show('each other program', sorted.slice(3).flatMap(([, l]) => l))
console.log(`  other programs: ${sorted.slice(3).map(([k, l]) => `${k} ${l.length}`).join(', ')}`)
```
