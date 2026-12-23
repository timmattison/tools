//! Tests of the Plugin Filters panel. The plugins are real components, thus an
//! edit that applies also renders.

use nle_plugins::Manifest;
use serde_json::{json, Value};

use super::*;

/// The name of the plugin with one option for each widget.
const WIDGETS: &str = "widgets";
/// The heading of the panel.
const HEADING: &str = "<h3>Plugin Filters</h3>";
/// The help text of the option `probe`.
const PROBE_HELP: &str = "What the plugin does. 日本語 🎉";

/// The manifest of the plugin `widgets`: the component of the conformance
/// plugin, with one option for each widget. The component reads only `probe`
/// and `argument`.
fn widgets_manifest() -> Value {
    json!({
        "name": WIDGETS,
        "version": "1.2.3",
        "type": "span-filter",
        "description": "One option for each widget",
        "entry": "./plugin.wasm",
        "options": {
            "argument": { "type": "string", "default": "", "label": "Argument" },
            "count": { "type": "integer", "default": 3, "min": 1, "max": 10, "label": "Count" },
            "level": {
                "type": "number", "default": 50, "min": 0, "max": 100, "step": 0.5,
                "label": "Level"
            },
            "loud": { "type": "boolean", "default": true, "label": "Loud" },
            "mode": {
                "type": "enum", "values": ["fast", "slow"], "default": "fast", "label": "Mode"
            },
            "probe": {
                "type": "string", "default": "echo", "max_length": 5, "label": "Probe",
                "help": PROBE_HELP
            },
            "rate": { "type": "number", "default": 1.5, "min": 0.5, "label": "Rate" }
        }
    })
}

/// A home whose one plugin has the manifest `manifest` and the component of the
/// conformance plugin.
fn home_with(manifest: &Value) -> Home {
    let home = Home::new(&[("conformance", CONFORMANCE)]);
    let file = home.plugins().join("conformance").join(Manifest::FILE_NAME);
    fs::write(file, manifest.to_string()).expect("the manifest");
    home
}

/// The app with an open recording and with the plugins of `home`.
async fn open_with_plugins(home: &Home) -> Window {
    let mut window = window_with_recording(&fakes_with_recording().plugins(home.store())).await;
    window.plugins_loaded().await;
    window
}

/// The markup of the panel, from its heading to its first button.
fn panel(page: &str) -> String {
    text_between(page, HEADING, "<button")
}

/// The markup of the field with the text `label`, up to the end of its label.
fn field(page: &str, label: &str) -> String {
    text_between(
        &panel(page),
        &format!("<label class=\"edit-field\">{label}"),
        "</label>",
    )
}

#[tokio::test]
async fn each_option_type_shows_its_widget_with_its_label_and_its_help() {
    let window = open_with_plugins(&home_with(&widgets_manifest())).await;
    let page = window.html();
    for (label, widget) in [
        ("Argument", "<input type=\"text\" value=\"\"/>"),
        (
            "Count",
            "<input type=\"number\" step=\"1\" min=\"1\" max=\"10\" value=\"3\"/>",
        ),
        (
            "Level",
            "<input type=\"range\" step=\"0.5\" min=\"0\" max=\"100\" value=\"50\"/>\
             <span class=\"plugin-option-value\">50</span>",
        ),
        ("Loud", "<input type=\"checkbox\" checked=true/>"),
        (
            "Mode",
            "<select><option value=\"fast\" selected=true>fast</option>\
             <option value=\"slow\">slow</option></select>",
        ),
        ("Probe", "<input type=\"text\" value=\"echo\"/>"),
        (
            "Rate",
            "<input type=\"number\" step=\"any\" min=\"0.5\" value=\"1.5\"/>",
        ),
    ] {
        assert_eq!(field(&page, label), widget, "{label}");
    }
    // The menu of the plugins, Start, and End, and then one field for each
    // option.
    let panel = panel(&page);
    assert_eq!(panel.matches("<label").count(), 3 + 7, "{panel}");
    assert_eq!(panel.matches(PROBE_HELP).count(), 1, "{panel}");
}

/// The labels of the fields that send `input` events, in the order of their
/// creation. The checkbox of `Loud` sends `change` events.
const INPUTS: [&str; 9] = [
    "Plugin",
    "Start (s)",
    "End (s)",
    "Argument",
    "Count",
    "Level",
    "Mode",
    "Probe",
    "Rate",
];

/// What `filters_root` takes from the test, and gives back to it.
#[derive(Clone)]
struct FiltersInput {
    store: PluginStore,
    /// The document signal of the root.
    loaded: Rc<Cell<Option<Signal<Option<Document>>>>>,
}

/// A test root that shows the banner and the Plugin Filters panel of a document.
fn filters_root() -> Element {
    let input = use_context::<FiltersInput>();
    let loaded = use_signal(|| {
        Some(Document::open(fixture(), Arc::new(crate::filters::registry())).expect("a document"))
    });
    input.loaded.set(Some(loaded));
    let plugins = use_plugins(input.store, PluginLimits::default(), loaded);
    let mut banner = use_signal(|| None::<String>);
    rsx! {
        div { role: "alert", {banner().unwrap_or_default()} }
        PluginFiltersPanel {
            loaded,
            plugins,
            on_result: move |outcome: Result<(), String>| banner.set(outcome.err()),
        }
    }
}

