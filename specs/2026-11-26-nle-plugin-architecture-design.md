# NLE plugin architecture design

This document answers issue #169 (branch `issue-169`), under the parent issue
#148. It defines how a third party writes a filter, a renderer, or an analyzer
for the NLE editor in `src/nle`. It contains no code. The issues of the
implementation come from [the slices](#the-implementation-slices) after this
document merges.

The plugin ABI is a contract that third parties build against. A change to that
contract after a release breaks their plugins. Thus the design comes before the
code.

**A rule in this document is a decision.** If the code of a slice disagrees
with a rule, the code or this document has an error. The slice corrects one of
the two. The WIT of the three filter worlds is the contract of slice 2, the WIT
of the analyzer world is the contract of slice 5, and the WIT of the renderer
world is the contract of slice 6.

## The decisions

1. **The runtime is wasmtime with the WIT component model**, not Extism. The
   host pins the newest LTS line of wasmtime. [The runtime](#the-runtime) gives
   the comparison.
2. **The ABI is one WIT package, `nle:plugin`**, with one world for each plugin
   type: `filter-plugin`, `in-place-filter-plugin`, `span-filter-plugin`,
   `analyzer-plugin`, and `renderer-plugin`. The three filter worlds match
   three of the forms of a filter in `src/nle`: the event form `FilterFn`, the
   in-place form `InPlaceFilterFn`, and the span form `SpanFilterFn`. The
   other forms that `FilterRegistry` registers have no world yet. Each world
   exports a versioned interface, thus the host reads the API version of a
   plugin from the plugin itself.
3. **One plugin is one folder, one manifest, one component, and one function.**
4. **Each call gets a new instance.** No state survives from one call to the
   next, and the same input always gives the same output. A failure at the
   fuel limit or at the memory limit is also the same on each machine,
   because fuel, not the clock, bounds the work of WASM code. The wall-clock
   backstop is the one limit that depends on the machine. It stops a call
   that spends its time in host functions that return, and such a call can
   pass it on a fast machine and fail on a slow one. [The host](#the-host)
   gives the limits.
5. **The sandbox gives a plugin no file, no network, no environment, no real
   clock, and no real random source.** Limits bound its memory and its work. A
   wall-clock deadline is only a backstop.
6. **The event form `FilterFn` returns a `Result`, like the in-place form and
   the span form.** A plugin can fail, and the pipeline must report that
   failure. Each form carries the error as a `String`. This change comes
   before the first built-in filter of the event form.
7. **The options are typed.** The manifest declares each option, the host makes
   sure of each value before the call, and typed values cross the boundary.
8. **The filter kind of a plugin is `plugin:<name>`.** A built-in kind never
   contains `:`, thus a plugin never takes the place of a built-in filter.
9. **A plugin loads from a local folder.** A URL installs a plugin into that
   folder, after the user accepts it. The editor never runs a plugin directly
   from the network.
10. **Hot reload applies only to development folders** that the user names
    with a flag.
11. **The API version stays below 1.0.0** until each of the five worlds
    ships. Below 1.0.0, the version obeys the convention
    of cargo: an addition increments the patch number, and a break increments
    the minor number. The semver promise comes at
    [the 1.0.0 gate](#the-100-gate).
12. **The six open questions** of the issue each get a recommendation in
    [The open questions](#the-open-questions).

## The current state

The design starts from the code on `main` at commit `7dabb8b2d`.

- `src/nle/src/pipeline.rs` defines three forms of a filter. The event form,
  `FilterFn`, is `dyn Fn(&[Event], &FilterOptions) -> Vec<Event> + Send + Sync`.
  The in-place form, `InPlaceFilterFn`, is
  `dyn Fn(&[Event], RegionView, &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync`,
  and `RegionView` holds the length of the region and `open`, which is true
  when nothing of the timeline comes after the region. The span form,
  `SpanFilterFn`, is
  `dyn Fn(Span, &FilterOptions) -> Result<Span, String> + Send + Sync`, and
  `Span` holds the events and the length of a region. `FilterRegistry` keeps
  one filter of one form for each `FilterKind`, from `register`,
  `register_in_place`, or `register_span`. The doc comments state the steps of
  one filter call: the region split, the relative times, the shift, and the
  sort.
- A filter of the event form cannot report an error. An in-place filter and a
  span filter answer `Err` with a message, and the pipeline then fails with
  `NleError::RenderError`, whose text names the kind and holds the message.
  For each form, the pipeline refuses an answered time that is not finite or
  is below zero. An in-place filter must also answer each time inside its
  region, and nothing after the region moves.
- `App` in `src/nle/src/ui.rs` starts with `filters::registry()` of
  `src/nle/src/filters.rs`. It registers three built-in filters. The cursor
  filter (issue #168) has the in-place form. Time dilation (issue #153) and
  typing speed (issue #155) have the span form. Typing speed has the span form
  because the event form cannot refuse a bad option. No built-in filter of the
  event form exists yet. The other filters of issues #152 thru #167 are open.
- `FilterKind` is a string, and `FilterOptions` is a JSON object. The project
  file keeps both in `AppliedFilter`. The project file has no version field.
- `src/nle` has no `TerminalState`, no frame, and no analysis type. Its reader
  of escape sequences, `src/nle/src/ansi.rs`, keeps the state of a sequence
  from one event to the next, and the cursor filter uses it.
  `TerminalState` and `Cell` are in the library crate `termstate`
  (`src/termstate/src/lib.rs`), which issue #768 added. `beta` uses
  `termstate`, but `src/nle` does not depend on it yet. The video export of
  `beta` draws into an `RgbImage`. The preview pane (issue #151), the export of an edited
  recording (issue #158), and the chapter index (issue #164) are open.
- The workspace has no WASM runtime. It already uses `dirs`, `notify`, `sha2`,
  and `reqwest`. `rust-toolchain.toml` installs no WASM target.
- `scripts/rust-checks.sh` runs clippy and the tests without
  `--all-features`. Thus code behind a cargo feature that is off by default gets
  no lint and no test.

## The runtime

The issue names two runtimes: Extism, and wasmtime. Extism runs on wasmtime
too, thus the choice is about the layer above wasmtime. The other choice is
wasmtime with the WIT component model and no layer between.

### The facts on 2026-11-26

- `extism` 1.41.0 came out on 2026-10-09. It depends on `wasmtime ^49` and
  `wasmtime-wasi ^49`, with WASI preview 1 only. An Extism plugin is a core
  module that imports `extism:host/env`, not a component.
- `wasmtime` 51.0.0 came out on 2026-11-20. Wasmtime ships a major version on
  the 20th of each month. A normal version gets security fixes for 2 months. A
  version that 12 divides is an LTS version, and it gets security fixes for 24
  months. Now the versions 50 and 51, and the LTS versions 36 and 48, get fixes
  ([the release policy](https://docs.wasmtime.dev/stability-release.html)).
- Version 49 got its last patch, 49.0.7, on 2026-11-19. Thus the newest Extism
  runs on a wasmtime that gets no more security fixes. An Extism host can move
  to a new wasmtime only after Extism releases.
- WASI 0.3 is stable since 2026-06-11, and wasmtime has it on by default since
  version 46. The pinned toolchain of this repository, 1.98.0, builds
  `wasm32-wasip2`, which is WASI 0.2.

### The comparison

| Property | Extism 1.41.0 | wasmtime with WIT |
| --- | --- | --- |
| The contract | Bytes in and bytes out. The two sides agree on JSON or MessagePack by convention. Each language reads and writes that format by hand, or through `xtp-bindgen`, whose last commit is from 2025-02-12. | A WIT world. `wasmtime::component::bindgen!` and `wit-bindgen` generate typed code for both sides. The link refuses a component that does not match the world. |
| The API version | Not part of the ABI. A manifest field must carry it. | Part of each export name, for example `nle:plugin/filter@0.1.0`. The link of wasmtime knows semver. |
| The frame of a renderer | A copy of the full image into the plugin and back, for each frame. | A resource that the host owns. The plugin calls its methods, and no image crosses. |
| Security fixes | Only after an Extism release. Version 1.41.0 is on wasmtime 49, which gets no fixes. | The host takes each patch of wasmtime directly. |
| The sandbox | No path and no host when the manifest lists none. A `null` in `allowed_hosts` lets every host. An HTTP host function exists. | Only what the host links. The host links no file and no network interface. |
| Limits | `timeout_ms`, `memory.max_pages`, and a fuel limit | A `ResourceLimiter`, an epoch deadline, and fuel |
| Calls from many threads | `Plugin::call` takes `&mut self`, and a `Pool` hands out plugins. | A new `Store` for each call, from one `InstancePre`, which is `Clone`, `Send`, and `Sync`. |
| Guest languages | Official PDKs for Rust, JavaScript, Python, Go, Haskell, AssemblyScript, .NET, C, C++, and Zig | Rust through `wasm32-wasip2` (tier 2 since Rust 1.82), Go through TinyGo and `wit-bindgen-go`, Python through `componentize-py`, C and C++ through `wit-bindgen` and wasi-sdk, JavaScript and TypeScript through `jco componentize` |
| TypeScript | The JavaScript PDK compiles to WASM with QuickJS-ng: ES2020, no event loop. | `jco componentize` embeds SpiderMonkey, which is about 8 MB in each plugin. |
| Dependencies | `wasmtime` and `wasmtime-wasi`, plus the Extism crates, `tracing-subscriber`, `toml`, `glob`, `uuid`, and `ureq` (optional) | `wasmtime` and `wasmtime-wasi` |

The official Go toolchain builds only `wasip1`, thus a Go author uses TinyGo
for a component.

### The choice

**wasmtime with the WIT component model.** The contract is the risk of this
issue, and WIT makes the contract a file that both sides compile against. A
plugin that does not match the contract fails at load, not in the middle of a
render. The API version is in the component, and the frame of a renderer
stays in the host. The security fixes of wasmtime reach the editor with no
wait.

Extism gives a faster start to authors in more languages, and smaller
TypeScript plugins. Its contract is a convention in prose, its frames copy,
and its wasmtime lags. The component toolchains are younger than the Extism
PDKs, and a TypeScript component is large. The Rust guest crate and the author
guide pay that cost for the first-class language.

**The host pins the newest LTS line of wasmtime**, now 48, which gets security
fixes until 2028-08-20. A normal version gets fixes for only 2 months, thus a
pin to it needs a major upgrade each month or two. The host moves to the next
LTS line, 60, after 2027-08-20.

## The ABI

### The package

All of the contract is one WIT package, `nle:plugin`. It holds these parts:

| Part | Kind | Content |
| --- | --- | --- |
| `types` | interface | The event, the options, and the shared records |
| `log` | interface | One function that writes a line to the plugin log of the editor |
| `filter` | interface | The `apply` function of a filter of the event form |
| `in-place-filter` | interface | The `region-view` record, and the `apply` function of a filter of the in-place form |
| `span-filter` | interface | The `span` record, the `span-context` record, and the `apply` function of a filter of the span form |
| `analyzer` | interface | The `analyze` function of an analyzer |
| `canvas` | interface | The `frame` resource that a renderer draws on |
| `renderer` | interface | The `render` function of a renderer |
| `filter-plugin` | world | Imports `log`, exports `filter` |
| `in-place-filter-plugin` | world | Imports `log`, exports `in-place-filter` |
| `span-filter-plugin` | world | Imports `log`, exports `span-filter` |
| `analyzer-plugin` | world | Imports `log`, exports `analyzer` |
| `renderer-plugin` | world | Imports `log` and `canvas`, exports `renderer` |

The worlds export an interface, not a bare function. The name of an exported
interface carries the package version, for example
`nle:plugin/filter@0.1.2`. Thus the host reads the API version of a component
from its export names before it instantiates the component. The host refuses a
version that it does not know, with a message that names both versions. It
knows its own version and each earlier version with the same minor number, thus
a component for `0.1.0` or for `0.1.1` loads in a host of `0.1.2`.

The WIT files live in the host crate, `src/nle-plugins/wit/`. The Rust guest
crate reads the same files. There is one copy.

At the version `0.1.0` of the package, before slice 5, `wasm-tools` 1.263.0
parsed all of the WIT blocks of this document as one package. A dummy component
of each world, from `wasm-tools component embed --dummy`, exported
`nle:plugin/filter@0.1.0`, `nle:plugin/in-place-filter@0.1.0`,
`nle:plugin/span-filter@0.1.0`, `nle:plugin/analyzer@0.1.0`, or
`nle:plugin/renderer@0.1.0`.

### The shared types

```wit
package nle:plugin@0.1.2;

interface types {
    /// The kind of a recording event. It matches `EventType` of beta.
    enum event-kind { output, input }

    /// One event. `time` is in seconds. A filter and an analyzer see times
    /// relative to the start of their region. A renderer sees times on the
    /// timeline.
    record event {
        time: f64,
        kind: event-kind,
        data: string,
    }

    /// A point on the timeline, for example the start of a command or of a
    /// compressed idle time. `time` is in seconds, as for an event.
    record mark {
        time: f64,
        label: string,
    }

    /// One point of a time map: a time before a filter, and the time that the
    /// filter moves it to. Both are in seconds, as for an event.
    record knot {
        before: f64,
        after: f64,
    }

    /// The value of one option. The manifest declares its type.
    variant option-value {
        number(f64),
        integer(s64),
        boolean(bool),
        text(string),
        choice(string),
    }

    record option-entry {
        key: string,
        value: option-value,
    }
}

interface log {
    enum level { debug, info, warn, error }

    /// Writes one line to the plugin log of the editor.
    write: func(level: level, message: string);
}
```

The host gives every option that the manifest declares, with its default when
the project sets no value. Thus a plugin never needs a default of its own.

### The filter worlds

This WIT is the contract of slice 2. A filter plugin has one of the three
forms of `src/nle/src/pipeline.rs` that have a world, and each of those forms
has its own world. The `type` of the manifest picks the form.

The event form is for a filter that changes the events of its region:

```wit
interface filter {
    use types.{event, option-entry};

    /// The filter. It obeys the steps on `FilterFn` in
    /// `src/nle/src/pipeline.rs`: it gets the events of its region with
    /// times relative to the region start, and it answers new events in the
    /// same relative time. The order of the answer does not matter.
    ///
    /// An `err` answer fails the render with the message.
    apply: func(events: list<event>, options: list<option-entry>) -> result<list<event>, string>;
}

world filter-plugin {
    import log;
    export filter;
}
```

The in-place form is for a filter that changes what the events say and not
when they occur, for example a filter that rewrites escape sequences: the
cursor (issue #168), a redaction (issue #156), or a color scheme (issue
#166). The view of the region tells its length, and whether anything of the
timeline comes after it. Thus a filter that sets a state of the terminal can
set it back at the end of a range, and leave it at the end of the recording.
The event form gets no view of its region.

```wit
interface in-place-filter {
    use types.{event, option-entry};

    /// What an in-place filter knows about its region.
    record region-view {
        /// The length of the region in seconds. It is never below zero.
        length: f64,
        /// True when nothing of the timeline comes after the region.
        open: bool,
    }

    /// The in-place filter. It obeys the steps on `InPlaceFilterFn` in
    /// `src/nle/src/pipeline.rs`: it gets the events of its region with
    /// times relative to the region start, and the view of the region. It
    /// answers new events in the same relative time, each from 0 to the
    /// length of the region. Nothing on the timeline moves.
    ///
    /// An `err` answer fails the render with the message.
    apply: func(events: list<event>, region: region-view, options: list<option-entry>) -> result<list<event>, string>;
}

world in-place-filter-plugin {
    import log;
    export in-place-filter;
}
```

The span form is for a filter that changes the length of its region, for
example a change of speed (issue #153), a pause insertion (issue #154), or an
idle time compression (issue #167). The event form cannot change the length
of a region that holds no event.

```wit
interface span-filter {
    use types.{event, knot, mark, option-entry};

    /// A region of the timeline.
    record span {
        /// The events of the region, with times relative to its start.
        events: list<event>,
        /// The length of the region in seconds.
        length: f64,
        /// The marks of the region, with times relative to its start.
        marks: list<mark>,
        /// The knots of the time map of the filter, with times relative to
        /// the start of the region. The host gives none.
        knots: list<knot>,
    }

    /// The size of a terminal, in cells.
    record terminal-size {
        width: u16,
        height: u16,
    }

    /// What a span filter knows about the timeline outside its region.
    record span-context {
        /// The events before the region, at their times on the timeline, in
        /// the order that they play.
        before: list<event>,
        /// The events after the region, at their times on the timeline before
        /// the pipeline moves them, in the order that they play.
        after: list<event>,
        /// The size of the terminal that the events draw on.
        size: terminal-size,
        /// True when a screen filter at an earlier step rewrote an event of
        /// the region. The output that it rewrote holds no line feed.
        screen-rewritten: bool,
    }

    /// The span filter. It obeys the steps on `SpanFilterFn` in
    /// `src/nle/src/pipeline.rs`: it gets the events, the length, and the
    /// marks of its region, and the context of the region. It answers new
    /// events, a new length, the marks of its result, and the knots of its
    /// time map. It moves each mark that it keeps as it moves time, and it can
    /// add marks. The pipeline moves the events and the marks after the region
    /// by the change in the length.
    ///
    /// An `err` answer fails the render with the message.
    apply: func(region: span, context: span-context, options: list<option-entry>) -> result<span, string>;
}

world span-filter-plugin {
    import log;
    export span-filter;
}
```

The context of a span is the `SpanContext` that a native span filter gets
(issue #152). Tim decided on 2026-12-22 that a plugin gets all of it: the
events before the region, the events after it, the size of the terminal, and
`screen-rewritten` (issue #808, decision D-808-1). Thus a call copies the events
of the whole timeline into the plugin, and not only the events of the region.

The knots of a span are the part of the filter in the time map of the render
(issue #819, decision D-819-1). The time map turns a time of the project into
a time of the rendered recording, and back, thus a playhead in project time can
follow the preview. Each knot pairs a time of the region before the filter with
the time that the filter moves it to. The rules are the rules of `TimeMap` and
of step 9 of `SpanFilterFn` in `src/nle/src/pipeline.rs`:

- The knots are in order: from one knot to the next, neither time decreases.
  Between two knots, a time moves linearly.
- Two knots with one time before make a jump, for example an inserted pause. A
  time at the jump goes after the inserted stretch.
- Two knots with one time after make a cut. Each time of the removed stretch
  maps to the start of the cut.
- The host refuses a knot that is not finite and knots out of order, and the
  render fails with a message that names the kind. It holds each other knot
  inside the region: the time before from 0 to the length, and the time after
  from 0 to the answered length.
- The host adds a knot at the start of the region, from 0 to 0, and one at its
  end, from the length to the answered length. Thus a filter that changes no
  time answers no knot, and a filter that answers no knot scales its region
  from its start.

A filter that moves events at different rates must answer its knots, else the
playhead moves at the wrong place inside the region. Each built-in span filter
that changes time answers its knots. Issue #819 added the field before the
first release of the ABI, thus the version stayed 0.1.0.

The host wraps the component in a closure, and it registers that closure in
`FilterRegistry` like a built-in filter: a `filter` plugin through
`FilterRegistry::register`, an `in-place-filter` plugin through
`FilterRegistry::register_in_place`, and a `span-filter` plugin through
`FilterRegistry::register_span`. Thus the pipeline and the editor do not know
that a filter is a plugin. The region split, the region view, the time
checks, the shift, and the sort stay in the pipeline.

### The analyzer world

Slice 5 made this world final, and it is the contract of an analyzer.

```wit
/// An analyzer: it reads the events of the whole timeline, and it changes
/// nothing.
interface analyzer {
    use types.{event, mark, option-entry};

    /// A named number, for example the count of the commands.
    record metric {
        name: string,
        /// The value. It is finite.
        value: f64,
        /// The unit of the value, for example `s`. A count has none.
        unit: option<string>,
    }

    /// What an analyzer found. The editor refuses an analysis with more than
    /// 10,000 marks or more than 10,000 metrics.
    record analysis {
        /// Places on the timeline. Each time is finite and not below zero.
        marks: list<mark>,
        /// Numbers about the whole timeline, in the order that the editor
        /// shows them.
        metrics: list<metric>,
    }

    /// The analyzer. It gets the events of the edited recording, after each
    /// filter of the project, in the order that they play. The times start at
    /// the start of the edited recording, and the marks use the same times.
    ///
    /// The editor calls it after each render. An `err` answer does not fail the
    /// render: the editor shows the message in the place of the analysis.
    analyze: func(events: list<event>, options: list<option-entry>) -> result<analysis, string>;
}

/// A plugin whose manifest has the type `analyzer`.
world analyzer-plugin {
    import log;
    export analyzer;
}
```

The issue gives an analyzer no options. This design gives it options, because
the manifest of every plugin type declares options, and the settings panel
works the same for each type.

The window calls a mark of an analyzer a marker, because the strip also shows
the marks of the filters. The editor shows the markers on the timeline (issue
#150) and in the panel of the analyzers, and it shows the metrics in that panel.
The chapter panel does not show the markers (issue #811, decision D-811-2).

### The renderer world

Slice 6 made this world final, and it is the contract of a renderer.

```wit
/// What a renderer draws on.
interface canvas {
    /// A color with its alpha. An alpha of 0 changes nothing, and an alpha of 255
    /// hides what is below the color. The channels are not multiplied by the
    /// alpha.
    record rgba {
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    }

    /// A box of pixels. The pixel (0, 0) is the top-left corner of the frame, `x`
    /// goes to the right, and `y` goes down. A part of the box, or all of it, can
    /// be outside the frame.
    record rect {
        x: s32,
        y: s32,
        width: u32,
        height: u32,
    }

    /// How a text looks.
    record text-style {
        /// The size in pixels: above 0, and at most 1,000.
        size: f64,
        color: rgba,
        bold: bool,
    }

    /// The frame of one time: an image that the editor owns. Each function clips
    /// to the frame, thus a renderer changes no pixel outside it. No function
    /// changes the size of the frame.
    resource frame {
        /// The number of pixels in one row.
        width: func() -> u32;

        /// The number of pixel rows.
        height: func() -> u32;

        /// The pixels of `area`, row by row, with 4 bytes for each pixel: red,
        /// green, blue, and alpha. A pixel of the frame has the alpha 255. For
        /// each pixel outside the frame, the 4 bytes are 0. Thus `write-pixels`
        /// with the answer changes nothing.
        ///
        /// The call of the plugin fails when the answer is larger than the memory
        /// limit of the plugin.
        read-pixels: func(area: rect) -> list<u8>;

        /// Blends `pixels` onto `area` with their alpha. The bytes have the form
        /// that `read-pixels` answers.
        ///
        /// It answers an error, and it draws nothing, when the number of bytes is
        /// not 4 for each pixel of `area`. A pixel outside the frame counts too.
        write-pixels: func(area: rect, pixels: list<u8>) -> result<_, string>;

        /// Blends `color` onto each pixel of `area` with its alpha.
        fill-rect: func(area: rect, color: rgba);

        /// Draws one line of text with the fonts of the editor. `x` is the left
        /// edge of the first character, and `y` is the top of the line.
        ///
        /// The characters are in columns, as in a terminal: a wide character has
        /// two columns. The grid of the frame gives the width of a column. For a
        /// text of the size `text-size`, it is `cell-width`, and it scales with
        /// the size. A control character, for example a line feed, draws nothing
        /// and has no column.
        ///
        /// It answers an error, and it draws nothing, when the size is outside its
        /// limits, or when the text has more than 1,000 characters.
        draw-text: func(x: s32, y: s32, text: string, style: text-style) -> result<_, string>;
    }
}

/// A renderer: it draws on each frame of an exported video.
interface renderer {
    use types.{event, option-entry};
    use canvas.{frame};

    /// A color.
    record rgb {
        r: u8,
        g: u8,
        b: u8,
    }

    /// The attributes of a cell that a renderer can show again.
    flags cell-style { bold, italic, underline }

    /// One cell of the screen.
    record cell {
        /// The character. An empty cell holds a space. A wide character has two
        /// cells, and the second one holds the character U+0000.
        ch: char,
        /// The color of the character on the screen.
        fg: rgb,
        /// The color behind the character on the screen.
        bg: rgb,
        style: cell-style,
    }

    /// The screen of the terminal at the time of the frame.
    record terminal-state {
        columns: u32,
        rows: u32,
        /// The cells, row by row: `columns * rows` of them.
        cells: list<cell>,
        /// The cursor as (column, row), or `none` when the recording hides it.
        /// The first column and the first row are 0.
        cursor: option<tuple<u32, u32>>,
    }

    /// Where the terminal is in the frame, in pixels. The cell at `column` and
    /// `row` has its top-left corner at `left + column * cell-width` and
    /// `top + row * cell-height`. Each value can have a fraction, because a small
    /// resolution can make the cells smaller. The editor rounds each edge of a
    /// cell to a whole pixel.
    record grid {
        left: f64,
        top: f64,
        cell-width: f64,
        cell-height: f64,
        /// The size of the text of the terminal, for `text-style` of `canvas`.
        text-size: f64,
    }

    /// What a renderer knows about the frame.
    record render-context {
        /// The time of the frame on the timeline, in seconds.
        time: f64,
        grid: grid,
        /// The input events of the last `lookback` seconds of the manifest, in the
        /// order of their time. An event at the time of the frame is one of them,
        /// and an event exactly `lookback` seconds before it is not. A `lookback`
        /// of 0 gives no event.
        recent-input: list<event>,
    }

    /// The renderer. It draws on `frame`, which holds the terminal, the
    /// annotations, and what each renderer before it drew.
    ///
    /// The editor calls it one time for each frame, in the order of their time,
    /// and each call gets a new instance. Thus a renderer keeps nothing from one
    /// frame to the next. An effect that changes with time computes from `time`
    /// and `recent-input`.
    ///
    /// An `err` answer fails the export with the message.
    render: func(
        state: terminal-state,
        frame: borrow<frame>,
        context: render-context,
        options: list<option-entry>
    ) -> result<_, string>;
}

/// A plugin whose manifest has the type `renderer`.
world renderer-plugin {
    import log;
    import canvas;
    export renderer;
}
```

**The frame is a resource that the host owns.** The plugin draws through its
functions, thus no copy of the full image crosses the boundary for each frame.
The plugin can write to no other place, and each function clips to the frame. No
function changes the size of the frame. `draw-text` uses the fonts of the host,
thus a captions plugin (issue #163) and a keystroke overlay (issue #161) need no
font of their own.

**The grid tells where the terminal is.** A frame has a margin around the
terminal, and it can have a band for an annotation. A small resolution can make
the cells smaller. Thus the size of a cell does not give the place of a cell in
the frame, and the grid holds the two.

**The host does the work of a function outside the fuel of the plugin.** Thus
`text-style` and `draw-text` have limits, and `write-pixels` refuses a wrong
number of bytes. `read-pixels` obeys the memory limit of the call, and the
wall-clock backstop stops a call that uses these functions again and again.

A renderer keeps no state between frames, because each frame gets a new
instance. The same screen, time, input, and options thus always give the same
frame. An effect that changes with time computes from `context.time` and
`context.recent-input`.

### Failures

Each of these failures stops the call. A failure of a filter fails the render,
and a failure of a renderer fails the video export. Each one gives a
`NleError::RenderError` that names the plugin, its version, and the cause. The
error of a renderer also gives the time of the frame:

- The plugin answers `err(message)`. The error shows the first 2,000 characters
  of the message, and U+FFFD for each control character other than a line feed.
- The plugin traps, for example on a Rust panic.
- The call passes its fuel limit, its memory limit, or the deadline of the
  backstop.
- The component does not export the interface of its manifest `type`, or it
  exports a version that the host does not know.

**A failure of an analyzer does not fail the render**, because an analyzer
changes nothing (issue #811). The failures above, a value of an option that
breaks its rule, and an absent plugin have this result:

- The render, the preview, the export, and the other analyzers complete as with
  no failed analyzer.
- The panel of the analyzers shows the reason below the row of that analyzer.
  There is no error banner.
- The timeline shows no marker of that analyzer.
- The project keeps the analyzer, and it runs again after the next render.

The editor makes three more checks of an analysis, and each one is such a failure.
The time of a marker must be finite and not below zero. The value of a metric
must be finite. An analysis has at most 10,000 markers and at most 10,000
metrics, because the window draws an element for each one.

**A renderer fails only an export to a video** (issue #812). The render, the
preview, and each other export complete:

- The export makes each renderer ready before it starts FFmpeg. Thus an absent
  plugin, or a value of an option that breaks its rule, fails the export at its
  start, and the file at the output path stays as it is.
- The panel of the renderers makes the same check. It shows the reason below the
  row of the renderer, thus a person sees it before an export.
- A failure on a frame stops the export and FFmpeg. FFmpeg writes to a temporary
  file, thus the file at the output path stays as it is.

A write past the bound of the log is not a failure. In one call, the host
keeps only the first 64 KiB of the bytes that the plugin writes through `log`,
standard output, and standard error together. The host drops each byte after
that bound. The write still returns at once with no error, and the call
continues. Thus a plugin that writes past the bound gives the same answer as
with no write. [The plugin log](#the-plugin-log) tells how the editor keeps the
log and shows it.

## The host

The host is a library crate, `src/nle-plugins`. `src/nle` depends on it with no
cargo feature, because the checks of the workspace do not build a feature that
is off by default.

- **One `Engine` for each process**, with the Cranelift compiler, NaN
  canonicalization, fuel, and epoch interruption on. NaN canonicalization makes
  the float results of a plugin the same on each platform. The threads
  proposal and the relaxed SIMD proposal stay off, because each can make two
  runs give different results.
- **One `InstancePre` for each plugin.** The host compiles and links a plugin
  once, when it loads. A call makes a new `Store` and a new instance from the
  `InstancePre`, and drops both when the call ends. The closure that wraps a
  plugin is thus `Send + Sync`, which `FilterFn`, `InPlaceFilterFn`, and
  `SpanFilterFn` ask for.
- **An empty WASI context.** Some guest toolchains import WASI even when the
  plugin uses none of it. The host links WASI 0.2 with a `WasiCtxBuilder`
  context of `wasmtime-wasi` that has no preopened directory, no environment,
  and no arguments. The host also calls `allow_tcp(false)`, `allow_udp(false)`,
  and `allow_ip_name_lookup(false)`, because the documentation of wasmtime 51
  does not agree with itself about the socket defaults. The wall clock and the
  monotonic clock always give the same fixed time. The random sources give a
  fixed sequence. The contract needs no async function, thus it does not
  depend on WASI 0.3. The host does not link WASI 0.3, because the pinned
  toolchain imports only WASI 0.2 for `wasm32-wasip2`. A component that imports
  WASI 0.3 gets a load error that names the import.
- **No host function waits.** Fuel and an epoch deadline act only in WASM
  code, thus neither one stops a call that waits inside a host function. The
  clock functions of `wasmtime-wasi` wait on a real Tokio timer:
  `subscribe-duration` and `subscribe-instant` of WASI 0.2, and `wait-for` and
  `wait-until` of WASI 0.3. A duration that overflows waits forever. Thus,
  with these functions, a plugin that calls `std::thread::sleep` holds the
  render thread forever. After the host links WASI, it defines the whole
  interface `wasi:clocks/monotonic-clock` again, with `Linker::allow_shadowing`
  on for that definition only. Each new function returns at once: a pollable
  that it gives is ready at once, because the clock of a plugin does not move.
  Standard input is closed. Standard output and standard error go through one
  `StdoutStream` of the host, under the bound of the log of
  [the failures](#failures). The host does not use `MemoryOutputPipe`. When
  its buffer is full, its `check_write` answers `StreamError::Closed`, and the
  `print!` of Rust std panics on that error. Its `poll_write` for WASI 0.3 then
  writes no byte. The stream of the host accepts each write and never waits.
  Its `check_write` always gives a permit, its `write` never fails, and its
  `poll_write` always answers the full length.
- **Each call has a thread of its own.** The functions of `wasmtime-wasi` that
  block panic on a thread that runs a Tokio runtime, and the editor runs the
  filters on such a thread. The thread of the caller waits for the call.
- **One trial instance at the load.** The host makes one instance of each
  component when it loads, and it makes sure of the types of the functions. Thus
  a component that does not agree with the WIT package fails at the load, and
  not at its first call.
- **Limits.** A `ResourceLimiter` of the host bounds the sum of all memories and
  tables of an instance. `StoreLimits` of wasmtime bounds each memory alone,
  thus a component with many memories passes it. The fuel of the host functions
  of wasmtime bounds the data of one answer to the same size. Fuel bounds
  the work of each call. Fuel counts the WASM instructions of the call, and
  that count does not depend on the speed or the load of the machine. Thus a
  call that passes the fuel limit fails on each machine, at the preview and at
  the export. Fuel does not count the work of a host function. An epoch
  deadline is only a backstop for a call that spends its time in host
  functions that return, for example a loop that asks `get-random-bytes` for
  its limit of 64 MiB at each step. The epoch check runs in WASM code, thus
  the deadline stops such a call when a host function returns. Its bound is
  many times the time that the fuel limit takes on a slow machine. Only the
  backstop depends on the machine. The thread of the caller increments the epoch
  after the deadline, and only the call that passed its deadline stops. The
  defaults are 1 GiB of memory, 10 billion units of fuel, and 5 minutes. On a
  busy machine, an endless loop used all of the fuel in 6.1 seconds. The limits
  are a parameter of the load, and [the settings of the
  limits](#the-settings-of-the-limits) give them (issue #808, decision D-808-2).
- **A cache of compiled code.** A compile with Cranelift costs time at each
  start of the editor. The host turns on the compilation cache of wasmtime
  (the `cache` feature of the crate), with its directory under
  `dirs::cache_dir()`. The host does not call `Component::deserialize`, because
  that function is `unsafe`: it trusts the bytes that it reads. Compiled code
  also fits only the exact version of wasmtime that made it.

A new instance for each call costs time, and fuel makes the code of a plugin
slower. [The measurements of slice 2](#the-measurements-of-slice-2) show that
the instantiation is a small part of a render. Thus the host does not use the
pooling allocator.

### The plugin log

The host keeps the plugin log in memory. The log goes away when the editor
ends.

- **Each plugin has a log of its own.** A person who looks for the cause of one
  failure does not read the lines of the other plugins.
- **Two bounds hold the size.** One call keeps its first 64 KiB, and the log of a
  plugin keeps its newest 1 MiB across calls. The size of a line includes the
  record that holds it, thus empty lines do not fill the memory. When the log is
  full, the oldest lines go first.
- **The host copies whole lines.** Each line keeps its source: one of the four
  levels of `log`, standard output, standard error, or the host. The lines of
  two calls that run at the same time do not mix.
- **The host drops a character that the bound cuts.** A byte that is not UTF-8
  becomes U+FFFD, and each control character other than a tab also becomes
  U+FFFD.
- **The host adds a note.** When a call writes past its bound, the last line of
  the call comes from the host, and it gives the number of the bytes that the
  bound dropped.
- **A person reads the log in the Plugins section of the properties panel.** The
  log tells the section about each call that added a line, thus new lines show
  at once. A test or a program reads the log with `PluginLog::lines`.

### The measurements of slice 2

The machine was a Linux x86-64 computer with 32 logical CPUs on 2026-12-22.
Other work ran at the same time, with a load average from 93 to 132.

The render of a recording of 100,000 events, in a release build, with fuel on.
Each value is the median of 11 runs:

| Render | Time |
| --- | --- |
| 100,000 events through a native span filter that answers its input | 101.1 ms |
| 100,000 events through a span plugin that answers its input | 118.5 ms |
| No event through the same plugin | 1.8 ms |

The plugin adds 17.4 ms to the render. The render of no event holds the
instantiation, the thread, and the rest of the call. Thus the instantiation is
at most 1.5% of the render of 100,000 events, and at most 11% of the time that
the plugin adds. The ignored test `measure_a_render_of_100_000_events` in
`src/nle/src/plugins/tests.rs` prints these values.

A clean `cargo build -p nle-plugins` in the dev profile, with no build cache:

| Commit | Wall time | CPU time | Target directory |
| --- | --- | --- | --- |
| `351082c87`, before wasmtime | 8.6 s | 11.9 s | 98 MB |
| `e04d8495e`, with wasmtime | 68.3 s | 227.2 s | 1.9 GB |

Thus wasmtime adds about 60 s of wall time and 215 s of CPU time to a clean
build on this machine. It adds 83 crate versions that `nle` did not use
before. `cranelift-codegen` is the slowest one, with 28 s.

## The manifest

Each plugin folder holds `plugin.json`. The example of the issue is valid:

```json
{
  "name": "my-filter",
  "version": "1.0.0",
  "type": "filter",
  "description": "Does something cool to your recording",
  "entry": "./plugin.wasm",
  "options": {
    "threshold": { "type": "number", "default": 3.0, "label": "Threshold (seconds)" },
    "mode": { "type": "enum", "values": ["fast", "slow"], "default": "fast", "label": "Mode" }
  }
}
```

### The fields

| Field | Necessary | Rule |
| --- | --- | --- |
| `name` | yes | 1 to 64 characters of `a-z`, `0-9`, and `-`. It starts with a letter. It is unique among the loaded plugins. |
| `version` | yes | A semver version of the plugin itself. The editor shows it, and the errors name it. |
| `type` | yes | `filter`, `in-place-filter`, `span-filter`, `analyzer`, or `renderer`. The component must export the interface of this type. |
| `description` | yes | One line of text for the plugin list. It has a visible character, no line break, and no control character. |
| `entry` | yes | A relative path to the component, inside the plugin folder. An absolute path, a `..` part, a control character, a `:`, and a symbolic link that leaves the folder are refused. The path names a regular file. |
| `options` | no | The options. An absent field is no options. |
| `lookback` | no | Only for a renderer: the seconds of `recent-input`, a finite number that is not below zero. The default is 0. On each other type, the field is refused. |

The editor refuses an unknown field. A typo in a field name thus fails at load,
and the plugin does not run with a default that its author did not mean. The
editor also refuses a field that occurs two times. A JSON `null` is a value of
the wrong type, not an absent field. These three rules also apply to the fields
of each option.

### The options

Each key of `options` is the key of one option. A key is `a-z`, `0-9`, and `_`,
and it starts with a letter. Each option has a `type`, a `default`, and a
`label`, and it can have a `help` text. The order of the options is their order
in the file. The types:

| Type | Value | Extra fields | Widget |
| --- | --- | --- | --- |
| `number` | a finite JSON number | `min`, `max`, `step` | a number field, or a slider when `min` and `max` are both set |
| `integer` | a JSON integer in the range of `s64` | `min`, `max` | a number field with step 1 |
| `boolean` | `true` or `false` | none | a checkbox |
| `string` | a JSON string | `max_length` | a text field |
| `enum` | one of `values` | `values`, a list of unique strings that is not empty | a select box |

The rules of the extra fields:

- An option has only the extra fields of its type. The editor refuses each
  other field, for example `max_length` on a `number`.
- `min` and `max` are values of the type of the option, and both are inclusive.
  `max` is not below `min`.
- `step` is a finite number above zero. It is only a hint for the widget, thus a
  value that is not a multiple of `step` is valid.
- `max_length` is a JSON integer in the range of `u64`. It counts characters
  (Unicode scalar values), not bytes.
- A JSON integer has no decimal point and no exponent, and `-0` is not one.
  Thus the editor refuses `3.0` for an `integer`.

The default must obey the type and its bounds. Else the plugin does not load.

`FilterOptions` in the project file stays a JSON object. `src/nle` depends on
`src/nle-plugins`, thus the host crate cannot name the type `FilterOptions`. It
takes the `serde_json::Map` that the type holds. Before each call, the host makes
the typed `list<option-entry>` from it:

1. Each declared key that the project does not set gets its default.
2. A key that the manifest does not declare fails the render, with a message
   that names the key and the plugin. A silent skip of the key changes the
   output of an old project with no notice.
3. A value of the wrong type, or outside its bounds, fails the render in the
   same way.

### The filter kind in a project

A filter plugin of each form registers under the kind `plugin:<name>`. A
project that uses
it keeps that kind in `AppliedFilter`. When the plugin is absent, the render
fails with the existing error of `FilterRegistry`, which names the kind. The
project does not keep the version of the plugin. A plugin is like a font in a
document: the project names it, and the machine that opens the project gives
it.

An analyzer plugin has a kind of the same form, `plugin:<name>`. The project
keeps it in `AppliedAnalyzer`, in a list of its own. An absent analyzer does not
fail the render, as [the failures](#failures) tell.

A renderer plugin also has the kind `plugin:<name>`. The project keeps it in
`AppliedRenderer`, in a list of its own. The order of that list is the order of
the draw, thus a later renderer draws over an earlier one. An absent renderer
fails the export to a video, and nothing else.

## Distribution

### The plugins directory

The editor loads each folder in `<data dir>/nle/plugins/` when it starts,
except a folder whose name starts with `.`. Before the load, it removes what
[a crash of an install](#after-a-crash-of-an-install) left there.
`<data dir>` is `dirs::data_dir()`: `~/Library/Application Support` on macOS
and `$XDG_DATA_HOME` or `~/.local/share` on Linux. A plugin that fails to load
does not stop the editor. The editor shows each failed folder with its reason.
If two folders have the same `name`, neither loads, and the error names both
folders. A development folder of [hot reload](#hot-reload) is the one
exception.

The load has these rules too:

- The load runs in the background, because a compile takes time, and because the
  start code of a plugin can run to its limit. A document that opens before the
  end of the load gets the plugins at that end.
- A `plugin.json` is a regular file of at most 64 KiB, the limit of
  [an install](#load-from-a-url). Thus a FIFO or a link to `/dev/zero` does not
  stop the load.
- The compare of the names comes before the check of the components. Thus each
  folder with a valid `plugin.json` counts for the rule of the same `name`, also
  when its component is absent or broken.
- The Plugins section at the end of the properties panel shows the result, also
  with no open recording (issue #809, decision D-809-1): the name, the version,
  the type, and the description of each plugin, and the reason of each failed
  folder.

### The settings of the limits

The user changes the limits of one call in the Plugins section. The editor keeps
them in `<config dir>/nle/settings.json`, and `<config dir>` is
`dirs::config_dir()`:

```json
{
  "plugin_limits": { "memory_mib": 1024, "fuel_billions": 10, "deadline_seconds": 300 }
}
```

- An absent file and an absent field give the defaults. The editor refuses an
  unknown field and a value outside its range. It then shows the reason, and it
  uses the defaults.
- The ranges are 1 to 65,536 MiB, 1 to 1,000,000 billion units of fuel, and 1 to
  86,400 seconds.
- New limits load all plugins again. Thus a plugin that failed to load at the old
  limits gets a second try, and the open project renders with the new limits.

### Load from a URL

A URL installs a plugin. It does not run one from the network.

1. The URL names a `plugin.json` on `https`. The editor refuses every other
   scheme, also as the target of a redirect. It also refuses a URL with a user
   name or a password, because it writes the URL to a file and shows it.
2. The editor downloads the manifest and the component that `entry` names,
   relative to the URL. It reads at most 64 KiB of the manifest and at most
   64 MiB of the component. At a limit, it stops the read and refuses the
   install, thus a body with no end does not fill the memory.
3. The editor shows the name, the version, the type, the size, the SHA-256 of
   the component, the source URL, and then the description and the options with
   their defaults. The download stays in memory until the user accepts.
4. If the user accepts, the editor writes the folder into a temporary folder
   of the plugins directory, `.nle-new-<random text>`. It loads the plugin from
   there with the limits of the user (issue #813, decision D-813-2). If the load
   fails, it refuses the install and deletes the temporary folder, and an old
   copy stays. Else it renames the temporary folder to the `name` of the plugin
   in one step, and it loads all installed plugins again. Thus a crash in the
   middle of an install leaves no half folder that loads. The file `source.json`
   beside the manifest keeps the source URL and the SHA-256. If the user refuses,
   the editor writes nothing.
5. An update is a new install from the same URL, with the same confirmation.
   Before the rename, the editor renames the old folder to `.nle-old-<name>`.
   After the rename, it deletes the old folder. If the rename fails, it puts the
   old folder back. When a file or a folder has a name that a rename needs, the
   error names it, and the user moves or deletes it.

A plugin with the same `name` from a different source is not an update. A
different source is a different URL, or a folder that a person put there. The
editor refuses the install, and it names the installed folder and its source
(issue #813, decision D-813-1). It refuses before it downloads the component.

The sandbox is the security boundary, not the source of the plugin. The
confirmation tells the user what they install, and the SHA-256 lets them
compare it with the one that the author publishes.

The user does not trust the author before the install, thus the confirmation
obeys three rules:

1. The size, the SHA-256 and the source, which the editor finds itself, come
   before each text of the author: the description, and the label and the
   default of each option. The name, the version and the type stay at the top,
   because the parser limits their characters.
2. Each text of the author shows with no line break of its own and in the order
   of its characters. A long text wraps, and a border at the left of each of its
   lines shows whose text it is. No fact of the editor has this border.
   Each control character, U+2028, U+2029, and each bidirectional control
   U+202A thru U+202E and U+2066 thru U+2069 shows as its escape, for example
   `\n` or `\u{202e}`. Each other character stays, also the zero-width joiner of
   an emoji and the marks U+200E and U+200F. A mark does no more than a letter
   of a right-to-left script.
3. The parser of the manifest does not change. A help text with line breaks is
   correct in the settings panel. After the install, the editor shows the texts
   as the author wrote them, because the user accepted the plugin.

### After a crash of an install

The next load of the plugins directory completes or removes what a crash left:

| Folder or file | Its fate |
| --- | --- |
| `.nle-new-<random text>` | The load deletes it. |
| `.nle-old-<name>`, and no folder `<name>` | The crash was between the two renames of an update. The load renames it to `<name>`, and the old copy loads. |
| `.nle-old-<name>`, and a folder `<name>` | The new copy is in place. The load deletes the old copy. |
| `.nle-lock` | It stays. |
| Each other name that starts with `.` | It stays, because the editor did not make it. |

An install and this work each hold a lock of the system on `.nle-lock`. Thus the
start of a second editor does not delete the folders of an install that runs. The
system releases the lock when a process ends, thus a crash does not keep it. A
folder that the load cannot rename or delete shows in the list of the failed
folders, with the next step.

### Hot reload

`nle --plugin-dev <dir>` loads the plugin in `<dir>` in addition to the
installed plugins, and it watches `<dir>` with `notify`. The flag can occur
more than one time. When the manifest or the component changes, the editor
loads the plugin again and builds the new registries of the filters, the
analyzers, and the renderers. It gives the new registries to the editor, and it
renders the preview again. If the new version fails to load, the editor keeps
the old version and shows the error.

A development folder takes the place of an installed plugin with the same
`name`, and the plugin list shows that replacement. Thus an author can
develop a new version of a plugin that is also installed. The rule of two
folders with the same `name` applies inside the plugins directory, and among
the development folders.

The replacement needs a development plugin that loaded. If no version of it
loaded, the installed plugin with that `name` stays in use, and the list shows
the reason for the development folder.

The rules of a reload:

- **The files decide, not the notice of the system.** A notice of `notify`, or a
  new directory at `<dir>`, only starts a look at the folder. The editor loads the
  plugin again only when the manifest or the SHA-256 of the component changed.
  Thus a touch, a read, or a change of a different file in the folder gives no
  reload and no new render. There is one
  exception. A load can fail for a cause that is not in the files, for example the
  time limit of a call on a busy machine. The next notice starts such a load
  again. The editor loads the same bytes that gave the SHA-256.
- **A reload waits for the end of a build.** It starts after 200 ms with no
  change, and at most 2 s after the first change. A build writes a component in
  many steps, and a load in the middle of them fails.
- **The watch starts before the look at the files**, at the start and after each
  reload. Thus no change between the two gets lost.
- **The folder can go away and come back.** The editor also compares, each
  500 ms, the directory at `<dir>` with the one at the start of the watch. Thus a
  clean build does not stop the hot reload. A build that swaps `<dir>` or a
  directory at any level above it, or a link with a new target, also does not
  stop it. `<dir>` can be absent when the editor starts. There is no watch above
  `<dir>`, because on macOS such a watch gets each event below that directory.
- **A reload touches only the plugins whose files changed**, and those whose last
  load failed for a cause that is not in the files. Each other plugin keeps its
  instance and its log.
- **Among the development folders, the names of the present manifests count.** If
  a change gives two folders the same `name`, the editor keeps the last version
  of each plugin that ran, and each folder shows the error.
- **A new set of limits drops the old versions.** An old version has the old
  limits, thus **Apply Limits** loads only what the files hold. An install from a
  URL keeps the old versions, because the limits stay.
- **A reload and a load of all plugins do not run at the same time.**
- **A folder that the editor cannot watch shows in the Plugins section**, with the
  cause and the next step. A change of a file in it starts no look. The editor
  still looks at it at the start, when a new directory comes to `<dir>`, and at
  each change in a different development folder.

The editor does not watch the plugins directory. Only the install flow of the
editor writes there, and that flow loads the plugin that it installs.

## Security

| Risk | Answer |
| --- | --- |
| A plugin reads or writes a file, or uses the network | The world imports no such interface, and the WASI context gives no directory and no socket. |
| A plugin reads the environment, for example a token | The WASI context gives no environment variable. |
| A plugin runs forever | The fuel limit stops the call. No host function waits, because each clock function of the WASI context returns at once. The epoch deadline stops a call that spends its time in host functions that return. |
| A plugin takes all of the memory | The memory limit stops the growth of an instance, over all of its memories and tables, and it bounds the answer. The host keeps at most 64 KiB of the log of one call, and at most 1 MiB of the log of one plugin. |
| A plugin escapes through a defect of the runtime | The host pins an LTS line of wasmtime, which gets security fixes for 24 months. A known advisory against wasmtime must stop the checks, thus slice 2 waited for issue #740, which put `cargo audit` in the one list of `scripts/rust-checks.sh`, at pre-push and in CI. |
| A renderer writes outside its frame | The frame resource is the only target, and each function clips to the frame. The conformance plugin tries each function with areas outside the frame, and a test compares each pixel. |
| A plugin puts HTML or JavaScript into the webview | A plugin gets no access to the webview. The settings panel comes from the options schema. |
| A URL serves a changed component | The install shows the SHA-256, the editor never downloads an update by itself, and the sandbox applies to the changed component too. |
| A text of the manifest looks like a fact of the editor | The confirmation shows the facts of the editor first. Then it shows each text of the author with no line break of its own, with an escape for each control character and bidirectional control, and with a border at the left of each of its lines. |

## The open questions

The issue closes with six open questions. Each one gets a recommendation.

1. **Built-in filters as plugins: no.** The built-in filters stay native
   closures of the event form, the in-place form, or the span form. The
   editor thus builds and runs with no WASM toolchain, a built-in filter costs
   no instantiation, and a debugger steps through it. The API gets its
   exercise from the other direction. The conformance test of slice 2 runs an
   example plugin of each form. The example span filter implements time
   dilation, the first built-in filter (issue #153). A test asserts that the
   plugin and the native filter give equal answers on one fixture.
2. **Versioning: the WIT package version is the API version.** The host reads
   it from the export names of the component, thus the manifest has no `api`
   field that can disagree with the component. Before 1.0.0, an addition
   increments the patch number and a break increments the minor number, as in
   cargo. Wasmtime links two `0.x` versions as compatible by the same rule. The
   author guide says that a `0.x` version can break plugins. From 1.0.0, a
   minor version only adds, and the host links the current major version and
   the major version before it. The version of the editor is not part of the
   contract. The `version` field of the manifest is the version of the plugin,
   for the user and for the errors.
3. **Marketplace or registry: no.** A registry is a service that needs
   hosting, review, and abuse handling. A curated list of plugins in the author
   guide, which grows through pull requests, comes first. A plugin installs
   from its URL. This question opens again when that list is too long for one
   page.
4. **Export formats from plugins: no.** An exporter writes files and often runs
   `ffmpeg`. The sandbox forbids both. The exports of issues #158 and #160 stay
   native. A later `exporter-plugin` world can take the rendered recording and
   answer bytes and a file extension, and the host writes the file. That world
   is an addition, thus it needs no change to the other worlds.
5. **TypeScript plugins: not first-class, and no JavaScript engine in the
   host.** An embedded engine, for example QuickJS or Boa, adds a second
   sandbox to keep secure, and a second way to call each plugin type. The WIT
   contract does not depend on a language, thus `jco componentize` already
   builds a TypeScript plugin as a component. That plugin holds about 8 MB of
   SpiderMonkey, and each call makes a new instance of that full JavaScript
   engine. Rust is the first-class guest language, with a guest crate and an
   example. Go, Python, C, and TypeScript authors use the component toolchains
   of their languages, and the author guide links them. This question opens
   again if users ask for TypeScript and the size of `jco` output stops them.
6. **A custom UI panel: no.** A Dioxus component is Rust code that compiles
   into the editor, thus a WASM plugin cannot give one. HTML or JavaScript from
   a plugin in the webview runs next to the interface of the editor, outside
   the sandbox. The editor generates the settings panel from the options
   schema. More layout control comes as more optional fields in the schema,
   for example groups and the order of the fields. The editor still draws
   every widget.

## The implementation slices

Each slice fits one review: at most 1,500 changed lines and 5 acceptance
criteria. Each slice keeps its documentation and its tests. Slices 0 and 1 can
start at once.

| Slice | Content | Comes after |
| --- | --- | --- |
| 0 | `FilterFn` returns a `Result` | nothing |
| 1 | The manifest and the options schema | nothing |
| 2 | The WASM filter host | slices 0 and 1, and issue #740 |
| 3 | The plugins directory in the editor | slice 2 |
| 4 | The generated settings panel | slices 1 and 3 |
| 5 | Analyzer plugins | slice 3 |
| 6 | Renderer plugins | slice 3, issue #151, and issue #158 |
| 7 | Install from a URL | slice 3 |
| 8 | Hot reload of development plugins | slice 3 |

### Slice 0: `FilterFn` returns a `Result`

- `FilterFn` is `dyn Fn(&[Event], &FilterOptions) -> Result<Vec<Event>, String> + Send + Sync`,
  and `FilterRegistry::register` takes a closure of that signature. The error
  type is the one of `InPlaceFilterFn` and `SpanFilterFn`.
- An `Err` fails `FilterRegistry::run` and `FilterRegistry::render` as step 2
  of `InPlaceFilterFn` and step 3 of `SpanFilterFn` do: with
  `NleError::RenderError`, whose text names the kind and holds the message.
- The steps on `FilterFn` state the error step.

This slice is small, and it must land before the first built-in filter of the
event form. Each event filter that lands after it uses the new signature, and
no filter needs a second change. The built-in filters of `main` have the
in-place form (the cursor filter) and the span form (time dilation and typing
speed), and this slice does not change them.

### Slice 1: The manifest and the options schema

A new library crate, `src/nle-plugins`, with no WASM runtime yet.

- It parses `plugin.json`, and it refuses each broken rule of
  [the fields](#the-fields) and [the options](#the-options) with an error that
  names the field.
- It makes the typed options from the JSON object of a `FilterOptions` by the
  three steps of [the options](#the-options). It does not depend on `src/nle`,
  and slice 2 connects the two crates.
- It has a test for each rule, with multi-byte text in a label, a description,
  and a `string` value.

### Slice 2: The WASM filter host

- The WIT package `nle:plugin@0.1.0` holds `types`, `log`, `filter`,
  `filter-plugin`, `in-place-filter`, `in-place-filter-plugin`, `span-filter`,
  and `span-filter-plugin`.
- The engine, the instances, the WASI context, the limits, and the cache obey
  [the host](#the-host).
- A function loads one plugin folder, and it answers a `FilterFn`, an
  `InPlaceFilterFn`, a `SpanFilterFn`, or a load error.
- Three example plugins in Rust, built for `wasm32-wasip2`, run in a conformance
  test: one of each form. The span filter implements time dilation. The
  in-place filter adds one event at the length of its region when the region
  is not open. The test asserts these results:
  - The span filter and the native time dilation filter give equal answers on
    one fixture. A mark of an earlier filter is inside the region of the
    dilation, and the two filters move it to the same time.
  - The in-place filter gets the view of the region from the pipeline. On a
    range that events come after, its event lands at the end of the range. On
    the region `All`, which is open, it adds no event.
  - Two calls with the same input give the same answer.
  - A file open and a socket connect fail.
  - The clock gives the fixed time.
  - A sleep of one hour through `std::thread::sleep`, and a wait through
    `subscribe-instant` for one hour after the fixed time, each answer in
    less than 60 seconds. A thread of the test bounds each call, thus a wait
    on the real clock fails the test and does not hang it.
  - A trap, an endless loop, and a memory bomb each fail with an error that
    names the cause. The endless loop fails at the fuel limit, not at the
    deadline.
  - A plugin that writes 1 MiB to standard output, to standard error, and
    through the `write` function of `log` gives the same answer as with no
    write. The host keeps only the first 64 KiB of that call.
- An author guide tells a plugin author how to build, test, and install a
  filter plugin of each form in Rust.

This slice decided how the editor keeps the plugin log, and how a person reads
it. [The plugin log](#the-plugin-log) holds the answer.

The slice adds the `wasm32-wasip2` target to `rust-toolchain.toml`. The test
builds the example plugins into a fixed directory under `target/`, and the lock
of cargo keeps two test runs apart. The slice records in its pull request the
build time that wasmtime adds to a clean build. The conformance test runs in
the one list of `scripts/rust-checks.sh`, like each other test of the
workspace. If it is too slow for the pre-commit hook, the slice moves it to the
pre-push stage of that list, which issue #740 adds. The slice does not make a
second list.

The slice uses the newest LTS line of wasmtime, now 48. It takes the newest
patch of that line that is older than the 7-day publish cooldown. It turns off
each default feature of wasmtime that the host does not use.

### Slice 3: The plugins directory in the editor

- The editor loads each folder of [the plugins directory](#the-plugins-directory)
  when it starts, except a folder whose name starts with `.`.
- It registers each filter plugin under `plugin:<name>`, through
  `FilterRegistry::register`, `FilterRegistry::register_in_place`, or
  `FilterRegistry::register_span` by its `type`.
- It shows each folder that failed to load, with the reason.
- It shows [the log](#the-plugin-log) of each loaded plugin in the Plugins
  section of the properties panel.
- It adds [the settings of the limits](#the-settings-of-the-limits) of one call
  (issue #808, decision D-808-2).
- Two folders with the same `name` both fail, and the error names both.

### Slice 4: The generated settings panel

- The panel shows one widget for each option, by the table of
  [the options](#the-options), with the label and the help text.
- A value that breaks its type or its bounds shows an error under its widget,
  and the edit does not apply.
- The panel adds a plugin filter with `Edit::AddFilter`, and it changes the
  options of one with `Edit::ReplaceFilter`. Thus undo and redo work.
- A `dioxus-ssr` test covers each widget type.

If no filter list exists in the editor when this slice starts, the slice adds a
small one.

The slice settled these points:

- No list of all filters exists. A panel has rows only for its own kind of
  filter, thus the Plugin Filters panel has one row for each plugin filter.
- The check of a value is the check that the host makes before a call. Thus the
  panel and the render refuse the same values with the same text.
- An added or a saved filter sets each declared option, also with its default.
  Thus a new version of the plugin with a different default does not change an
  old project. A key that the manifest does not declare goes away.
- A saved filter keeps its plugin. A filter of a different plugin is a new
  filter.
- A filter whose plugin did not load has a row that can only remove it. The
  removal applies also when the project does not render after it. Else two
  filters of absent plugins hold each other in the project.

### Slice 5: Analyzer plugins

- The WIT package gets the `analyzer` interface and the `analyzer-plugin`
  world, and its version goes to `0.1.1`. A filter plugin built for `0.1.0`
  still loads, and a test asserts it.
- The project keeps a list of applied analyzers with their options, like its
  list of filters. The field has a serde default, thus an old project file
  still loads.
- The editor runs each applied analyzer after each render, and it shows the
  markers and the metrics in a panel.
- When the timeline of issue #150 exists, the markers show on it.

The slice settled these points:

- The markers show on the strip under the tracks, which is in the time of the
  edited recording. They have a color of their own, and a click on a marker does
  nothing (issue #811, decision D-811-1). Below the strip, their count is a line
  of its own.
- Only the panel of the analyzers and the timeline show the markers. The chapter
  panel does not (issue #811, decision D-811-2).
- The analyzers run on a background thread, thus the window does not wait for
  them. They run after each render, after each edit of an analyzer, and after
  each load of the plugins. An edit of an analyzer does not render the project
  again.
- Only one run goes at a time, because each call can take the memory of its
  limit. The editor never shows the result of a run that a newer render
  replaced, because its times are those of the old render.
- A failed analyzer does not fail the render. [The failures](#failures) give the
  result.
- The panel of the analyzers and the Plugin Filters panel are one form. An
  analyzer has no region, because it reads the whole edited recording.

### Slice 6: Renderer plugins

- The WIT package gets `canvas`, `renderer`, and `renderer-plugin`, and its
  version goes to `0.1.2`. A plugin built for `0.1.0` or for `0.1.1` still loads,
  and a test asserts it.
- The project keeps a list of applied renderers with their options. The field
  has a serde default, thus an old project file still loads.
- The host builds `terminal-state` from `termstate::TerminalState`. It gives
  the frame to each applied renderer, in the order of the list.
- The export of issue #158 runs the renderers on each frame.
- The preview shows a notice that the renderers apply to the export only. The
  preview of issue #151 draws in the webview, thus no RGBA frame exists in Rust
  for it.

The slice settled these points:

- The editor draws a video in its own process, through the crate `termvideo`, and
  it runs the plugins there (issue #812, decision D-812-1). It does not start
  `beta export video`, and it needs FFmpeg itself. `beta export video` uses the
  same crate, thus the two make equal frames for a project with no renderer.
- The renderers draw after the terminal and the annotations. They run one after
  the other on the thread of the export, thus their work adds to the time of the
  export.
- An export that has no frames, to `.html`, `.json`, or `.json.gz`, writes its
  file with no renderer. The export bar then shows a notice that the renderers
  apply to MP4 and GIF only (issue #812, decision D-812-2).
- The panel of the renderers and the Plugin Filters panel are one form (issue
  #812, decision D-812-3). A renderer has no region, because it draws on each
  frame. Its row also has two buttons that move it up and down. Each change is
  one undo step, and it does not render the project again.

### Slice 7: Install from a URL

- The editor installs a plugin by the five steps of
  [load from a URL](#load-from-a-url).
- A test serves a plugin from a local `https` server with a test certificate.
  It covers the refusal of the user, a wrong scheme, a redirect to `http`, a
  body over each size limit, and an `entry` that leaves the folder.
- A temporary folder that an install leaves behind does not load at the next
  start, and a test asserts it.

The slice settled these points:

- A plugin with the same `name` from a different source stays, and the editor
  refuses the install (issue #813, decision D-813-1).
- The editor loads the plugin from the temporary folder before the rename (issue
  #813, decision D-813-2). Thus a plugin that does not load never replaces one
  that does.
- The component is relative to the URL that the user gave, also after a redirect
  of the manifest. Each part of `entry` becomes one part of the path, thus an
  `entry` cannot name a different server. The manifest refuses a control
  character in `entry`, because a URL drops a tab and a line break, and `..` with
  a tab then becomes `..`. The manifest also refuses a `:` on each platform.
  Windows reads a part such as `C:` as a drive, and the component then leaves
  the folder.
- An `entry` that is `plugin.json` or `source.json` fails the install, because
  the component must not replace the manifest that the user accepted.
- An install and a load of the plugins do not run at the same time. After an
  install, the editor loads all installed plugins again, thus each of their logs
  starts empty.
- The editor waits 60 s for a connection and for each next part of an answer. A
  download has no limit for its full time, because the user can cancel it.
- The editor trusts only the public root certificates that are part of the
  program. Thus it reads a certificate in the same way on each platform, and it
  refuses a certificate from a private authority.
- The confirmation shows the facts of the editor before the texts of the author,
  and each of those texts with escapes and with a border at the left, by the
  rules of [load from a URL](#load-from-a-url).

### Slice 8: Hot reload of development plugins

- `nle --plugin-dev <dir>` loads and watches the plugin in `<dir>`, by
  [hot reload](#hot-reload).
- A change of the component gives a new render with the new plugin.
- A broken change keeps the old plugin and shows the error.
- A development folder takes the place of an installed plugin with the same
  `name`, and the plugin list shows that replacement.
- Two development folders with the same `name` both fail to load, and the error
  names both folders.

### The 1.0.0 gate

The API goes to `1.0.0` when slices 2, 5, and 6 are on `main` and the example
plugins exercise all five worlds. From then, the host links the current major
version and the major version before it. This gate is a decision for Tim, not a
slice.

## What this design does not cover

- A plugin that adds an export format. See open question 4.
- The publication of the guest crate on crates.io. The author guide points at
  the git repository until that decision.
- Signed plugins. The SHA-256 of an install is a check of identity, not a
  signature.
