# beta - Terminal Session Recorder and Player

`beta` is a terminal session recorder and player that captures all terminal output with high-resolution timestamps, allowing you to record and replay terminal sessions exactly as they happened. Because Betamax was always better than VHS.

## Features

### Recording & Playback
- Records all terminal input and output with microsecond precision timestamps
- Plays back recordings with accurate timing
- Supports playback speed control (slow down or speed up)
- Pause/resume functionality during playback
- Rewind and fast-forward by 5 seconds using arrow keys
- Optional gzip compression for recordings
- JSON-based recording format for easy parsing and manipulation
- Terminal size tracking and restoration

### Export Options
- **Web Export**: Generate self-contained HTML files with embedded JavaScript player
- **Video Export**: Create MP4 or GIF videos from terminal recordings
- **High-quality text rendering**: Uses JetBrains Mono Nerd Font with programming ligatures and icons
- Multiple theme support (Dracula, Monokai, Solarized Dark/Light)
- Configurable video settings (FPS, resolution, optimization)
- No external dependencies for web playback

## Installation

```bash
cargo install --path .
```

Or from the tools repository:

```bash
cargo install --git https://github.com/timmattison/tools beta
```

## Usage

### Recording a Session

Basic recording:
```bash
beta record
```

Record with custom output file:
```bash
beta record -o session.json
```

Record a specific command:
```bash
beta record -c "npm test"
```

Record with compression:
```bash
beta record --compress -o session.json.gz
```

#### Stopping Recording

To stop the recording, end the recorded program. In a shell, type `exit` or
press `Ctrl-D`. `beta` then saves the recording and exits with the status 0.

`beta` has no key of its own that stops a recording, because each key goes to
the recorded program. `Ctrl-C` thus interrupts the recorded program, and the
recording continues.

A signal also stops the recording. `beta` ends the recorded program, saves the
recording, and exits with 128 plus the number of the signal:

| Signal | Source | Exit status |
| --- | --- | --- |
| SIGHUP | A closed terminal window, a dropped SSH session, or a killed tmux pane | 129 |
| SIGINT | `kill -INT` from a different terminal | 130 |
| SIGTERM | `kill` from a different terminal | 143 |

`beta` ends the recorded program as a closed terminal does: it sends SIGHUP to
the program, to the command in the foreground, and to each background job, also
a job that the shell disowned. After 3 seconds, `beta` sends SIGKILL only to
what still runs of the program or of the foreground command. A background job of
an interactive shell thus continues if it ignores SIGHUP, for example with
`nohup`. A script has no job control, so its background jobs are in the process
group of the script. Thus the SIGKILL ends such a job too, also with `nohup`. A
process with a session of its own, for example from `setsid`, gets no signal.

After the recorded program ends, or after a stop signal, `beta` waits at most
2 seconds for the terminal to show the last output. The recording holds all of
that output.

If the parent of `beta` set one of these signals to ignore, that signal has no
effect. When such a run ignores SIGHUP and its terminal closes, the recording
continues until the recorded program ends.

A program at its prompt or a program that reads lines then gets the end of its
input, again each second. Thus a shell ends after its command. A line that you
typed but did not submit does not run.

If you type an unfinished here-document during a command of `bash` or `zsh`, the
shell does not run it on Linux. On macOS, `bash` can run such a here-document.
With `zsh` on macOS, the recording can continue until a signal stops `beta`.

A command of an interactive shell that reads single keys, for example an editor
or a second shell, gets no key, because a key can change or interrupt its work.
The recording then continues until that command ends, or until a signal stops
`beta`.

A script has no job control, so `beta` cannot tell its command from a shell at
its prompt. A command of a script that reads single keys, for example `ffmpeg`,
gets a `Ctrl-D` each second. It also gets a `Ctrl-C`, which can stop the script,
in two cases: a key came at a time when the script read single keys, or you did
not submit the last line that you typed. The answer of the terminal to a query,
for example for the cursor position, also counts as a key.

### Playing Back a Recording

Basic playback:
```bash
beta play session.json
```

Play at double speed:
```bash
beta play session.json -s 2.0
```

Start playback paused:
```bash
beta play session.json --paused
```

### Exporting Recordings

Export to self-contained HTML:
```bash
beta export web session.json -o session.html
```

Export to video with custom theme:
```bash
beta export video session.json -o session.mp4 --theme dracula --fps 30
```