/// The Plugin Filters panel of an open document, with the plugins of a home.
struct Panel {
    window: Window,
    loaded: Signal<Option<Document>>,
    /// The Add Filter button. A Save Filter button is the same element.
    add: ElementId,
}

impl Panel {
    /// The panel after the load of the plugins of `home`.
    async fn open(home: &Home) -> Self {
        let input = FiltersInput {
            store: home.store(),
            loaded: Rc::default(),
        };
        let dom = VirtualDom::new(filters_root).with_root_context(input.clone());
        let mut window = Window::of(dom);
        window.settle().await;
        assert!(window.html().contains(HEADING), "{}", window.html());
        Self {
            add: window.newest[0],
            window,
            loaded: input.loaded.take().expect("the root stored its signal"),
        }
    }

    /// Types or chooses `text` in the field with the text `label`.
    fn set(&mut self, label: &str, text: &str) {
        let place = INPUTS.iter().position(|input| *input == label);
        match place {
            Some(place) => {
                let field = self.window.listeners["input"][place];
                self.window.type_into(field, text);
            }
            None => {
                let checkbox = self.window.listeners["change"][0];
                self.window.choose(checkbox, text);
            }
        }
    }

    /// The filters of the project.
    fn filters(&self) -> Vec<AppliedFilter> {
        self.window.dom.in_runtime(|| {
            let document = self.loaded.peek();
            let open = document.as_ref().expect("a document");
            open.editor.project().filters.clone()
        })
    }

    /// Makes one step of the undo history, as the Undo button and the Redo
    /// button do.
    fn step(&mut self, step: HistoryStep) {
        let changed = self
            .window
            .dom
            .in_runtime(|| step_history(self.loaded, step));
        assert_eq!(changed, Ok(true), "{step:?}");
        self.window.render();
    }

    /// The text of the banner. It is empty after an edit that applied.
    fn banner(&self) -> String {
        text_between(&self.window.html(), "role=\"alert\">", "</div>")
    }
}

/// The options that the panel writes for the defaults of `widgets`.
fn default_options() -> FilterOptions {
    FilterOptions::new()
        .with("argument", "")
        .with("count", 3)
        .with("level", 50.0)
        .with("loud", true)
        .with("mode", "fast")
        .with("probe", "echo")
        .with("rate", 1.5)
}

#[tokio::test]
async fn add_filter_adds_the_values_of_the_widgets_as_one_undo_step() {
    let mut panel = Panel::open(&home_with(&widgets_manifest())).await;
    panel.window.click(panel.add);
    assert_eq!(panel.banner(), "");
    let defaults = plugin_filter(WIDGETS, default_options());
    assert_eq!(panel.filters(), [defaults.clone()]);

    for (label, text) in [
        ("Start (s)", "10"),
        ("End (s)", "20.5"),
        ("Argument", " 日本語 🎉 café "),
        ("Count", "7"),
        ("Level", "12.5"),
        ("Loud", "false"),
        ("Mode", "slow"),
        ("Rate", "2"),
    ] {
        panel.set(label, text);
    }
    panel.window.click(panel.add);
    assert_eq!(panel.banner(), "");
    let changed = AppliedFilter {
        region: FilterRegion::Range {
            start: Seconds::new(10.0).expect("a time"),
            end: Seconds::new(20.5).expect("a time"),
        },
        ..plugin_filter(
            WIDGETS,
            default_options()
                .with("argument", " 日本語 🎉 café ")
                .with("count", 7)
                .with("level", 12.5)
                .with("loud", false)
                .with("mode", "slow")
                .with("rate", 2.0),
        )
    };
    let both = [defaults.clone(), changed];
    assert_eq!(panel.filters(), both);

    panel.step(HistoryStep::Undo);
    assert_eq!(panel.filters(), [defaults]);
    panel.step(HistoryStep::Redo);
    assert_eq!(panel.filters(), both);
}

/// A number field sends each text that a person types. The field must keep
/// that text, because a "1.0" that becomes "1" stops the input of "1.05".
#[tokio::test]
async fn a_widget_keeps_the_text_that_a_person_typed() {
    let mut panel = Panel::open(&home_with(&widgets_manifest())).await;
    for (label, text) in [
        ("Rate", "1.0"),
        ("Count", "07"),
        ("Argument", " a "),
        ("Start (s)", "1.50"),
    ] {
        panel.set(label, text);
        let field = field(&panel.window.html(), label);
        assert!(field.contains(&format!("value=\"{text}\"")), "{field}");
    }
    panel.set("Level", "0.5");
    let level = field(&panel.window.html(), "Level");
    assert!(level.contains("value=\"0.5\""), "{level}");
    assert!(level.contains(">0.5</span>"), "{level}");
    panel.set("Loud", "false");
    let loud = field(&panel.window.html(), "Loud");
    assert!(!loud.contains("checked"), "{loud}");
    panel.set("Mode", "slow");
    let mode = field(&panel.window.html(), "Mode");
    assert!(
        mode.contains("<option value=\"slow\" selected=true>"),
        "{mode}"
    );
}
