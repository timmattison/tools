# Write a plugin for nle

A plugin is a folder with two files: a manifest, `plugin.json`, and a WASM
component. This guide tells you how to build, test, and install a filter plugin,
an analyzer plugin, or a renderer plugin in Rust.

- A **filter** changes the recording.
- An **analyzer** reads the edited recording and changes nothing. It gives
  marks, which show on the timeline, and metrics, which show in a panel.
- A **renderer** draws on each frame of an exported video, over the terminal.

**The plugin API has the version 0.1.2.** A plugin for the version 0.1.0 or
0.1.1 still loads. Below 1.0.0, a new minor version of the API can break your plugin. The
editor refuses a plugin that it cannot run, and the error names both versions.

## Select the form

A filter plugin has one of three forms. An analyzer plugin and a renderer plugin
each have one form. The `type` of the manifest names the form.

| Your plugin | `type` | Trait and macro | Example |
| --- | --- | --- | --- |
| moves the events that it gets, and keeps their number | `filter` | `Filter`, `export_filter!` | [`nle-example-filter`](../nle-example-filter) |
| changes, adds, or removes events, and moves nothing | `in-place-filter` | `InPlaceFilter`, `export_in_place_filter!` | [`nle-example-in-place-filter`](../nle-example-in-place-filter) |
| changes the length of its region, for example its speed or a pause | `span-filter` | `SpanFilter`, `export_span_filter!` | [`nle-example-span-filter`](../nle-example-span-filter) |
| reads the edited recording, and changes nothing | `analyzer` | `Analyzer`, `export_analyzer!` | [`nle-example-analyzer`](../nle-example-analyzer) |
| draws on each frame of an exported video | `renderer` | `Renderer`, `export_renderer!` | [`nle-example-renderer`](../nle-example-renderer) |

**Use the event form only if your filter answers as many events as it gets.**
The editor moves everything after the region as far as the last event of the
region moves. Thus an event filter that removes the last event of its region, or
adds an event after it, moves the rest of the timeline. A time inside the
region, for example the time of a chapter, then moves in proportion to the last
event. Thus a chapter can go to the other side of an event.

If your filter adds or removes events and also moves events, use the span form.
A span filter answers the knots of its time map, and each time then obeys the
knots.

The files in [`wit/`](wit) are the contract. Their comments give the rules of
each form.

## Build

1. Install the target of the plugins:

   ```sh
   rustup target add wasm32-wasip2
   ```

2. Make a library crate, and write this `Cargo.toml`:

   ```toml
   [package]
   name = "hide-input"
   version = "0.1.0"
   edition = "2021"

   [lib]
   crate-type = ["cdylib"]

   [dependencies]
   nle-plugin-guest = { git = "https://github.com/timmattison/tools" }
   ```

