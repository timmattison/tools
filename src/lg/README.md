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
  priority. `N` is 1 or more. `N` can be more than the logical core count. lg refuses `N` above
  8 times the logical core count with exit 1.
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

- Each of `-c`, `--pid`, and `--timeout` changes its value only when the call gives it.
- Each update starts the timeout again.
- The start time does not change.
- A call with a new name must give `-c`. Without it, lg exits 1.

lg finds a watched process by its PID and its start time, because the system can give the PID of
an ended process to a new process. If the watched process does not run when lg gets the request,
lg exits 1.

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
of busy threads, the watched PID or `-`, the start time in the 12-hour local format, and the time
left before the timeout. The load is the count of busy threads that the daemon runs at that
moment. With no request, `lg` prints that no load runs. `lg --json` gives the same data, with the
times in ISO 8601.

## One load for the whole Mac

The CPU is one resource, thus one daemon runs the load of all users.

- Each user sees all requests in the list.
- lg finds a request by its user and its name. Two users can each have a request named `bench`. A
  user updates or stops only the requests of that user. `--stop --all` is the one exception.
- The daemon reads the user of a request from the socket, not from the message.
- The first `lg` that finds no daemon starts one. The daemon holds a lock on a lock file, thus
  only one daemon runs. The daemon exits when no request remains. A crash gives less load, never
  more.

## The directory

lg keeps its lock file and its sockets in `/var/tmp/lg/`, with mode 1777. lg refuses a path that
is not a real directory with that mode. The variable `LG_DIR` changes the directory. The tests
use it.

## Limit on the life of the daemon

The variable `LG_LIFE_LIMIT` gives a hard limit, in seconds, on the life of the daemon. The tests
set it, so a daemon that a test leaves behind ends on its own. A value that is absent, empty, 0,
or not a number gives no limit.
