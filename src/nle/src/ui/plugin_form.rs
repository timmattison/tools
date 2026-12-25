//! The form of the plugins in the properties panel, and the Plugin Filters
//! panel. Issue #810.
//!
//! The Plugin Filters panel, the Analyzers panel of the `analyzers` module, and
//! the Renderers panel of the `renderers` module are the same form over a
//! different list of the project: [`PluginList`]. The form draws one widget for each option that the manifest of a plugin declares,
//! thus a plugin gives no interface of its own. The check of each value is the
//! check that the host makes before a call.
//!
//! The form keeps only what a person typed. It reads the plugins and the list of
//! the project again in each render, thus an undo, an edit of a different panel,
//! and a new load of the plugins each change what it shows.

use std::collections::BTreeMap;

use dioxus::prelude::*;
use nle_plugins::{DeclaredOption, Manifest, OptionType, OptionValue, PluginType};
use serde_json::Value;

use super::history::keep_keys_in_field;
use super::plugins::Plugins;
use super::{
    chapters, edit_document, insert_filter, region_from_fields, region_text, report, Document,
    END_LABEL, REGION_HINT, REMOVE_LABEL, START_LABEL,
};
use crate::editor::Edit;
use crate::plugins::directory::{kind, plugin_of, shown_name};
use crate::types::{AppliedAnalyzer, AppliedFilter, AppliedRenderer, FilterOptions, FilterRegion};

/// The label of the menu of the plugins.
const PLUGIN_LABEL: &str = "Plugin";
/// The text of the button that ends an edit.
const CANCEL_LABEL: &str = "Cancel";
/// The text of the button that puts the item of a row in the form.
const EDIT_LABEL: &str = "Edit";
/// The text of the button that moves a renderer one place to the start.
const MOVE_UP_LABEL: &str = "Move Up";
/// The text of the button that moves a renderer one place to the end.
const MOVE_DOWN_LABEL: &str = "Move Down";
/// The start of the message for a renderer that does not move.
const MOVE_FAILED: &str = "Failed to move the renderer";
/// The note in the row of an item whose plugin is not there.
const NOT_LOADED: &str = "the plugin is not loaded";
/// The problem of a text that is no number.
const NOT_A_NUMBER: &str = "is not a number. Write a number.";
/// The step of a field that takes each number.
const ANY_STEP: &str = "any";

/// The list of the project that a panel changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PluginList {
    /// The filters, of which the panel shows those of a plugin.
    Filters,
    /// The analyzers.
    Analyzers,
    /// The renderers. They draw in the order of the list, thus the panel moves
    /// them too.
    Renderers,
}

/// The texts of a panel.
struct Texts {
    /// The heading of the panel.
    heading: &'static str,
    /// The hint at the top of the form.
    hint: &'static str,
    /// The text of the button that adds an item.
    add: &'static str,
    /// The text of the button that saves the item in edit.
    save: &'static str,
    /// The start of the message for an item that the panel does not add.
    add_failed: &'static str,
    /// The start of the message for an item that a save does not change.
    save_failed: &'static str,
    /// The start of the message for an item that a Remove does not remove.
    remove_failed: &'static str,
}

impl PluginList {
    /// The texts of the panel of this list.
    fn texts(self) -> Texts {
        match self {
            Self::Filters => Texts {
                heading: "Plugin Filters",
                hint: REGION_HINT,
                add: "Add Filter",
                save: "Save Filter",
                add_failed: "Failed to add the plugin filter",
                save_failed: "Failed to change the plugin filter",
                remove_failed: "Failed to remove the plugin filter",
            },
            Self::Analyzers => Texts {
                heading: "Analyzers",
                hint: "An analyzer reads the whole edited recording after each render, and it \
                       changes nothing.",
                add: "Add Analyzer",
                save: "Save Analyzer",
                add_failed: "Failed to add the analyzer",
                save_failed: "Failed to change the analyzer",
                remove_failed: "Failed to remove the analyzer",
            },
            Self::Renderers => Texts {
                heading: "Renderers",
                hint: "A renderer draws on each frame of an MP4 or GIF export, and a later one \
                       draws over an earlier one. The preview does not show it.",
                add: "Add Renderer",
                save: "Save Renderer",
                add_failed: "Failed to add the renderer",
                save_failed: "Failed to change the renderer",
                remove_failed: "Failed to remove the renderer",
            },
        }
    }

