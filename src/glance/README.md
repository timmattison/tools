# glance (CPU and memory at a glance)

Show two small charts in the macOS menu bar: the share of the CPU time that the system processes and the user processes use, and the memory pressure. The 1-minute load average is in the upper left corner, in a color that compares it with the number of cores. In local mode, the status item reads each value from the kernel in one call, starts no child process, and draws its charts into a pixel buffer itself. Thus the monitor adds almost nothing to the load that it shows.

`glance --host <destination>` shows the same charts for a second host, a Mac or a Linux host, through one SSH connection that stays open. See [Show a second host](#show-a-second-host).

`glance --matrix <address>` shows the charts of this host on a WLED LED matrix of 64x64 pixels, or the charts of up to 3 hosts, one band for each host. With `--wide`, it shows a longer history of one host. It runs on macOS and on Linux. See [Show the charts on an LED matrix](#show-the-charts-on-an-led-matrix).

`glance` starts the status item in the background and returns to the shell. A second run of the same command stops it. `glance -f` keeps the status item in the foreground. See [Start and stop](#start-and-stop).

## What it shows

- **The left chart is the CPU.** Each column is one sample. The red part at the bottom is the system share, and the blue part above it is the user share. A nice process counts as a user process. These are the colors of the CPU chart in Activity Monitor.
- **The right chart is the memory pressure.** The height of each column is the memory in use as a percentage, and its color is the pressure level of that sample: green for normal, orange for warn, and red for critical. A level that `glance` does not know is gray, never green.
- **Each chart is as high as the menu bar**, inside a thin frame, and the two charts share one border. Thus a low load is easy to see: on a menu bar of 22 points, each chart has 20 rows, and a CPU share of 10% fills 2 of them.
- **The charts show the last 32 samples.** At the default interval, that is the last 32 seconds. The newest column is at the right edge, so a short spike stays visible after it ends.
- **The 1-minute load average is in small text in the upper left corner of the CPU chart**, with two decimals, for example `3.42`, as `uptime` gives it. A CPU chart that is full does not tell how much work waits for a CPU, but the load does. The color compares the load, with the two decimals that the text shows, with the number of cores (the logical CPUs that are online) of the same host. These are the limits for a host with 20 cores:

  | Load | Color | With 20 cores |
  | --- | --- | --- |
  | below 0.95 × cores | green | below 19.00 |
  | from 0.95 × cores to 1.05 × cores | yellow | from 19.00 to 21.00 |
  | above 1.05 × cores | red | above 21.00 |

- **The load is in reverse video where a CPU column is behind it.** Where the chart is empty, the digits have the color of the load. On a light menu bar, that color is darker, because the bright one is too weak there. Where a column is behind the text, the pixel shows a box in the bright color, and the digits on the box are black. Thus the color also shows when the CPU is at 100%. The load stays inside the CPU chart, and a text that is too long ends in an ellipsis.
- **The charts never show an old load.** There is no load text before the first sample, while the last read or the connection is in error, and for a second host whose `glance` sends no load (see [Show a second host](#show-a-second-host)). The name of the host stays on its row.
- **The name of the host is in small text in the row below the load.** In local mode, it is the short name of this Mac: the name before the first `.`, as `hostname -s` gives it (`M4-Pro-Mac-Mini`, not `M4-Pro-Mac-Mini.local`). In remote mode, it is the destination of `--host` as you typed it, or, with `--resolve`, the name that the second host reports after the first line arrives (see [Show a second host](#show-a-second-host)). The name goes across both charts, over the columns. Each pixel of the name is black or white, whichever contrasts more with the pixel behind it. Thus the name is black where it crosses a column, and it has the text color of the menu bar where the chart is empty. The charts are wide enough for a name such as `M4-Pro-Mac-Mini`. A longer name ends in an ellipsis, and the status item does not grow. If the menu bar has room for only one row of text, that row shows the name, and there is no load text. If it is too thin for one row, there is no text.
- **A click on the charts opens a menu** with the host (`Host: <name>`, the full name, or `Host: <destination> (ssh)` in remote mode, or `Host: <name> (ssh <destination>)` with `--resolve` when the reported name differs from the destination), the current values (user %, system %, idle %, the pressure level, and the percentage in use), and a **Quit glance** item.
- `glance` has no Dock icon and no window.

## Basic Usage

```bash
glance                         # start the status item in the background; a second run stops it
glance -f                      # start it in the foreground, where it keeps the terminal
glance --interval 2            # one sample every 2 seconds
glance --sample                # print one reading as JSON, then stop
glance --stream --count 3      # print 3 JSON lines, one each interval, then stop
glance --matrix wled.local     # show the charts of this host on an LED matrix
glance --matrix wled.local --wide  # the same, with the CPU chart above the memory chart and 62 samples in each
glance --matrix wled.local --local --host m1-ts   # show this host above m1-ts on an LED matrix
glance --host m1-ts            # show the charts of the host that ssh calls m1-ts; a second run stops only m1-ts
glance --host m1-ts --resolve  # the same, with the name that the second host reports
```

## Options

- `--interval <SECONDS>`: The time between two samples, in seconds. A decimal number is permitted. Defaults to `1`. A value below `0.25` is a usage error. A longer interval uses less CPU time and shows a longer history.
- `--sample`: Take two readings one interval apart, print one JSON object, and stop. This mode needs no window server. It works on macOS and on Linux.
- `--stream`: Print one JSON line for each interval until the standard output closes. A closed pipe stops the stream with status 0. This mode needs no window server, thus it runs in an SSH session. It works on macOS and on Linux. It cannot go with `--sample`.
- `--count <N>`: Stop after `N` lines of `--stream`, or after `N` frames of `--matrix`. It needs one of the two. With no `--count`, there is no limit.
- `--matrix <ADDRESS>`: Show the charts of this host on a WLED LED matrix, or the charts of the hosts of `--host`. The matrix shows from 1 to 3 hosts (see [Show more than one host](#show-more-than-one-host)). `ADDRESS` is a host or `host:port`, and the default port is `4048`. An IPv6 address with a port needs brackets, for example `[2001:db8::10]:4048`. A link-local address needs its zone, for example `fe80::10%en0`. An address that is empty, that starts with `-`, that names no host, that is an IPv6 address with a typo or with one bracket, or that has a port that is not a number from 1 to 65535 is a usage error. It works on macOS and on Linux. It cannot go with `--sample`, `--stream`, or `--foreground`.
- `--host <DESTINATION>`: Show the charts of a second host: a Mac or a Linux host. `DESTINATION` is anything that `ssh` takes: an alias of `~/.ssh/config`, `user@host`, or an address. A destination that is empty or that starts with `-` is a usage error. With `--matrix`, `--host` can occur up to 3 times, each time with a different destination. Without `--matrix`, a second `--host` is a usage error. It cannot go with `--stream` or `--sample`.
- `--local`: Show this host too, in the top band of the matrix, above the hosts of `--host`. It counts as one of the 3 hosts. It needs `--matrix` and `--host`.
- `--wide`: Put the CPU chart of one host above its memory chart on the matrix, thus each chart shows 62 samples, not 30 (see [Show a longer history of one host](#show-a-longer-history-of-one-host)). It needs `--matrix`. It shows one host: this host, or the host of one `--host`. With more than one host (two `--host`, or `--local` with `--host`), it is a usage error.
- `--remote-binary <PATH>`: The path of `glance` on each host of `--host`. Defaults to `~/.cargo/bin/glance`. It needs `--host`.
- `--resolve`: Show the name that each host of `--host` reports (`hostname -s` on that host), not the destination as you typed it. Before the first line arrives, the charts show the destination. It needs `--host`.
- `-f`, `--foreground`: Run the status item in the process of the run, which keeps the terminal until the status item stops. Give it to a LaunchAgent (see [Start at login](#start-at-login)). With no `-f`, `glance` starts the status item in a copy that has no terminal, and returns to the shell when the status item is up. It cannot go with `--stream`, `--sample`, or `--matrix`.
- `-V`, `--version`: Print the version, the git hash, and whether the build was clean.
- `-h`, `--help`: Print the usage.

## Start and stop

Without `--matrix`, each host that `glance` shows has one status item: this Mac, and each destination of `--host`. Such a run of `glance` first looks for the status item of its own host. When that status item runs, the run stops it, starts nothing, and exits with status 0. Thus a second run of the same command closes the status item that the first run opened.

```bash
glance                    # glance: the status item runs as PID 4242. Run glance again to stop it.
glance --host m1-ts       # glance: the status item of the host m1-ts runs as PID 4250. Run glance again with the same --host to stop it.
glance --host m1-ts       # glance: stopped the status item of the host m1-ts that ran as PID 4250.
glance                    # glance: stopped the status item that ran as PID 4242.
```

- **A run stops only the status item of its own host.** A plain run stops the local status item, never a status item of `--host`. A run with `--host m1-ts` stops only the status item of `m1-ts`.
- **The host is the destination as you typed it.** `m1-ts` and `tim@m1-ts` are two different status items, even when they log in to the same host.
- **A new status item runs in the background.** The start returns to the shell when the status item is up. `-f` keeps a new status item in the foreground.
- **The default changed.** Before, a plain run kept the terminal, and `-b` started the status item in the background. Now a plain run starts it in the background. `-b` and `--background` are gone, and each one is a usage error. A LaunchAgent that runs a plain `glance` must get `--foreground` (see [Start at login](#start-at-login)).
- **`--foreground` does not change which status item a run stops.** A run with or without `-f` stops the status item of its host. `-f` only decides where a new status item runs.
- **`--resolve` does not change which status item a run stops.** `glance --host m1-ts` stops the status item that `glance --host m1-ts --resolve` started, and the reverse is also true.
- **A background status item has no terminal.** It runs in a new session, thus the close of the terminal or Control-C does not stop it. Until the status item is up, the start shows what the copy writes to its standard error. After that, the standard output and the standard error of the status item go to `/dev/null`. The start returns when the status item is up, or it prints why the status item did not start and exits with status 1.
- **A foreground status item (`-f`) keeps the terminal** until **Quit glance**, Control-C, or a second run. It prints the same line as a background start when it is up.
- **`--sample`, `--stream`, and `--matrix` never stop a status item.**
- **A stop is a quit.** The run sends `SIGTERM`, and the status item exits with status 0 at once, as **Quit glance** does. Thus a LaunchAgent does not start it again (see [Start at login](#start-at-login)). In remote mode, the `ssh` child then stops on its next write, as after `kill -9` (see [Show a second host](#show-a-second-host)).
- **A lock file marks each status item** in `~/Library/Application Support/glance/`: `local.lock`, and `host-<destination>.lock` for each destination. The name writes each byte of the destination as `%` and two hex digits, unless the byte is a lowercase letter, a digit, `.`, `-`, `_`, or `@`. The default file system of macOS folds case, so `Alpha` and `alpha` get two files. The kernel releases the lock when its status item ends, also after a crash or `kill -9`. Thus a lock file that stays behind stops nothing and blocks nothing. The files are not in `$TMPDIR`, because macOS deletes old files there, and the lock of a status item that runs for days must stay.

## The `--sample` and `--stream` output

`--sample` prints one JSON object, and `--stream` prints one for each line. The keys are `host` (the short host name of the host that read the kernel), `user`, `system`, and `idle` (fractions whose sum is 1), `pressure_level` (`normal`, `warn`, `critical`, or `unknown`), `pressure_level_raw` (the value of the kernel), `pressure_percent` (the memory in use), `load_1m` (the 1-minute load average), and `cores` (the number of logical CPUs that are online).

```json
{"host":"M4-Pro-Mac-Mini","user":0.08,"system":0.05,"idle":0.87,"pressure_level":"normal","pressure_level_raw":1,"pressure_percent":53,"load_1m":3.42,"cores":14}
```

In `--stream`, a failed read gives the line `{"host":"<name>","error":"<reason>"}`, and the stream continues.

A Linux host prints the same nine keys, and its raw levels are the levels of macOS. A Linux kernel that gives no memory pressure gives `"pressure_level":"unknown"` and `"pressure_level_raw":0` (see [A Linux host](#a-linux-host)).

## Show a second host

`glance --host <destination>` runs on the Mac at your desk. It starts one `ssh` child, and that child runs `glance --stream` on the second host. The second host can be a Mac or a Linux host (see [A Linux host](#a-linux-host)). The connection stays open while the status item runs, thus each sample costs one line of text, not one SSH handshake. The charts, the colors, and the menu lines are the same as in local mode.

1. Install `glance` on the second host: `cargo install --git https://github.com/timmattison/tools glance`. The same command works on a Linux host.
2. Make sure that `ssh <destination>` logs in with a key and asks for nothing. `glance` starts `ssh` with `BatchMode=yes`, thus a refused key gives an error line in the menu, never a password prompt.
3. Start `glance --host <destination>` on the Mac at your desk. Run a second, local `glance` next to it to see this Mac too.

**The label shows the destination as you typed it**, for the full life of the status item. That is the name that you know the host by. `tim@m1-ts` stays `tim@m1-ts`, and `studio.example.com` is not cut at the first `.`. A destination that is too wide for the label ends in an ellipsis. The first line of the menu is `Host: <destination> (ssh)`.

**This default changed.** Before, the label showed the name that the second host reports. To get that label, add `--resolve`. A wrong alias then cannot show a false name. Before the first line arrives, the label shows the destination. After that, it shows the name that the newest line reports, which is `hostname -s` on the second host. When that name is different from the destination, the first line of the menu is `Host: <name> (ssh <destination>)`.

**The default remote binary is the full path `~/.cargo/bin/glance`**, where `cargo install` puts it. `sshd` runs the command through the login shell of the remote user with `-c`. zsh then reads `~/.zshenv`, but not `~/.zprofile` or `~/.zshrc`, thus a bare `glance` is often not on `PATH` there. For a different place, give `--remote-binary`:

```bash
glance --host m1-ts --remote-binary '~/bin/glance'      # ~/ is the home directory of the remote user
glance --host m1-ts --remote-binary /opt/tools/glance   # an absolute path
glance --host m1-ts --remote-binary glance              # a bare name: the remote PATH finds it
```

Put quotes around a value that starts with `~/`. Without the quotes, your local shell expands `~` to your local home directory before `glance` sees it. `glance` keeps a leading `~/` outside the quotes of the remote command, so that the remote shell expands it. It quotes the rest of the path, so a space or a quote in the path stays in one word.

**When the connection stops**, the menu shows why, for example `Cannot read m1-ts: zsh:1: no such file or directory: /Users/tim/.cargo/bin/glance` or `Cannot read m1-ts: ssh: connect to host m1-ts port 22: Connection refused`. The reason is the last line that `ssh` wrote to its standard error, or its exit status. `glance` then connects again on its own: 5 seconds after the first stop, and twice as long after each failure, up to 60 seconds. The first sample of a connection sets the delay back to 5 seconds. The charts keep their history across a new connection.

**No process stays behind.** **Quit glance** stops the `ssh` child before `glance` stops. When the connection closes, the remote `glance --stream` fails on its next write and stops. If the local `glance` stops with no clean-up (for example, `kill -9`), its end of the pipe closes, and `ssh` and then the remote `glance --stream` stop on their next write. If the network goes down, `ssh` finds the loss within about 45 seconds (`ServerAliveInterval=15`, `ServerAliveCountMax=2`), and the menu shows the error line.

**The load of a second host is its own load.** The second host sends its load and its number of cores in each line, thus the color never compares its load with the cores of this Mac. An older `glance` on the second host sends neither key. Its charts work, and they show no load text.

A remote `glance` that does not know `--stream` gives a usage error, and that error shows in the menu. Install the same version on both hosts.

### A Linux host

On Linux, `glance --sample` and `glance --stream` work, and they print the same JSON lines as on macOS. `glance --matrix` works too, also with `--host`, and it sends the same frames as on macOS. A Linux host has no status item. Each other run exits with status 1, and its message names the three modes that work. A Mac shows the charts of a Linux host with `glance --host`, and the status item does not change.

The reader of Linux reads five files. It needs no unsafe code and starts no child process.

| Value | Source on Linux |
| --- | --- |
| user ticks, nice ticks | `user` and `nice` of the `cpu` line of `/proc/stat`. `guest` and `guest_nice` are already in them. |
| system ticks | `system` + `irq` + `softirq` + `steal` |
| idle ticks | `idle` + `iowait` |
| free percentage | `MemAvailable` / `MemTotal` of `/proc/meminfo`, rounded to the nearest whole percentage |
| pressure level | `avg10` of `/proc/pressure/memory`: critical if `full` is 10 or more, else warn if `some` is 10 or more, else normal |
| load | the first value of `/proc/loadavg` |
| cores | the number of `cpu<N>` lines of `/proc/stat`: one for each logical CPU that is online |
| host name | `/proc/sys/kernel/hostname`, the name before the first `.` |

- **The raw levels are the levels of macOS**: 1 is normal, 2 is warn, and 4 is critical. Thus the Mac reads a line of a Linux host as it reads a line of a Mac.
- **The two thresholds of 10 are a first choice, not a measurement.** `avg10` of `some` is the percentage of the last 10 seconds in which at least one task waited for memory. `avg10` of `full` is the percentage in which all tasks that were not idle waited for memory.
- **A kernel that gives no memory pressure gives the unknown level**, which shows gray, never green. The read does not fail. A kernel without pressure stall information gives no `/proc/pressure/memory`. A kernel that starts with it off, for example with `psi=0`, can keep the file and refuse its read with `EOPNOTSUPP`.
- **A file that does not parse gives an error line**, for example `cannot read /proc/stat: the file has no line that starts with "cpu "`, and the stream continues.

## Show the charts on an LED matrix

`glance --matrix <address>` sends the charts of this host, or of up to 3 hosts, to an LED matrix that runs [WLED](https://kno.wled.ge/), for example an Apollo Automation M-1. The matrix must have one panel of 64x64 pixels. The mode runs on macOS and on Linux, in the foreground, until you stop it with Control-C. It starts no status item, and it does not stop or change a status item that runs on the same Mac.

```bash
glance --matrix wled.local                # one frame each second
glance --matrix 192.0.2.10 --interval 5   # one frame every 5 seconds
glance --matrix 192.0.2.10:4048 --count 2 # send two frames, then stop
```

In WLED, turn on the realtime input (**Config → Sync Interfaces → Realtime**). `glance` sends the frames through the Distributed Display Protocol (DDP) on UDP port 4048.

- **The picture is the picture of the menu bar**, on black: the CPU chart on the left, the memory chart on the right, the load at the top left, and the name of the host in the row below. With one host, it uses all 64 rows of the panel (see [Show more than one host](#show-more-than-one-host)). Each chart shows the last 30 samples, not 32, because the panel is 64 pixels wide. The last column of the panel stays black. `--wide` changes this picture (see [Show a longer history of one host](#show-a-longer-history-of-one-host)).
- **The load and the name have a font of 3x5 pixels**, with letters of one case, the digits, and `.`, `-`, `_`, and `@`. A different character shows as a full box. A name of 15 characters and a load below 10000 fit. A longer text ends in an ellipsis of two dots.
- **Each interval gives one frame.** The first frame goes out at once. Its charts are empty, because one sample needs two readings. `--count` counts these frames.
- **A long interval keeps the picture.** WLED goes back to its own effect after 2.5 seconds with no frame. When the interval is longer than 1 second, `glance` sends the last frame again each second. `--count` does not count such a repeat. After `glance` stops, the matrix goes back to its own effect.
- **A failed read of the kernel gives a red frame** around the charts of this host, and it removes the load text. The columns stay as they were until a read works again.
- **A failure does not stop the mode.** A failed read and a failed send each print one line on the standard error when the failure starts, and one line when it ends. A failure of the sends ends after the sends work for 10 seconds in a row.
- **A matrix that has no power can give no line.** UDP gives no answer, so `glance` sees only a failure that this host reports, for example a network that is down. A Mac on the same network accepts some sends to such a matrix and refuses others. This is one failure, so `glance` prints one line. When the matrix is back, the charts come back too.
- **`glance` resolves the address one time, at the start.** An address that does not resolve stops the run with status 1. If the matrix gets a different IP address, start `glance` again.

### Show a longer history of one host

With one host, each chart has 62 rows, which is more than one host needs, but only 30 columns. `--wide` puts the CPU chart at the top of the panel and the memory chart below it. Each chart is then as wide as the panel.

```bash
glance --matrix wled.local --wide                # this host
glance --matrix wled.local --wide --host m1-ts   # only m1-ts
```

| | Without `--wide` | With `--wide` |
| --- | --- | --- |
| The charts | CPU on the left, memory on the right | CPU at the top, memory at the bottom |
| The samples of each chart | 30 | 62 |
| The history at an interval of 1 second | 30 seconds | 62 seconds |
| The rows of each chart, inside its frame | 62 | 30 |
| One row | 1.6% | 3.3% |
| The part of the panel that stays black | the last column | the last row |

- **All other rules stay the same**: the colors, the frame, the newest sample at the right edge, and the red frame of a host that fails. The red frame goes around the two charts.
- **The load and the name are over the CPU chart only.** The load is at its left edge, and the name is centered in the row below. A name of 15 characters fits, as it does without `--wide`.
- **`--wide` shows one host.** With more than one host, it is a usage error. A band of 2 or 3 hosts has no room for two charts, one above the other.
- **For a still longer history, give a longer `--interval`.** With `--interval 5`, each chart shows about 5 minutes.

### Show more than one host

The matrix shows from 1 to 3 hosts at the same time. Give one `--host` for each host. Add `--local` to show this host too.

```bash
glance --matrix wled.local                                    # this host
glance --matrix wled.local --host m1-ts                       # only m1-ts
glance --matrix wled.local --host m1-ts --host studio         # m1-ts above studio
glance --matrix wled.local --local --host m1-ts --host studio # this host, m1-ts, studio
```

- **Each host has one band**, which is the picture of the menu bar for that host. The bands are in a stack from the top of the panel. One host uses all 64 rows, two hosts use 32 rows each, and three hosts use 21 rows each. With three hosts, the last row of the panel stays black.
- **The order is the order of the command line.** This host is the top band when it is shown, also when `--local` comes after `--host`. The hosts of `--host` come below it.
- **With `--host`, the matrix shows only the hosts of `--host`**, unless `--local` adds this host.
- **Each host can be a Mac or a Linux host.** `glance` keeps one `ssh` connection open for each `--host`, as the status item does. The steps and the rules of [Show a second host](#show-a-second-host) also apply here. `--remote-binary` and `--resolve` apply to each `--host`.
- **The name of a band** is the destination as you typed it. With `--resolve`, it is the name that the host reports.
- **A host that fails has a red frame and no load text.** Its columns stay as they were, and the other bands continue. When its connection stops, `glance` connects again on its own, with the same delays as the status item. The frame gets its normal color, and the load comes back, with the next sample.
- **The standard error names the host that fails.** It gets one line when the failure starts and one line when it ends. The line names a host of `--host` by its destination, also with `--resolve`. The line also tells what to do, for the kind of the failure: the connection, a read that fails on that host, or a line that does not come from glance. If the kind changes before the failure ends, the new kind also gets one line. Each kind gets its line one time, thus one failure prints a maximum of 3 lines and the line of its end.
- **More than 3 hosts, or one destination two times, is a usage error.** `--local` counts as one host.
- **No `ssh` child stays behind.** At the end of `--count`, `glance` stops each one. Control-C goes to each one too. After a different stop of `glance`, each `ssh` child stops on its next write.

## Start at login

`glance` has no "start at login" item. A LaunchAgent starts it instead. Write this file to `~/Library/LaunchAgents/com.timmattison.glance.plist`, and replace `YOU` with your account name. launchd does not expand `~`, thus the path must be complete.

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.timmattison.glance</string>
    <key>ProgramArguments</key>
    <array>
        <string>/Users/YOU/.cargo/bin/glance</string>
        <string>--foreground</string>
    </array>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
</dict>
</plist>
```

Then load it:

```bash
launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.timmattison.glance.plist
```

`RunAtLoad` starts `glance` at each login. `KeepAlive` with `SuccessfulExit` set to `false` starts it again after a crash, but not after **Quit glance**, which exits with status 0. `--foreground` is necessary. Without it, `glance` starts a copy in a new session and exits with status 0. launchd then watches no process, and it does not start the status item again after a crash. A run of `glance` in a terminal stops it the same way, with status 0. To stop it and keep it stopped until the next login, run `launchctl bootout gui/$(id -u)/com.timmattison.glance`.

For the status item of a second host, write a second file with its own label, for example `~/Library/LaunchAgents/com.timmattison.glance.m1-ts.plist`. Replace `m1-ts` with your SSH destination:

```xml
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>com.timmattison.glance.m1-ts</string>
    <key>ProgramArguments</key>
    <array>
        <string>/Users/YOU/.cargo/bin/glance</string>
        <string>--foreground</string>
        <string>--host</string>
        <string>m1-ts</string>
    </array>
    <key>LimitLoadToSessionType</key>
    <string>Aqua</string>
    <key>RunAtLoad</key>
    <true/>
    <key>KeepAlive</key>
    <dict>
        <key>SuccessfulExit</key>
        <false/>
    </dict>
</dict>
</plist>
```

Load it with `launchctl bootstrap gui/$(id -u) ~/Library/LaunchAgents/com.timmattison.glance.m1-ts.plist`. launchd starts `glance` with its own `PATH` (`/usr/bin:/bin:/usr/sbin:/sbin`), thus `glance` runs `/usr/bin/ssh`, which reads `~/.ssh/config` as in a terminal. launchd does not give `glance` the variables that your shell sets. If `ssh` needs one of them, the menu shows the error of `ssh`.

## Notes

- **The sources on macOS.** The CPU ticks come from `host_statistics(HOST_CPU_LOAD_INFO)`. The pressure level is `kern.memorystatus_vm_pressure_level` (1 is normal, 2 is warn, 4 is critical). The percentage in use is `100 - kern.memorystatus_level`, and `kern.memorystatus_level` is the free percentage that `memory_pressure` prints. The load comes from `getloadavg`, and the number of cores is `hw.logicalcpu`.
- **The height of the memory chart can be different from Activity Monitor.** Activity Monitor computes its graph with a formula that Apple does not document. The color is the level of the kernel, which is the same value that Activity Monitor uses.
- **Activity Monitor calls the warn level yellow.** `glance` shows it orange.
- **The sources on Linux.** See [A Linux host](#a-linux-host).
- **Weeks of uptime are safe.** The tick counters are 32 bits wide and wrap after about 31 days on a Mac with 16 cores. `glance` subtracts them with wrapping arithmetic, so a wrap does not show a false spike. Linux gives 64-bit counters, and `glance` keeps the low 32 bits of each, so they wrap the same way. A difference above 2^31 ticks is a counter that decreased, which `proc_stat(5)` permits for `iowait`, and it counts as no ticks. Thus a decrease does not show a false idle of 100%.
- **Child processes and threads.** In local mode, the status item starts no child process and no thread. A start with no `--foreground` starts one copy of `glance`, which runs the status item, and one thread that reads the standard error of the copy. The start then ends. In remote mode, it starts one `ssh` child at a time and two threads that read its pipes. The remote host sends samples, not raw tick counters, thus one sample line is the same object that `--sample` prints. For this host, `--matrix` starts no child process and no thread. For each `--host`, it starts one `ssh` child at a time and two threads, as remote mode does.
- **The status item needs macOS.** On Linux, `--sample`, `--stream`, and `--matrix` work, and each other run exits with status 1 and names those three modes. The host of `--host` can be a Mac or a Linux host. On a platform other than macOS and Linux, `glance` prints `glance supports macOS only.` and exits with status 1.

## Install

```bash
cargo install --git https://github.com/timmattison/tools glance
```
