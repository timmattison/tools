# ccviz (Claude Code visualizer)

Draws pictures of the work in the Claude Code transcripts.

Claude Code keeps each session as a JSONL file below `~/.claude/projects`. `ccviz` reads all of these
files, also the files of the subagents, and writes one HTML page. Each picture is a subcommand.

```bash
cargo install --git https://github.com/timmattison/tools ccviz
ccviz stream
```

## ccviz stream

`ccviz stream` draws a [stream graph](https://neoformix.com/2008/StreamGraph.html). The horizontal
axis is time. Each layer is one project, one tool, or one model, and the thickness of a layer is its
activity.

```bash
ccviz stream                                   # the messages of each project, for each day
ccviz stream --by tool                         # the tool calls of each tool
ccviz stream --by model --measure tokens       # the tokens of each model
ccviz stream --bucket week --since 2026-01-01  # one bucket for each week of this year
ccviz stream --top 5 -o ~/Desktop/work.html    # the 5 largest projects, and one layer for the others
```

The command prints the path of the page on standard output. It does not open a browser. When the
pointer is over a layer, the page highlights that layer and shows its name, the bucket, and the value.
When the pointer is over an entry of the legend, the page highlights the layer of that entry.

### Options

| Option | Default | Effect |
| --- | --- | --- |
| `--by <project\|tool\|model>` | `project` | What one layer is. |
| `--measure <messages\|tokens>` | `messages` | What the thickness counts. With `--by tool`, it is always the count of the tool calls, and `--measure tokens` is a usage error. |
| `--top <N>` | `12` | The `N` largest layers keep their name. The others go into one gray layer, `other`. When a layer that keeps its name has the name `other`, the gray layer has the name `(other)`. |
| `--bucket <day\|week>` | `day` | The width of a bucket: a calendar day or an ISO week, in the local time zone. |
| `--since <DATE>` | the first entry that counts | The first day of the range (`YYYY-MM-DD`, local, inclusive). |
| `--until <DATE>` | the last entry that counts | The last day of the range (`YYYY-MM-DD`, local, inclusive). |
| `--projects-dir <DIR>` | `~/.claude/projects` | The directory that holds the transcripts. |
| `-o`, `--output <FILE>` | `ccviz-stream.html` | The page to write. The default is in the current directory. The command replaces a file that exists. |

### What counts

- **The entries.** `ccviz` uses each entry of the type `user` or `assistant` that has a `timestamp`. The
  result of a tool call is an entry of the type `user` too.
- **The project.** The project is the last component of the working directory. A path in
  `X-worktrees/` counts for `X`, thus all of the worktrees that `nwt` makes for a repository are in one
  layer with that repository.
- **The model.** Only an answer has a model. Thus `--by model` does not count the entries of the type
  `user`.
- **The tokens.** `--measure tokens` is the sum of `input_tokens` and `output_tokens`. It does not hold
  the tokens of the cache. A transcript holds one answer on more than one line, and each line holds a
  usage. Thus the tokens of an answer count one time for each `message.id`, with the largest usage, also
  when two files hold the same answer. `--measure messages` counts each entry.
- **The tool calls.** Each `tool_use` item is one tool call. A copy of a session repeats the ID of the
  item, thus each ID counts one time, also when two files hold it.
- **The name `(unknown)`.** This layer holds the entries with no working directory or with no model.
- **An empty bucket.** A bucket with no entry inside the range has the value 0.

### The page

The page is one file. It holds inline SVG, CSS, and JavaScript, and it asks the network for nothing.

- **Privacy.** The page holds names of layers, dates, and numbers. It never holds the text of a prompt,
  of an answer, or of a tool call.
- **The shape.** The baseline is the "wiggle" baseline of
  [Byron and Wattenberg](https://leebyron.com/streamgraph/): it makes the sum of the squared slopes of
  the edges smallest. The layers with the earliest peak are in the middle. An edge is a smooth curve
  that never goes past its data. A layer with the value 0 at two buckets has no thickness between
  them.
- **The colors.** The page has 36 colors, and gray for the layer of the others. The first 12 are the
  easiest to tell apart, and the other 24 are lighter and darker forms of them. When `--top`
  is above 36, the colors start again. Two layers of one color can then touch and look like one layer,
  where each layer between them is 0.

### When something is wrong

A file or a line that `ccviz` cannot read never stops a run. The closing line on standard error gives
the counts:

```text
files read: 19,828, files not readable: 0, entries used: 1,348,821, lines skipped: 0
```

A skipped line is not a JSON object, or its `timestamp` is not a time. A line of a different type is
not in this count.

These cases stop the run with status 1 and a message that gives the next step: a projects directory
that does not exist, a range that holds no entry, a range of more than 10,000 buckets, and a page that
cannot be written. A usage error has status 2.

### Speed

`ccviz` reads the files on one thread for each processor. On 2026-12-24, on a Linux machine with 32
processors, it read 19,828 files (21 GB) in 1.5 s to 2.6 s from the file cache of the system. `jq`
needed 13.4 s for the same files, in 16 processes.