    /// Whether a plugin of the type `plugin_type` belongs to this list.
    pub(super) fn takes(self, plugin_type: PluginType) -> bool {
        match self {
            Self::Filters => plugin_type.is_filter(),
            Self::Analyzers => plugin_type == PluginType::Analyzer,
            Self::Renderers => plugin_type == PluginType::Renderer,
        }
    }

    /// Each item of this list in the project of `document`, in its order.
    fn items(self, document: Option<&Document>) -> Vec<Item> {
        let Some(open) = document else {
            return Vec::new();
        };
        let project = open.editor.project();
        match self {
            Self::Filters => project.filters.iter().cloned().map(Item::Filter).collect(),
            Self::Analyzers => {
                let analyzers = project.analyzers.iter().cloned();
                analyzers.map(Item::Analyzer).collect()
            }
            Self::Renderers => {
                let renderers = project.renderers.iter().cloned();
                renderers.map(Item::Renderer).collect()
            }
        }
    }

    /// The edit that removes the item at `index`.
    fn remove(self, index: usize) -> Edit {
        match self {
            Self::Filters => Edit::RemoveFilter { index },
            Self::Analyzers => Edit::RemoveAnalyzer { index },
            Self::Renderers => Edit::RemoveRenderer { index },
        }
    }
}

/// One item of a list: a filter, an analyzer, or a renderer of the project.
#[derive(Clone, Debug, PartialEq)]
enum Item {
    Filter(AppliedFilter),
    Analyzer(AppliedAnalyzer),
    Renderer(AppliedRenderer),
}

impl Item {
    fn options(&self) -> &FilterOptions {
        match self {
            Self::Filter(filter) => &filter.options,
            Self::Analyzer(analyzer) => &analyzer.options,
            Self::Renderer(renderer) => &renderer.options,
        }
    }

    /// The region of a filter. An analyzer and a renderer have the whole timeline.
    fn region(&self) -> Option<&FilterRegion> {
        match self {
            Self::Filter(filter) => Some(&filter.region),
            Self::Analyzer(_) | Self::Renderer(_) => None,
        }
    }

    /// Adds the item to the project of `loaded`. An edit of a filter after which
    /// the project does not render is refused.
    fn add(self, loaded: Signal<Option<Document>>) -> Result<(), String> {
        match self {
            Self::Filter(filter) => insert_filter(loaded, filter),
            Self::Analyzer(analyzer) => {
                chapters::edit_document(loaded, |_| Edit::AddAnalyzer { analyzer })
            }
            Self::Renderer(renderer) => {
                chapters::edit_document(loaded, |_| Edit::AddRenderer { renderer })
            }
        }
    }

    /// Puts the item at `index` of the list in the project of `loaded`. An edit
    /// of a filter after which the project does not render is refused.
    fn replace(self, index: usize, loaded: Signal<Option<Document>>) -> Result<(), String> {
        match self {
            Self::Filter(filter) => {
                edit_document(loaded, |_| Ok(Edit::ReplaceFilter { index, filter }))
            }
            Self::Analyzer(analyzer) => {
                chapters::edit_document(loaded, |_| Edit::ReplaceAnalyzer { index, analyzer })
            }
            Self::Renderer(renderer) => {
                chapters::edit_document(loaded, |_| Edit::ReplaceRenderer { index, renderer })
            }
        }
    }
}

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

/// The text that the widget of `option` shows before a person changes it.
pub(super) fn default_text(option: &DeclaredOption) -> String {
    text_of(option.option_type(), &option.default_value().clone().into())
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
    /// The item that Edit put in the form. `None` when the form adds an item.
    target: Option<Target>,
}

