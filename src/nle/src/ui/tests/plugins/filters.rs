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

/// The markup below the field with the text `label`: its help text and its
/// problem. It ends at the next field or at the first button.
fn below_field(page: &str, label: &str) -> String {
    let panel = panel(page);
    let (_, field) = panel
        .split_once(&format!("<label class=\"edit-field\">{label}"))
        .unwrap_or_else(|| panic!("no field {label} in {panel}"));
    let (_, below) = field.split_once("</label>").expect("the end of the label");
    below.split("<label").next().unwrap_or_default().to_owned()
}

#[tokio::test]
async fn each_option_type_shows_its_widget_with_its_label_and_its_help() {
    let window = open_with_plugins(&home_with(&widgets_manifest())).await;
    let page = window.html();
    for (label, widget) in [
        ("Argument", "<input type=\"text\" value=\"\" aria-invalid=false/>"),
        (
            "Count",
            "<input type=\"number\" step=\"1\" min=\"1\" max=\"10\" value=\"3\" aria-invalid=false/>",
        ),
        (
            "Level",
            "<input type=\"range\" step=\"0.5\" min=\"0\" max=\"100\" value=\"50\" aria-invalid=false/>\
             <span class=\"plugin-option-value\">50</span>",
        ),
        ("Loud", "<input type=\"checkbox\" checked=true aria-invalid=false/>"),
        (
            "Mode",
            "<select aria-invalid=false><option value=\"fast\" selected=true>fast</option>\
             <option value=\"slow\">slow</option></select>",
        ),
        ("Probe", "<input type=\"text\" value=\"echo\" aria-invalid=false/>"),
        (
            "Rate",
            "<input type=\"number\" step=\"any\" min=\"0.5\" value=\"1.5\" aria-invalid=false/>",
        ),
    ] {
        assert_eq!(field(&page, label), widget, "{label}");
        let below = below_field(&page, label);
        assert_eq!(below.contains(PROBE_HELP), label == "Probe", "{label}: {below}");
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

/// A test root that shows the banner and the Plugin Filters panel of a document,
/// and `LOADING` while the plugins load.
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
        if plugins.is_loading() {
            p { {LOADING} }
        }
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
    /// The Add Filter button, when a plugin loaded. The Save Filter button is
    /// the same element.
    submit: Option<ElementId>,
}

impl Panel {
    /// The panel of a project with no filter, after the load of the plugins of
    /// `home`.
    async fn open(home: &Home) -> Self {
        let input = FiltersInput {
            store: home.store(),
            loaded: Rc::default(),
        };
        let dom = VirtualDom::new(filters_root).with_root_context(input.clone());
        let mut window = Window::of(dom);
        window.plugins_loaded().await;
        Self {
            submit: window.newest.first().copied(),
            window,
            loaded: input.loaded.take().expect("the root stored its signal"),
        }
    }

    /// The panel of a project with `filters`, after the load of the plugins of
    /// `home`. The filters need no plugin.
    async fn with_filters(home: &Home, filters: Vec<AppliedFilter>) -> Self {
        let mut panel = Self::open(home).await;
        let edits = filters.into_iter().enumerate();
        panel.apply(edits.map(|(index, filter)| Edit::AddFilter { index, filter }));
        panel
    }

    /// Clicks Add Filter or Save Filter.
    fn submit(&mut self) {
        self.window.click(self.submit.expect("a plugin loaded"));
    }

    /// The problem under the widget of the option `label`, or `None`.
    fn problem(&self, label: &str) -> Option<String> {
        let page = self.window.html();
        let widget = field(&page, label);
        let problem = below_field(&page, label)
            .split_once("<p class=\"plugin-failure plugin-text\">")
            .map(|(_, problem)| text_between(problem, "", "</p>"));
        assert_eq!(
            widget.contains(" aria-invalid=true"),
            problem.is_some(),
            "{widget}"
        );
        problem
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

    /// The texts of the rows of the filters.
    fn rows(&self) -> Vec<String> {
        self.window
            .html()
            .split("<div class=\"edit-row\"><span class=\"plugin-text\">")
            .skip(1)
            .map(|row| text_between(row, "", "</span>"))
            .collect()
    }

    /// The Edit button and the Remove button of each row that the newest render
    /// made. A row makes its Remove button first, because Edit is conditional.
    fn row_buttons(&self) -> Vec<(ElementId, ElementId)> {
        let buttons = &self.window.newest;
        assert_eq!(buttons.len(), 2 * self.rows().len(), "{buttons:?}");
        let rows = buttons.as_chunks().0.iter();
        rows.map(|&[remove, edit]| (edit, remove)).collect()
    }

    /// The value of the input of the field with the text `label`.
    fn value(&self, label: &str) -> String {
        text_between(&field(&self.window.html(), label), " value=\"", "\"")
    }

    /// Whether the form changes a filter of the project. Else it adds one.
    fn is_in_edit(&self) -> bool {
        let page = self.window.html();
        let [add, save, cancel] =
            [">Add Filter<", ">Save Filter<", ">Cancel<"].map(|button| page.contains(button));
        assert_eq!([add, save], [!cancel, cancel], "{page}");
        cancel
    }

    /// Applies `edits` to the project, as a different panel does.
    fn apply(&mut self, edits: impl IntoIterator<Item = Edit>) {
        self.window.apply_edits(self.loaded, edits);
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
        self.window.make_step(self.loaded, step);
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
    panel.submit();
    assert_eq!(panel.banner(), "");
    let defaults = plugin_filter(WIDGETS, default_options());
    assert_eq!(panel.filters(), std::slice::from_ref(&defaults));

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
    panel.submit();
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

/// The values obey their rules, but the plugin answers an error for them.
#[tokio::test]
async fn an_edit_that_the_plugin_refuses_changes_nothing_and_keeps_the_form() {
    let mut panel = panel_in_edit().await;
    panel.set("Probe", "error");
    panel.set("Argument", "no 日本語 🎉");
    panel.submit();
    let banner = panel.banner();
    let start = "Failed to change the plugin filter: ";
    assert!(banner.starts_with(start), "{banner}");
    assert!(banner.contains("no 日本語 🎉"), "{banner}");
    assert_eq!(panel.filters(), [built_in_filter(), changed_filter()]);
    assert!(panel.is_in_edit());
    assert_eq!(panel.value("Probe"), "error");
    assert_eq!(panel.value("Argument"), "no 日本語 🎉");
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

#[tokio::test]
async fn a_value_that_breaks_its_rule_shows_its_problem_and_adds_nothing() {
    let mut panel = Panel::open(&home_with(&widgets_manifest())).await;
    let labels = [
        "Argument", "Count", "Level", "Loud", "Mode", "Probe", "Rate",
    ];
    for label in labels {
        assert_eq!(panel.problem(label), None, "{label}");
    }
    for (label, bad, problem, good) in [
        (
            "Count",
            "11",
            "is 11, which is above the maximum 10. Write 10 or a smaller number.",
            "10",
        ),
        (
            "Count",
            "0",
            "is 0, which is below the minimum 1. Write 1 or a larger number.",
            "1",
        ),
        (
            "Count",
            "2.5",
            "is a number, but not a plain integer in the range.",
            "2",
        ),
        ("Count", "", "is not a number. Write a number.", "3"),
        (
            "Level",
            "100.5",
            "is 100.5, which is above the maximum 100.",
            "100",
        ),
        (
            "Mode",
            "turbo",
            "is not a permitted value. Write one of",
            "slow",
        ),
        (
            "Probe",
            "日本語 🎉🎉",
            "has a length of 6. Write at most 5 characters.",
            "echo",
        ),
        (
            "Rate",
            "0.4",
            "is 0.4, which is below the minimum 0.5.",
            "0.5",
        ),
        ("Rate", "fast", "is not a number. Write a number.", "1"),
        ("Rate", "inf", "is not a number. Write a number.", "1"),
        ("Rate", "1e999", "is not a number. Write a number.", "1"),
    ] {
        let case = format!("{label} {bad:?}");
        panel.set(label, bad);
        let shown = panel.problem(label).unwrap_or_else(|| panic!("{case}"));
        assert!(
            shown.starts_with(&format!("The value {problem}")),
            "{case}: {shown}"
        );
        for other in labels.into_iter().filter(|other| *other != label) {
            assert_eq!(panel.problem(other), None, "{case}: {other}");
        }

        panel.submit();
        assert_eq!(panel.filters(), [], "{case}");
        let banner = panel.banner();
        let start = format!("Failed to add the plugin filter: the value of `{label}` {problem}");
        assert!(banner.starts_with(&start), "{case}: {banner}");

        panel.set(label, good);
        assert_eq!(panel.problem(label), None, "{label} {good:?}");
    }
    panel.submit();
    assert_eq!(panel.banner(), "");
    assert_eq!(panel.filters().len(), 1);
}

#[tokio::test]
async fn the_menu_selects_the_plugin_and_shows_its_widgets() {
    let home = home_with(&widgets_manifest());
    install_in(SPAN_FORM, &home.plugins().join("dilation"));
    let mut panel = Panel::open(&home).await;
    let menu = |selected: &str| {
        let options = [WIDGETS, "time-dilation"]
            .map(|name| menu_option(name, name, name == selected))
            .concat();
        format!("<select>{options}</select>")
    };
    assert_eq!(field(&panel.window.html(), "Plugin"), menu(WIDGETS));
    panel.set("Count", "11");
    panel.set("Start (s)", "0");
    panel.set("End (s)", "10");

    panel.set("Plugin", "time-dilation");
    let page = panel.window.html();
    assert_eq!(field(&page, "Plugin"), menu("time-dilation"));
    assert!(!page.contains(">Count<"), "{page}");
    assert!(page.contains("2 plays the region twice as fast"), "{page}");
    let [speed] = panel.window.newest_listeners_of("input")[..] else {
        panic!("the plugin has one option");
    };
    panel.window.type_into(speed, "2");
    panel.submit();
    assert_eq!(panel.banner(), "");
    let region = FilterRegion::Range {
        start: Seconds::ZERO,
        end: Seconds::new(10.0).expect("a time"),
    };
    let dilation = AppliedFilter {
        region,
        ..plugin_filter("time-dilation", FilterOptions::new().with("speed", 2.0))
    };
    assert_eq!(panel.filters(), [dilation]);

    // A different plugin can have an option with the same key, thus no text of
    // an option goes from one plugin to the other.
    panel.set("Plugin", WIDGETS);
    assert_eq!(panel.problem("Count"), None);
    let count = field(&panel.window.html(), "Count");
    assert!(count.contains("value=\"3\""), "{count}");
}

/// The options of a filter that differs from the defaults of `widgets` in each
/// option but `probe`.
fn changed_options() -> FilterOptions {
    default_options()
        .with("argument", "日本語 🎉")
        .with("count", 7)
        .with("level", 12.5)
        .with("loud", false)
        .with("mode", "slow")
        .with("rate", 2.0)
}

#[tokio::test]
async fn each_plugin_filter_has_a_row_and_remove_takes_it_away() {
    let home = home_with(&widgets_manifest());
    let filters = vec![
        plugin_filter(WIDGETS, default_options()),
        built_in_filter(),
        changed_filter(),
    ];
    let mut panel = Panel::with_filters(&home, filters.clone()).await;
    let first = "widgets: the whole timeline";
    let second = "widgets: 1.5 s to 20 s, Argument \u{201c}日本語 🎉\u{201d}, Count 7, \
                  Level 12.5, Loud false, Mode slow, Rate 2";
    assert_eq!(panel.rows(), [first, second]);

    let [_, (_, remove)] = panel.row_buttons()[..] else {
        panic!("the panel has two rows");
    };
    panel.window.click(remove);
    assert_eq!(panel.banner(), "");
    assert_eq!(panel.rows(), [first]);
    assert_eq!(panel.filters(), filters[..2]);

    panel.step(HistoryStep::Undo);
    assert_eq!(panel.rows(), [first, second]);
    assert_eq!(panel.filters(), filters);
    panel.step(HistoryStep::Redo);
    assert_eq!(panel.filters(), filters[..2]);
}

/// The time dilation filter of the editor on the whole timeline. It is no
/// plugin filter.
fn built_in_filter() -> AppliedFilter {
    crate::filters::time_dilation::applied(FilterRegion::All, Speed::new(2.0).expect("a speed"))
}

/// A `widgets` filter from 1.5 s to 20 s with `changed_options`.
fn changed_filter() -> AppliedFilter {
    AppliedFilter {
        region: FilterRegion::Range {
            start: Seconds::new(1.5).expect("a time"),
            end: Seconds::new(20.0).expect("a time"),
        },
        ..plugin_filter(WIDGETS, changed_options())
    }
}

/// The panel of a project with a built-in filter and `changed_filter`, after a
/// click on the Edit button of the one row.
async fn panel_in_edit() -> Panel {
    let filters = vec![built_in_filter(), changed_filter()];
    let mut panel = Panel::with_filters(&home_with(&widgets_manifest()), filters).await;
    assert!(!panel.is_in_edit());
    let [(edit, _)] = panel.row_buttons()[..] else {
        panic!("the panel has one row");
    };
    panel.window.click(edit);
    assert!(panel.is_in_edit());
    panel
}

#[tokio::test]
async fn save_filter_changes_the_options_of_a_filter_as_one_undo_step() {
    let mut panel = panel_in_edit().await;
    let page = panel.window.html();
    for (label, text) in [
        ("Start (s)", "1.5"),
        ("End (s)", "20"),
        ("Argument", "日本語 🎉"),
        ("Count", "7"),
        ("Level", "12.5"),
        ("Probe", "echo"),
        ("Rate", "2"),
    ] {
        assert_eq!(panel.value(label), text, "{label}");
    }
    assert!(!field(&page, "Loud").contains("checked"), "{page}");
    let slow = menu_option("slow", "slow", true);
    assert!(field(&page, "Mode").contains(&slow), "{page}");
    // A different plugin is a different filter, thus the menu is off.
    let menu = field(&page, "Plugin");
    assert!(menu.starts_with("<select disabled=true>"), "{menu}");

    panel.set("Count", "11");
    panel.submit();
    let banner = panel.banner();
    let start = "Failed to change the plugin filter: the value of `Count` is 11, which is above";
    assert!(banner.starts_with(start), "{banner}");
    assert_eq!(panel.filters(), [built_in_filter(), changed_filter()]);
    assert!(panel.is_in_edit());

    panel.set("Count", "8");
    panel.submit();
    assert_eq!(panel.banner(), "");
    let saved = AppliedFilter {
        options: changed_options().with("count", 8),
        ..changed_filter()
    };
    assert_eq!(panel.filters(), [built_in_filter(), saved.clone()]);
    assert!(!panel.is_in_edit());
    assert_eq!(panel.value("Count"), "3");
    assert_eq!(panel.value("Start (s)"), "");

    panel.step(HistoryStep::Undo);
    assert_eq!(panel.filters(), [built_in_filter(), changed_filter()]);
    panel.step(HistoryStep::Redo);
    assert_eq!(panel.filters(), [built_in_filter(), saved]);
}

#[tokio::test]
async fn cancel_ends_the_edit_and_changes_nothing() {
    let mut panel = panel_in_edit().await;
    panel.set("Count", "9");
    // The render that showed the filter in the form made only Cancel.
    let [cancel] = panel.window.newest[..] else {
        panic!("the edit made one button");
    };
    panel.window.click(cancel);
    assert!(!panel.is_in_edit());
    assert_eq!(panel.value("Count"), "3");
    assert_eq!(panel.filters(), [built_in_filter(), changed_filter()]);
}

#[tokio::test]
async fn an_edit_stays_with_its_filter_when_a_different_edit_moves_it() {
    let mut panel = panel_in_edit().await;
    panel.set("Count", "9");
    panel.apply([Edit::RemoveFilter { index: 0 }]);
    assert!(panel.is_in_edit());
    assert_eq!(panel.value("Count"), "9");

    panel.submit();
    assert_eq!(panel.banner(), "");
    let saved = AppliedFilter {
        options: changed_options().with("count", 9),
        ..changed_filter()
    };
    assert_eq!(panel.filters(), [saved]);
}

#[tokio::test]
async fn save_filter_changes_the_filter_in_edit_and_not_an_equal_one() {
    let filters = vec![changed_filter(), changed_filter()];
    let mut panel = Panel::with_filters(&home_with(&widgets_manifest()), filters).await;
    let (edit, _) = panel.row_buttons()[1];
    panel.window.click(edit);
    panel.set("Count", "8");
    panel.submit();
    let saved = AppliedFilter {
        options: changed_options().with("count", 8),
        ..changed_filter()
    };
    assert_eq!(panel.filters(), [changed_filter(), saved]);
}

#[tokio::test]
async fn an_edit_ends_when_the_project_does_not_hold_its_filter() {
    let mut panel = panel_in_edit().await;
    panel.set("Count", "9");
    panel.apply([Edit::ReplaceFilter {
        index: 1,
        filter: plugin_filter(WIDGETS, default_options()),
    }]);
    assert!(!panel.is_in_edit());
    assert_eq!(panel.value("Count"), "3");

    // The undo gives the exact filter back, and the edit with it.
    panel.step(HistoryStep::Undo);
    assert!(panel.is_in_edit());
    assert_eq!(panel.value("Count"), "9");
}

/// Each added filter is equal to the filter that was in edit before the undo.
#[tokio::test]
async fn an_add_filter_does_not_bring_an_ended_edit_back() {
    let mut panel = Panel::open(&home_with(&widgets_manifest())).await;
    panel.submit();
    let (edit, _) = panel.row_buttons()[0];
    panel.window.click(edit);
    panel.set("Count", "9");
    panel.step(HistoryStep::Undo);
    for added in 1..=2 {
        panel.submit();
        assert!(!panel.is_in_edit());
        assert_eq!(panel.filters().len(), added);
    }
}

#[tokio::test]
async fn a_remove_of_the_filter_in_edit_ends_the_edit() {
    // The second filter is equal, but it is not the filter in edit.
    let filters = vec![changed_filter(), changed_filter()];
    let mut panel = Panel::with_filters(&home_with(&widgets_manifest()), filters).await;
    let [(edit, remove), _] = panel.row_buttons()[..] else {
        panic!("the panel has two rows");
    };
    panel.window.click(edit);
    assert!(panel.is_in_edit());
    panel.window.click(remove);
    assert_eq!(panel.filters(), [changed_filter()]);
    assert!(!panel.is_in_edit());
}

#[tokio::test]
async fn a_remove_of_a_different_filter_keeps_the_edit() {
    let filters = vec![plugin_filter(WIDGETS, default_options()), changed_filter()];
    let mut panel = Panel::with_filters(&home_with(&widgets_manifest()), filters).await;
    let [(_, remove), (edit, _)] = panel.row_buttons()[..] else {
        panic!("the panel has two rows");
    };
    panel.window.click(edit);
    panel.set("Count", "9");
    panel.window.click(remove);
    assert!(panel.is_in_edit());
    panel.submit();
    let saved = AppliedFilter {
        options: changed_options().with("count", 9),
        ..changed_filter()
    };
    assert_eq!(panel.filters(), [saved]);
}

/// The Remove moves the filter in edit one place to the start. An equal filter
/// then has its old index.
#[tokio::test]
async fn a_remove_before_the_filter_in_edit_keeps_the_edit_on_it() {
    let filters = vec![
        plugin_filter(WIDGETS, default_options()),
        changed_filter(),
        changed_filter(),
    ];
    let mut panel = Panel::with_filters(&home_with(&widgets_manifest()), filters).await;
    let [(_, remove), (edit, _), _] = panel.row_buttons()[..] else {
        panic!("the panel has three rows");
    };
    panel.window.click(edit);
    panel.set("Count", "9");
    panel.window.click(remove);
    assert!(panel.is_in_edit());
    panel.submit();
    assert_eq!(panel.banner(), "");
    let saved = AppliedFilter {
        options: changed_options().with("count", 9),
        ..changed_filter()
    };
    assert_eq!(panel.filters(), [saved, changed_filter()]);
}

/// A person removes the filters of absent plugins one at a time, thus a Remove
/// applies also when the project does not render after it.
#[tokio::test]
async fn a_filter_with_no_loaded_plugin_has_a_row_with_only_remove() {
    let filters = vec![
        plugin_filter("gone", FilterOptions::new().with("speed", 2)),
        plugin_filter("空", FilterOptions::new()),
    ];
    let mut panel = Panel::with_filters(&Home::new(&[]), filters).await;
    assert_eq!(
        panel.rows(),
        ["gone", "空"].map(|name| format!("{name}: the whole timeline, the plugin is not loaded"))
    );
    let page = panel.window.html();
    assert!(!page.contains(">Add Filter<"), "{page}");
    let [remove, _] = panel.window.newest[..] else {
        panic!("each row has one button: {page}");
    };
    // The next row takes the place of a removed row, and its button too.
    for left in [1, 0] {
        panel.window.click(remove);
        assert_eq!(panel.banner(), "");
        assert_eq!(panel.filters().len(), left);
    }
    // With no plugin and no filter of a plugin, there is no panel.
    let page = panel.window.html();
    assert!(!page.contains(HEADING), "{page}");
}

/// A new version of a plugin can refuse the values of an old project.
#[tokio::test]
async fn a_row_and_an_edit_show_each_value_of_the_project_that_breaks_its_rule() {
    let broken = FilterOptions::new()
        .with("argument", 5)
        .with("count", 3.0)
        .with("level", "high")
        .with("loud", "true")
        .with("mode", "turbo")
        .with("old", "a key that the plugin does not declare")
        .with("rate", 0.25);
    let filters = vec![plugin_filter(WIDGETS, broken.clone())];
    let mut panel = Panel::with_filters(&home_with(&widgets_manifest()), filters).await;
    let row = "widgets: the whole timeline, Argument 5, Count 3.0, Level high, Loud true, \
               Mode turbo, Rate 0.25";
    assert_eq!(panel.rows(), [row]);
    let [(edit, _)] = panel.row_buttons()[..] else {
        panic!("the panel has one row");
    };
    panel.window.click(edit);
    for (label, problem) in [
        ("Argument", "is a number. Write a string."),
        (
            "Count",
            "is a number, but not a plain integer in the range.",
        ),
        ("Level", "is a string. Write a number."),
        ("Loud", "is a string. Write `true` or `false`."),
        ("Mode", "is not a permitted value."),
        ("Rate", "is 0.25, which is below the minimum 0.5."),
    ] {
        let shown = panel.problem(label).unwrap_or_else(|| panic!("{label}"));
        assert!(
            shown.starts_with(&format!("The value {problem}")),
            "{label}: {shown}"
        );
    }
    // The project does not set `probe`, thus its widget shows the default.
    assert_eq!(panel.problem("Probe"), None);
    assert_eq!(panel.value("Probe"), "echo");
    // A menu that shows "fast" for "turbo" sends no event when a person selects
    // "fast". Thus the menu shows the value of the project.
    let mode = field(&panel.window.html(), "Mode");
    assert!(
        mode.contains("<option value=\"turbo\" disabled=true selected=true>turbo</option>"),
        "{mode}"
    );

    panel.submit();
    let banner = panel.banner();
    assert!(
        banner.contains("the value of `Argument` is a number"),
        "{banner}"
    );
    assert_eq!(panel.filters(), [plugin_filter(WIDGETS, broken)]);

    for (label, text) in [
        ("Argument", ""),
        ("Count", "3"),
        ("Level", "50"),
        ("Loud", "true"),
        ("Mode", "fast"),
        ("Rate", "1.5"),
    ] {
        panel.set(label, text);
    }
    let mode = field(&panel.window.html(), "Mode");
    assert!(!mode.contains("turbo"), "{mode}");
    panel.submit();
    assert_eq!(panel.banner(), "");
    // The new options hold only the keys that the plugin declares.
    assert_eq!(panel.filters(), [plugin_filter(WIDGETS, default_options())]);
}
