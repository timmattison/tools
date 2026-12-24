# krt (Knights of the Round Trip)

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
  time. Each of the two writes the record that closes the run, whatever screen that run shows.
  On macOS and Linux, Ctrl-C also stops the run and writes that record, and so do `SIGTERM` and
  `SIGHUP`. All three give the exit code 0. A run that draws the live table takes Ctrl-C as a
  key, and a run that draws no table takes it as a signal. On Windows, the live table is what
  reads that key, and a Windows run that draws no table stops at a limit of the command line
  alone.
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
  `SIGINT`. A run that draws no table takes the `SIGINT`.
- A closed terminal window and a dropped SSH session send `SIGHUP`, so each of them stops a run
  and closes its record. A write to a terminal that is gone fails, and that failure stops nothing
  and changes no exit code.
- A signal that the parent set to ignore stays ignored. `nohup krt example.com &` therefore keeps
  its run when the terminal closes. A run that ignores the hangup and draws the live table keeps
  the recording and loses the display. Stop such a run with `kill <pid>`, or give it a limit with
  `--rounds` or `--duration`.
- The terminal always comes back. The live table draws on the alternate screen, and a guard
  gives the terminal back on every way out of the run: the key or the signal that stopped it, a
  write to the recorded file that failed (exit code 3), a tracer that died (exit code 4), and a
  panic that nobody asked for. A panic hook gives the terminal back ahead of the message of the
  panic, so that message lands on the screen the reader keeps. The line that closes the run
  prints there too, under the lines that stood in the terminal before the run. A destination
  that resolves to no address (exit code 1) and a platform that withholds the privilege of a raw
  socket (exit code 2) both print before the run takes the terminal at all.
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
