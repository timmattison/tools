# ccviz (Claude Code visualizer)

Draws pictures of the work in the Claude Code transcripts.

Claude Code keeps each session as a JSONL file below `~/.claude/projects`. `ccviz` reads all of these
files, also the files of the subagents, and draws a picture of them. Each picture is a subcommand.

```bash
cargo install --git https://github.com/timmattison/tools ccviz
ccviz stream    # the activity of all projects over time
ccviz replay    # the sessions of this repository, as they move through its files
ccviz skyline   # a 3D model of the activity of one year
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

## ccviz replay

`ccviz replay` draws an animation of the sessions of one project, as [Gource](https://gource.io) does it
for the authors of a repository. The tree of the files grows on the screen, and each session moves to
the files that it reads and changes.

```bash
ccviz replay                                   # the repository that holds the current directory
ccviz replay --project ~/code/tools            # a different project
ccviz replay --since 2026-12-20 --duration 60  # the last days, in 1 minute
```

The command prints the path of the page on standard output. It does not open a browser.

### The options of replay

| Option | Default | Effect |
| --- | --- | --- |
| `--project <DIR>` | the repository that holds the current directory | The project. It can be a directory that is gone. A worktree counts as its repository. |
| `--duration <SECONDS>` | `120` | The longest play time. |
| `--max-gap <SECONDS>` | `60` | The longest gap between two events, in seconds of real time. |
| `--max-events <N>` | `50000` | The most events on the page. |
| `--since <DATE>` | the first event | The first day of the range (`YYYY-MM-DD`, local, inclusive). |
| `--until <DATE>` | the last event | The last day of the range (`YYYY-MM-DD`, local, inclusive). |
| `--projects-dir <DIR>` | `~/.claude/projects` | The directory that holds the transcripts. |
| `-o`, `--output <FILE>` | `ccviz-replay.html` | The page to write. The default is in the current directory. The command replaces a file that exists. |

### What the replay shows

- **The events.** Each call of `Read` is a read. Each call of `Edit`, `Write`, `MultiEdit`, or
  `NotebookEdit` is a change. A copy of a session repeats the ID of a call, thus each ID counts one time.
  The replay does not show the files that a shell command reads or changes.
- **The sessions.** A session belongs to the project when its working directory is the project or is
  below it. Each session is one large dot, and each of its subagents is one small dot.
- **The worktrees.** `<repository>-worktrees/<name>/` and `<repository>/.claude/worktrees/<name>/` count
  as the repository itself, also when the worktree is gone. Thus a file has one place in the tree for all
  worktrees.
- **The files outside the project.** They are below one node, `(outside)`, and only their names show. Two
  such files with the same name are one dot.

### The play time

Most of the real time has no event. Thus the replay does not run at one constant speed:

1. It cuts each gap between two events to `--max-gap`.
2. The gaps must fit in `--duration` together with the time before the first event (at most 1 s) and the
   time after the last event (at most 2 s). If they do not fit, the command makes all gaps smaller by the
   same factor. It never goes slower than the real time, thus a short history ends before `--duration`.

When there are more events than `--max-events`, the replay keeps each change first, and then an even
sample of the reads. If the changes alone are too many, it keeps an even sample of the changes. The
command says how many events it left out.

### The page of the replay

The page is one file, and it asks the network for nothing. It has a play and pause button, a speed
control, and a scrub bar. When the scrub bar has the focus, an arrow key moves the replay by 1 second.
The page also shows the local date and time of what is on the screen.

- **The tree.** The root of the project is in the center. Each directory is inside the angle of its
  parent, and the angle is in proportion to the count of the files.
- **The colors.** A file appears at its first event. It gets bright at each event, blue for a read and
  orange for a change, and then it fades.
- **Privacy.** The page holds the name of the project, the paths of the files below the project, times,
  and the first 8 characters of each session ID. It never holds the text of a prompt, of an answer, or
  of a file. It holds only the name of a file outside the project, and never its directory.

## ccviz skyline

`ccviz skyline` makes a 3D model of one year, with one column for each day. The height of a column shows
the activity of that day, for all projects together. You can look at the model in a 3D viewer, and you can
print it on a 3D printer.

```bash
ccviz skyline                                   # this year: ccviz-skyline.glb and ccviz-skyline.png
ccviz skyline --year 2025 --measure tokens      # the tokens of a different year
ccviz skyline -o year.stl -o year.3mf           # two files for a slicer
ccviz skyline --script-only                     # only the script: ccviz-skyline.sculta
```

The command prints the path of each file on standard output.

### Install Sculta

[Sculta](https://github.com/wrong-nebula/sculta) makes the model. `ccviz` writes a script in the language
of Sculta, and it starts the command `sculta`. Install the version that the script is written for:

```bash
npm install --global sculta-3d@0.5.0
```

The package needs Node.js 18 or later, and it needs no GPU. `--script-only` does not need it.

**The license.** Sculta has the license GPL-3.0, and `ccviz` has the license MIT. `ccviz` starts `sculta`
as a separate program. It holds no code of Sculta, and it has no crate dependency on Sculta.

### The options of skyline

| Option | Default | Effect |
| --- | --- | --- |
| `--year <YYYY>` | the current year | The year of the model, in the local time zone. |
| `--measure <messages\|tokens>` | `messages` | What the height counts. It has the same meaning as in [`ccviz stream`](#what-counts). |
| `--scale <sqrt\|linear>` | `sqrt` | How a value becomes a height. With `sqrt`, a small day stays visible beside a large one. With `linear`, the height is in proportion to the value. |
| `--projects-dir <DIR>` | `~/.claude/projects` | The directory that holds the transcripts. |
| `-o`, `--output <FILE>` | `ccviz-skyline.glb` and `ccviz-skyline.png` | A file to write. Give the option one time for each file. The extension selects the format. The defaults are in the current directory. The command replaces a file that exists. |
| `--script-only` | off | Writes only the script, and does not start `sculta`. The default file is `ccviz-skyline.sculta`, and only one `-o` is possible. |
| `--sculta <PATH>` | `sculta` | The command: a path, or a name on `PATH`. |

The path of a model or of an image cannot hold a comma, because `sculta` reads a comma as the end of a path.
It also cannot end with white space, because `sculta` removes that white space.

### The model

- **The grid.** A week is one step from the left to the right, and it starts on a Monday. Monday is at the
  back, and Sunday is at the front. A year has 53 or 54 weeks, because its first and its last week can hold
  less than 7 days.
- **The heights.** The largest day of the year has a height of 30 mm. A day with no activity has no column.
  Each other day has a height of at least 0.2 mm, so that a printer can make it.
- **The colors.** The color of a column is in proportion to its height, from a light blue to a dark blue. An
  STL file holds no color.
- **The base.** It is 160 mm long, 28.4 mm deep, and 10 mm high. Its front has the raised text
  `Claude Code` and the year. The font of Sculta has only capital letters.
- **The check.** The last lines of the script make sure that the model is one connected solid that stands on
  the ground. If it is not, `sculta` writes no file, and the run stops.
- **Privacy.** The script and the model hold the height of each day, the year, and the text `Claude Code`.
  They never hold the name of a project, a path, or the text of a session.

### Open or print the result

- **`.glb`**: open it in a glTF viewer, or import it into Blender (File > Import > glTF 2.0).
- **`.png`**: an image with four views of the model. For one large view, start `sculta` with the script:

  ```bash
  ccviz skyline --script-only
  sculta render --view iso --size 1600 --out large.png ccviz-skyline.sculta
  ```

- **`.stl` or `.3mf`**: open it in the slicer of your 3D printer. The unit is the millimeter. An STL file
  does not name its unit, thus select millimeters if the slicer asks. Put the base flat on the bed, which
  must have room for 160 mm.

## When something is wrong

A file or a line that `ccviz` cannot read never stops a run. The closing line on standard error gives
the counts:

```text
files read: 19,828, files not readable: 0, entries used: 1,348,821, lines skipped: 0
```

A skipped line is not a JSON object, or it is a `user` or `assistant` entry whose `timestamp` is not a
time.

These cases stop the run with status 1 and a message that gives the next step:

- a projects directory that does not exist, and a page or a script that cannot be written
- `ccviz stream`: a range that holds no entry, and a range of more than 10,000 buckets
- `ccviz replay`: a project with no event in the range, and no `--project` in a directory that is in no
  git repository
- `ccviz skyline`: a year with no entry, or with no token for `--measure tokens`, a `sculta` that cannot be
  started, and a `sculta` that fails. When `sculta` fails, the message shows the first 10 lines of its error.
  It also gives the path of the script, which stays in the temporary directory, and the command that you can
  run again

A usage error has status 2.

## Speed

`ccviz` reads the files on one thread for each processor. On 2026-12-24, on a Linux machine with 32
processors, it read 19,828 files (21 GB) in 1.5 s to 2.6 s from the file cache of the system. `jq`
needed 13.4 s for the same files, in 16 processes.
