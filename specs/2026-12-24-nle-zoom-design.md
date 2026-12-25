# The zoom of nle and beta: a dynamic focus on a region of the terminal

Issue: #846 (branch `issue-846`), a follow-up of issue #165. Parent: #148.

At a time of the recording, the view moves into a region of the terminal, and
the cells outside the region become dim. After the focus duration, the view is
back at the full screen.

## Decisions

Tim made these decisions on issue #846 on 2026-12-22:

| Decision | Answer |
|---|---|
| D-846-1: what branch `issue-846` delivers | This spec, the model, the render, and `beta export web`. `beta export video` and `beta play` are follow-up issues. |
| D-846-2: the zoom in `beta play` | No scale. The cells outside the region become dim in place, with the ease as a color ramp. |
| D-846-3: dim or blur | Dim only, with one fixed strength. |
| D-846-4: the editor | A panel in the properties sidebar and a bar on the timeline. The preview shows no zoom. |

## The path of a zoom

A zoom is data beside the events, as a chapter and an annotation are. No escape
sequence can carry it, thus it is not a filter.

1. The project of `nle` holds the zoom markers in `EditProject::zooms`. Their
   times are on the timeline before the filters. The project file has the key
   `zooms`.
2. The render moves the start and the end of each marker through the filters, and
   it writes the zooms into `Recording::zooms`. The recording file has the key
   `zooms`.
3. The export of issue #158 gives the rendered recording to each exporter. For a
   web page, `nle` writes that recording to a file and runs `beta export web` on
   it. For a video, `nle` calls the crate `termvideo` with the recording. Thus
   each exporter reads the zooms from the recording, and no exporter needs a new
   option.

`beta` and `nle` each have a type for the recording file. The type of `beta` is
`termvideo::zoom::Zoom`, because the video export and `beta play` can share that
crate. The type of `nle` is `nle::zoom::Zoom`.

## The file form

```json
"zooms": [
  {
    "start": 12.0,
    "duration": 4.0,
    "level": 2.0,
    "region": {"first_row": 5, "last_row": 10, "first_column": 0, "last_column": 39},
    "transition_duration": 0.5
  }
]
```

| Key | Meaning |
|---|---|
| `start` | The time when the view starts to move, in seconds. |
| `duration` | The focus duration in seconds. It holds the two transitions. The view is back at the full screen at `start + duration`. |
| `level` | The largest scale of the terminal, from 1 to 8. A level of 1 only dims. |
| `region` | The cells of the focus. Row 0 is the top row, and column 0 is the left column. The last row and the last column are in the region, as for a highlight. |
| `transition_duration` | The length of the move in, and of the move out, in seconds. 0 gives a jump. |

A project file adds the key `id` to each zoom. A file with no zoom has no `zooms`
key, thus an old file loads, and an old `beta` ignores the new key.

`nle` refuses a marker with a duration of 0, with an end that is not finite, with
a level outside 1 to 8, or with a region whose first row or first column is after
the last one. `beta` checks no value, as for an annotation: it limits each value
at the draw.

## The times in the render

The rules are the rules of an annotation (rule 8 of `FilterRegistry::render`):

- The start and the end move through the filters as the time of a chapter does.
- A zoom whose start is at or after the end of the recording is dropped. An end
  after that end becomes that end. A zoom with no time left is dropped.
- The transition duration does not change. A filter that makes the zoom shorter
  thus does not make its move faster, except by the limit of half the duration.
- The region does not change. It names cells of the rendered recording. Thus a
  `viewport` filter that crops the screen gives the cells a new number, and the
  person sets the region for the cropped screen.

## The view at a time

Each player uses these rules. The web page has them in its JavaScript
(`zoomProgress`, `zoomTarget`, and `ZoomLayer` in `src/beta/src/export/web.rs`).

**Progress.** For a zoom at time `t`, with `end = start + duration`:

- The progress is 0 when `t` is before `start`, or at or after `end`.
- The transition lasts `T = min(transition_duration, duration / 2)`. Thus each
  zoom gets to its full level, as each fade of an annotation gets to full opacity.
- Else, `p = min(1, (t - start) / T, (end - t) / T)`, and `p` is 1 when `T` is 0.
- The ease in and out is `e = p * p * (3 - 2 * p)`. The view starts and stops
  slowly, and the middle of a transition is at half the way.

**Target.** The screen has `C` columns and `R` rows, and it is `W` by `H` pixels:

