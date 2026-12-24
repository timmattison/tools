# NLE Editor Roadmap

Parent issue: [#148](https://github.com/timmattison/tools/issues/148)

## Dependency Graph

```
#170 + #761 (Dioxus scaffold) ──► #149 (Core engine) ─┬──► All filters (#152-#168)
                                                      ├──► #151 (Preview pane)
                                                      ├──► #158 (Export)
                                                      ├──► #157 (Multi-clip splicing)
                                                      └──► #169 (Plugin architecture)

#159 (Timeline research) ──────────► #150 (Timeline UI)

#170 + #761 (Dioxus scaffold) + #149 (Core engine) + #150 (Timeline UI) + #151 (Preview pane) = Minimum viable editor

#160 (Rendering pipeline) ─── Done. No other issue waits for it.
```

## Phases

### Phase 0: Foundation (1-2 days)

| Issue | Description | Notes |
|-------|-------------|-------|
| #170 | Scaffold the desktop app | Sets up the dev tooling, the app shell with its layout regions, and the Rust functions that load and save recordings and run the existing exporters. #170 built the scaffold on Tauri 2 and React. |
| #761 | Move the scaffold to Dioxus | Dioxus 0.7 with the desktop (webview) renderer, in one Rust crate. The components call the Rust code directly, thus no IPC layer and no generated TypeScript types exist. `dx serve` runs the app, and `dx bundle` builds it. |
| #149 | Core editing engine | Done. The project model (clips, tracks, filters), the filter pipeline and its registry, the render step that flattens a project into one recording, the edit operations with undo and redo, and project save/load. The types are in `src/nle/src/types.rs`. The app keeps the `Editor` in its Dioxus state. |
| #159 | Research timeline UI components | Done. The findings, the frame times of a prototype, and the recommendation are in [specs/2026-11-26-nle-timeline-research.md](../../specs/2026-11-26-nle-timeline-research.md). No Dioxus crate or JavaScript library fits, thus #150 builds a custom timeline. |

### Phase 1: Quick Wins (3-5 days, all parallel)

Every filter below is a pure function `Event[] → Event[]`. They can all be developed and tested with zero UI — load a JSON recording, pipe through the filter, write a new JSON, play it with `beta play`.

All of these can be built **simultaneously** after Phase 0 types exist.

| Issue | Description | Effort | Notes |
|-------|-------------|--------|-------|
| #153 | Time dilation | Done | A span filter (`src/nle/src/filters/time_dilation.rs`): it divides the times and the length of a range by a speed, and the pipeline moves everything after by the change in the length. The speed panel of the properties panel applies it to the region that is selected on the timeline (#785), or to a region that the user types. The time map of the render converts the selection to the times after the earlier filters. |
| #154 | Pause removal/insertion | Done | `pause-removal`, `pause-insertion`, and `auto-trim` in `src/nle/src/filters.rs`. Each one is a span filter whose options parse as a Rust type, thus the render refuses bad options. Auto-trim cuts the time after the last event, and a pause in a range moves the events after the range also when no event of the range moves: each one changes the length of its region. A point past the end of the region by more than a microsecond would move events that are before the point, thus pause insertion refuses it. The microsecond is for the rounding of a range with decimal bounds. Each one moves the marks of the earlier filters as it moves time: a mark in a shortened gap shrinks with it in proportion. The **Pause Tool** of the timeline is done (#804): a click adds a pause at its time through the stage of the new filter (`src/nle/src/timeline/pause.rs`), each pause has a mark on the timeline, and the pause panel sets the duration of the next pause, changes the duration of each pause, and removes it (`src/nle/src/ui/pauses.rs`). The marker where a pause was removed waits for issue #805. |
| #155 | Typing speed normalization | Done | A span filter (`src/nle/src/filters/typing_speed.rs`): it puts the keys of each burst of typing one interval apart, at a rate in characters per second, with an optional jitter that repeats in each render. Each output keeps its delay after its key, and a mark of an earlier filter moves as an output does. A gap longer than the pause threshold and the gap after a line end stay. No panel applies it yet. |
| #167 | Idle time compression | Done | A span filter (`src/nle/src/filters/idle_compression.rs`): it replays the output through `termstate`, on the size of the screen at its step, from the screen at the start of its region. A screen filter before it, for example the viewport filter, can change that size. A key, or an output event that changes a cell outside the ignored rows, is activity. Each idle stretch of at least the threshold becomes the compressed length. The idle panel applies it to the whole timeline, and the marks of the filter show on a strip under the tracks of the timeline. |
| #156 | Text replacement/redaction | Done | A span filter (`src/nle/src/filters/redaction.rs`) that replaces text in `event.data` and keeps each time. It joins the events of a stream, so a match can cross events and escape sequences, and it never searches or changes an escape sequence. Presets find emails, IP addresses, AWS keys, tokens, and hostnames. The redaction panel of the properties panel applies it. The timeline marks of the redactions wait for issue #818. |
| #168 | Cursor customization | 1 day | Done. The `cursor` filter (`src/nle/src/filters/cursor.rs`) rewrites DECTCEM, DECSCUSR, mode 12, and OSC 12 in the output events: honor, always visible, always hidden, or smart (hidden during a burst of output), and a shape, a blink, and a color. The video export draws the shape, the blink, and the color since #794. The render-only items are open: custom shapes, size, opacity, glow, an outline, the blink rate, a smooth blink, animation, CSS in the web export, and the editor preview. A private OSC sequence, which the filter writes and each exporter reads, will take them to the exporters (decision D-794-3 on #794). |
| #160 | Rendering pipeline progress | Done | `beta export video --progress json` writes one JSON object on each line of stdout (`src/beta/src/export/progress.rs`). The [README of beta](README.md#the-report-for-a-program) gives the form. The editor reads the frame count and the percentage from it (`src/nle/src/export.rs`). |

### Phase 2: Viewer and Export (1 week)

At the end of this phase: load a recording, apply filters, preview the result, export it. Useful even without the timeline UI.

| Issue | Description | Notes |
|-------|-------------|-------|
| #151 | Terminal preview pane | Done. The preview replays the rendered recording through the emulator of `src/termstate` (issue #768), the emulator of the video export, and draws the cell grid as RSX (`src/nle/src/preview.rs`, `src/nle/src/ui/preview.rs`). Snapshots of the terminal let a seek replay only from the nearest snapshot. The pane has Play/Pause, Stop, a time readout, and the five themes of `beta export --theme`. The playhead is a line on the timeline of #150 (#820). It shows at its project time, before the filters, through the map between the two times that the render gives (#819), and the preview seeks the time of the render. #820 removed the range input of the playhead. |
| #158 | Export edited recordings | Done. `Editor::export` takes the render of the present state of the project, then writes it as a `beta` recording file, or runs `beta export web` or `beta export video` on it. The export bar in the menu bar picks the format and its settings, and shows the frames that `beta` reports as a progress bar (#160). |
| #164 | Chapter index | Manual markers are done. The project holds them, the properties panel adds, edits, removes, and searches them, and the render moves them through the filters. `beta export web` shows them on the progress bar, and `beta export video` writes them into an MP4. The timeline shows a marker for each chapter, and a click on the label of a marker moves the playhead to the chapter (#820). The chapter panel does not read or move the playhead of #151, because the playhead is a time of the edited recording and a chapter time is before the filters. Auto-detect commands is a future enhancement. |

### Phase 3: Timeline UI (2-3 weeks)

The big UI push. This is the most complex part of the project.

| Issue | Description | Notes |
|-------|-------------|-------|
| #150 | Timeline UI component | Done, in five parts. Part 1 is done: the timeline shows the clips on their tracks in project time, with a ruler of adaptive ticks, a zoom by buttons, keys, and Cmd or Ctrl with the wheel, a horizontal scroll, tiles of 512 px that each draw their event density as one SVG path, and a mark where the terminal size changes (`src/nle/src/timeline.rs`, `src/nle/src/ui/timeline.rs`). It takes the design of the #159 research ([specs/2026-11-26-nle-timeline-research.md](../../specs/2026-11-26-nle-timeline-research.md)). Part 2 is done (#820): the playhead shows on the timeline at its project time through the time map of #819. A click on the ruler or on an empty area of a track seeks it, a drag on the ruler scrubs the preview, and the timeline scrolls during playback so that the playhead stays in view. When the timeline has the focus, space plays and pauses, `j`, `k`, and `l` shuttle back, pause, and forward (a second press of `j` or `l` doubles the speed, up to 8 times), the arrows step one frame of 1/30 s, `a` goes to the start, and `e` goes to the end. An edit that changes time keeps the project time of the playhead. Part 3 is done (#821): a drag of the block of a clip moves the clip in time or to another track. The drag starts after 4 px, an edge snaps within 10 px to time 0, the playhead, and the edges of the other clips, Escape cancels it, and the release gives one `Edit::MoveClip`. **Add Track** adds an empty track. Part 4 is done (#822): a drag of the handle of 8 px at an edge of a block trims the clip, with one `Edit::TrimClip` or `Edit::TrimClipStart` at the release, and a block narrower than 24 px has no handles. #841 added the drag with Alt held that reorders the clips of a track. The move, the trim, and the reorder are in `src/nle/src/timeline/drag.rs`. Part 5 is done (#823): a drag on an empty area of a track selects a region of project time, and the timeline shows it as a band (`src/nle/src/timeline/selection.rs`). `i` sets the start of the selection at the playhead, `o` sets its end, and `x` removes it. **Cut** gives one `Edit::SplitClip` at the playhead, which cuts each clip under the playhead, on each track, into two clips. The splice joins the two clips of a cut again while they stay together (rule 13 of `src/nle/src/splice.rs`), thus a cut does not change the edited recording. |
| #819 | Time map from project time to rendered time | Done. `render_with_marks` gives a `TimeMap` (`src/nle/src/pipeline/time_map.rs`) with `project_to_rendered` and `rendered_to_project`. Each step that changes time adds its part, and the steps compose in the order of the filters. Each span filter that changes time answers its own knots, each one a time before the filter and the time after it, so the map is exact (decision D-819-1). The pipeline knows the cuts of a cut filter, and an event filter moves the map as it moves a chapter. A time inside a removed stretch maps to the start of the cut, and a time at an inserted pause plays after the pause. The span record of the plugin spec holds the knots too. |
| #157 | Multi-clip splicing | Done (decision H-157-1). **Add Recording** puts one more recording after the end of the timeline. The render plays the clips in the order of their start (`src/nle/src/splice.rs`): each clip after the first starts with a hard cut that leaves the alternate screen, resets origin mode, selects the ASCII character set, shows the cursor, resets the attributes and the scroll region, clears the screen, and moves the cursor home, and the start of a clip with a length ends each clip that still plays. The terminal has the largest width and the largest height of the clips that play, a clip with fewer rows scrolls in its own rows, and the timeline warns that it pads. `Edit::ReorderClip` puts a clip at a new place on its track and puts the track back to back, and the clip list of the properties panel applies it with Move Earlier and Move Later. Issue #840 added the fade of the last seconds of the earlier clip to black or to the background of a named theme, in 24-bit colors, and the repaint of a trimmed clip at its in point. An export in a different theme shows a jump of color at the start of the fade. Issue #841 added the drag with Alt held (Option on macOS) on the timeline: an insertion mark shows the new place of the clip in the play order of its track, and the release applies one `Edit::ReorderClip`. The edits keep the clips of each track in the order of their starts (decision D-841-1). |

### Phase 4: Advanced Filters (1-2 weeks, parallel)

These filters need deeper terminal state analysis or more complex heuristics.

| Issue | Description | Why harder |
|-------|-------------|-----------|
| #152 | Smart backspace removal | Done. The `backspace-removal` cut filter (`src/nle/src/filters/backspace.rs`) removes a typed key and its erase (Backspace, Ctrl+W, Ctrl+U), with their output and their time, only when the screen of the `termstate` emulator after the erase equals the screen before the key. Thus the backspaces that a TUI writes in its output stay. A mark of an earlier filter moves earlier by the removed time before it, and a mark inside the removed time moves to the place of the cut. |
| #162 | Output fast-forward | Done. A span filter (`src/nle/src/filters/fast_forward.rs`) with three modes: skip to end, accelerate (above 1×, with the scale of #153), and summary (the first and the last lines of the output, with a `...` line in place of the lines between them). A mark of an earlier filter moves as an event at its time does. The fast-forward panel of the properties panel applies it to the region that is selected on the timeline (#856), or to a region that the user types. The time map of the render converts the selection to the times after the earlier filters. Auto-detection (future) needs the prompt heuristic. |
| #166 | Color scheme conversion | Done. The `color-scheme` filter (`src/nle/src/filters/color_scheme.rs`) is an in-place filter at the event level (decision H-166-2, the same choice as H-168-1). It rewrites the SGR colors in `event.data` with the palette of a theme, and it sets the default colors through OSC 10/11. At the end of a range that does not reach the end of the timeline, it writes OSC 110, the OSC 10 value of the recording, OSC 111, the OSC 11 value of the recording, and one SGR of the converted colors that the recording set in the range. Thus the text after the range has the colors of the recording. The color scheme panel of the properties panel adds it. |
| #161 | Keystroke overlay / HUD | Done. The `keystroke-hud` screen filter (`src/nle/src/filters/keystroke_hud.rs`) reads the input events of its region, gives each special key a label, and draws the keys in a box with output events. It replays the events through the `termstate` emulator, thus it puts back the cells under the box and keeps the box in place when the output scrolls. The keystroke HUD panel of the properties panel adds it, with each option of the filter (issue #842). The window keeps each HUD after each redaction: a new redaction goes before the first HUD, thus a redaction of the input events also hides the keys in the box. |

### Phase 5: Polish and Extensions (ongoing)

| Issue | Description | Notes |
|-------|-------------|-------|
| #163 | Captions and annotations | Text annotations are done (`src/nle/src/annotation.rs`). The project holds them, and the properties panel adds, edits, and removes them, with the presets "Callout box" and "Subtitle bar". The render moves the start and the end of each one through the filters, as it moves a chapter. The timeline shows a bar for each one, with no drag. `beta export web` draws them as HTML/CSS overlays, and `beta export video` draws them onto the frames of an MP4 or a GIF (#861, `src/termvideo/src/annotation_layer.rs`). `beta play` draws them in the cells of the terminal (#862, `src/beta/src/player/annotated.rs`). The highlight regions with the preset "arrow pointer", and the drag of a marker on the timeline (blocked by #821) are follow-up issues. |
| #165 | Terminal crop and zoom | The static crop and the hiding of rows and columns are done. The `viewport` filter (`src/nle/src/filters/viewport.rs`) is a screen filter: it runs the `termstate` emulator, and it writes the visible cells again as escape sequences, so each player and each exporter shows the crop. The dynamic zoom and focus waits for #158 in a follow-up issue, because no escape sequence can carry it. |
| #169 | Plugin architecture | Designed in [the plugin spec](../../specs/2026-11-26-nle-plugin-architecture-design.md): WASM components on wasmtime, with a WIT contract. The spec lists the slices of the implementation. Its slice 0 (the event form `FilterFn` returns a `Result`, like the in-place form and the span form) is done (#806). |

## Difficulty Assessment

### Easiest (half day each)
- #153 (time dilation)
- #154 (pause removal)
- #155 (typing speed normalization)
- #167 (idle time compression)
- #160 (progress reporting on existing pipeline)

### Medium (1 day each)
- #156 (text replacement — ANSI-aware)
- #168 (cursor customization)
- #158 (export — flatten + pipe to existing code)

### Hard (multi-day to multi-week)
- #150 (timeline UI — DAW-style component, most complex UI work)
- #152 (smart backspace — needs terminal state analysis)
- #157 (multi-clip splicing — terminal state transitions between clips)
- #165 (the dynamic zoom: it needs a path to the exporters. The static crop is done.)
- #169 (plugin architecture — API design, manifest, sandboxing)

## Shared Infrastructure

**Prompt detection** is needed by both #162 (output fast-forward) and #164 (chapter index) for their auto-detect enhancements. When implemented, it should be a shared utility. The simplest heuristic: the last output event before a user input event is likely a prompt. This won't work in TUI applications but covers standard shell workflows.

## Architectural Decisions

1. **Dioxus app**: One Rust crate, with the desktop (webview) renderer of Dioxus 0.7. The components call the Rust code directly, thus no IPC layer and no second copy of the types exist. The state of the app is Dioxus state (signals), which is Rust, thus the one source of truth is in Rust by construction. On 2026-11-25, Tim chose Dioxus in place of Tauri (issue #761).

2. **Filter interface**: `Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String>` is the core API (`FilterFn` in `src/nle/src/pipeline.rs`). A filter of each form can answer an error, for example for options that do not fit its region, and the render then fails with a message that names the kind. A filter gets the events of its region, with times relative to the start of the region. The pipeline moves the events after the region by the change in the time of the last event of the region. A filter that changes the length of its region is a span filter (`SpanFilterFn`, `FilterRegistry::register_span`): it also gets the length of its region and answers a new length, and the pipeline moves the events after the region by the change in the length. Time dilation (#153) is a span filter, because a region with no event must also change its length. The filters of #154 are span filters for the same reason, and idle time compression (#167) has the same need. Output fast-forward (#162) is a span filter, because skip to end and summary remove the time of the output that they compress. A span filter also gets a `SpanContext`: the events before and after its region, and the size of the terminal. Thus a filter that keeps a model of the screen, for example idle time compression (#167), replays the screen up to its region. Typing speed (#155) is a span filter too, because the end of its region moves with its last key. A span filter also gets the marks inside its region and answers the marks of its result (`Mark`, `FilterRegistry::render_with_marks`), so a place that a filter marks stays correct through each later filter. Idle time compression (#167) marks the start of each stretch that it compresses. A span filter that changes time also answers the knots of its time map (`Knot`, `TimeMap`), and the render composes the map of each step into one map from project time to rendered time (#819). A filter that removes events and their time is a cut filter (`CutFilterFn`, `FilterRegistry::register_cut`): it gets the events of its region and a `SpanContext`, and it marks each event to keep or to remove. The pipeline removes the marked events and their time, and it moves the later events earlier by that time. Backspace removal (#152) is a cut filter, and it replays the screen through its `SpanContext`. A cut filter does not see the marks. The pipeline moves each mark inside its region earlier by the removed time before it, and a mark inside the removed time moves to the place of the cut. Some filters (#166 color scheme, #168 cursor) operate at the ANSI escape sequence level within `event.data` rather than at the timestamp level. Such a filter uses the in-place form (`InPlaceFilterFn`, `register_in_place`): it also gets a `RegionView` (the length of its region, and whether anything comes after it), it answers a `Result`, and nothing on the timeline moves, the marks included. Thus a filter that sets a state of the terminal can set it back at the end of a range. A filter that must know what is on the screen, or that changes the size of the screen, uses the screen form (`ScreenFilterFn`, `register_screen`): it also gets the size of the screen and the events before its region, nothing on the timeline moves, the marks included, and on the region `All` it can answer a new size. A later span filter or cut filter gets that size in its `SpanContext`. The keystroke HUD (#161) and the viewport filter (#165) are screen filters. The reader of escape sequences in `src/nle/src/ansi.rs` keeps its state from one event to the next, and the `Splicer` of `src/nle/src/filters/splice.rs` puts each rewritten sequence back into the event where it ends. The cursor filter (#168) and the color scheme filter (#166) use both. The redaction filter (#156) uses neither: it joins the events of a stream, and a tokenizer of its own in `src/nle/src/filters/redaction/stream.rs` reads the escape sequences.

3. **Existing code to reuse**:
   - `src/main.rs`: the `Recording` struct, and `src/termvideo/src/source.rs`: the `Event`, `EventType`, and `Chapter` types (the types in `src/nle/src/types.rs` must mirror these exactly)
   - `src/export/web.rs`: `TerminalPlayer` JavaScript class. #151 did not use it: the preview uses the Rust emulator of `src/termstate`, so the preview and the video export draw from one emulator.
   - `src/termvideo/` (the `termvideo` crate): the draw of each frame and the pipe to FFmpeg (#160). #939 moved it out of `beta`, so that the renderer plugins of #812 can draw on each frame in the process of `nle`. `termvideo::export_video` takes a hook for that. `nle` starts `beta export video` until #812 changes it.
   - `src/termstate/src/lib.rs` (the `termstate` crate): VT100 emulator. Idle time compression (#167) replays the output through it, and backspace removal (#152) compares its screens with it.

4. **Plugins**: Third-party filters, analyzers, and renderers are WASM components that run on wasmtime, in a sandbox with no file, no network, and no real clock. One WIT package, `nle:plugin`, is the contract. A plugin filter has the event form, the in-place form, or the span form, like a built-in filter. The other forms of a built-in filter have no plugin world yet (decision 2 of the spec). An analyzer plugin (#811) reads the edited recording after each render, and its failure does not fail the render. The built-in filters stay native closures. Slice 0 of the spec (#806) gave the event form of decision 2 the return type `Result<Vec<Event>, String>`, with the error type of the in-place form and the span form, because a plugin filter can fail. See [the plugin spec](../../specs/2026-11-26-nle-plugin-architecture-design.md) (issue #169).
