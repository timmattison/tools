# nle (non-linear editor)

A desktop application for the terminal recordings that `beta` writes. It opens
a `.json` or `.json.gz` recording, makes an edit project of it, shows its
metadata, shows its clips on a timeline, plays the edited recording in its
preview pane, and exports the edited recording. The window can add, edit, and
remove the chapter markers, the annotations, and the [zooms](#zooms) of the
project, and the timeline shows them. Under the tracks, the timeline shows the marks of the
filters and the markers of the analyzers on a strip of the edited recording. The
window also loads your [plugins](#plugins): filters, analyzers, and renderers.

The preview pane draws the terminal of the edited recording at the playhead,
the red line on the timeline. **Play** plays
the recording from the playhead, and the same button then says **Pause**.
**Stop** stops playback and goes back to the start. Playback stops at the end,
and **Play** at the end starts again from the beginning. The readout shows the
time of the playhead and the duration of the edited recording. The **Theme**
menu selects one of the palettes of `beta export --theme`: Auto, Dracula,
Monokai, Solarized Dark, or Solarized Light. The terminal grows or shrinks to
fit the pane, and each edit shows in the preview at once. A new recording opens
stopped, at time zero.

The timeline shows the clips of the project on their tracks, in project time:
the times before the filters change them. Each clip is a block with the title
of its recording, and the lines in the block show how many events each part of
the clip holds. The ruler above the tracks shows the time, and its labels
adapt to the zoom. A dashed line marks the start of a clip whose terminal size
differs from the size of the clip that plays before it, with the new size as
its label. A clip that plays nothing gets no line: for example a clip with no
length, or a clip that a clip on a later track cuts at its start. A blue line
marks the time of each chapter, with its label on the ruler. A yellow bar at
the bottom of the tracks marks the time of each annotation, with the first line
of its text that is not blank. The list shows the same label. The bar of a
highlight shows its kind and its place, for example `Row range: rows 5 to 10`. An
orange bar above the yellow bars marks the time of each zoom, with its level. A
green line marks each pause that you added, with the duration of the pause as its
label. A purple line with a block (`█`) marks each place where a redaction changed
the recording.

- Click **−** or **+** to zoom out or in, or click the tracks and press `-` or
  `+`.
- Hold Cmd or Ctrl and turn the wheel to zoom at the pointer.
- Scroll horizontally, or hold Shift and turn the wheel, to move along the
  timeline.
- Click **Fit**, or press `0`, to show the whole project. A new recording opens
  with the whole project in view.

The playhead shows on the timeline at its time of the project. A filter that
changes the speed or cuts time moves the edited recording away from the time
of the ruler, and the render gives a map between the two times (see **Time
map** below). The preview and the readout show the time of the edited
recording.

- Click the ruler or an empty area of a track to pause and move the playhead
  to that time. Drag on the ruler to scrub the preview. A click on a clip does
  not move the playhead. Click the label of a chapter to go to the chapter.
- During playback, the timeline scrolls one window when the playhead leaves
  the window.
- An edit that changes time keeps the playhead at its place on the timeline,
  and the preview shows the same part of the recording. An undo does the same.

Click the tracks, so the timeline has the focus. Then these keys control
playback. They do nothing while a text field of a panel has the focus, and
they do nothing with Cmd, Ctrl, or Alt.

| Key | What it does |
| --- | --- |
| Space | Play, or pause during playback. At the end, play from the start. |
| `l` | Play forward. Each more press doubles the speed, up to 8 times. |
| `j` | Play back. Each more press doubles the speed, up to 8 times. |
| `k` | Pause. |
| Left arrow, right arrow | Pause, and move one frame (1/30 s) back or forward. |
| `a` | Go to the start. |
| `e` | Go to the end. |
| `i` | Set the start of the selection at the playhead. |
| `o` | Set the end of the selection at the playhead. |
| `x` | Remove the selection. |

A held arrow key moves frame after frame. A held `j`, `l`, or space does the
action one time. A key that moves the playhead also scrolls the timeline to it.

Drag on an empty area of a track to select a region of the timeline. The
timeline shows the region as a blue band:

- The press moves the playhead to that time, and the playhead stays there
  during the drag. The drag starts after the pointer moves 4 px. A shorter
  press is a click, and it changes no selection.
- The region is between the time of the press and the time under the pointer.
  The release keeps it. Press Escape during the drag to put back the selection
  of before the press.
- With no selection, `i` selects from the playhead to the end of the project,
  and `o` selects from the start of the project to the playhead. With a
  selection, they move only one end of it.
- The selection fills the start and the end of the speed panel and of the
  fast-forward panel. See the text about those panels below.
- A new recording opens with no selection.

Drag the block of a clip to move the clip in time, or to another track:

- The drag starts after the pointer moves 4 px. A shorter press is a click,
  and it moves nothing.
- During the drag, only the block moves. The project changes at the release,
  with one edit, thus one **Undo** puts the clip back.
- An edge of the clip snaps to the nearest target within 10 px: time 0, the
  playhead, and the start and the end of each other clip on each track. A
  start that snaps to no target goes to the nearest whole millisecond, or
  back to its start before the drag when that is as near.
- Move the pointer half a track or more up or down to put the clip on the
  track above or below.
- Press Escape during the drag to stop it. The project does not change. If
  the window does not get the release, the next move of the pointer also
  stops the drag with no change.
- A moved clip can overlap a clip on another track. Then the later start
  wins, as the list below says.

Hold Alt (Option on macOS) when you press on the block of a clip, and drag, to
put the clip at a new place in the play order of its track:

- The drag starts after the pointer moves 4 px, as a move does. During the
  drag, only the block and a yellow insertion mark move. The block does not
  snap.
- The mark shows when the front edge of the block passes the middle of a
  neighbor clip on the same track. The front edge is the end of the block
  when you drag it to the right, and its start when you drag it to the left.
  The mark is at the start of the clip that the dragged clip goes before, or
  at the end of the last clip.
- If clips of the track overlap, the front edge can be past the middle of a
  neighbor clip already at the press. Then the mark can show as soon as the
  drag starts, at 4 px. A drag back past the place of the press removes that
  mark. Thus each order is possible, also a swap of a clip that lies inside
  another clip.
- At the release, the clip goes to the place of the mark, with one edit. The
  clips of the track then play back to back, from the start of the first clip
  of the track, as with **Move Earlier** and **Move Later**. One **Undo** puts
  the old order back.
- A release on another track, or when no mark shows, changes nothing. Escape
  stops the drag with no change.
- The press decides the kind of the drag. A press with no Alt held is a move,
  also when you press Alt later in the drag. A press with Alt held on a trim
  handle also reorders, and it trims nothing.

Drag an edge of the block of a clip, with no Alt held, to trim the clip:

- Each block has a handle of 8 px at each edge. A block narrower than 24 px
  has no handles, and a press on it moves the clip. Zoom in to trim a short
  clip. The largest zoom is 1000 px each second, thus a clip shorter than
  24 ms has no handles at any zoom.
- The trim starts after the pointer moves 4 px. A shorter press is a click,
  and it changes nothing.
- The right edge changes where the clip ends in its recording. The left edge
  changes where the clip starts in its recording, and it moves the start of
  the clip on the timeline by the same time. Thus the rest of the clip stays
  at its time on the timeline.
- The edge snaps to the same targets as a move, within 10 px. An edge that
  snaps to no target goes to the nearest whole millisecond, or back to its
  place before the drag when that is as near.
- The trim stops at the start and at the end of the recording, at time 0, and
  where the block is 24 px wide.
- During the drag, only the block changes. The project changes at the
  release, with one edit, thus one **Undo** puts the clip back.
- Press Escape during the drag to stop it. The project does not change.

Drag the yellow bar of an annotation to move the annotation in time, or drag the
right edge of the bar to change its duration:

- The drag starts after the pointer moves 4 px. A shorter press is a click,
  and it changes nothing. A drag that ends at the time of the press changes
  nothing too.
- A move keeps the duration of the annotation. A drag of the right edge keeps
  its start. The left edge has no handle, thus a drag of it moves the bar.
- The handle at the right edge is 8 px wide. A bar with less than 24 px inside
  the timeline has no handle, and a press on it moves the annotation. Zoom in to
  change the duration of a short annotation. A drag of the edge stops where the
  bar is 24 px wide.
- The start and the end snap to the same targets as a moved clip, within 10 px:
  time 0, the playhead, and the start and the end of each clip. A time that
  snaps to no target goes to the nearest whole millisecond, or back to its value
  before the drag when that is as near.
- The whole bar stays in the timeline. The start stops at time 0, and the end
  stops at the end of the last clip. If a short clip ends a long clip, the end
  stops at the end of the short clip, because the render drops an annotation
  that starts later. A move puts a bar that passed that end before the drag
  wholly into the timeline.
- During the drag, only the bar changes, and its tooltip gives the new times.
  The project changes at the release, with one edit, thus one **Undo** puts the
  annotation back.
- Press Escape during the drag to stop it. The project does not change.
- Where two bars overlap, the press takes the bar on top: the annotation that
  you added last.

**Add Track**, beside the zoom buttons, adds an empty track under the last
track. One **Undo** removes it.

**Cut**, beside **Add Track**, cuts each clip under the playhead into two
clips at the playhead, on each track:

- The edited recording is the same before and after the cut. The two clips
  play as one clip while they stay together, as the list below says.
- Move one of the two clips, or trim the edge between them, and the second
  clip starts with a hard cut, as each other clip does.
- At the start or at the end of a clip, or in a gap, no clip is under the
  playhead. Then **Cut** does nothing and shows no error.
- The cut is one edit, thus one **Undo** puts back each clip that it cut.

**Pause Tool**, beside **Cut**, adds pauses to the edited recording. A pause
shows the screen of its time for the duration of the pause, and then the
recording continues:

- Click **Pause Tool** to turn the tool on. The button is green while the tool
  is on. Click the button again, or press Escape, to turn it off. A new
  recording also turns it off.
- Click the ruler or the tracks to add a pause at that time. The tool stays on,
  so each more click adds one more pause. While the tool is on, a click moves no
  playhead, selects nothing, and drags nothing.
- **Pause duration (s)** of the pause panel gives the duration of the next
  pause. It is 1 s at first.
- A pause makes the edited recording longer. The timeline shows the times
  before the filters, so it does not become longer, and the green line of the
  pause stays at the time of the click. A click in a stretch that a filter
  removed, for example with **Skip to End**, puts the pause and its line at the
  start of that stretch.
- The clips can play for less time than the timeline is long, for example when a
  short clip ends a long clip. A click after the end of the edited recording
  adds no pause, and the banner gives the reason.
- Each click is one edit, thus one **Undo** removes the pause.

**Add Recording** in the menu bar puts one more recording into the open
project, for example a second take, a step of a tutorial that you recorded
alone, or an intro. The whole recording becomes one clip, after the end of the
timeline, on the first track. **Open Recording** still starts a new project.
One **Undo** removes an added recording.

The edited recording plays the clips in the order of their start on the
timeline:

- Each clip after the first starts with a hard cut. The cut resets the colors
  and the scroll region, clears the screen, and moves the cursor home, so no
  output of one clip stays under the next clip. It also leaves the alternate
  screen, resets origin mode, selects G0 with the ASCII character set in G0
  and G1, shows the cursor, and gives the cursor its default shape, blink, and
  color back. Thus the next clip gets none of these modes of the earlier clip.
  The cut resets no other mode, for example autowrap.
- When two clips overlap, for example on two tracks, the later start wins. The
  start of a clip ends each clip that still plays, and the rest of the earlier
  clip does not play. A clip with no length plays nothing, and it ends no clip.
- The two clips of a cut play as one clip while they stay together: on one
  track, from one recording, with the second clip after the first in time and
  in the recording, and with a hard cut as the transition of the second clip.
  The second clip then gets no hard cut and no repaint, and its start ends no
  clip.
- The edited recording has the largest width and the largest height of the
  clips that play. A clip that plays nothing does not change the size. A
  smaller clip draws at the top left, and a clip with fewer rows
  scrolls in its own rows. A clip of 1 row scrolls in the whole terminal,
  because a terminal cannot hold a scroll region of 1 row. A narrower clip
  does not wrap at its own width. The timeline then shows a warning that names
  the padded size.
- A clip whose in point is above 0 starts with the whole screen of its source
  at the in point, not only with the changes after the in point. This also
  applies to the first clip. The repaint brings a clear terminal to that
  screen: the cells, the scroll region, autowrap, the pen, the saved cursor,
  the character sets, the cursor with its shape, blink, and color, and an
  escape sequence that the source left open. An event at the in point is the
  first event of the clip. In a padded terminal, the repaint covers only the
  rows and the columns of the clip.
- The transition of a clip is the transition at the cut that starts it. The
  default is a hard cut. A fade is the other choice, and the first clip that
  plays has no cut. See [Fade transitions](#fade-transitions).

The clip list under the metadata shows the clips of each track in their play
order, with the title and the length of each one. **Move Earlier** and
**Move Later** move a clip one place. The clips of the track then play back to
back, from the start of the first clip of the track, and one **Undo** puts the
order back. A drag with Alt held on the timeline also reorders the clips of a
track, as the text about the drag above says.

The row of each clip that starts with a cut also has a second line, under the
title and the buttons, with a **Transition** select with **Hard cut** and
**Fade**. For a fade, that line has three more controls:
**Fade length (s)**, **Fade to** (**Black** or **Background**), and **Theme**
(**Auto**, **Dracula**, **Monokai**, **Solarized Dark**, or **Solarized
Light**). Each change is one undo step. A length that is not a number above 0
shows a banner and changes nothing.

The speed panel under the clip list changes the speed of a region. Select the
region on the timeline, type a speed, then click **Apply Speed**. A speed of 2
plays the region twice as fast, and 0.5 plays it at half speed. Each later event
moves by the change in the length of the region, also when the region holds no
event, for example a silent build step. Each region gets a row with a **Remove**
button, and different regions can have different speeds.

**Start (s)** and **End (s)** hold the times of the region in seconds, on the
timeline after the speed changes, idle compressions, fast-forwards, and pauses
that you applied before it:

- Each new selection fills the two fields. The timeline shows the times before
  the filters, so the panel converts the selection. After a speed of 2 on the
  first 10 s, a selection from 20 s to 30 s fills 15 and 25. The times are on
  whole milliseconds.
- The times stay on the selected content. An edit that changes time, for
  example an idle compression or an undo, also changes the two fields.
- You can type the times, with a selection or with no selection. An edit does
  not change typed times, but a new selection takes their place. When you remove
  the selection, the last typed times come back. Escape during a drag puts back
  the typed times of before the press.

The fast-forward panel under the speed panel compresses a region that holds a
long burst of command output, for example a build, an install, or a test run.
Select the region on the timeline, then click one of three buttons:

- **Skip to End** jumps straight to the final state of the region. Each event
  of the region moves to the start of the region, and the region gets no
  length.
- **Accelerate** plays the region at the speed in **Speed (Accelerate)**, which
  is 20 at first. The speed must be above 1. To slow a region, use the speed
  panel.
- **Summarize** keeps the first and the last lines of the output of the region
  (**First lines** and **Last lines**, 3 each at first), with a `...` line in
  place of the lines between them. The time of the dropped lines goes away. A
  summary also drops each terminal change that the dropped lines hold, for
  example a color or a cursor movement. It keeps the last change of the scroll
  region of the dropped lines. A scroll region change that the terminal
  ignores, because its top is not above its bottom, is no change. So the
  scroll region after the span is the same as in the full render and a clip
  after a hard cut scrolls in its own rows.
  That change moves the cursor home only when the dropped lines move the
  cursor home and do not restore an earlier cursor after that, as in a hard
  cut. Else, for example after the progress bar of apt, which saves and
  restores the cursor, the cursor stays below the `...` line. When that change
  moves the cursor home and the dropped lines clear the whole screen, as a hard
  cut does, the summary also resets the colors and clears the screen before the
  `...` line. Then the `...` line and the last lines start at the top of a
  clear screen, as the next clip does in the full render. In a terminal of 1
  row, a summary over a hard cut keeps no reset of the colors and no clear, so
  the last lines show in the colors that the earlier clip left. A summary over
  a hard cut also drops the mode resets of the cut. Thus the last lines keep
  each mode that the earlier clip set before the `...` line, for example a
  hidden cursor or the line-drawing set. A summary suits
  line-oriented output, such as a build log, and not a full-screen
  application. A summary after a screen filter, for example `viewport`, on the
  same part of the timeline fails, because the screen filter writes no line
  feed. The banner gives the
  reason. A speed change, an idle compression, a fast-forward, or a redaction
  between them moves that part with its events. A filter between them that removes or adds events
  in its region, for example backspace removal, or that answers its events in a
  different order, makes the failure cover the whole region of that filter. In the `filters` list of the project file, put
  the summary before the screen filter.

A button reads only the fields that its mode uses. Each fast-forward gets a row
with a **Remove** button. The panel does not find a burst of output itself, so
you select the region.

**Start (s)** and **End (s)** of the fast-forward panel obey the same rules as
the two fields of the speed panel. A new selection fills the fields of both
panels, and you can type other times in each panel. The times that you type in
one panel do not change the other panel. After **Skip to End**, the selected
region has no length, so the two fields show the same time. A second
fast-forward of that region shows the reason in the banner and changes nothing.

The idle panel under the fast-forward panel compresses idle time. The terminal
is idle when no key is pressed and no cell of the screen changes. A cursor
move, a change of the window title, or a redraw of the same text changes no
cell. Type the shortest idle stretch to compress (**Idle after**, 3 s at first)
and its new length (**Compress to**, 1 s at first), then click **Compress Idle
Time**. A length of 0 removes the idle time. If a status bar shows a clock,
type its rows in **Ignore top rows** or **Ignore bottom rows**, so that a tick
of the clock is not activity. The compression covers the whole timeline, and
each later event moves back by the time that the idle stretches before it lost.
Each compression gets a row with a **Remove** button. The strip of the timeline
gets a tick at the start of each compressed stretch. The text of the tick gives
the length of the stretch before and after the compression. When **Compress
to** is 0, the text gives only the length of the removed stretch.

The pause panel under the idle panel holds **Pause duration (s)**, the duration
of the next pause of the **Pause Tool**. The duration is a number of seconds that
is not below zero. Under it, each pause gets a row, in the order of their times:

- The label of the row gives the time of the pause on the timeline. The rows
  show no time when the recording does not render. Type a new duration in the
  field of the row, then press Enter or leave the field.
- **Remove** removes the pause.
- Each change and each **Remove** is one edit, thus one **Undo** takes it back.
- A new duration of one pause, or its removal, moves no other pause, also with
  another filter between them. There is one exception. An idle compression or a
  fast-forward between two pauses can then remove the time of the later pause.
  That pause then shows at the start of the removed stretch.
- A text that is not a duration shows the reason in the banner and changes
  nothing. The field then shows the duration of the pause again.
- An edit that makes the recording end before a pause is refused, for example a
  trim of the last clip, or the **Remove** of a slow speed. Remove the pause
  first.
- The **Remove** of a plugin filter always applies, also when the recording then
  ends before a pause. The preview then shows the error. The row of the first
  pause that the render refuses then shows **Pause past the end** in place of a
  time. Remove that pause. The next pause past the end then gets that label.
  **Undo** takes the removal of the plugin filter back.

Under the four panels, the properties panel shows the duration of the edited
recording. Each panel refuses a change after which the recording does not
render, and it shows the reason in the banner. When the recording does not
render, the pause panel cannot keep the places of the later pauses. **Remove**
then applies only to the row **Pause past the end** and to the last row of the
pauses. For each other row, the banner says what to do first.

The redaction panel under the duration finds text on the whole timeline and
replaces it, for example to remove API keys, tokens, hostnames, or user names
from a recording. **Find** takes an exact text, a regular expression, or a
preset: email addresses, IP addresses, AWS keys, tokens, or hostnames.
**Replace with** takes asterisks or blocks (`█`), one for each terminal column
of the match, or a text. **Events** selects the output events, or the output
and the input events. Then click **Apply Redaction**. Each redaction gets a row
with a **Remove** button.

A redaction does not change the time of an event, and it knows escape
sequences:

- A match can cross events and escape sequences, because the terminal can
  split a word across writes, or color part of it.
- An escape sequence never changes, and a search never matches inside one. A
  search for `31` does not change the color code `ESC [ 31 m`.
- The text of an OSC sequence, for example a window title, is searched, but a
  match never crosses from the visible text into an OSC sequence. The text
  starts after the number of the sequence and its `;`, thus a search for `0`
  does not change the title sequence `ESC ] 0 ;`. Image data (DCS and APC
  strings) is not searched. The clipboard data of OSC 52 is not searched
  either, because it is base64, and a text search cannot read it.
- The iTerm2 sequence OSC 1337 holds a command `Key=value`. The value is
  searched, thus a redaction of a user name also changes the host and the
  directory that the shell integration writes as `RemoteHost=user@host` and
  `CurrentDir=/Users/user`. The key is not searched. The base64 value of a
  key such as `File` (an image) or `SetUserVar` is not searched.
- A mask keeps the control characters of a match, for example a line feed, so
  the layout of the screen stays the same.
- In a regular expression, a capture group named `redact` replaces only its
  own text. The AWS key preset uses it to keep the name of a key visible, and
  the token preset uses it to keep the word `Bearer`.

The timeline shows where the redactions changed the recording. Each event that
a redaction changed has a purple mark on the tracks, at its time before the
filters:

- An event with no match has no mark, and neither has a match that is the same
  after the redaction. A match that crosses two events marks each of them.
- Redactions that are near each other share one mark. A mark holds each one that
  is less than 8 px after its first one at the present zoom, and it shows their
  count next to the block. Zoom in to divide it.
- A click or a drag on the block of a mark works on the clip under it, the
  same as a click or a drag on that clip. With no clip there, it works as on an
  empty area of the track.
- Put the pointer on the block to see the time, or the count and the first and
  the last time. An event that two redactions changed counts two times.
- A redaction can come after a filter that cuts time. The mark of an event at the
  cut is then at the start of the removed stretch. The playhead is at the same
  place when that event plays.
- **Remove** also removes the marks of the redaction.

The color scheme panel under the redaction panel plays the recording in the
colors of another theme. Pick a **Target theme** and the options, then click
**Apply Color Scheme**. Leave both times empty for the whole timeline, or type
the start and the end of a range in seconds. Each color scheme gets a row with
a **Remove** button. See [The color scheme filter](#the-color-scheme-filter)
for the options.

The keystroke HUD panel under the color scheme panel shows the keys of the
presenter in a box on the screen. Leave both times empty for the whole
timeline, or type the start and the end of a range in seconds. Pick a
**Position**, type a **Duration** and a **Fade** in seconds, pick a **Theme**,
and pick the **Text color**, the **Accent color**, the **Background**, and the
**Border** of the box. Each field starts at the default of its option. Then
click **Add Keystroke HUD**. A bad value, for example a duration that is not a
number above 0, shows its reason in the banner, and the panel adds no HUD.
Each HUD gets a row with a **Remove** button. The row names the theme and each
color that is not the default. The paragraphs on the keystroke HUD filter
below give its options.

A redaction always runs before each keystroke HUD. A new HUD goes to the end
of the list of filters, and a new redaction goes before the first HUD, also
when you add the redaction after the HUD. Thus a redaction of the input events
also hides the keys in the box, for example the keys of a password.

A new color scheme also goes to the end of the list, after each HUD. Thus add
a color scheme before you add a HUD. Then a fade of the box starts from the
background of the color scheme, as the paragraphs on the keystroke HUD filter
below say.

**Undo** and **Redo** in the menu bar take back the last edit of the project
and apply it again, for example a speed change, a redaction, or the removal of
a row. The keys are Cmd+Z and Cmd+Shift+Z on macOS, and Ctrl+Z and
Ctrl+Shift+Z on Linux and Windows. The tooltip of each button names its keys.
A button is disabled when the editor has nothing to undo or to redo. After each
step, the preview, the timeline, and the panels show the project at once. While
a text field has the focus, the keys undo and redo the typing in the field, and
the project does not change. A new recording opens with an empty history.

The application is one Rust crate on Dioxus 0.7, with the desktop (webview)
renderer. Its components call the Rust code directly, and the open project is
Dioxus state, thus no IPC layer and no frontend package exist.

The editing engine of the crate has eight parts:

- **Edit project** (`EditProject`): clips of source recordings, placed on the
  tracks of the timeline, the transition of each clip, the filters that apply
  to the result, the analyzers that read the edited recording, the chapter
  markers, the annotations, and the zooms. An edit never changes a source
  recording. A project saves to JSON, plain or gzip, and loads back. A save
  writes each source recording once, also when several clips cut it.
- **Filter pipeline** (`FilterRegistry`): a filter is a pure function,
  registered by kind. The filters of a project run in order, each on the whole
  timeline or on a range of it. An event filter,
  `Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String>`, gets the events
  of its region, and the later events move by the change in the time of its last
  event. A filter of each form can answer an error message. The render then
  fails with an error that names the kind and holds the message. An
  in-place filter (`register_in_place`) also gets the length of its region and
  whether anything comes after it. It rewrites its region and moves nothing. A
  span filter (`register_span`) also gets the length of its region and answers
  a new length, and the later events move by the change in the length. A span
  filter also gets the events before and after its region, whether a screen
  filter at an earlier step rewrote part of its region, and the size of the
  terminal: the largest width and the largest height of the clips that play,
  the size that `FilterRegistry::run_on` gets, or 80 by 24 in
  `FilterRegistry::run`. A span filter can also mark places on the timeline.
  It gets the marks inside its region and answers the marks of its result,
  and `render_with_marks` gives the marks with the recording. It also gives the
  time of the project timeline of each event that a `redaction` changed
  (`Rendered::redactions`). A span filter that changes time also answers the
  knots of its time map: each knot is a time of its region before the filter
  and the time that the filter moves it to. A cut filter (`register_cut`) gets the events of its region and the same
  events and size as a span filter. It marks each event to keep or to remove. The pipeline
  removes the marked events and their time, and the later events move earlier
  by that time. The pipeline moves the marks of the earlier filters inside the
  region as it moves a chapter. A screen filter (`register_screen`) gets the
  same view as an in-place filter, the size of the screen, and the events
  before its region, so that it can replay the screen. It rewrites its region,
  moves nothing, and on the region `All` it can change the size of the screen.
  A later span filter, cut filter, or screen filter gets that size, and the
  rendered recording has the size that the last screen filter gives.
  `FilterRegistry::run_on` and the render give a screen filter its size.
  `FilterRegistry::run` has no size, so a screen filter fails there.
  `filters::registry()` holds the filters that ship. The cursor filter and the
  color scheme filter are in-place filters, the backspace removal filter is a
  cut filter, the keystroke HUD and the viewport filter are screen filters,
  and each other one is a span filter:
  - `cursor` (`visibility`, `shape`, `blink`, `color`, issue #168): sets how
    the cursor looks. [The cursor filter](#the-cursor-filter) below gives its
    options.
  - `color-scheme` (`theme`, `swap`, `cube`, `grayscale`, `truecolor`, issue
    #166): plays its region in the colors of another theme.
    [The color scheme filter](#the-color-scheme-filter) below gives its
    options.
  - `time-dilation` (`speed`, issue #153): plays its region faster or slower.
  - `fast-forward` (`mode`, `speed`, `head`, `tail`, issue #162): compresses a
    region of command output. The `mode` is `skip-to-end`, `accelerate`, or
    `summary`. A mark moves as an event at its time does. The fast-forward
    panel above adds it.
  - `keystroke-hud` (`position`, `duration`, `fade`, `theme`, `text`,
    `accent`, `background`, `border`, issue #161): draws the keys of the
    presenter in a box on the screen. The keystroke HUD panel above adds it.
    The paragraphs on this filter below give its rules and its options.
  - `redaction` (`find`, `replace`, `input`, issue #156): replaces text in the
    data of the events and keeps each time. The paragraphs on the redaction
    panel above give its rules.
  - `typing-speed` (`chars_per_second`, `pause`, `jitter`, issue #155): plays
    each burst of typing at one rate. The paragraph on this filter below gives
    its rules.
  - `pause-removal` (`threshold`, `max_pause`, issue #154): each gap between two
    events that is longer than `threshold` becomes `max_pause` long. A mark in
    a shortened gap shrinks with it in proportion. The filter marks the start
    of each gap that it shortens. The strip of the timeline shows a tick there,
    and the text of the tick gives the time that the gap lost, for example
    `Pause shortened by 0m 5.0s at 0m 3.0s`. A loss that rounds to zero shows as
    `less than 0.1s`. A gap that stays gets no tick, for example a gap equal to
    `threshold`.
  - `pause-insertion` (`at`, `duration`, issue #154): each event and each mark
    at or after `at` moves later by `duration`, and so do the events after a
    range and the end of the timeline. An `at` past the end of the region by more than a
    microsecond is an error. The **Pause Tool** and the pause panel above add
    it and change it.
  - `auto-trim` (`leading`, `trailing`, both on when not set, issue #154):
    removes the time before the first input event and the time after the last
    output event. A mark moves as an event at its time does.
  - `idle-compression` (`threshold`, `compress_to`, `ignore_top_rows`,
    `ignore_bottom_rows`, issue #167): compresses each idle stretch, and marks
    the start of each one. It replays the output through the terminal emulator
    of the `termstate` crate, on the size of the screen at its step, and it
    replays the output before its region first. A screen filter before it can
    change that size. The idle panel below gives its rules.
  - `backspace-removal` (no options, issue #152): removes each typo, the erase
    key after it, their output, and their time. A mark moves as a kept event
    at its time does, and a mark inside the removed time moves to the cut.
    [The backspace removal filter](#the-backspace-removal-filter) below gives
    its rules.
  - `viewport` (`rows`, `columns`, `hide_rows`, `hide_columns`, issue #165):
    crops the screen and hides rows and columns.
    [The viewport filter](#the-viewport-filter) below gives its options.

  The filters of issue #154 parse their options as a Rust type, so the render
  refuses a missing option, a value of the wrong type, and a key that the
  filter does not know. The window adds a pause insertion with a click on the
  timeline, but it cannot add the other two yet.

  The two in-place filters read the escape sequences with one reader, and one
  splicer (`filters/splice.rs`) puts each rewritten sequence back into the
  event where it ends.
- **Render**: the registry flattens a project into one `beta` recording. It
  splices the clips by the rules above: the play order, the hard cut or the
  fade, the repaint of a trimmed clip, the later start that wins, and the
  padded size. The chapter markers go into the
  `chapters` list of the recording, the annotations go into its `annotations`
  list, and the zooms go into its `zooms` list. `render_with_marks` also gives
  the marks of the filters, the time map (`TimeMap`, issue #819), and the
  stages. A stage
  (`Stage`) holds the time map and the end of the timeline that one filter
  gets, after the filters before it. The pause tool converts a click with the
  stage of the new filter, because the option `at` of a pause is on that
  timeline.
- **Time map** (`TimeMap`): it turns a time of the project timeline, before
  the filters, into a time of the rendered recording, after them
  (`project_to_rendered`), and back (`rendered_to_project`). Thus the
  playhead of the preview can show on the timeline, which shows project time.
  Each filter step that changes time adds its part, and the steps compose in
  the order of the filters:
  - A span filter answers its knots. Between two knots, a time moves
    linearly. A filter that answers no knot gets a map that scales its region
    from its start.
  - A cut filter gives no knot, because the pipeline knows each cut.
  - An event filter moves the map as it moves a chapter.
  - An in-place filter and a screen filter add nothing. Thus a project with
    no filter that changes time has a map that gives each time as it gets it.

  A time inside a removed stretch maps to the start of the cut, for example
  for a skip to end, a removed idle period, or a removed typo. The time of
  the cut maps back to the start of the removed stretch. A time at an inserted
  pause plays after the pause, and a time inside the pause maps back to the
  point of the pause. A slower key of the typing speed filter inserts a
  stretch in the same way. Where the map is one to one, the two functions
  give back the time that the other one got, within the rounding of the
  times. Each filter that ships and changes time gives an exact map:
  `time-dilation`, `typing-speed`, `idle-compression`, `fast-forward`,
  `pause-removal`, `pause-insertion`, `auto-trim`, and `backspace-removal`.
- **Analyzers** (`AnalyzerRegistry`): an analyzer is a pure function, registered
  by kind, `Fn(&[Event], &FilterOptions) -> Result<Analysis, String>`. It gets
  the events of the edited recording and its options. It answers an `Analysis`,
  which holds places on the timeline and metrics, or an error message. The
  analyzers of a project run in order after the render, and each one has an
  outcome of its own. Thus an analyzer that fails stops no other analyzer, and
  it does not fail the render. [Analyzers](#analyzers) below tells what the
  window shows.
- **Renderers** (`RendererRegistry`): a renderer draws on each frame of a video
  export, over the terminal and the annotations. It gets its options one time,
  before the first frame, and it gives the function that draws. The renderers of
  a project draw in the order of their list. No other export and no preview has a
  frame, thus no renderer runs there. [Renderers](#renderers) below tells what
  the window shows.
- **Edits and history** (`Editor`): each change of a project is an `Edit`. The
  editor refuses an edit that breaks a rule of the project, and it keeps an
  undo and redo history. The Undo and Redo controls of the window step
  through that history.
- **Preview** (`preview::Preview`): replays the events of the rendered
  recording through the terminal emulator of `termstate`, which the video
  export of `beta` also uses. On the way it keeps snapshots of the terminal,
  about one for each second of the recording, so a seek replays only from the
  nearest snapshot and not from time zero. The number of snapshots has a
  limit that depends on the size of the grid.
- **Playback** (`preview::playback`): a `Rate` moves the playhead forward or
  back at 1, 2, 4, or 8 times the normal speed, in frames of 1/30 s. The
  `Playhead` holds its time of the rendered recording, its time of the
  project, and the time map of its render. On a render with a different map,
  it seeks the time that the new map gives for its project time.

The typing speed filter plays each burst of typing at one rate. Its option
`chars_per_second` sets the rate, and each input event counts as one
character. A gap between two keys that is longer than `pause` (2 s when the
option is missing) keeps its length, and so does the gap after a key that
holds a line end. Thus each hesitation inside a command goes away, and each
pause between two commands stays. An output keeps its delay after the key
before it, so the echo of a key follows the key. When the gap to the next key
becomes shorter, the delay becomes shorter by the same ratio. An output at the
time of the next key plays with that key. A mark of an earlier filter, for
example the start of an idle period, moves as an output does. The option
`jitter` (0 when missing, and below 1) changes each interval by up to that
fraction, so the typing does not look mechanical. Each render gives the same
times. The window cannot add the filter to a project yet.

The keystroke HUD filter (`keystroke-hud`) shows the keys of the presenter
in a box with rounded corners, as a screencast tool does. It reads the input
events of its region. Typed text shows as text, for example `ls -la`. A special
key shows as a label in the accent color, for example `Enter`, `Tab`, `Ctrl+R`,
`Alt+.`, or `↑`. Fast typing goes into one box, and `Enter` closes the box.
The keys of one input event stay in one box. Thus an input event that holds
`ls`, `Enter`, `pwd`, `Enter` shows as `ls Enter pwd Enter`. A paste gives
such an event in a shell with no bracketed paste mode. A bracketed paste,
which zsh and bash turn on by default, shows as one `Paste` label, with none
of the pasted text. A held key shows once with a count, for example `↓ ×12`.
The box fades in and out in steps of 24-bit color.

The filter draws with output events: each one saves the cursor, draws the box,
and restores the cursor. It replays the events through the emulator of
`termstate`, so it knows the cells under the box. It puts them back when the
box goes away, and it keeps the box in place when the output scrolls. Thus
`beta play`, `beta export web`, and `beta export video` show the HUD with no
change. The filter draws nothing while the output of the program stops inside
an escape sequence, because the first `ESC` of a draw ends that sequence in the
viewer. At the end of the region, the last draw writes the start of that
sequence again, so the output after the region finishes it. The keystroke HUD
panel adds the filter. A project holds it in its list of filters:

```json
{
  "kind": "keystroke-hud",
  "region": "All",
  "options": { "position": "bottom-right", "duration": 2.0, "theme": "dracula" }
}
```

| Option | Default | Meaning |
|--------|---------|---------|
| `position` | `top-right` | `top-left`, `top-center`, `top-right`, `bottom-left`, `bottom-center`, or `bottom-right` |
| `duration` | `1.5` | The seconds that a box stays after its last key |
| `fade` | `0.2` | The seconds of each fade. `0` turns the fade off |
| `theme` | `auto` | The fade starts from the default background that an OSC 11 sets, for example the OSC 11 of a color scheme filter before the HUD. With no OSC 11, it starts from the background of this theme. An export to a web page or a video uses the theme of the export in place of this option. The preview uses the theme of its Theme menu in place of this option. For a recording file, give the theme of a later `beta export --theme` |
| `text` | `#ffffff` | The color of typed text |
| `accent` | `#ffc83c` | The color of the labels of special keys |
| `background` | `#303030` | The color of the inside of the box |
| `border` | `#808080` | The color of the border |

A redaction of input events (issue #156) must come before the HUD in the list
of filters of the project. Then the HUD does not show the hidden keys, for
example a password. A redaction after the HUD does not protect the keys. It
finds a match in the text that the output writes, but a draw of a box writes
only the cells that change. Thus a box can show all of the hidden keys, for
example a whole password. The window keeps this order: it puts a new redaction
before the first HUD.

A color scheme filter (issue #166) must come before the HUD in the list of
filters of the project. Then the fade starts from the background of the color
scheme. A color scheme filter after the HUD writes its OSC 11 after the HUD
ran. Thus the fade starts from the background of the `theme` option, and a box
can fade from a dark color on a light screen. The window does not keep this
order: it puts a new color scheme at the end of the list. Thus add the color
scheme before you add the HUD.

The limits of the HUD:

- A modifier key alone (Ctrl, Alt, Shift) shows nothing, because a terminal
  sends no byte for it. A terminal with the kitty keyboard protocol sends a
  code, and the HUD skips it.
- The HUD never makes a region longer. A box that is still on the screen at the
  end of its region goes away there.
- While the edge of a box covers one half of a wide character of the program
  (for example `日`), the other half shows blank. A terminal cannot show one
  half of a wide character.
- A character of no width, for example a combining accent, does not show in a
  label. `termstate` gives it no cell.
- The HUD saves and restores the cursor with `ESC 7` and `ESC 8`, and the
  program shares that one save of the terminal. When the program saves the
  cursor, the HUD draws, and then the program restores the cursor, the
  viewer gets the cursor of the draw. The output of that event goes there
  first, and the HUD then repairs the screen. If that place is the last
  row, a newline scrolls the viewer and puts one more line into its
  scrollback.
- When the region ends inside a string sequence of the program (OSC or DCS),
  the viewer gets that sequence twice: first cut at the last draw of the HUD,
  then whole.

## Fade transitions

A fade takes the last seconds of the clip before the cut. That clip keeps
playing under the fade, and each frame paints its live screen. No clip moves,
and the timeline does not get longer. A fade that is longer than the clip
before it takes that whole clip. The next clip starts after a hard cut.

- The colors of each cell go from the screen of the earlier clip to the target
  color. The target is black, or the background of the theme of the fade. The
  fade has 30 frames for each second, at least 2 frames and at most 300.
- A fade names a theme of `beta export --theme`: `auto`, `dracula`, `monokai`,
  `solarized-dark`, or `solarized-light`. A new fade is 1 s long, goes to
  black, and names `auto`.
- The render does not know the theme of the preview or of the export, because
  they choose it later. Thus a fade writes 24-bit colors. It takes the default
  colors of a cell (SGR 39 and 49) and the 16 base colors from the theme that
  it names.
- **Limit:** an export or a preview with a different theme shows a jump of
  color at the start of the fade, because the first frame paints the screen in
  the colors of the theme of the fade. To prevent the jump, give the fade the
  theme of the export.
- In a padded terminal, the fade covers only the rows and the columns of the
  earlier clip. The rest of the terminal keeps its colors until the hard cut.
- The cursor is hidden during the fade. The hard cut shows it again.
- A cell whose two colors are equal in a frame shows a space with no
  attribute. The draw of `beta` and of the preview forces a contrasting text
  color onto such a cell. Without this rule, the text shows again at the end of
  a fade to the background of a theme.
- The project file saves the transition of each clip that has a fade. A project
  file from an older version loads each clip with a hard cut.
- The first frame turns origin mode and insert mode off, because the emulator
  does not model these modes. It also selects the ASCII character set, because
  the paint writes the characters of the cells as they are.

## Chapters

The properties panel holds a chapter panel. To add a chapter, type its time and
its label, then click **Add Chapter**. The time can be seconds (`83.5`),
`M:SS` (`1:23.5`), or `H:MM:SS` (`1:02:03.5`). **Edit** puts a chapter back in
the form, and **Remove** deletes it. When an undo or a redo removes or changes
the chapter in the form, the form is empty again and shows **Add Chapter**. If a
redo returns the same chapter before you type in the form or click another
**Edit**, the form shows that edit again. The search field shows only the
chapters whose label holds the search text, with no attention to case.

The list shows the chapters in time order. A chapter after the end of the
timeline gets the note `after the end`. Each change is an edit, thus undo and
redo include it, and the project file keeps the chapters.

When `nle` opens a recording, each chapter of the recording becomes a marker.
Thus a render with no filter keeps the chapters of the recording. A chapter
time below zero stops the open, and the banner gives the time. A chapter label
that is empty or holds only white space also stops the open, and the banner
gives the number of the chapter in the recording.

The time of a chapter is on the timeline before the filters. The render moves
each chapter through the filters. Thus a filter that changes the timing, for
example a speed change, keeps the chapter on the same content. A span filter,
for example a speed change, pause insertion, typing speed, or fast-forward,
moves a chapter through its part of the time map. Thus the chapter gets the
time that the time map gives it, as the marks of the filter do. A speed change
scales a chapter also in a region with no event, for example a silent build
step. A chapter at an inserted pause plays after the pause, and a chapter in
the dropped lines of a fast-forward summary moves to the `...` line. The
backspace removal filter moves a chapter
earlier by the time of the typos before it, and a chapter inside a removed typo
moves to the place of the typo. The cursor filter moves no chapter. A chapter
after the end of the rendered recording is not in it.

`beta export web` shows the chapters of a rendered recording as markers on the
progress bar. A click on a marker moves the player to that chapter.
`beta export video` writes them into an MP4 as chapters. The timeline
shows a marker at the time of each chapter, with its label. A click on the
label of a marker moves the playhead to its chapter. A chapter after the end
of the rendered recording is not in it, so a click on its label does not move
the playhead. The chapter panel does not read or move the playhead.

## Annotations

An annotation is text that a player shows over or beside the terminal for a
time, for example "This flag enables verbose output", or a highlight of a region
of the screen. The properties panel holds an annotation panel. To add an
annotation, type its start and its duration, select its **Kind**, and fill in the
fields of that kind. Then click **Add Annotation**. The start and the duration
take the same forms as the time of a chapter. **Edit** puts an annotation back in
the form, and **Remove** deletes it. Each change is an edit, thus undo and redo
include it, and the project file keeps the annotations.

| Kind | What it shows | Fields |
|---|---|---|
| **Text** | A text over or beside the terminal. | The text and its look, as the list below says |
| **Row range** | The rows of the range stay clear, and a dim area covers the other rows. | **First row**, **Last row** |
| **Box** | A border around a range of rows and columns. | **First row**, **Last row**, **First column**, **Last column**, **Color** |
| **Arrow** | An arrow of a fixed length that points at a cell. | **Row**, **Column**, **Direction** (the way that it points), **Color** |

A row range, a box, and an arrow are highlights. Row 0 is the top row, column 0
is the left column, and the last row and the last column are in the region. The
panel refuses a region whose first row or first column is after the last one. A
highlight has no text. To give the words, add a text annotation beside it, for
example a callout box.

A drag of the bar of an annotation on the timeline also changes its start or its
duration, as the text about that drag above says. If the form edits that
annotation, the edit stays open. The form takes the start and the duration of the
drag, and it keeps the other fields that you typed.

The form also sets the look of a text:

- **Position**: **Above** or **Below** puts the text in a band above or below
  the terminal. **Overlay** puts the top-left corner of the box on the cell at
  **Row** and **Column**. Row 0 is the top row, and column 0 is the left column.
- **Background** and **Text color**: the colors of the box and of its text.
- **Font scale**: the size of the text, as a multiple of the size of the
  terminal text, from 0.25 to 4.
- **Corner radius**: the radius of the corners of the box, in units of the size
  of the text, from 0 (square corners) to 2.
- **Transition**: **Instant** shows and hides the text at once. **Fade** fades
  it in over the **Fade time** after the start, and out over the same time
  before the end. Each fade lasts at most half the duration, thus the text
  reaches full opacity. A highlight has a transition too.

The preset buttons set the look of the form, and keep its start and its
duration:

- **Callout box** is dark text in a yellow box with round corners, over row 1 and
  column 2.
- **Subtitle bar** is white text on black in the band below the terminal, at 1.25
  times the size of the terminal text.
- **Arrow pointer** is a yellow arrow that points left at row 1 and column 2.

Each preset fades over 0.25 s, and it keeps the text of the form. An arrow has
no text. Thus the form hides the text, and an annotation that you add or save as
an arrow does not hold it.

The list shows the annotations in the order of their start, with the place of
each one. A highlight shows its kind in the list. An annotation that starts at the end of the timeline or later gets the
note `after the end`, because the render drops it.

When `nle` opens a recording, each annotation of the recording becomes an
annotation of the project. A start or a duration below zero stops the open, and
the banner gives the time. An empty text, a duration of 0, a color that is not
`#rrggbb`, a style value outside its range, or a region whose first row or first
column is after the last one also stops the open, and the banner gives the reason.

The start of an annotation is on the timeline before the filters. The render
moves its start and its end through the filters, as it moves a chapter. Thus a
speed change of 2 makes an annotation half as long. An annotation that
starts at or after the end of the rendered recording is not in it. An
annotation that continues after the end stops at the end. An annotation whose
whole time a filter removed is not in the rendered recording.

`beta export web` and `beta export video` show the text annotations of a
rendered recording. A text above or below the terminal makes the frame of a
video higher. When such a text is in the recording and the export has a
resolution, the video keeps that size, and the terminal and the texts scale down
to fit into it. A recording with no such text does not scale, thus a small
resolution cuts its frame. `beta play` shows the text annotations too, in the
cells of the terminal. The
[README of beta](../beta/README.md#annotations-in-beta-play) gives its rules. The
preview pane of `nle` does not draw annotations yet.

Only a web page draws the highlights: the export of a web page in `nle`, and
`beta export web`. A video and `beta play` leave them out. For an MP4 or a GIF, the
export bar shows a notice when the project has a highlight. The
[README of beta](../beta/README.md#highlights-in-the-html-player) gives the rules
of the draw.

## Zooms

A zoom moves the view of a player into a region of the screen for a time, and it
makes the other cells dim. Then the view moves back to the full screen. The
properties panel holds the **Zooms** panel. To add a zoom, fill in its fields, and
click **Add Zoom**. **Edit** puts a zoom back in the form, and **Remove** deletes
it. Each change is an edit, thus undo and redo include it, and the project file
keeps the zooms.

| Field | Meaning | New zoom |
|---|---|---|
| **Start** | The time when the view starts to move. It takes the same forms as the time of a chapter. | empty |
| **Duration** | The time from the start until the view is back at the full screen. | 3 |
| **Level** | The largest scale of the terminal, from 1 to 8. A level of 1 does not scale, and it only makes the other cells dim. | 2 |
| **First row**, **Last row** | The rows of the region. Row 0 is the top row, and the last row is in the region. | 0 and 11 |
| **First column**, **Last column** | The columns of the region. Column 0 is the left column, and the last column is in the region. | 0 and 39 |
| **Transition time** | The seconds of the move into the region, and of the move back. Each move lasts at most half the duration. A time of 0 gives a jump. | 0.5 |

The view shows the whole region also when the level is too large for it: the
scale is then smaller than the level. Two zooms can overlap. When the second one
starts, the view moves from the first region to the second one with no jump,
except for a transition time of 0.

The start of a zoom is on the timeline before the filters. The render moves its
start and its end through the filters by the rules of an annotation, and the list
shows the same note `after the end`. The level, the region, and the transition
time do not change. The region names cells of the edited recording. Thus, if a
[viewport filter](#the-viewport-filter) crops the screen, use the row and column
numbers of the cropped screen.

The preview pane does not show the zooms, and the bar of a zoom on the timeline
has no drag. Only a web page shows the zooms: the export of a web page in `nle`,
and `beta export web`. A video and `beta play` leave them out. For an MP4 or a GIF,
the export bar shows a notice when the project has a zoom. The
[README of beta](../beta/README.md#zooms-in-the-html-player) gives the rules of the
view. The design is in `specs/2026-12-24-nle-zoom-design.md`.

When `nle` opens a recording, each zoom of the recording becomes a zoom of the
project. A value that the panel refuses, for example a level above 8, stops the
open.

## The cursor filter

The `cursor` filter sets how the cursor looks in the rendered recording. It
rewrites the escape sequences that set the cursor in the output events. Thus
`beta play` and the web export of `beta` show the result as a terminal shows
it. The video export of `beta` also draws the visibility, the shape, the blink,
and the color. The [README of beta](../beta/README.md#the-cursor-in-a-video)
gives the rules of that draw.

The window cannot add this filter to a project yet. A project file names it in
its `filters` list:

```json
{
  "kind": "cursor",
  "region": "All",
  "options": { "visibility": "smart", "shape": "bar", "blink": false, "color": "#ffcc00" }
}
```

| Option | Values | What it does |
|---|---|---|
| `visibility` | `honor` (the default), `always-visible`, `always-hidden`, `smart` | `honor` obeys the DECTCEM sequences (`CSI ? 25 h` and `CSI ? 25 l`) of the recording. `always-visible` and `always-hidden` drop them and set the cursor. `smart` obeys the recording, but hides the cursor during a burst of output. |
| `burst_gap` | seconds, above zero, 0.1 by default | For `smart` only. A burst is two or more output events, each less than `burst_gap` after the one before it, with no input event between them. Thus the echo of typed keys is not a burst. |
| `shape` | `block`, `underline`, `bar` | Sets the shape through DECSCUSR (`CSI Ps SP q`). The blink of the recording stays, unless `blink` is set. A recording that sets no blink has a steady cursor. |
| `blink` | `true`, `false` | Sets the blink through DECSCUSR, and drops mode 12 of the recording. The shape of the recording stays, unless `shape` is set. |
| `color` | `#rrggbb` | Sets the color through OSC 12, and drops each cursor color of the recording: OSC 12, OSC 112, and the cursor slot of an OSC 10 or 11 list. |

An option that the options do not name obeys the recording. An unknown key or
value fails the render, and the message names it.

On a range, the filter sets the cursor at the start of the range, and it sets
the state of the recording back at the end. The filter sees only its range, thus
it takes the state before the range to be a visible, steady cursor with the
default shape and the default color. For a recording that sets no blink, the end
of the range writes `CSI 0 SP q` and then `CSI ? 12 l`. After a full reset (RIS)
or a soft reset (DECSTR or DECSCL) of the terminal in the recording, the filter
sets the cursor again.

## The color scheme filter

The `color-scheme` filter plays a recording in the colors of another theme.
For example, it plays a recording made in Dracula in the colors of Solarized
Light. It rewrites the SGR color parameters in the output events, and it sets
the default foreground and background of the theme through OSC 10 and OSC 11.
The events keep their times. Thus the preview, `beta play`, and the web and
video exports of `beta` show the colors of the theme, with each `--theme`.

The color scheme panel adds the filter. A project file names it in its
`filters` list:

```json
{
  "kind": "color-scheme",
  "region": "All",
  "options": { "theme": "solarized-light", "swap": false, "cube": "nearest", "grayscale": "invert", "truecolor": "invert-lightness" }
}
```

| Option | Values | What it does |
|---|---|---|
| `theme` | `auto`, `dracula`, `monokai`, `solarized-dark`, `solarized-light` | Necessary. The 16 base colors (`30`-`37`, `40`-`47`, `90`-`97`, `100`-`107`, and `38;5;n`, `48;5;n`, `58;5;n` with n below 16) become the 24-bit colors of this theme. The default foreground and background become the colors of this theme. These are the palettes of `beta export --theme`. |
| `swap` | `true`, `false` (the default) | `true` swaps the default foreground and the default background of the theme. The panel calls it **Default colors**. |
| `cube` | `keep` (the default), `nearest` | For the 6x6x6 cube, the indexes 16 to 231. `nearest` gives the nearest of the 16 colors of the theme, by the distance in RGB. |
| `grayscale` | `keep` (the default), `invert` | For the grayscale ramp, the indexes 232 to 255. `invert` swaps the ends of the ramp, thus 232 becomes 255. Use it for a change between a dark and a light theme. |
| `truecolor` | `keep` (the default), `invert-lightness` | For a 24-bit color. `invert-lightness` changes the lightness L of the color to 1 - L, and it keeps the hue and the saturation. Use it for a change between a dark and a light theme. |

An unknown key or value fails the render, and the message names it. The filter
also reads the colon form of a color (`38:2::r:g:b`), and it writes each new
color in the semicolon form, which the emulator of `termstate` reads. It drops
each default color that the recording sets: OSC 10, OSC 11, OSC 110, OSC 111,
and the default-color values of an OSC 10 or 11 list. After a reset of the
terminal (RIS) in the recording, it sets the default colors of the theme
again.

At the end of a range that does not reach the end of the timeline, the filter
writes OSC 110, then the default foreground that the recording set, then OSC
111, then the default background that the recording set, and then the SGR colors
that the recording set inside the range. A soft reset of the terminal (DECSTR or
DECSCL) in the range clears those SGR colors, and it keeps the default colors.
Thus the text after the range has the colors of the recording. The filter sees
only its range, thus a color that the recording set before the start of the
range stays as the recording wrote it, until the next SGR in the range. The
filter does not read OSC 4. A terminal that shows bold text in the bright colors
does not do so for a converted base color, because that color is a 24-bit color.

## The viewport filter

The `viewport` filter crops the screen and hides rows and columns, for example
the status bar of a multiplexer or an empty part of a wide terminal. It runs the
terminal emulator of `termstate` over the recording, and it writes the visible
cells again as escape sequences. Thus `beta play`, each export of `beta`, and
the preview show the crop, and none of them changes. The colors go out as the
recording gave them (a base color, a color of the 256-color palette, or a 24-bit
color), thus the `--theme` of an export still applies.

A project file names the filter in its `filters` list:

```json
{
  "kind": "viewport",
  "region": "All",
  "options": { "rows": { "start": 1, "end": 24 }, "columns": { "start": 0, "end": 80 }, "hide_rows": [12] }
}
```

| Option | Values | What it does |
|---|---|---|
| `rows` | `{ "start": n, "end": m }` | Shows only the rows from `start` up to, and not including, `end`. The count starts at 0. All rows show when it is missing. |
| `columns` | `{ "start": n, "end": m }` | The same for the columns. |
| `hide_rows` | a list of row numbers | Hides these rows of the full screen, also when they are not next to each other. |
| `hide_columns` | a list of column numbers | The same for the columns. |

On the region `All`, the rendered recording gets the size of the visible cells:
a hidden row or column goes out, and the cells after it move up or left. On a
range, the size stays, each cell keeps its place, and each cell that is not
visible is blank during the range. At the end of the range, the filter writes
the full screen again, and it sets the scrolling region, the autowrap mode, the
pen, the position of the saved cursor, a pending wrap, the character sets, and
the cursor back to the state of the recording.

A wide character, for example 日, covers two cells. If a crop, a hidden column,
or the mask cuts it in half, the visible half shows as a space. A character of
no width, for example a combining mark, does not show in the output.

An unknown key fails the render. A crop that does not start before its end, a
crop or a hidden number that is not on the screen, and options that leave no
row or no column visible also fail the render, and the message names the
option. A screen larger than 500 by 500 fails too. When every row and every
column is visible, the filter changes nothing.

The output shows the screen as `termstate` models it, which is the model of the
video export of `beta`. A sequence that `termstate` does not model, for example
the insert mode or a second screen buffer for mode 1049, thus has no effect in
the output. The filter keeps the OSC sequences (the title, the palette, the
default colors, and the cursor color), DECSCUSR, mode 12, and BEL. In place of
each full reset (RIS) and each soft reset (DECSTR or DECSCL), it writes a reset
of the palette (OSC 104) and of the shape and the blink of the cursor
(`CSI 0 SP q`, then `CSI ? 12 l`), because the terminal resets them there. The
color of the cursor stays, as in xterm. The design is in
`specs/2026-11-27-nle-viewport-filter-design.md`. A zoom into a region over time
cannot go into escape sequences, thus it is not a filter. [Zooms](#zooms) gives
its rules.

## The backspace removal filter

The `backspace-removal` filter removes the typing errors of a recording. It
removes a typed key, the key that erased it, and the output of both, so the
recording shows the text that the typist meant. It also removes their time, so
no pause shows where the error was. For example, `h`, `r`, Backspace, `e`
becomes `h`, `e`, and the `e` comes at the time of the `r`. A mark of an
earlier filter, for example the start of a compressed idle stretch, moves
earlier by the removed time before it. A mark inside the removed time moves to
the place of the cut, where the `e` goes.

The filter removes keys only when the screen proves that the removal changes
nothing that a viewer sees after it. The filter keeps a model of the screen,
the emulator of the `termstate` crate. It compares the screen after the erase
with the screen before the typed key. It compares each cell, the cursor, and the
other state of the emulator, for example the pen and the visibility of the
cursor. Thus output that writes backspaces with no erase key before it stays,
for example a progress bar. A full-screen program in which Backspace does a
different thing also stays, because its screen does not come back.

| Key | Data | What goes |
|---|---|---|
| Backspace | DEL (`\x7f`) or BS (`\x08`) | The newest typed key, the Backspace, and their output. |
| Ctrl+W | `\x17` | The typed keys that the erase removed from the screen, the Ctrl+W, and their output. |
| Ctrl+U | `\x15` | The same as for Ctrl+W. |

An erase key that has output and changes nothing on the screen goes with that
output, for example a Backspace at the start of a line that rings the bell. An
erase key that no typed key explains and that has no output before the next key
stays, because over a slow link its echo can come after the next key. A key
that is not a typed character or an erase key ends the line that the filter
follows: for example Enter, Tab, an arrow, or a paste. An erase after such a
key does not remove a typed key before it.

The filter takes no option. A project file names it in its `filters` list:

```json
{ "kind": "backspace-removal", "region": "All", "options": {} }
```

On a range, the filter replays the output before the range into its screen, so
it compares the screens that the viewer sees. The events after the range move
earlier by the removed time. When the first event after the range is output,
the end of the range cuts the output of the last key of the range. That key
stays, because the filter cannot see all of its output.

The limits:

- The comparison is as exact as the emulator. The emulator does not model each
  sequence, for example the insert mode or a second screen buffer for mode
  1049. Thus a typo near such output usually stays.
- At a prompt that echoes nothing, more than one typed key leaves the screen as
  a Ctrl+W or a Ctrl+U leaves it. The filter cannot tell how many keys the
  erase removed, so it keeps them all.
- Type-ahead over a slow link can put the echo of a key after the next key.
  The filter then removes a key and keeps its echo. The screen at the end is
  correct, but the viewer sees one moment that the typist did not type. Two
  cases are known:
  - At a prompt that echoes nothing, a typed key and a Backspace with no output
    go together. Double type-ahead gives the same order of events, and then
    their echoes stay: the typo shows with no key.
  - Under single type-ahead, the output after a Backspace can be unrelated
    output that changes nothing on the screen, for example a bell. The
    Backspace then goes with that output, and its late echo stays. Thus an
    earlier typed character goes with no Backspace.
- The filter keeps a copy of the screen for each typed key of a line: at most
  256 copies, and at most 4,194,304 cells for all copies. A line of more typed
  keys keeps its oldest keys. A terminal of more than 1,048,576 cells fails the
  render.

## Plugins

A plugin is a folder with a manifest, `plugin.json`, and a WASM component. It
gives the editor one of these:

- **A filter.** It obeys the same rules as a built-in filter.
- **An analyzer.** It reads the edited recording after each render, and it
  changes nothing. It gives markers and metrics, for example the pauses of the
  recording and the length of the longest pause.
- **A renderer.** It draws on each frame of an MP4 or GIF export, for example a
  bar with a caption.

At its start, the editor loads each folder of the plugins directory:

| System | Plugins directory | Settings file |
| --- | --- | --- |
| macOS | `~/Library/Application Support/nle/plugins/` | `~/Library/Application Support/nle/settings.json` |
| Linux | `$XDG_DATA_HOME/nle/plugins/`, or `~/.local/share/nle/plugins/` | `$XDG_CONFIG_HOME/nle/settings.json`, or `~/.config/nle/settings.json` |

- The editor ignores a folder whose name starts with `.`, and it ignores a file.
- The load runs in the background, thus the window opens at once. A recording
  that you open before the load ends gets the plugins when the load ends.
- A project names a filter, an analyzer, or a renderer of a plugin by the kind
  `plugin:<name>`. When the plugin of a filter is absent, the render fails with
  an error that names the kind. An absent analyzer does not fail the render. An
  absent renderer fails only an MP4 or GIF export.
- The editor does not watch the directory. After you add or change a folder by
  hand, start the editor again. [An install from a URL](#install-a-plugin-from-a-url)
  needs no new start. To write a plugin, use
  [a development folder](#develop-a-plugin-with---plugin-dev), which the editor
  watches.

### Filter plugins

The **Plugin Filters** panel of the properties panel adds the filter of a plugin
to the project. It shows for an open recording when a filter plugin loaded, or
when the project has a plugin filter. To add a filter:

1. Select the plugin.
2. Set the start and the end of the region in seconds. Leave both empty for the
   whole timeline.
3. Set the options. The editor draws one widget for each option of the
   manifest, with the label and the help text of the option.
4. Click **Add Filter**.

| Type of the option | Widget |
| --- | --- |
| `number` | A number field, or a slider when the option has `min` and `max` |
| `integer` | A number field with step 1 |
| `boolean` | A checkbox |
| `string` | A text field |
| `enum` | A select box |

- A value that breaks its type or its limits shows the problem under its widget.
  The project does not change until you correct the value.
- When the plugin refuses the values, the error banner shows the reason, and the
  project does not change.
- Each plugin filter of the project has a row. **Edit** puts the filter in the
  form, and **Save Filter** changes it. **Cancel** ends the edit and changes
  nothing. **Remove** removes the filter, also when the recording does not
  render after it.
- A filter whose plugin did not load has a row with only **Remove**.
- Undo and Redo work for each change.

### Analyzers

The **Analyzers** panel of the properties panel adds an analyzer to the project.
It shows for an open recording when an analyzer plugin loaded, or when the
project has an analyzer. The form is the same as in the **Plugin Filters** panel,
but it has no region, because an analyzer reads the whole edited recording. To add
an analyzer, select it, set its options, and click **Add Analyzer**.

- The analyzers run in the background after each render, thus the window does not
  wait for them. They also run after a change of an analyzer and after a load of
  the plugins. During a run, the panel says `The analyzers run now.`
- Each analyzer of the project has a row with **Edit** and **Remove**. Its metrics
  and its markers show below the row.
- The strip under the tracks shows each marker in teal, in its bottom half. The
  marks of the filters have a different color and the full height, thus both show
  at one time. The text of a marker shows when the pointer is on it. A click on a
  marker does nothing.
- The times of the markers are those of the edited recording. Thus an old marker
  goes away at the next render, and a new one shows at the end of the run.
- The project file keeps the analyzers and their options. It does not keep the
  markers and the metrics.
- An export does not contain the markers of an analyzer.

**When an analyzer fails, only its own row changes.** A failure is a panic, an
error of the plugin, a call that passes a limit, an answer that the editor
refuses, or an absent plugin. The row shows the reason. The render, the preview,
the export, and the other analyzers complete as with no failed analyzer. The strip
shows no marker of the failed analyzer. The project keeps it, and it runs again
after the next render.

### Renderers

The **Renderers** panel of the properties panel adds a renderer to the project. It
shows for an open recording when a renderer plugin loaded, or when the project has
a renderer. The form is the same as in the **Plugin Filters** panel, but it has no
region, because a renderer draws on each frame. To add a renderer, select it, set
its options, and click **Add Renderer**.

- **The renderers apply to an MP4 or GIF export only.** The preview does not show
  them, and a notice below its toolbar says so. An export to `.json`, `.json.gz`,
  or `.html` ignores them, and a notice in the export bar says so.
- Each renderer of the project has a row with **Edit**, **Move Up**, **Move
  Down**, and **Remove**. A later renderer draws over an earlier one.
- When the export cannot use a renderer, its row shows the reason. For example,
  its plugin did not load, or a value breaks a rule of a new version of the plugin.
  The export then fails before it writes to the file.
- When a renderer fails on a frame, the export stops. The error banner names the
  renderer and the time of the frame. The old file, if there is one, stays as it
  was.
- The project file keeps the renderers, their options, and their order.
- Undo and Redo work for each change.

### The Plugins section

The **Plugins** section is at the end of the properties panel, also when no
recording is open. It shows:

- Each plugin that loaded, with its name, version, type, and description. Click
  **Show Log** to read what the plugin wrote. New lines show at once.
- Each folder that did not load, with the reason. Such a folder stops neither
  the editor nor the other plugins. When folders have the same plugin name, none
  of them loads, and the reason names each of them.
- The path of each [development folder](#develop-a-plugin-with---plugin-dev), the
  version of the installed plugin that it replaces, and the reason when its files
  do not load after a change.
- The form for [an install from a URL](#install-a-plugin-from-a-url).
- The limits of one call of a plugin. **Apply Limits** saves them in the
  settings file and loads all plugins again, thus each log starts empty.

| Limit | Default | Range | Field of `plugin_limits` in the settings file |
| --- | --- | --- | --- |
| Memory | 1024 MiB | 1 to 65536 | `memory_mib` |
| Work | 10 billion units of fuel | 1 to 1000000 | `fuel_billions` |
| Time | 300 s | 1 to 86400 | `deadline_seconds` |

When the settings file breaks a rule, the error banner shows the reason, and the
editor uses the defaults. **Apply Limits** then replaces the file.

The rules of each plugin:

- A plugin gets no file, no network, no environment, no real clock, and no real
  random number. The same input always gives the same output.
- One unit of fuel is about one WASM instruction. A call that passes a limit, a
  panic, and an error of the plugin each give an error that names the plugin, its
  version, and the cause. For a filter, this error fails the render. For an
  analyzer, it shows in the **Analyzers** panel. For a renderer, it fails the
  video export.
- Each plugin has a log in memory. The host keeps the first 64 KiB that each
  call writes, and the newest 1 MiB of all calls.
- The compiled code of the plugins is in the directory `nle/wasmtime` of the
  cache directory of the user. You can delete it. The next load then compiles
  the plugins again.

In code, `nle_lib::plugins::directory::load` loads a plugins directory,
`nle_lib::plugins::load` loads one plugin folder,
`nle_lib::plugins::install` holds the download and the install, and
`nle_lib::plugins::development` holds the development folders and their watch.

### Install a plugin from a URL

1. In the **Plugins** section, write the URL of the `plugin.json` into **Plugin
   URL**, and click **Download Plugin**. **Cancel** stops the download.
2. Read the facts of the plugin: the name, the version, the type, the size, the
   SHA-256 of the component, the URL, and then the description and the options
   with their defaults. Compare the SHA-256 with the one that the author
   publishes. The description and the options show with no line break of their
   own, and a line break, a different control character or a bidirectional
   control shows as an escape, for example `\n`. A long text wraps, and a border
   at the left of each of its lines shows that it is the text of the author.
3. Click **Install Plugin**, or click **Cancel** to refuse the plugin.

The editor writes no file before you click **Install Plugin**. After an install,
it loads all installed plugins again, thus each of their logs starts empty.

- **The URL must be on `https`**, and so must the target of each redirect. It
  must name a `plugin.json`, and it must hold no user name and no password.
- The editor trusts only the public root certificates that are part of the
  program. It refuses a server with a certificate from a private authority, for
  example a company proxy that opens each `https` connection.
- The manifest has at most 64 KiB, and the component has at most 64 MiB. The
  editor stops the download at the limit.
- **To update a plugin, install it again from the same URL.** The editor never
  looks for an update by itself. The new copy replaces the whole folder of the old
  one, thus a file that you added to that folder goes away.
- **A plugin with the same name from a different source stays.** The editor
  refuses the install, and the error banner names the installed folder and its
  source. This rule also applies to a folder that you put there by hand. To
  replace that plugin, delete its folder first.
- **The editor loads the downloaded plugin before it installs it.** When the
  plugin does not load, the banner shows the reason. The editor then installs
  nothing, and an old copy stays.
- The file `source.json` in the plugin folder keeps the URL and the SHA-256. When
  you delete that file, the editor cannot update the plugin.

An install that a crash stops leaves no plugin that is not complete. The names of
its folders start with `.`, and the next load of the plugins does this work:

| Folder or file in the plugins directory | What the next load does |
| --- | --- |
| `.nle-new-<random text>`, the new copy during an install | It deletes the folder. |
| `.nle-old-<name>`, the old copy during an update, with no folder of the new copy | It gives the folder its name `<name>` again, and it loads the old copy. |
| `.nle-old-<name>`, with the new copy in the folder `<name>` | It deletes `.nle-old-<name>`, and it loads the new copy. |
| `.nle-lock`, the lock that keeps two editors apart | Nothing. The file is empty, and it stays. |

The editor does not change a different folder whose name starts with `.`.

### Develop a plugin with `--plugin-dev`

`--plugin-dev <dir>` loads the plugin in the folder `<dir>`, and loads it again
after each change of its files:

```sh
nle --plugin-dev dist/hide-input
nle --plugin-dev dist/hide-input --plugin-dev ../grid/dist/grid
```

`<dir>` holds the `plugin.json` and the component of one plugin. Give the flag
one time for each folder. The development plugins load in addition to the
installed plugins.

- **A change of the manifest or of the component loads the plugin again.** The
  editor waits until the files are quiet for 200 ms, but not more than 2 s. Then it
  renders the project with the new version, and the forms show the new options.
  The other plugins and their logs stay. There is one exception. If the last load
  of a development plugin failed for a cause that is not in its files, for example
  a time limit, the editor loads that plugin again too.
- **A change that breaks the plugin keeps the last version that loaded.** The
  **Plugins** section shows the reason at the plugin. The next change that loads
  removes the reason.
- **A development plugin takes the place of an installed plugin with the same
  name.** The **Plugins** section shows the version of the installed plugin. The
  editor changes no file of that plugin. If no version of the development plugin
  loaded, the installed plugin stays in use.
- **Two development folders with the same plugin name do not load.** The error
  names both folders.
- You can delete the folder and make it again, for example with a clean build. A
  build can also swap the folder, or a directory above it. You can also point a
  link on the way to the folder at a new target. The folder can also be absent
  when the editor starts. The plugin loads when its files are there.
- **Apply Limits** loads each development plugin again with the new limits. It
  does not keep an old version, because that version has the old limits.
- If the editor cannot watch a folder, the **Plugins** section shows the reason
  and the next step.

[The author guide](../nle-plugins/PLUGINS.md) tells how to build, test, and
install a plugin. The design is in
`specs/2026-11-26-nle-plugin-architecture-design.md`.

## Export

The export bar in the menu bar writes the edited recording. The edited
recording is the render of the project into one `beta` recording, with each
filter, clip, and time change applied. The export writes that recording in the
format that you pick:

| Format | File | How |
| ------ | ---- | --- |
| Beta recording | `.json` or `.json.gz` | The editor writes it. `beta play` plays it, and the editor opens it again. |
| Web page | `.html` | `beta export web`, with a theme and an option to compress the embedded recording. |
| MP4 video or GIF | `.mp4` or `.gif` | The editor draws each frame, and FFmpeg encodes it. The settings are a theme, the frame rate (FPS), the resolution (`WIDTHxHEIGHT`), and an option to optimize for the web. An empty FPS field gives 60, and an empty resolution gives the size of the recording. |

To export:

1. Open a recording.
2. Select the format and the settings in the export bar.
3. Click **Export**, then select the file in the save dialog.

The save dialog offers `<name>-edited` with the ending of the format, in the
folder of the recording. If the file name that you type has a different
ending, the editor replaces it with the ending of the format. If the file that
you select is a symbolic link, the export writes the file that the link points
to, and keeps the link. That file must have the same ending as the link, so a
link `out.mp4` to `real.gif` is refused.

Open Recording, Add Recording and Export are disabled while a dialog, a load,
or an export runs. Thus a recording cannot open or go onto the timeline during
an export, and an export cannot start during an open or an add.

For a web page, the editor writes the rendered recording to a temporary file and
runs `beta export web` on it. The editor deletes the temporary file when `beta`
stops.

For a video, the editor draws the frames in its own process, with the crate
`termvideo`. `beta export video` uses the same crate, thus the two videos look
the same. The [renderers](#renderers) of the project then draw on each frame.
During the export, the bar shows the frame count and the percentage, for example
`frame 31 of 300 (10%)`. FFmpeg can need more time after the last frame. A video
export needs no `beta`, but it needs FFmpeg. If the editor does not find
`ffmpeg`, the error banner gives the command that installs it. FFmpeg writes to
a hidden temporary file in the folder of the video, and the file gets its name
only after a complete export. If the editor stops during an export, that
temporary file (`.tmp….mp4` or `.tmp….gif`) can stay, and you can delete it. The
export fails when a frame has a larger area than FFmpeg can open, which is about
268 million pixels.

When an export ends, the bar shows the path of the file. If the export fails, the
error banner shows the reason. A long reason scrolls in the banner, and the
scroll starts at its end.

In code, `Editor::export` writes the render of the present state of the
project, and reports each stage through an `ExportProgress` callback. Its doc
comment states when the export uses the render that the editor keeps.
`Editor::save_recording` writes the rendered recording only.

The crate also has functions that list the recordings in a directory, and
export a recording file through the `beta` CLI as a web player.

The editor looks for `beta` and `ffmpeg` in the PATH of the app, then in
`$CARGO_HOME/bin`, `~/.cargo/bin`, `/opt/homebrew/bin`, and `/usr/local/bin`.
A macOS app that starts from Finder or the Dock gets only the system PATH.

To run it from a checkout, install the Dioxus CLI (`cargo install dioxus-cli`)
and `portplz`, then run:

```bash
./src/nle/scripts/dev.ts
```

The script asks `portplz` for a free port. Then it starts
`dx serve --desktop --port <port>` in `src/nle`.

To build the desktop application, run `dx bundle --desktop` from `src/nle`.
On macOS, the app (`Nle.app`) and a disk image go to
`target/dx/nle/bundle/macos/macos/`.