- A row or a column of the region outside the screen becomes the last one.
- The scale is `S = min(level, C / region columns, R / region rows)`. Thus the
  whole region stays in the view, also when the level is too large for it. `S` is
  never below 1.
- The center of the region goes to the center of the view. If the view then
  shows a place outside the screen, it moves until its edge is on the edge of the
  screen. In pixels, with the center of the region at `cx`:
  `X = min(0, max(W * (1 - S), W / 2 - S * cx))`. `Y` has the same rule.

**One zoom.** The scale is `1 + e * (S - 1)`, and the screen moves by `e * X` and
`e * Y`. Thus one point of the screen stays at its place during the move, and the
view never shows a place outside the screen.

**Two zooms at the same time.** A zoom that starts later goes over a zoom that
starts earlier. The weight of a zoom is its `e`, multiplied by `1 - e` of each
later zoom. The scale is 1 plus the sum of `weight * (S - 1)`, and the move is the
sum of `weight * X` and of `weight * Y`. Thus the view never jumps, except for a
transition of 0 s. When zoom B starts while zoom A is at its full level, the view
goes directly from the region of A to the region of B. `nle` thus does not refuse
two zooms at the same time.

**Dim.** Black at an opacity of `0.6 * weight` covers each cell outside the region
of the zoom. A cell outside the regions of two zooms gets the sum of the two
opacities, thus the dim stays at 0.6 while the view goes from one region to the
next. This strength is the strength of the row range of a highlight.

**What moves.** The highlights and the texts over the terminal name cells, thus
they move and scale with the terminal. A text above or below the terminal is in a
band, thus it stays. The dim is over the cells, and under each highlight and each
text. The view cuts each part of the terminal and of its layers outside the
screen.

## `beta export web`

- A page with a zoom keeps the terminal at the columns and the rows of the
  recording, as a page with an annotation does. A recording that is wider than
  the page gets a smaller font.
- `#terminal` gets the CSS `transform: translate(X, Y) scale(S)` with the origin
  at its top left corner. It also gets a `clip-path` with the rectangle of the
  screen that is in the view. The clip is in the coordinates before the transform,
  thus the page needs no element around the terminal, and the bands stay outside
  the clip. With a scale of 1, the two styles are `none`.
- `.terminal-container` gets `overflow: clip` only while the transform is active,
  because a transform makes the scroll area of the page larger and a `clip-path`
  does not make it smaller. Thus a highlight that goes outside the container
  shows at the full screen.
- While the terminal is scaled, `#terminal` gets `pointer-events: none`.
  xterm.js finds the cell of the pointer with the cell size before the
  transform, thus a selection or a link gets the wrong cell.
- One layer over the screen holds one element for each zoom. The element covers
  the region, and its shadow dims the other cells.
- The page draws the zoom in the same function as the annotations, thus a pause, a
  seek, and a change of speed show the correct view. The player continues after
  the last event until the last zoom ends, but not after the duration.
- The page of a recording with no zoom holds no zoom code.

## The follow-up issues

**`beta export video`, and the video export of `nle`.** `termvideo` gets the
zooms in its `Source`. It draws each frame as now. Then it scales the area of the
terminal by the rules above, and cuts the result to the size of that area. Each
hook of a renderer plugin gets the frame after the zoom. The function that gives
the view at a time goes into `termvideo::zoom`. Then the report line of
`beta export video` and the notice of the export bar go away.

**`beta play`.** The player has no scale (D-846-2). It draws the cells through
the emulator, as for a text annotation. Each cell outside the region gets its two
colors mixed with black at `0.6 * weight`. The weight comes from
`termvideo::zoom` too.

Until then, a video and `beta play` leave the zooms out. The report of
`beta export video` gives their count, and the export bar of `nle` shows a notice,
as for the highlights.

## The editor

- The **Zooms** panel is below the annotation panel. Its form has the fields
  Start, Duration, Level, First row, Last row, First column, Last column, and
  Transition time. Add, Save, and Remove each make one edit (`Edit::AddZoom`,
  `Edit::UpdateZoom`, `Edit::RemoveZoom`), thus undo and redo include them.
- The timeline shows a bar for each zoom, above the bars of the annotations. The
  bar has no drag, as the bar of an annotation had none before issue #864.
- The preview shows no zoom (D-846-4), as it shows no annotation.

## The size of the change

The estimate for the whole of issue #846 was more than 3,000 changed lines, thus
D-846-1 splits it. The estimate for this branch is 2,200 lines with the tests and
the documentation.