3. Write the plugin in `src/lib.rs`. Implement the trait of your form, and give
   the type to the macro of your form.

   The plugin `hide-input` has the in-place form. It gets the events of its
   region, a view of the region, and the options:

   ```rust
   use nle_plugin_guest::{Event, EventKind, InPlaceFilter, OptionEntry, RegionView};

   /// Removes what the user typed.
   struct HideInput;

   impl InPlaceFilter for HideInput {
       fn apply(
           events: Vec<Event>,
           _region: RegionView,
           _options: Vec<OptionEntry>,
       ) -> Result<Vec<Event>, String> {
           Ok(events
               .into_iter()
               .filter(|event| event.kind != EventKind::Input)
               .collect())
       }
   }

   nle_plugin_guest::export_in_place_filter!(HideInput);
   ```

   The view gives the length of the region, and `open`. `open` is true when
   nothing of the timeline comes after the region.
   [`nle-example-in-place-filter`](../nle-example-in-place-filter/src/lib.rs)
   uses the two values to add an event at the end of a range.

   The event form gets the events and the options, and no view of the region:

   ```rust
   use nle_plugin_guest::{Event, Filter, OptionEntry};

   /// Moves each event to the nearest tenth of a second.
   struct SnapToTenths;

   impl Filter for SnapToTenths {
       fn apply(mut events: Vec<Event>, _options: Vec<OptionEntry>) -> Result<Vec<Event>, String> {
           for event in &mut events {
               event.time = (event.time * 10.0).round() / 10.0;
           }
           Ok(events)
       }
   }

   nle_plugin_guest::export_filter!(SnapToTenths);
   ```

   The span form gets the region with its length and its marks, and the context
   of the region. It answers a new region. A filter that moves events at
   different rates must also answer the knots of its time map, else the playhead
   goes to a wrong time.

   ```rust
   use nle_plugin_guest::{OptionEntry, Span, SpanContext, SpanFilter};

   /// Adds one second with no output after the region.
   struct Hold;

   impl SpanFilter for Hold {
       fn apply(
           region: Span,
           _context: SpanContext,
           _options: Vec<OptionEntry>,
       ) -> Result<Span, String> {
           let length = region.length + 1.0;
           // The events do not move. The new second comes after the old end.
           let knots = vec![nle_plugin_guest::Knot {
               before: region.length,
               after: region.length,
           }];
           Ok(Span { length, knots, ..region })
       }
   }

   nle_plugin_guest::export_span_filter!(Hold);
   ```

   An analyzer gets the events of the whole edited recording, after each filter
   of the project. It answers marks and metrics. The marks use the times of
   the events. The unit of a metric is text that the editor shows after the
   value.

   ```rust
   use nle_plugin_guest::{Analysis, Analyzer, Event, EventKind, Mark, Metric, OptionEntry};

   /// Marks each press of Enter, and counts them.
   struct FindEnter;

   impl Analyzer for FindEnter {
       fn analyze(events: Vec<Event>, _options: Vec<OptionEntry>) -> Result<Analysis, String> {
           let marks: Vec<Mark> = events
               .iter()
               .filter(|event| event.kind == EventKind::Input && event.data.contains('\r'))
               .map(|event| Mark { time: event.time, label: "Enter".to_owned() })
               .collect();
           let metrics = vec![Metric {
               name: "Presses of Enter".to_owned(),
               value: marks.len() as f64,
               unit: None,
           }];
           Ok(Analysis { marks, metrics })
       }
   }

   nle_plugin_guest::export_analyzer!(FindEnter);
   ```

   The time of a mark must be finite and not below zero, and the value of a
   metric must be finite. An analysis has at most 10,000 marks and at most
   10,000 metrics.

   A renderer gets the screen of the terminal, the frame, the context of the
   frame, and the options. It draws with the functions of the frame.

   ```rust
   use nle_plugin_guest::{
       Frame, OptionEntry, Rect, RenderContext, Renderer, Rgba, TerminalState,
   };

   /// Shows how much of each minute passed, as a line at the top of the frame.
   struct MinuteLine;

   impl Renderer for MinuteLine {
       fn render(
           _state: TerminalState,
           frame: &Frame,
           context: RenderContext,
           _options: Vec<OptionEntry>,
       ) -> Result<(), String> {
           let part = (context.time % 60.0) / 60.0;
           let width = (f64::from(frame.width()) * part) as u32;
           let line = Rect { x: 0, y: 0, width, height: 8 };
           frame.fill_rect(line, Rgba { r: 255, g: 200, b: 60, a: 255 });
           Ok(())
       }
   }

   nle_plugin_guest::export_renderer!(MinuteLine);
   ```

   The frame already holds the terminal, the annotations, and what each renderer
   before yours drew. These rules apply:

   - Each function clips to the frame, thus an area can be partly or fully
     outside it.
   - `context.grid` gives the place of the terminal on the frame, the size of a
     cell, and the size of the text. A frame has a margin around the terminal.
   - `draw_text` draws one line with the fonts of the editor. The size is above 0
     and at most 1,000 pixels, and the text has at most 1,000 characters.
   - `write_pixels` and `read_pixels` use 4 bytes for each pixel: red, green,
     blue, and alpha.
   - The editor makes a new instance for each frame. Thus compute an effect that
     changes with time from `context.time` and `context.recent_input`.
   - `context.recent_input` holds the input events of the last `lookback` seconds.
     `lookback` is a field of `plugin.json` for a renderer, for example
     `"lookback": 1.5`. Its default is 0, which gives no event, also not one at
     the time of the frame.

