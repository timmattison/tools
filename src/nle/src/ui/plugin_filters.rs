//! The Plugin Filters panel of the properties panel. Issue #810.
//!
//! The panel draws one widget for each option that the manifest of a plugin
//! declares, thus a plugin gives no interface of its own.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use nle_plugins::{DeclaredOption, Manifest, OptionType, OptionValue};
use serde_json::Value;

use super::history::keep_keys_in_field;
use super::plugins::Plugins;
use super::{
    add_filter, chapters, region_from_fields, region_text, report, Document, END_LABEL,
    REGION_HINT, REMOVE_LABEL, START_LABEL,
};
use crate::editor::Edit;
use crate::plugins::directory::{kind, plugin_of};
use crate::types::{AppliedFilter, FilterOptions};

/// The heading of the panel.
const PLUGIN_FILTERS_HEADING: &str = "Plugin Filters";
/// The label of the menu of the plugins.
const PLUGIN_LABEL: &str = "Plugin";
/// The text of the button that adds a filter.
const ADD_LABEL: &str = "Add Filter";
/// The start of the message for a filter that the panel does not add.
const ADD_FAILED_PREFIX: &str = "Failed to add the plugin filter";
/// The start of the message for a filter that a Remove does not remove.
const REMOVE_FAILED_PREFIX: &str = "Failed to remove the plugin filter";
/// The problem of a text that is no number.
const NOT_A_NUMBER: &str = "is not a number. Write a number.";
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

/// The JSON value of the `text` in the widget of an option of the type
/// `option_type`, or the problem of a text that is no value of that type.
fn value_of(option_type: &OptionType, text: &str) -> Result<Value, String> {
    let number = || {
        text.trim()
            .parse::<f64>()
            .ok()
            .filter(|number| number.is_finite())
            .map(Value::from)
            .ok_or_else(|| NOT_A_NUMBER.to_owned())
    };
    match option_type {
        OptionType::Number { .. } => number(),
        OptionType::Integer { .. } => text
            .trim()
            .parse::<i64>()
            .map_or_else(|_| number(), |integer| Ok(integer.into())),
        OptionType::Boolean => Ok((text == true.to_string()).into()),
        OptionType::String { .. } | OptionType::Enum { .. } => Ok(text.into()),
    }
}

/// What a person typed and chose in the panel.
#[derive(Clone, Debug, Default, PartialEq)]
struct Form {
    /// The name of the plugin of the form. `None` is the first plugin, until a
    /// person chooses a plugin or types in the widget of an option.
    plugin: Option<String>,
    /// The start of the region. Empty with an empty end for the whole timeline.
    start: String,
    /// The end of the region.
    end: String,
    /// The text of each widget that a person changed, by the key of its option.
    /// It is the exact text, thus a "1.0" on the way to "1.05" stays.
    typed: BTreeMap<String, String>,
}

/// One option in the form: the text that its widget shows, and the value of
/// that text, or the reason why the option refuses it. The reason comes after a
/// subject, for example "the value".
struct Field {
    text: String,
    value: Result<Value, String>,
}

