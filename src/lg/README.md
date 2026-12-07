# lg (load generator)

- Runs one CPU load for the whole machine. A caller asks for a number of busy threads, and `lg`
  runs the **max** of all requests, not their sum. macOS and Linux only.
- The problem: an agent that needs CPU load often starts one `yes` loop for each core. When two
  agents do this at the same time, the machine gets two times as many busy loops as it has cores.
  The test that each agent wanted then runs under a load that nobody asked for.
- Install: `cargo install --git https://github.com/timmattison/tools lg`

## The command line

```text
lg                                                       # print the list of requests
lg --json                                                # print the same list as JSON
lg -c <N> [--name <NAME>] [--pid <PID>] [--timeout <SECONDS>]
lg --name <NAME> [-c <N>] [--pid <PID>] [--timeout <SECONDS>]   # update a named request
lg --stop [--name <NAME> | --pid <PID>]
lg --stop --all
```

- `-c`, `--cores <N>`: the number of busy threads. Each thread keeps one core at 100%, at normal
  priority. `N` is 1 or more. `N` can be more than the logical core count, because some flakes
  show only at a load average of 40 to 90. lg refuses `N` above 8 times the logical core count
  with exit 1 (112 on a Mac with 14 cores).
- `--name <NAME>`: the name of the request. Without it, the name is the watched PID. A name has 1
  to 64 characters, with no whitespace and no control character.
- `--pid <PID>`: the PID to watch. When that process ends, lg removes the request.
- `--timeout <SECONDS>`: the timeout of the request. The default is 300 s. A value of 0 is a
  usage error.
- `--stop`: remove a request. `--stop --name X` removes request `X`. `--stop` alone removes the
  request of the parent PID, or the request named after `--pid` when the call gives it.
  `--stop --all` removes all requests of all users, thus all load stops.
- `--json`: with no other option, print the list as JSON.

```text
lg -c 14     # exit 0: the load is now 14 busy threads
lg -c 2      # exit 3: lg keeps the request, but the load stays at 14
             # ... the request of 14 ends ...
             # the load drops to 2, because the request of 2 remains
```

## The life of a request

A request ends at the first of these events:

1. Its timeout expires.
2. The process that it watches ends.
3. A caller removes it with `--stop`.

| Call | Name | Watched PID |
| --- | --- | --- |
| `lg -c 4` | the parent PID of `lg` | the parent PID of `lg` |
| `lg -c 4 --pid 1234` | `1234` | 1234 |
| `lg -c 4 --name bench` | `bench` | none: only the timeout and `--stop` end it |
| `lg -c 4 --name bench --pid 1234` | `bench` | 1234 |

A call with the name of a request that exists updates that request:

- Each of `-c`, `--pid`, and `--timeout` changes its value only when the call gives it. Thus
  `lg --name bench --pid 5678` moves the watch to 5678, and the load does not stop.
- Each update starts the timeout again: from now, for the given `--timeout`, or for the timeout
  length that the request has. Thus `lg --name bench` alone keeps `bench` for one more timeout.
- The start time does not change.
- A call with a new name must give `-c`. Without it, lg exits 1.

lg finds a watched process by its PID and its start time, because the system can give the PID of
an ended process to a new process. A zombie counts as ended. If the watched process does not run
when lg gets the request, lg exits 1.

The daemon looks at the timeouts and at the watched processes each 500 ms. It gives each client at
most 200 ms to send its message and 200 ms to take its reply. Thus a request ends less than 1 s
after its timeout or after the end of its watched process. When the max changes, the daemon starts
or stops busy threads before it answers.

When a request returns, lg prints one line with the load and the count of the request:

```text
$ lg -c 2 --name bench
lg: the load is 2 busy threads. Request bench asks for 2.
$ lg -c 1 --name small
lg: the load stays at 2 busy threads, because a different request asks for more. Request small asks for 1.
```

## In the Bash tool of Claude Code

The Bash tool of Claude Code starts a new shell for each call, and that shell ends with the call.
An unnamed request watches that shell. Measured on 2026-12-02:

- `lg -c 1 --timeout 60` alone in one call: the next call found no request and no daemon. The
  request ended with the shell of its call.
- `lg -c 1 --timeout 60 && sleep 3 && lg` in one call: the list showed the request, with the
  shell of the call as its watched PID. Thus `lg -c 14 && cargo test` in one call works.
- `lg -c 1 --name across --timeout 60` in one call: the next call found the request, and the
  unnamed request of the call before it was gone.

For load across more than one call, give `--name` and `--timeout`, and stop the request with
`lg --stop --name <NAME>` when the work is done.

## Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Success. For a request: the load is now exactly the count of this request. |
| 1 | An error. lg changed nothing. |
| 2 | A usage error. |
| 3 | lg kept the request, but the load is higher, because a different request asks for more. |

`--stop` gives 0 also when no such request exists. A `set -e` script that can get 3 writes
`lg -c 2 || [ $? -eq 3 ]`.