/// The item that the form changes.
#[derive(Clone, Debug, PartialEq)]
struct Target {
    /// The index of the item in its list of the project.
    index: usize,
    /// The item as the project held it at the click on Edit.
    item: Item,
}

impl Target {
    /// The index of the item in the `items` of the project now. A different edit
    /// can move the item, thus the one equal item at a different index is the
    /// target too. It is `None` when the project does not hold the item, and when
    /// more than one equal item is at a different index, because each of them can
    /// be the target.
    fn place(&self, items: &[Item]) -> Option<usize> {
        if items.get(self.index) == Some(&self.item) {
            return Some(self.index);
        }
        let mut equal = items
            .iter()
            .enumerate()
            .filter(|(_, item)| **item == self.item)
            .map(|(index, _)| index);
        let first = equal.next()?;
        equal.next().is_none().then_some(first)
    }
}

/// The index of the item that was at `index`, after a move of the item at `from`
/// to `to`.
fn index_after_move(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && to >= index {
        index.saturating_sub(1)
    } else if from > index && to <= index {
        index.saturating_add(1)
    } else {
        index
    }
}

/// One option in the form: the text that its widget shows, and the value of
/// that text, or the reason why the option refuses it. The reason comes after a
/// subject, for example "the value".
struct Field {
    text: String,
    value: Result<Value, String>,
}

impl Form {
    /// The form that changes `item`, an item of the plugin `name` at `index`.
    fn of_item(name: &str, index: usize, item: Item) -> Self {
        let (start, end) = match item.region() {
            Some(FilterRegion::Range { start, end }) => {
                (start.get().to_string(), end.get().to_string())
            }
            Some(FilterRegion::All) | None => (String::new(), String::new()),
        };
        Self {
            plugin: Some(name.to_owned()),
            start,
            end,
            typed: BTreeMap::new(),
            target: Some(Target { index, item }),
        }
    }

    /// The form as it is for a project with these `items` and the plugins of the
    /// `manifests`. It is the empty form in two cases:
    ///
    /// - An undo, a redo, or a Remove took the target away. A redo that gives the
    ///   target back gives the edit back too.
    /// - The index of the target holds a different item, and more than one equal
    ///   item is in the list. An undo or a redo that puts the target back at its
    ///   index gives the edit back.
    /// - The plugin of the form is not there. New limits load the plugins again,
    ///   and the form comes back with its plugin.
    ///
    /// Nothing comes back after a person changes the empty form or adds an item,
    /// because the panel then keeps the form that it shows.
    fn for_project(&self, items: &[Item], manifests: &[Manifest]) -> Self {
        if self.plugin.is_some() && self.manifest(manifests).is_none() {
            return Self::default();
        }
        let mut form = self.clone();
        if let Some(target) = &mut form.target {
            match target.place(items) {
                Some(index) => target.index = index,
                None => return Self::default(),
            }
        }
        form
    }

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

    /// The text and the value of `option`: what a person typed, else the value of
    /// the item in edit, else the default. The check is the one that the host
    /// makes before each call, thus the panel refuses what the render refuses.
    fn field(&self, option: &DeclaredOption) -> Field {
        let option_type = option.option_type();
        let key = option.key().as_str();
        let (text, value) = match self.typed.get(key) {
            Some(text) => (text.clone(), value_of(option_type, text)),
            None => {
                let set = self
                    .target
                    .as_ref()
                    .and_then(|target| target.item.options().get(key));
                let value = set.map_or_else(|| option.default_value().clone().into(), Value::clone);
                (text_of(option_type, &value), Ok(value))
            }
        };
        Field {
            text,
            value: value.and_then(|value| option.check(&value).map(|_| value)),
        }
    }