impl Form {
    /// The manifest of the plugin of the form.
    fn manifest<'m>(&self, manifests: &'m [Manifest]) -> Option<&'m Manifest> {
        match &self.plugin {
            Some(name) => manifests
                .iter()
                .find(|manifest| manifest.name().as_str() == name),
            None => manifests.first(),
        }
    }

    /// A person chose the plugin `name`. Its widgets start at its defaults,
    /// because the same key in a different plugin is a different option.
    fn choose_plugin(&mut self, name: String) {
        self.plugin = Some(name);
        self.typed.clear();
    }

    /// A person typed or chose `text` in the widget of the option `key` of the
    /// plugin `name`.
    fn type_option(&mut self, name: &str, key: &str, text: String) {
        self.plugin = Some(name.to_owned());
        self.typed.insert(key.to_owned(), text);
    }

    /// The text and the value of `option`. The check is the one that the host
    /// makes before each call, thus the panel refuses what the render refuses.
    fn field(&self, option: &DeclaredOption) -> Field {
        let option_type = option.option_type();
        let (text, value) = match self.typed.get(option.key().as_str()) {
            Some(text) => (text.clone(), value_of(option_type, text)),
            None => {
                let value = Value::from(option.default_value().clone());
                (text_of(option_type, &value), Ok(value))
            }
        };
        Field {
            text,
            value: value.and_then(|value| option.check(&value).map(|_| value)),
        }
    }

    /// The filter of the form for the plugin of `manifest`, or the reason why
    /// the fields do not make one. The filter sets each declared option, thus a
    /// new version of the plugin with a different default does not change it.
    fn filter(&self, manifest: &Manifest) -> Result<AppliedFilter, String> {
        let region = region_from_fields(&self.start, &self.end)?;
        let mut options = FilterOptions::new();
        for option in manifest.options() {
            let value = self
                .field(option)
                .value
                .map_err(|problem| format!("the value of `{}` {problem}", option.label()))?;
            options = options.with(option.key().as_str(), value);
        }
        Ok(AppliedFilter {
            kind: kind(manifest.name()),
            region,
            options,
        })
    }
}

/// One plugin filter of the project.
struct Row {
    /// The index of the filter in the project.
    index: usize,
    /// The name of the plugin, the region, and each option that is not the
    /// default.
    text: String,
}

/// One row for each plugin filter of the project. Filters of other kinds have
/// no row, but they keep their place in the index.
fn rows_of(document: Option<&Document>, manifests: &[Manifest]) -> Vec<Row> {
    let Some(open) = document else {
        return Vec::new();
    };
    open.editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let name = plugin_of(&filter.kind)?;
            let mut text = format!("{name}: {}", region_text(&filter.region));
            let manifest = manifests
                .iter()
                .find(|manifest| manifest.name().as_str() == name);
            for option in manifest.into_iter().flat_map(Manifest::options) {
                if let Some(value) = filter.options.get(option.key().as_str()) {
                    text.push_str(&changed_text(option, value));
                }
            }
            Some(Row { index, text })
        })
        .collect()
}

/// The part of a row for `option` with `value`. It is empty for the default.
fn changed_text(option: &DeclaredOption, value: &Value) -> String {
    let typed = option.check(value);
    if typed.as_ref() == Ok(option.default_value()) {
        return String::new();
    }
    let text = text_of(option.option_type(), value);
    let label = option.label();
    match typed {
        // The quotes show an empty text and the spaces at its ends.
        Ok(OptionValue::Text(_)) => format!(", {label} \u{201c}{text}\u{201d}"),
        _ => format!(", {label} {text}"),
    }
}

