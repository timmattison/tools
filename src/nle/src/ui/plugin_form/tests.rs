//! Tests of the form. The tests of the panels are in `ui/tests/plugins/`.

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
    let item = typed.item(PluginList::Filters, &manifest("first"));
    let items = [item.expect("a filter")];
    let in_edit = Form::of_item("first", 0, items[0].clone());
    let both = ["second", "first"].map(manifest);
    for form in [typed, in_edit] {
        assert_eq!(form.for_project(&items, &both), form);
        assert_eq!(form.for_project(&items, &both[..1]), Form::default());
        // No plugin is there during a load.
        assert_eq!(form.for_project(&items, &[]), Form::default());
    }
}

#[test]
fn an_index_changes_only_when_its_item_moves_or_a_move_crosses_it() {
    let cases = [
        ("the item itself moves up", (2, 2, 1), 1),
        ("the item itself moves down", (2, 2, 3), 3),
        ("an item above moves down to the index", (2, 1, 2), 1),
        ("an item below moves up to the index", (1, 2, 1), 2),
        ("an item above moves down and stays above", (3, 0, 1), 3),
        ("an item above moves up", (3, 1, 0), 3),
        ("an item below moves up and stays below", (0, 2, 1), 0),
        ("an item below moves down", (0, 1, 2), 0),
    ];
    for (name, (index, from, to), expected) in cases {
        assert_eq!(index_after_move(index, from, to), expected, "{name}");
    }
}
