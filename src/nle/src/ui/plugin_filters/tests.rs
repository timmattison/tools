//! Tests of the form of the Plugin Filters panel. The tests of the panel itself
//! are in `ui/tests/plugins/filters.rs`.

use super::*;

/// The manifest of the plugin `name` with the integer option `count`.
fn manifest(name: &str) -> Manifest {
    let text = serde_json::json!({
        "name": name,
        "version": "1.0.0",
        "type": "filter",
        "description": "A plugin for a test",
        "entry": "./plugin.wasm",
        "options": { "count": { "type": "integer", "default": 3, "label": "Count" } }
    });
    Manifest::parse(&text.to_string()).expect("a valid manifest")
}

/// New limits load the plugins again, and a plugin can fail at the new limits.
#[test]
fn a_form_whose_plugin_is_not_loaded_is_the_empty_form_until_the_plugin_loads() {
    let mut typed = Form {
        start: "1".to_owned(),
        end: "2".to_owned(),
        ..Form::default()
    };
    typed.type_option("first", "count", "5".to_owned());
    let filter = typed.filter(&manifest("first")).expect("a filter");
    let in_edit = Form::of_filter("first", 0, filter.clone());
    let [first, second] = ["first", "second"].map(manifest);
    for form in [typed, in_edit] {
        let shown = |manifests: &[Manifest]| form.for_project(&[filter.clone()], manifests);
        assert_eq!(shown(&[second.clone(), first.clone()]), form);
        assert_eq!(shown(&[second.clone()]), Form::default());
        // No plugin is there during a load.
        assert_eq!(shown(&[]), Form::default());
    }
}
