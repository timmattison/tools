# Write a filter plugin for nle

A plugin is a folder with two files: a manifest, `plugin.json`, and a WASM
component. This guide tells you how to build, test, and install a filter plugin
in Rust.

**The plugin API has the version 0.1.0.** Below 1.0.0, a new version of the API
can break your plugin. The editor refuses a plugin that it cannot run, and the
error names both versions.

## Select the form

A filter plugin has one of three forms. The `type` of the manifest names the
form.

| Your filter | `type` | Trait and macro | Example |
| --- | --- | --- | --- |
| moves the events that it gets, and keeps their number | `filter` | `Filter`, `export_filter!` | [`nle-example-filter`](../nle-example-filter) |
| changes, adds, or removes events, and moves nothing | `in-place-filter` | `InPlaceFilter`, `export_in_place_filter!` | [`nle-example-in-place-filter`](../nle-example-in-place-filter) |
| changes the length of its region, for example its speed or a pause | `span-filter` | `SpanFilter`, `export_span_filter!` | [`nle-example-span-filter`](../nle-example-span-filter) |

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

3. Write the filter in `src/lib.rs`. Implement the trait of your form, and give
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

### The options

The manifest declares each option of the plugin, with its type, its default,
and its label:

```json
"options": {
  "seconds": { "type": "number", "default": 0.1, "min": 0.01, "label": "Grid step (seconds)" }
}
```

The editor draws one widget for each option in its **Plugin Filters** panel, in
the order of the manifest, with the `label` and the `help` text. The type and
the extra fields select the widget:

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

**Put the work of the filter in a function with no WASM in it.** `cargo test`
then runs its unit tests on your machine, with no component. Each of the three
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

Make the folder, and then run the test:

```sh
mkdir -p dist/hide-input
cp plugin.json dist/hide-input/
cp target/wasm32-wasip2/release/hide_input.wasm dist/hide-input/plugin.wasm
cargo test
```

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

A project names the filter by the kind `plugin:<name>`, for example
`plugin:hide-input`.

Then start the editor again, because it does not watch the directory.
The **Plugins** section of the properties panel shows each plugin that loaded,
and each folder that did not load with the reason. The editor ignores a folder
whose name starts with `.`. Two folders with the same `name` in `plugin.json` do
not load.

To use the plugin, open a recording and select the plugin in the **Plugin
Filters** panel. Then set its options and click **Add Filter**. The editor runs
the plugin at once. When the plugin answers an error, the error banner shows it,
and the project does not change.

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
| Time | 5 minutes | It stops a call that spends its time in the functions of WASI. |

A call that passes a limit fails the render. The error names the plugin, its
version, and the limit. An `Err` answer and a panic also fail the render. The
editor shows the text of an `Err` answer to the user, thus write in it what the
user can do. The text can have more than one line. The editor shows its first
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
for the world `filter-plugin`, `in-place-filter-plugin`, or
`span-filter-plugin` of the files in [`wit/`](wit). These projects have the
tools, and nobody did a test of a plugin in these languages:

- [All languages of the component model](https://component-model.bytecodealliance.org/language-support.html)
- [C and C++: `wit-bindgen`](https://github.com/bytecodealliance/wit-bindgen)
- [Go: `go-modules`](https://github.com/bytecodealliance/go-modules)
- [Python: `componentize-py`](https://github.com/bytecodealliance/componentize-py)
- [JavaScript and TypeScript: `jco`](https://github.com/bytecodealliance/jco)

[design]: ../../specs/2026-11-26-nle-plugin-architecture-design.md