## The list

`lg` with no options prints the load and one row for each request: the user, the name, the count
of busy threads, the watched PID or `-`, the start time in the 12-hour local format (with the date
when it is not today), and the time left before the timeout. The load is the count of busy threads
that the daemon runs at that moment. It is not a value that lg calculates from the list. With no
request, `lg` prints `lg: no load runs.` and exits 0.

```text
$ lg
Load: 2 busy threads (daemon PID 73384)

USER  NAME   CORES  PID    STARTED     LEFT
tim   bench      2  -      4:43:32 PM  4m 48s
tim   48213      1  48213  4:43:40 PM  4m 56s
```

`lg --json` gives the same data for a script, with the times in ISO 8601. With no daemon, the
document has a `load` of 0, a `daemon_pid` of `null`, and no request.

```json
{
  "load": 1,
  "daemon_pid": 73384,
  "requests": [
    {
      "user": "tim",
      "uid": 501,
      "name": "bench",
      "cores": 1,
      "pid": null,
      "started_at": "2026-12-02T16:43:32.984-05:00",
      "expires_at": "2026-12-02T16:44:02.984-05:00",
      "seconds_left": 29
    }
  ]
}
```

## One load for the whole Mac

The CPU is one resource, thus one daemon runs the load of all users.

- Each user sees all requests in the list.
- lg finds a request by its user and its name. Two users can each have a request named `bench`. A
  user updates or stops only the requests of that user. `--stop --all` is the one exception.
- The daemon reads the user of a request from the socket, not from the message.
- The first call with `-c`, `--name`, `--pid`, or `--timeout` that finds no daemon starts one, in
  a new session with no terminal. A list or a stop never starts a daemon. The daemon holds a
  `fcntl` write lock on the lock file, thus only one daemon runs. When two calls start a daemon at
  the same moment, the daemon that does not get the lock exits, and both calls talk to the other
  daemon.
- The daemon exits when no request remains. A new daemon waits at most 30 s for the first set
  message of the call that started it. The requests are only in the memory of the daemon, thus a
  crash stops all load. A crash gives less load, never more.

## The directory

lg keeps its lock file and its sockets in `/var/tmp/lg/`, with mode 1777. macOS deletes old files
in `/tmp` and in `$TMPDIR`, but not in `/var/tmp`. lg refuses a path that is not a real directory
with that mode. The variable `LG_DIR` changes the directory. The tests use it.

In a directory with mode 1777, a user cannot remove a file of a different user. Thus each daemon
binds the socket of its own user, `daemon-<uid>.sock`, and a stale socket of a different user
never stops a new daemon. A client finds the live daemon through the lock: the kernel gives the
PID of the holder of the lock, and the PID gives the user of the socket. The lock file and each
socket have mode 0666, because the daemon and the clients of each user open them. The daemon sets
its umask to 0111 as one of its first acts, thus the open and the bind give that mode at once.

## When lg refuses its lock file

lg uses `lg.lock` only when it is a regular file with one name. Each local user can break that
rule, because the file has mode 0666: `ln /var/tmp/lg/lg.lock ~/x` gives the file a second name.
Then each lg command of each user exits 1, until a person fixes the state. lg does not fix it
itself. The text of the refusal gives each step, with its exact command, in the order to run it:

```text
$ lg -c 1
lg: lg refuses /var/tmp/lg/lg.lock: the file has 2 names, and lg uses a lock file with one name only.
The daemon of scyloswork runs as process 4321 and holds the lock. Stop the daemon first. Its owner (scyloswork) or root can do this:
  sudo kill 4321
Then remove the file. Its owner (timmattison), the owner of /var/tmp/lg (timmattison), or root can do this:
  rm '/var/tmp/lg/lg.lock'
Do not remove the file while the daemon runs. A second daemon can then start, and the load becomes the sum of the two daemons.
```

- A command starts with `sudo` when the user that runs lg cannot do the step. The owner of the
  file, the owner of the directory, and root can remove the file, because the directory has the
  sticky bit. The owner of the daemon and root can stop the daemon.
- The text gives the stop step only when the holder of the lock is a daemon of lg.
  A daemon of lg is a process whose command name is `lg` or the file name of the lg binary that you
  run. For a different holder, the text gives its PID and its command name, and tells you not to stop it.
- A FIFO, a socket, a symbolic link, or a directory at the lock path gets a text with the kind of
  the thing and its removal command: `rm`, or `rmdir` or `rm -r` for a directory. The sticky bit
  does not reach the entries in a directory, thus only its owner and root can run `rm -r` with no
  `sudo`.
- A daemon that cannot start for this cause gives the same text.

## Limit on the life of the daemon

The variable `LG_LIFE_LIMIT` gives a hard limit, in seconds, on the life of the daemon. The tests
set it, so a daemon that a test leaves behind ends on its own. A value that is absent, empty, 0,
or not a number gives no limit.