    /// The item of `list` that the form makes for the plugin of `manifest`, or the
    /// reason why the fields do not make one. The item sets each declared option,
    /// thus a new version of the plugin with a different default does not change
    /// it.
    fn item(&self, list: PluginList, manifest: &Manifest) -> Result<Item, String> {
        let kind = kind(manifest.name());
        Ok(match list {
            PluginList::Filters => Item::Filter(AppliedFilter {
                kind,
                region: region_from_fields(&self.start, &self.end)?,
                options: self.options(manifest)?,
            }),
            PluginList::Analyzers => Item::Analyzer(AppliedAnalyzer {
                kind,
                options: self.options(manifest)?,
            }),
            PluginList::Renderers => Item::Renderer(AppliedRenderer {
                kind,
                options: self.options(manifest)?,
            }),
        })
    }

    /// The value of each option that `manifest` declares, or the problem of the
    /// first bad value.
    fn options(&self, manifest: &Manifest) -> Result<FilterOptions, String> {
        let mut options = FilterOptions::new();
        for option in manifest.options() {
            let value = self
                .field(option)
                .value
                .map_err(|problem| format!("the value of `{}` {problem}", option.label()))?;
            options = options.with(option.key().as_str(), value);
        }
        Ok(options)
    }
}

/// One item of the list in the project that has a row: a filter of a plugin, an
/// analyzer, or a renderer.
struct Row {
    /// The index of the item in its list of the project.
    index: usize,
    /// The name of the plugin, or the complete kind of an analyzer or a renderer
    /// with no prefix `plugin:`.
    name: String,
    /// The `name`, the region of a filter, and each option that is not the
    /// default.
    text: String,
    item: Item,
    /// Whether the plugin is there. Else no manifest tells the options, thus the
    /// form cannot change the item.
    loaded: bool,
}