4. Build the component:

   ```sh
   cargo build --release --target wasm32-wasip2
   ```

   The file is `target/wasm32-wasip2/release/hide_input.wasm`.

5. Write `plugin.json`:

   ```json
   {
     "name": "hide-input",
     "version": "0.1.0",
     "type": "in-place-filter",
     "description": "Removes what the user typed",
     "entry": "./plugin.wasm"
   }
   ```

   `entry` is the relative path of the component, inside the plugin folder. The
   editor refuses an absolute path, a `..` part, a control character, and a `:`.
   It refuses a `:` because Windows reads a name such as `C:` as a drive.

### The options

The manifest declares each option of the plugin, with its type, its default,
and its label:

```json
"options": {
  "seconds": { "type": "number", "default": 0.1, "min": 0.01, "label": "Grid step (seconds)" }
}
```

The editor draws one widget for each option, in the order of the manifest, with
the `label` and the `help` text. The options of a filter show in the **Plugin
Filters** panel, the options of an analyzer show in the **Analyzers** panel, and
the options of a renderer show in the **Renderers** panel. The type and the extra fields select the widget:

| Type | Extra fields | Widget |
| --- | --- | --- |
| `number` | `min`, `max`, `step` | A number field, or a slider when `min` and `max` are both set |
| `integer` | `min`, `max` | A number field with step 1 |
| `boolean` | none | A checkbox |
| `string` | `max_length` | A text field |
| `enum` | `values` | A select box |

The editor gives the plugin each declared option in each call, with the default
when the project sets no value. It refuses a value that breaks its rule before
the call. The panel shows the problem under the widget. `step` is only a hint
for the widget, thus the plugin can get a value between two steps.
[`nle-example-filter`](../nle-example-filter/src/lib.rs) reads an option. The
section "The manifest" of [the design][design] gives all of the rules.

## Test

**Put the work of the plugin in a function with no WASM in it.** `cargo test`
then runs its unit tests on your machine, with no component. Each of the five
examples does this.

To test the component as the editor runs it, load the plugin folder with the
crate `nle-plugins`. Add these lines to `Cargo.toml`:

```toml
[dev-dependencies]
nle-plugins = { git = "https://github.com/timmattison/tools" }
serde_json = "1"
```

Write the test in `tests/component.rs`:

```rust
use std::path::Path;

use nle_plugins::abi::{Event, EventKind, RegionView};
use nle_plugins::{Host, Limits, Plugin};

#[test]
fn the_component_removes_the_input() {
    let host = Host::new(None).expect("the host starts");
    let plugin = host
        .load(Path::new("dist/hide-input"), Limits::default())
        .unwrap_or_else(|error| panic!("{error}"));
    let Plugin::InPlaceFilter(filter) = &plugin else {
        panic!("the plugin has another form");
    };
    let event = |kind, data: &str| Event { time: 0.5, kind, data: data.to_owned() };
    let events = [event(EventKind::Input, "ls"), event(EventKind::Output, "ls")];
    let region = RegionView { length: 1.0, open: false };
    let answer = filter
        .apply(&events, region, &serde_json::Map::new())
        .unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(answer, [event(EventKind::Output, "ls")]);
    for line in plugin.log().lines() {
        println!("{:?}: {}", line.source, line.text);
    }
}
```

For an analyzer, match `Plugin::Analyzer(analyzer)`, and call
`analyzer.analyze(&events, &serde_json::Map::new())`.