Export to optimized GIF:
```bash
beta export video session.json -o session.gif --fps 15 --optimize-web
```

A recording can hold chapters (see [Recording Format](#recording-format)). The
HTML player shows one marker for each chapter on its progress bar, and a click
on a marker moves the player to that chapter. An MP4 gets the chapters as
chapter metadata, which video players show as a chapter list. Both exports skip
a chapter whose time is below 0 or after the duration. The MP4 also skips a
chapter that starts less than 1 ms before the next one or before the end, and
the export says how many chapters it skipped. A GIF has no chapters, and the
export says so.

A recording can also hold annotations. Each annotation is a text or a highlight,
and it shows for a time. Only the HTML player shows a highlight, by the rules of
[Highlights in the HTML player](#highlights-in-the-html-player).

The HTML player, an MP4, and a GIF show a text annotation over or beside the
terminal. A text above or below the terminal goes into a band. Each band keeps
the height of its tallest text, thus the page does not move when a text appears,
and the frame size of a video stays the same. An overlay text goes over the
terminal, with the top-left corner of its box on a cell. A fade text fades in
after its start and fades out before its end. Each fade lasts at most half the
duration of the text, thus each text reaches full opacity. A long text wraps at
the right edge of the terminal, between two words or after a hyphen in a word.
`beta play` shows the text annotations too, by the rules of
[Annotations in `beta play`](#annotations-in-beta-play).

The HTML player keeps its time running after the last event until the last
annotation ends. The page of a recording with no annotation holds no annotation
code. The page of a recording with annotations keeps the terminal at the columns
and the rows of the recording. If the recording is wider than the page, the
terminal gets a smaller font.

### Highlights in the HTML player

An annotation can hold a highlight of a region of the screen in place of a text.
Only the HTML player draws the highlights. A video and `beta play` leave them out,
and the report of `beta export video` says how many highlights are not in the
video.

- **Row range**: the rows of the range stay clear, and a dim area covers the other
  rows: black, at an opacity of 0.6. Two row ranges at the same time each cover the
  rows of the other one.
- **Box**: a border of 2 px goes around the region, outside its cells.
- **Arrow**: the tip touches the edge of its cell, and the arrow is outside the
  cell. Its direction is the way that it points: an arrow with the direction `left`
  is at the right of its cell. It is 3 cell heights long and 1 cell height wide.
- **Layers**: a dim area is under each box and each arrow, and these are under each
  text. Thus a dim area never makes another annotation dim.
- **Outside the screen**: a row or a column outside the screen becomes the last
  one.
- **Fade**: a highlight fades as a text does. Each fade lasts at most half the
  duration.

### Zooms in the HTML player

A recording can hold zooms. During a zoom, the view of the HTML player moves into
a region of the screen, and the other cells become dim. Only the HTML player shows
the zooms. A video and `beta play` leave them out, and the report of
`beta export video` says how many zooms are not in the video.

- **Move**: the view moves in after the start, and it is back at the full screen at
  the end. Each move starts and stops slowly, and it lasts at most half the
  duration.
- **Scale**: the terminal gets at most `level` times larger. If the region does not
  fit into the view at that scale, the scale is smaller, thus the whole region
  shows.
- **Place**: the center of the region goes to the center of the view. Near an edge
  of the screen, the view stops at that edge.
- **Dim**: black at an opacity of 0.6 covers the cells outside the region.
- **Annotations**: the highlights and the texts over the terminal move with it, and
  they are not dim. A text above or below the terminal stays at its place.
- **Selection**: while the terminal is scaled, it gets no pointer, because
  xterm.js then finds the wrong cell. To select text or to open a link, pause at a
  time when the full screen shows.
- **Two zooms at the same time**: the view goes from the region of the first zoom to
  the region of the second zoom with no jump, except for a transition of 0 s.
- **Outside the screen**: a row or a column outside the screen becomes the last
  one.

The player keeps its time running after the last event until the last zoom ends. A
page with a zoom keeps the terminal at the columns and the rows of the recording, as
a page with an annotation does. The page of a recording with no zoom holds no zoom
code.

### Annotations in a video

A video draws the text of an annotation with the font of the terminal. A band
makes the frame of a video higher. With `--resolution`, the video keeps the
exact size, and the terminal and the bands scale down to fit into it. They
never scale up. A recording with no band does not scale: `--resolution` cuts
the frame, or adds empty space at the right and at the bottom. An MP4 and a GIF
can be at most 65535 px high. From 159 columns, the limit is lower, because
FFmpeg also limits the area of a frame. For example, it is 53048 px for 200
columns. Without `--resolution`, an export whose bands make the frame higher
than its limit fails, and the error names the highest annotation and the limit.
An export also fails when its frame has a larger area than FFmpeg can open,
which is about 268 million pixels, with or without `--resolution`.

### The report for a program

`beta export video` writes a report to stdout while it runs. By default, the
report is text for a person. A program that shows the progress of an export
asks for JSON:

```bash
beta export video session.json -o session.mp4 --progress json
```

Each line of stdout is then one JSON object, and `event` names its kind:

```json
{"event":"message","text":"Resolution: 2160x1592"}
{"event":"frame","done":31,"total":300,"percent":10}
```

| `event` | Keys | Meaning |
|---|---|---|
| `frame` | `done`, `total`, `percent` | FFmpeg got `done` of `total` frames. `percent` is a whole number, rounded down. |
| `message` | `text` | One line of the text report. |

The first frame, each 30th frame after it, and the last frame have a `frame`
line. FFmpeg can need more time after the last frame. Thus the video is
complete when `beta` ends with status 0, not when `percent` is 100. An error
goes to stderr as text, and `beta` then ends with a different status. A program
must ignore an event and a key that it does not know.

### The cursor in a video

A video shows the cursor that the recording sets:

| Sequence | What the video shows |
|---|---|
| `CSI ? 25 h`, `CSI ? 25 l` | The cursor, or no cursor. |
| `CSI Ps SP q` (DECSCUSR) | `0` and `1` give a blinking block, and `2` a steady one. `3` and `4` give an underline, and `5` and `6` a bar. An odd number blinks. |
| `CSI ? 12 h`, `CSI ? 12 l` | A blinking cursor, or a steady one. The shape stays. |
| `OSC 12`, `OSC 112` | A cursor of that color, or a cursor in the text color of its cell. |

For `OSC 12`, the video knows `#rrggbb`, `rgb:rr/gg/bb`, `rgb:rrrr/gggg/bbbb`,
and a color name of X11 with no number in it, for example `orange`. Another
value changes nothing.

A recording with none of these sequences has a steady block. A reset of the
terminal (RIS, DECSTR, or DECSCL) also gives a visible, steady block, and it
keeps the color, as in xterm.

A block fills its cell, and the character below it shows in the background color
of the cell. An underline is a line at the bottom of the cell, and a bar is a
line at its left. A blinking cursor is on for 0.5 s and then off for 0.5 s, as
in the HTML player. Each output event starts the blink again, thus the cursor
stays on while a program writes.

### Annotations in `beta play`

`beta play` draws each text annotation in the cells of your terminal, on top of
the screen of the recording. When the annotation ends, the cells under it come
back. In this section, an annotation is a text annotation, because `beta play`
does not draw a highlight.

- **Overlay**: the box starts at the row and the column of the annotation. A
  cell outside the recording becomes the last column or the last row.
- **Above and below**: the text goes outside the rows of the recording when your
  terminal has room there for all of its lines. Else, it goes over the top rows
  or the bottom rows of the recording. The annotations above get the free rows
  first. The recording then starts lower, and it does not move during the
  playback.
- **Colors**: a `background` that is not `#rrggbb` gives a text with no box. A
  `foreground` that is not `#rrggbb` gives the default text color.
- **Fade**: a terminal cell has no opacity. Thus the two colors of the
  annotation move from the default background to their full values, and back
  before the end. The default background is the color that the recording sets
  with OSC 11, or else black. Each fade lasts at most half the duration of the
  annotation, as in the exports.
- **Size**: `font_scale` and `corner_radius` do not apply to terminal cells.
  Each character has the size of the terminal text, and each box has square
  corners.

The annotations stay correct after a pause, a seek, a change of speed, and a
change of the size of your terminal. The playback continues after the last event
until the last annotation ends, but not after the `duration` of the recording.

For a recording that shows a text annotation, `beta play` runs the output through
the terminal emulator of the video export, and it draws the cells of that
emulator. Thus a sequence that is not in the cells, for example a window title
or a hyperlink, does not get to your terminal. If your terminal is smaller than
the recording, it shows only the top-left part, and `beta play` says so before
the start. Such a recording can have at most 1,000,000 cells. For each other
recording, also one that has only highlights, `beta play` writes the recorded
bytes directly.

The emulator does not do all that a real terminal does. Thus one annotation can
change how the recording looks, and a video has the same limits. For example:

- Each blank cell that an erase, an insert, a delete, or a scroll makes gets the
  default background, not the current one. A colored bar can thus lose its fill.
- The alternate screen has no cells of its own. When a full-screen program such
  as `vim` ends, its text stays on the screen.
- A character of no width, such as a combining accent, does not show. A file
  name of macOS can hold such accents.
- Insert mode (`CSI 4 h`) does nothing. New text replaces the text at the cursor
  and does not move it to the right.
- `CSI b`, which repeats the last character, does nothing.

### Playback Controls

During playback, you can use the following keyboard controls:

- **Space**: Pause/Resume playback
- **←**: Rewind 5 seconds
- **→**: Fast-forward 5 seconds
- **↑**: Increase playback speed
- **↓**: Decrease playback speed
- **q** or **Esc**: Quit playback

## Recording Format

The recording format is JSON-based and compatible with asciinema v2 format structure:

```json
{
  "version": 2,
  "width": 80,
  "height": 24,
  "timestamp": 1234567890.123,
  "duration": 123.456,
  "command": "bash",
  "title": "Terminal recording at 2024-01-01 12:00:00",
  "env": {},
  "events": [
    {"time": 0.0, "type": "o", "data": "$ "},
    {"time": 1.234, "type": "i", "data": "ls\r"},
    {"time": 1.345, "type": "o", "data": "file1.txt  file2.txt\r\n$ "}
  ],
  "chapters": [
    {"time": 1.234, "label": "List the files"}
  ],
  "annotations": [
    {
      "start": 1.5,
      "duration": 3.0,
      "text": "These are the files of the project",
      "position": {"kind": "overlay", "row": 2, "column": 10},
      "style": {"background": "#ffd75f", "foreground": "#1e1e1e", "font_scale": 1.0, "corner_radius": 0.5},
      "transition": {"kind": "fade", "seconds": 0.25}
    },
    {
      "start": 5.0,
      "duration": 3.0,
      "highlight": {"kind": "rows", "first_row": 5, "last_row": 10},
      "transition": {"kind": "instant"}
    }
  ],
  "zooms": [
    {
      "start": 9.0,
      "duration": 4.0,
      "level": 2.0,
      "region": {"first_row": 5, "last_row": 10, "first_column": 0, "last_column": 39},
      "transition_duration": 0.5
    }
  ]
}
```

Event types:
- `"o"`: Output from the terminal
- `"i"`: Input to the terminal

`chapters` is optional. Each chapter has a time in seconds from the start and a
label. `beta record` writes no chapters. The `nle` editor writes them, in time
order. A file with no `chapters` key has no chapters.

`annotations` is optional too. An annotation holds a text or a highlight. An
annotation with the two keys `text` and `highlight` is an error. Each annotation
has these keys:

- `start` and `duration`: the time in seconds from the start of the recording,
  and how long the annotation shows.
- `transition`: `{"kind": "instant"}`, or `{"kind": "fade", "seconds": S}` for
  a fade in and a fade out of `S` seconds. Each fade lasts at most half the
  `duration`.

A text also has these keys:

- `text`: the text. A line end in it starts a new line.
- `position`: `{"kind": "above"}` or `{"kind": "below"}` for a band above or
  below the terminal, or `{"kind": "overlay", "row": R, "column": C}` for a box
  over the terminal. Row 0 is the top row, and column 0 is the left column.
- `style`: the CSS colors `background` and `foreground` (`#rrggbb`),
  `font_scale` (a multiple of the size of the terminal text), and
  `corner_radius` (in units of the size of the annotation text). An export
  limits `font_scale` to 0.25 through 4, and `corner_radius` to 0 through 2.
  `beta play` does not use these two keys. A
  video with a `background` that is not `#rrggbb` shows the text with no box,
  and a `foreground` that is not `#rrggbb` gives the text color of the theme.

A highlight also has the key `highlight`, with one of these values. The first and
the last row and column are in the region, and `color` is a CSS color:

- `{"kind": "rows", "first_row": R, "last_row": R}` for a range of rows.
- `{"kind": "box", "first_row": R, "last_row": R, "first_column": C, "last_column": C, "color": "#ff5555"}`
  for a box around a range of rows and columns.
- `{"kind": "arrow", "row": R, "column": C, "direction": "left", "color": "#ffd75f"}`
  for an arrow that points at a cell. `direction` is `up`, `down`, `left`, or
  `right`.

`beta record` writes no annotations. The `nle` editor writes them, in the order
of their start.

`zooms` is optional too. Each zoom has these keys:

- `start` and `duration`: the time in seconds from the start of the recording when
  the view starts to move, and the time until it is back at the full screen.
- `level`: the largest scale of the terminal. The player limits it to 1 through 8.
- `region`: the rows and the columns that stay clear. Row 0 is the top row, and
  column 0 is the left column. The last row and the last column are in the region.
- `transition_duration`: the length in seconds of the move in, and of the move
  back. Each move lasts at most half the `duration`.

`beta record` writes no zooms. The `nle` editor writes them, in the order of their
start.

## Examples

### Recording Examples

#### Record a build process
```bash
beta record -o build.json -c "cargo build --release"
```

#### Record an interactive session
```bash
beta record -o demo.json
# ... do your work ...
# Press Ctrl-D or type 'exit' to finish
```

#### Create a compressed recording
```bash
beta record --compress -o session.json.gz
```

### Playback Examples

#### Play back at half speed
```bash
beta play demo.json -s 0.5
```

#### Start playback paused
```bash
beta play demo.json --paused
```

### Export Examples

#### Export to Web (HTML)
```bash
# Basic web export
beta export web demo.json -o demo.html

# With Dracula theme
beta export web demo.json -o demo.html --theme dracula

# With compressed data embedding
beta export web demo.json -o demo.html --compress
```

#### Export to Video
```bash
# Basic MP4 export
beta export video demo.json -o demo.mp4

# Create an optimized GIF
beta export video demo.json -o demo.gif --fps 15 --optimize-web

# High-quality video with custom settings
beta export video demo.json -o demo.mp4 --fps 60 --resolution 1920x1080 --theme monokai

# Web-optimized MP4
beta export video demo.json -o demo.mp4 --optimize-web --theme solarized-dark

# Render with exactly one font file, and skip the system fonts
beta export video demo.json -o demo.mp4 --font ~/fonts/SourceCodePro-Regular.ttf
```

**Font Requirements for Video Export:**

**Recommended (Best Quality):**
- **JetBrains Mono Nerd Font** - Modern coding font with programming ligatures and icons
  - Download: https://github.com/ryanoasis/nerd-fonts/releases
  - macOS: `brew tap homebrew/cask-fonts && brew install font-jetbrains-mono-nerd-font`
  - Linux: Download and extract to `~/.local/share/fonts/`

**Fallback Options:**
- macOS: Monaco or Menlo (pre-installed)
- Linux: `sudo apt install fonts-dejavu fonts-liberation`

**One font file:** `--font <PATH>` renders with exactly that TTF or OTF file and skips the system fonts. The frames then do not depend on the fonts of the machine.

## Technical Details

- Uses pseudo-terminals (PTY) to capture all terminal I/O
- **Transparent byte-level recording** - no interpretation of escape sequences
- **Signal handling**: SIGHUP, SIGINT, and SIGTERM save the recording before `beta` exits
- **Thread-based I/O** for reliable data capture and storage
- Preserves all ANSI escape sequences and terminal control codes exactly
- Records terminal dimensions for accurate playback
- Direct stdin/stdout to PTY forwarding for zero interference
- Async playback engine for smooth performance
- The video export is the shared crate `termvideo` (`src/termvideo/`): the fonts, the draw of each frame, the annotations, the chapters, and the pipe to FFmpeg. `beta` keeps the command line and the text of the report
- **Automatic recording save** on shell exit, a closed terminal, or a stop signal

## Recording Controls

- **Stop recording**: Type `exit` in the shell, or end the recorded program
- **Interactive programs**: All keyboard input, `Ctrl-C` included, and escape sequences pass through transparently
- **Recovery**: `beta` saves the recording when the shell exits unexpectedly, when the terminal closes, and when SIGINT or SIGTERM stops `beta` (see [Stopping Recording](#stopping-recording))

## Limitations

- Currently only supports Unix-like systems (Linux, macOS)
- Requires a terminal environment for recording
- Does not capture terminal resize events during recording (uses initial size)