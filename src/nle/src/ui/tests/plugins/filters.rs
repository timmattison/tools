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