A renderer needs a frame of the video export, and only the export makes one. In
the test, match `Plugin::Renderer(renderer)`, and call
`renderer.prepare(&serde_json::Map::new())`. This call checks the options. To see
what the renderer draws, export a short recording from the editor.

Make the folder, and then run the test:

```sh
mkdir -p dist/hide-input
cp plugin.json dist/hide-input/
cp target/wasm32-wasip2/release/hide_input.wasm dist/hide-input/plugin.wasm
cargo test
```

## Try the plugin in the editor

Start the editor with your plugin folder:

```sh
nle --plugin-dev dist/hide-input
```

The editor watches that folder. After each build, copy the files into it again.
The editor then loads the new version and renders the project again, with no new
start:

```sh
cargo build --release --target wasm32-wasip2
cp plugin.json dist/hide-input/
cp target/wasm32-wasip2/release/hide_input.wasm dist/hide-input/plugin.wasm
```

When the new version does not load, the editor keeps the last version that
loaded. The **Plugins** section of the properties panel shows the reason, and
**Show Log** shows what the plugin wrote.

A plugin that is also installed is no problem: the plugin of `--plugin-dev` takes
the place of the installed plugin with the same `name`. To work on more than one
plugin, give the flag one time for each folder. Two of these folders with the
same `name` do not load. [The README of the
editor](../nle/README.md#develop-a-plugin-with---plugin-dev) gives all of the
rules.

## Install

Copy the plugin folder into the plugins directory of the editor:

| System | Directory |
| --- | --- |
| macOS | `~/Library/Application Support/nle/plugins/` |
| Linux | `$XDG_DATA_HOME/nle/plugins/`, or `~/.local/share/nle/plugins/` |

```sh
# Linux
mkdir -p ~/.local/share/nle/plugins
cp -R dist/hide-input ~/.local/share/nle/plugins/
```

A project names the filter, the analyzer, or the renderer by the kind
`plugin:<name>`, for example `plugin:hide-input`.

Then start the editor again, because it does not watch the plugins directory.
The **Plugins** section of the properties panel shows each plugin that loaded,
and each folder that did not load with the reason. The editor ignores a folder
whose name starts with `.`. Two folders with the same `name` in `plugin.json` do
not load.

To use a filter, open a recording and select the plugin in the **Plugin
Filters** panel. Then set its options and click **Add Filter**. The editor runs
the plugin at once. When the plugin answers an error, the error banner shows it,
and the project does not change.

To use an analyzer, select it in the **Analyzers** panel, set its options, and
click **Add Analyzer**. The editor runs the analyzer after each render. The panel
shows the metrics and the marks, and the strip under the tracks shows the
marks.

To use a renderer, select it in the **Renderers** panel, set its options, and
click **Add Renderer**. Then export the recording as an MP4 or a GIF. The preview
does not show the renderer. When the project has more than one renderer, a later
one draws over an earlier one, and **Move Up** and **Move Down** change the order.

## Publish

A user can install your plugin from a URL, in the **Plugins** section of the
editor. To publish a plugin, put its two files on a server:

1. Put `plugin.json` and the component on `https`. The editor refuses `http`,
   also as the target of a redirect. A static server is sufficient. The
   certificate of the server must be from a public authority, because the editor
   trusts no private one.
2. Keep the place of the component that `entry` gives. The editor reads the
   component relative to the URL of `plugin.json`. For the URL
   `https://example.com/hide-input/plugin.json` and the entry `./plugin.wasm`, it
   gets `https://example.com/hide-input/plugin.wasm`.
3. Publish the URL of `plugin.json` and the SHA-256 of the component. The editor
   shows the SHA-256 before the install, thus the user can compare the two:

   ```sh
   # Linux. On macOS, the command is `shasum -a 256`.
   sha256sum plugin.wasm
   ```

These rules apply:

- `plugin.json` has at most 64 KiB, and the component has at most 64 MiB.
- The URL must end with the file name `plugin.json`. A query after it is
  permitted, but the editor does not add it to the URL of the component.
- When the server redirects the request for `plugin.json`, the component still
  comes from the folder of the URL that the user gave.
- Give the component a name other than `plugin.json` and `source.json`. The
  editor writes the source of an installed plugin into `source.json`.
- The editor loads the plugin with the limits of the user before it installs it.
  When the load fails, it installs nothing.
- Before the install, the editor shows the description, each label and each
  default with no line break of its own. A line break, a different control
  character and a bidirectional control show as an escape, for example `\n`. A
  long text wraps, and a border at the left of each of its lines shows whose
  text it is.

To publish a new version, change the files at the same URL. The user then
installs the plugin again from that URL, and the new copy replaces the old one.
The editor does not look for a new version by itself. **Keep the URL and the
`name`**, because the editor refuses a plugin whose `name` is installed from a
different URL.

## What a plugin can do

Each call runs in a new instance of the component. The plugin keeps no state
from one call to the next, and the same input always gives the same answer.

| Item | What the plugin gets |
| --- | --- |
| Files, network, environment, arguments | Nothing. Each open and each connect gives an error. |
| Standard input | It is empty and closed. |
| The two clocks | One fixed time. A sleep ends at once. |
| Random numbers | One fixed sequence, the same in each call. |
| Threads | None. |
| WASI | Version 0.2. A component that imports WASI 0.3 does not load. |

One call has these limits. The user can change them in the **Plugins** section:

| Limit | Default | Notes |
| --- | --- | --- |
| Work | 10 billion units of fuel | One unit is about one WASM instruction. |
| Memory | 1 GiB | The sum of all memories and tables. The answer of the plugin has the same limit. |
| Time | 5 minutes | It stops a call that spends its time in the functions of the editor, for example those of the frame or of WASI. They use no fuel. |

A call of a filter that passes a limit fails the render. The error names the
plugin, its version, and the limit. An `Err` answer and a panic also fail the
render. The same failures of an analyzer do not fail the render: the
**Analyzers** panel shows the error in the place of the analysis. The same
failures of a renderer stop the video export, and the error also names the time
of the frame. The limits apply to the call for one frame. The editor shows the text of an `Err` answer to the user, thus write in it what the user can
do. The text can have more than one line. The editor shows its first
2,000 characters, and it shows each other control character as U+FFFD.

## The log

`nle_plugin_guest::log::write` writes one line with a level. The host also keeps
what the plugin writes with `println!` and `eprintln!`, and the message of a
panic.

- The host keeps the first 64 KiB of each call, and it adds a line with the
  number of the bytes that it dropped. A write past this bound has no effect on
  the plugin.
- The host keeps the newest 1 MiB of each plugin in memory. Each plugin has a
  log of its own.
- Each control character other than a tab becomes U+FFFD. Thus write no ANSI
  colors to the log.
- In the editor, click **Show Log** of the plugin in the **Plugins** section. In
  a test, read the log with `plugin.log().lines()`, as the test above does.
- When the component does not start, no plugin exists. The load error shows the
  last 5 lines of the log, and `LoadProblem::Start` holds all of them.

## Other languages

Each language that can make a component of WASI 0.2 can make a plugin. Build it
for the world `filter-plugin`, `in-place-filter-plugin`, `span-filter-plugin`,
`analyzer-plugin`, or `renderer-plugin` of the files in [`wit/`](wit). These projects have the tools, and nobody did a test of a plugin in these languages:

- [All languages of the component model](https://component-model.bytecodealliance.org/language-support.html)
- [C and C++: `wit-bindgen`](https://github.com/bytecodealliance/wit-bindgen)
- [Go: `go-modules`](https://github.com/bytecodealliance/go-modules)
- [Python: `componentize-py`](https://github.com/bytecodealliance/componentize-py)
- [JavaScript and TypeScript: `jco`](https://github.com/bytecodealliance/jco)

[design]: ../../specs/2026-11-26-nle-plugin-architecture-design.md
