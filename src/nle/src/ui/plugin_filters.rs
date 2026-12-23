//! The Plugin Filters panel of the properties panel. Issue #810.
//!
//! The panel draws one widget for each option that the manifest of a plugin
//! declares, thus a plugin gives no interface of its own.

use dioxus::prelude::*;
use nle_plugins::{DeclaredOption, OptionType};
use serde_json::Value;

use super::history::keep_keys_in_field;
use super::plugins::Plugins;
use super::{Document, END_LABEL, REGION_HINT, START_LABEL};

/// The heading of the panel.
const PLUGIN_FILTERS_HEADING: &str = "Plugin Filters";
/// The label of the menu of the plugins.
const PLUGIN_LABEL: &str = "Plugin";
/// The text of the button that adds a filter.
const ADD_LABEL: &str = "Add Filter";
/// The step of a field that takes each number.
const ANY_STEP: &str = "any";

/// The text that the widget of an option of the type `option_type` shows for
/// `value`.
fn text_of(option_type: &OptionType, value: &Value) -> String {
    match (option_type, value) {
        (_, Value::String(text)) => text.clone(),
        // JSON writes 1.0 for a whole number, and a person writes 1.
        (OptionType::Number { .. }, Value::Number(number)) => number
            .as_f64()
            .map_or_else(|| number.to_string(), |number| number.to_string()),
        _ => value.to_string(),
    }
}

/// The Plugin Filters panel. `on_result` gets the outcome of each edit.
#[component]
pub(super) fn PluginFiltersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let manifests = plugins.manifests();
    let Some(manifest) = manifests.first() else {
        return rsx! {};
    };
    rsx! {
        div { class: "edit-panel",
            h3 { {PLUGIN_FILTERS_HEADING} }
            p { class: "edit-hint", {REGION_HINT} }
            label { class: "edit-field",
                {PLUGIN_LABEL}
                select {
                    for name in manifests.iter().map(|manifest| manifest.name().as_str()) {
                        option {
                            key: "{name}",
                            value: name,
                            selected: name == manifest.name().as_str(),
                            {name}
                        }
                    }
                }
            }
            for label in [START_LABEL, END_LABEL] {
                label { class: "edit-field", key: "{label}",
                    {label}
                    input {
                        r#type: "number",
                        step: ANY_STEP,
                        min: "0",
                        value: "",
                        onkeydown: keep_keys_in_field,
                    }
                }
            }
            for option in manifest.options() {
                // The name is in the key, thus a different plugin gets new
                // widgets, and no widget keeps the limits of an old one.
                div { key: "{manifest.name()}/{option.key()}", {option_field(option)} }
            }
            button { {ADD_LABEL} }
        }
    }
}

/// The widget of `option` with its label, and its help text.
fn option_field(option: &DeclaredOption) -> Element {
    let text = text_of(
        option.option_type(),
        &Value::from(option.default_value().clone()),
    );
    rsx! {
        label { class: "edit-field",
            {option.label()}
            {widget(option.option_type(), &text)}
        }
        if let Some(help) = option.help() {
            p { class: "edit-hint plugin-text", {help} }
        }
    }
}

/// The widget of an option of the type `option_type` that shows `text`, by the
/// table of the options of the design.
fn widget(option_type: &OptionType, text: &str) -> Element {
    // The webview limits the value of a slider to the limits that it knows,
    // thus each `value` comes after them.
    match option_type {
        &OptionType::Number {
            min: Some(min),
            max: Some(max),
            step,
        } => rsx! {
            input {
                r#type: "range",
                step: step_text(step),
                min: "{min}",
                max: "{max}",
                value: "{text}",
            }
            span { class: "plugin-option-value", {text} }
        },
        &OptionType::Number { min, max, step } => {
            number_field(text, step_text(step), limit_text(min), limit_text(max))
        }
        &OptionType::Integer { min, max } => {
            number_field(text, "1".to_owned(), limit_text(min), limit_text(max))
        }
        OptionType::Boolean => rsx! {
            input { r#type: "checkbox", checked: text == true.to_string() }
        },
        // The attribute `maxlength` counts UTF-16 units, but `max_length` counts
        // characters. Thus the field takes each text, and the check refuses it.
        OptionType::String { .. } => rsx! {
            input { r#type: "text", value: "{text}", onkeydown: keep_keys_in_field }
        },
        OptionType::Enum { values } => rsx! {
            select {
                for value in values {
                    option { key: "{value}", value: "{value}", selected: value == text, {value.as_str()} }
                }
            }
        },
    }
}

/// A number field that shows `text`. The webview steps the value by `step` from
/// `min` to `max`, but a person can type each number.
fn number_field(text: &str, step: String, min: Option<String>, max: Option<String>) -> Element {
    rsx! {
        input {
            r#type: "number",
            step,
            min,
            max,
            value: "{text}",
            onkeydown: keep_keys_in_field,
        }
    }
}

/// The step of the widget of a `number` option.
fn step_text(step: Option<f64>) -> String {
    step.map_or_else(|| ANY_STEP.to_owned(), |step| step.to_string())
}

/// The text of a limit, when the option has it.
fn limit_text(limit: Option<impl ToString>) -> Option<String> {
    limit.map(|limit| limit.to_string())
}