/// The Plugin Filters panel: the menu of the plugins, two fields for a region,
/// one widget for each option of the plugin, the button that adds the filter,
/// and one row for each plugin filter of the project. `on_result` gets the
/// outcome of each Add Filter and each Remove. With no plugin, there is no
/// panel.
#[component]
pub(super) fn PluginFiltersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut form = use_signal(Form::default);
    let manifests = plugins.manifests();
    let rows = rows_of(loaded.read().as_ref(), &manifests);
    let shown = form();
    let Some(manifest) = shown.manifest(&manifests) else {
        return rsx! {};
    };
    rsx! {
        div { class: "edit-panel",
            h3 { {PLUGIN_FILTERS_HEADING} }
            p { class: "edit-hint", {REGION_HINT} }
            label { class: "edit-field",
                {PLUGIN_LABEL}
                select { oninput: move |event| form.write().choose_plugin(event.value()),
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
            label { class: "edit-field",
                {START_LABEL}
                input {
                    r#type: "number",
                    step: ANY_STEP,
                    min: "0",
                    value: "{shown.start}",
                    oninput: move |event| form.write().start = event.value(),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "edit-field",
                {END_LABEL}
                input {
                    r#type: "number",
                    step: ANY_STEP,
                    min: "0",
                    value: "{shown.end}",
                    oninput: move |event| form.write().end = event.value(),
                    onkeydown: keep_keys_in_field,
                }
            }
            for option in manifest.options() {
                // The name is in the key, thus a different plugin gets new
                // widgets, and no widget keeps the limits of an old one.
                div { key: "{manifest.name()}/{option.key()}",
                    {
                        let name = manifest.name().clone();
                        let key = option.key().clone();
                        option_field(option, &shown.field(option), move |text| {
                            form.write().type_option(name.as_str(), key.as_str(), text);
                        })
                    }
                }
            }
            button {
                onclick: {
                    let manifest = manifest.clone();
                    move |_| {
                        let change = form.read().filter(&manifest);
                        add_filter(loaded, on_result, ADD_FAILED_PREFIX, change);
                    }
                },
                {ADD_LABEL}
            }
            for Row { index, text } in rows {
                div { class: "edit-row", key: "{index}",
                    span { class: "plugin-text", "{text}" }
                    button {
                        onclick: move |_| {
                            let outcome = chapters::edit_document(
                                loaded,
                                |_| Edit::RemoveFilter { index },
                            );
                            report(on_result, REMOVE_FAILED_PREFIX, outcome);
                        },
                        {REMOVE_LABEL}
                    }
                }
            }
        }
    }
}

/// The widget of `option` with its label, its help text, and the problem of its
/// value. The widget shows `field`, and `set` gets each text that a person types
/// or chooses.
fn option_field(
    option: &DeclaredOption,
    field: &Field,
    set: impl FnMut(String) + 'static,
) -> Element {
    let problem = field.value.as_ref().err();
    rsx! {
        label { class: "edit-field",
            {option.label()}
            {widget(option.option_type(), &field.text, problem.is_some(), set)}
        }
        if let Some(help) = option.help() {
            p { class: "edit-hint plugin-text", {help} }
        }
        if let Some(problem) = problem {
            p { class: "plugin-failure plugin-text", "The value {problem}" }
        }
    }
}

/// The widget of an option of the type `option_type` that shows `text`, by the
/// table of the options of the design. `invalid` marks a value with a problem.
/// `set` gets each new text.
fn widget(
    option_type: &OptionType,
    text: &str,
    invalid: bool,
    mut set: impl FnMut(String) + 'static,
) -> Element {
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
                aria_invalid: invalid,
                oninput: move |event| set(event.value()),
            }
            span { class: "plugin-option-value", {text} }
        },
        &OptionType::Number { min, max, step } => number_field(
            text,
            invalid,
            step_text(step),
            limit_text(min),
            limit_text(max),
            set,
        ),
        &OptionType::Integer { min, max } => number_field(
            text,
            invalid,
            "1".to_owned(),
            limit_text(min),
            limit_text(max),
            set,
        ),
        OptionType::Boolean => rsx! {
            input {
                r#type: "checkbox",
                checked: text == true.to_string(),
                aria_invalid: invalid,
                onchange: move |event| set(event.checked().to_string()),
            }
        },
        // The attribute `maxlength` counts UTF-16 units, but `max_length` counts
        // characters. Thus the field takes each text, and the check refuses it.
        OptionType::String { .. } => rsx! {
            input {
                r#type: "text",
                value: "{text}",
                aria_invalid: invalid,
                oninput: move |event| set(event.value()),
                onkeydown: keep_keys_in_field,
            }
        },
        OptionType::Enum { values } => rsx! {
            select { aria_invalid: invalid, oninput: move |event| set(event.value()),
                for value in values {
                    option { key: "{value}", value: "{value}", selected: value == text, {value.as_str()} }
                }
            }
        },
    }
}

/// A number field that shows `text`. The webview steps the value by `step` from
/// `min` to `max`, but a person can type each number. `invalid` marks a value
/// with a problem. `set` gets each new text.
fn number_field(
    text: &str,
    invalid: bool,
    step: String,
    min: Option<String>,
    max: Option<String>,
    mut set: impl FnMut(String) + 'static,
) -> Element {
    rsx! {
        input {
            r#type: "number",
            step,
            min,
            max,
            value: "{text}",
            aria_invalid: invalid,
            oninput: move |event| set(event.value()),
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