/// One row for each filter of a plugin, each analyzer, and each renderer of the
/// `items`. A built-in filter has no row, but it keeps its place in the index.
fn rows_of(items: Vec<Item>, manifests: &[Manifest]) -> Vec<Row> {
    items
        .into_iter()
        .enumerate()
        .filter_map(|(index, item)| {
            let name = match &item {
                Item::Filter(filter) => plugin_of(&filter.kind)?,
                Item::Analyzer(analyzer) => shown_name(&analyzer.kind),
                Item::Renderer(renderer) => shown_name(&renderer.kind),
            }
            .to_owned();
            let mut text = match item.region() {
                Some(region) => format!("{name}: {}", region_text(region)),
                None => name.clone(),
            };
            let manifest = manifests
                .iter()
                .find(|manifest| manifest.name().as_str() == name);
            match manifest {
                Some(manifest) => {
                    for option in manifest.options() {
                        if let Some(value) = item.options().get(option.key().as_str()) {
                            text.push_str(&changed_text(option, value));
                        }
                    }
                }
                None => text.push_str(&format!(", {NOT_LOADED}")),
            }
            Some(Row {
                index,
                name,
                text,
                item,
                loaded: manifest.is_some(),
            })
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

/// The state of a panel. A copy is the same state.
#[derive(Clone, Copy)]
pub(super) struct Panel {
    list: PluginList,
    /// The form as the last change left it. `current` gives the form that the
    /// panel shows.
    form: Signal<Form>,
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
}

/// The state of the panel of `list`, with an empty form at the first render.
pub(super) fn use_panel(
    list: PluginList,
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
) -> Panel {
    Panel {
        list,
        form: use_signal(Form::default),
        loaded,
        plugins,
    }
}

impl Panel {
    /// The form as the panel shows it for the project now.
    fn current(self) -> Form {
        let items = self.list.items(self.loaded.read().as_ref());
        self.form
            .read()
            .for_project(&items, &self.plugins.manifests(self.list))
    }

    /// Makes `change` to the form that the panel shows.
    fn change(mut self, change: impl FnOnce(&mut Form)) {
        let mut form = self.current();
        change(&mut form);
        self.form.set(form);
    }

    /// Adds the item of the form to the project, or puts it in the place of the
    /// item in edit. The edit ends when the project takes the item. A form with a
    /// problem changes nothing. `on_result` gets the outcome.
    fn submit(mut self, on_result: EventHandler<Result<(), String>>) {
        let form = self.current();
        let manifests = self.plugins.manifests(self.list);
        let Some(manifest) = form.manifest(&manifests) else {
            return;
        };
        let change = form.item(self.list, manifest);
        let Some(Target { index, .. }) = form.target else {
            self.form.set(form);
            let outcome = change.and_then(|item| item.add(self.loaded));
            report(on_result, self.list.texts().add_failed, outcome);
            return;
        };
        let outcome = change.and_then(|item| item.replace(index, self.loaded));
        if outcome.is_ok() {
            self.end_edit();
        }
        report(on_result, self.list.texts().save_failed, outcome);
    }

    /// Removes the item at `index` from the project, also when the project does
    /// not render after it. Else two filters of absent plugins hold each other in
    /// the project. `on_result` gets the outcome.
    fn remove(self, index: usize, on_result: EventHandler<Result<(), String>>) {
        let in_edit = self.current().target.map(|target| target.index);
        let outcome = chapters::edit_document(self.loaded, |_| self.list.remove(index));
        if let (Ok(()), Some(target)) = (&outcome, in_edit) {
            if target == index {
                self.end_edit();
            } else if index < target {
                self.set_target_index(target.saturating_sub(1));
            }
        }
        report(on_result, self.list.texts().remove_failed, outcome);
    }

    /// Moves the renderer at `from` to the place `to` of the list. An edit stays
    /// with its renderer. `on_result` gets the outcome.
    fn move_renderer(self, from: usize, to: usize, on_result: EventHandler<Result<(), String>>) {
        let in_edit = self.current().target.map(|target| target.index);
        let outcome = chapters::edit_document(self.loaded, |_| Edit::MoveRenderer { from, to });
        if let (Ok(()), Some(index)) = (&outcome, in_edit) {
            self.set_target_index(index_after_move(index, from, to));
        }
        report(on_result, MOVE_FAILED, outcome);
    }

    /// The two buttons that move the renderer at `index` of a list with `count`
    /// renderers. The first one cannot move up, and the last one cannot move down.
    fn move_buttons(
        self,
        index: usize,
        count: usize,
        on_result: EventHandler<Result<(), String>>,
    ) -> Element {
        let up = index.checked_sub(1);
        let down = index.checked_add(1).filter(|below| *below < count);
        rsx! {
            for (label , to) in [(MOVE_UP_LABEL, up), (MOVE_DOWN_LABEL, down)] {
                button {
                    key: "{label}",
                    disabled: to.is_none(),
                    onclick: move |_| {
                        if let Some(to) = to {
                            self.move_renderer(index, to, on_result);
                        }
                    },
                    {label}
                }
            }
        }
    }

    /// Puts the item in edit at `index`, after an edit that moved it. The rest of
    /// the form stays.
    fn set_target_index(mut self, index: usize) {
        if let Some(target) = &mut self.form.write().target {
            target.index = index;
        }
    }

    /// Empties the form. The next click on its button adds an item.
    fn end_edit(mut self) {
        self.form.set(Form::default());
    }

    /// The fields and the buttons of the form `shown` for the plugin of
    /// `manifest`. The menu holds the plugin of each of the `manifests`.
    fn fields(
        self,
        shown: &Form,
        manifest: &Manifest,
        manifests: &[Manifest],
        on_result: EventHandler<Result<(), String>>,
    ) -> Element {
        let in_edit = shown.target.is_some();
        let texts = self.list.texts();
        rsx! {
            p { class: "edit-hint", {texts.hint} }
            label { class: "edit-field",
                {PLUGIN_LABEL}
                select {
                    // An item of a different plugin is a different item.
                    disabled: in_edit,
                    oninput: move |event| self.change(|form| form.choose_plugin(event.value())),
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
            if self.list == PluginList::Filters {
                {self.region_fields(shown)}
            }
            for option in manifest.options() {
                // The name and the type with its limits are in the key, thus a
                // different plugin and a new version get new widgets, and no
                // widget keeps the limits of an old one.
                div { key: "{manifest.name()}/{option.key()}/{option.option_type():?}",
                    {
                        let name = manifest.name().clone();
                        let key = option.key().clone();
                        option_field(option, &shown.field(option), move |text| {
                            self.change(|form| form.type_option(name.as_str(), key.as_str(), text));
                        })
                    }
                }
            }
            div { class: "edit-buttons",
                button { onclick: move |_| self.submit(on_result),
                    if in_edit {
                        {texts.save}
                    } else {
                        {texts.add}
                    }
                }
                if in_edit {
                    button { onclick: move |_| self.end_edit(), {CANCEL_LABEL} }
                }
            }
        }
    }

    /// The Start and End fields of the form `shown`.
    fn region_fields(self, shown: &Form) -> Element {
        rsx! {
            label { class: "edit-field",
                {START_LABEL}
                input {
                    r#type: "number",
                    step: ANY_STEP,
                    min: "0",
                    value: "{shown.start}",
                    oninput: move |event| self.change(|form| form.start = event.value()),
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
                    oninput: move |event| self.change(|form| form.end = event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
        }
    }

    /// The panel: the menu of the plugins, two fields for the region of a filter,
    /// one widget for each option of the plugin, the button that adds or saves
    /// the item, and one row for each filter of a plugin, each analyzer, and each
    /// renderer. The row of a renderer has two buttons that move it. `detail`
    /// gives what shows below the row of the item at an index of the list.
    ///
    /// `on_result` gets the outcome of each edit of the project. Edit and Cancel
    /// change no project, so they send nothing. With no plugin, there is no form,
    /// and with no plugin and no row, there is no panel.
    pub(super) fn view(
        mut self,
        on_result: EventHandler<Result<(), String>>,
        detail: impl Fn(usize) -> Element,
    ) -> Element {
        let manifests = self.plugins.manifests(self.list);
        let items = self.list.items(self.loaded.read().as_ref());
        let count = items.len();
        let rows = rows_of(items, &manifests);
        let moves = self.list == PluginList::Renderers;
        let shown = self.current();
        let manifest = shown.manifest(&manifests);
        if manifest.is_none() && rows.is_empty() {
            return rsx! {};
        }
        rsx! {
            div { class: "edit-panel",
                h3 { {self.list.texts().heading} }
                if let Some(manifest) = manifest {
                    {self.fields(&shown, manifest, &manifests, on_result)}
                }
                for Row { index, name, text, item, loaded } in rows {
                    div {
                        class: if moves { "edit-row movable-row" } else { "edit-row" },
                        key: "{index}",
                        span { class: "plugin-text", "{text}" }
                        div { class: "edit-buttons",
                            if loaded {
                                button {
                                    onclick: move |_| {
                                        self.form.set(Form::of_item(&name, index, item.clone()));
                                    },
                                    {EDIT_LABEL}
                                }
                            }
                            if moves {
                                {self.move_buttons(index, count, on_result)}
                            }
                            button { onclick: move |_| self.remove(index, on_result), {REMOVE_LABEL} }
                        }
                    }
                    {detail(index)}
                }
            }
        }
    }
}

/// The Plugin Filters panel: the panel of the filters of the project. `on_result`
/// gets the outcome of each Add Filter, Save Filter, and Remove.
#[component]
pub(super) fn PluginFiltersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    use_panel(PluginList::Filters, loaded, plugins).view(on_result, |_| rsx! {})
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
                // The webview shows the first value for a text that is not in
                // the menu, and a choice of that value then sends no event.
                if !values.iter().any(|value| value == text) {
                    option { value: "{text}", disabled: true, selected: true, {text} }
                }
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

#[cfg(test)]
mod tests;
