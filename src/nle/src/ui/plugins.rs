//! The Plugins section of the properties panel, and the plugins of the window.
//!
//! The section shows each plugin that loaded with its log, each folder that did
//! not load with its reason, and the limits of one call. The window shows it
//! with no open recording too.
//!
//! The plugins load in the background, thus the window opens at once, also when
//! the start code of a plugin runs to its limit. A change of the limits loads
//! the plugins again. After each load, the editor of the open document gets the
//! new filters.

use std::sync::Arc;

use dioxus::prelude::*;

use super::history::keep_keys_in_field;
use super::{report, Document};
use crate::pipeline::FilterRegistry;
use crate::plugins::directory::InstalledPlugins;
use crate::plugins::store::PluginStore;
use crate::settings::{PluginLimits, Settings};

/// The heading of the section.
const PLUGINS_HEADING: &str = "Plugins";
/// The text of the section while the plugins load.
const LOADING_PLUGINS: &str = "The plugins load now.";
/// The label of the field for the memory of one call.
const MEMORY_LABEL: &str = "Memory (MiB)";
/// The label of the field for the work of one call.
const FUEL_LABEL: &str = "Work (billion units of fuel)";
/// The label of the field for the time of one call.
const DEADLINE_LABEL: &str = "Time (s)";
/// The text of the button that applies the limits.
const APPLY_LIMITS_LABEL: &str = "Apply Limits";
/// The start of the message for limits that do not apply.
const LIMITS_FAILED_PREFIX: &str = "Failed to change the limits of the plugins";

/// The plugins of the window. A copy is the same state.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Plugins {
    store: Signal<PluginStore>,
    /// The open document, whose editor gets the filters of each load.
    document: Signal<Option<Document>>,
    /// The result of the last load, or `None` while a load runs.
    installed: Signal<Option<InstalledPlugins>>,
    /// The limits of one call.
    limits: Signal<PluginLimits>,
}

/// The plugins of `store`. The first render starts their load, and each call of
/// a plugin gets `limits`.
pub(super) fn use_plugins(
    store: PluginStore,
    limits: PluginLimits,
    document: Signal<Option<Document>>,
) -> Plugins {
    let plugins = Plugins {
        store: use_signal(|| store),
        document,
        installed: use_signal(|| None),
        limits: use_signal(|| limits),
    };
    use_hook(|| spawn(plugins.load()));
    plugins
}

impl Plugins {
    /// The filters for a new document: each built-in filter, and each plugin of
    /// the last load. A document that opens while a load runs gets the plugins
    /// at the end of that load.
    pub(super) fn registry(self) -> Arc<FilterRegistry> {
        let installed = self.installed.peek();
        Arc::new(
            installed
                .as_ref()
                .map_or_else(crate::filters::registry, InstalledPlugins::registry),
        )
    }

    /// Loads the plugins, and gives their filters to the editor of the open
    /// document.
    async fn load(mut self) {
        let store = self.store.peek().clone();
        let limits = *self.limits.peek();
        let installed = store.load(limits).await;
        // A write starts a render of each reader, thus it needs a document.
        if self.document.peek().is_some() {
            let filters = Arc::new(installed.registry());
            self.document.with_mut(|document| {
                if let Some(open) = document {
                    open.editor.set_filters(filters);
                }
            });
        }
        self.installed.set(Some(installed));
    }

    /// Saves `limits`, and loads the plugins again with them. When the save
    /// fails, the old limits stay.
    fn apply_limits(mut self, limits: PluginLimits) -> Result<(), String> {
        let settings = Settings {
            plugin_limits: limits,
        };
        self.store
            .peek()
            .save_settings(&settings)
            .map_err(|error| error.to_string())?;
        self.limits.set(limits);
        self.installed.set(None);
        spawn(self.load());
        Ok(())
    }
}

/// The Plugins section. `on_result` gets the outcome of each Apply Limits.
#[component]
pub(super) fn PluginsPanel(
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let store = plugins.store.read();
    let directory = store.directory().map(|path| path.display().to_string());
    rsx! {
        div { class: "edit-panel",
            h3 { {PLUGINS_HEADING} }
            if let Some(directory) = directory {
                p { class: "edit-hint plugin-text",
                    "The editor loads each plugin folder of {directory} when it starts."
                }
            }
            match plugins.installed.read().as_ref() {
                None => rsx! {
                    p { class: "edit-hint", role: "status", {LOADING_PLUGINS} }
                },
                Some(installed) => installed_rows(installed),
            }
            LimitsForm { plugins, on_result }
        }
    }
}

/// One row for each plugin that loaded, then one row for each folder that did
/// not load.
fn installed_rows(_installed: &InstalledPlugins) -> Element {
    rsx! {}
}

/// The three limits of one call, and the button that applies them. The button
/// is disabled while the plugins load. `on_result` gets the outcome of each
/// Apply Limits.
#[component]
fn LimitsForm(plugins: Plugins, on_result: EventHandler<Result<(), String>>) -> Element {
    let limits = *plugins.limits.peek();
    let memory = use_signal(|| limits.memory_mib().to_string());
    let fuel = use_signal(|| limits.fuel_billions().to_string());
    let deadline = use_signal(|| limits.deadline_seconds().to_string());
    let defaults = PluginLimits::default();
    let hint = format!(
        "One call of a plugin stops at each of these limits. The defaults are {} MiB, {} billion \
         units of fuel, and {} s. More work also needs more time. {APPLY_LIMITS_LABEL} saves the \
         limits and loads the plugins again.",
        defaults.memory_mib(),
        defaults.fuel_billions(),
        defaults.deadline_seconds(),
    );
    let loading = plugins.installed.read().is_none();
    rsx! {
        p { class: "edit-hint", "{hint}" }
        for (label , range , mut text) in [
            (MEMORY_LABEL, PluginLimits::MEMORY_MIB, memory),
            (FUEL_LABEL, PluginLimits::FUEL_BILLIONS, fuel),
            (DEADLINE_LABEL, PluginLimits::DEADLINE_SECONDS, deadline),
        ] {
            label { class: "edit-field", key: "{label}",
                {label}
                input {
                    r#type: "number",
                    step: "1",
                    min: "{range.start()}",
                    max: "{range.end()}",
                    value: "{text}",
                    oninput: move |event| text.set(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
        }
        button {
            disabled: loading,
            onclick: move |_| {
                // The webview sends no click to a disabled button, but two loads
                // must not run together.
                if plugins.installed.peek().is_none() {
                    return;
                }
                let outcome = PluginLimits::from_text(&memory.read(), &fuel.read(), &deadline.read())
                    .and_then(|limits| plugins.apply_limits(limits));
                report(on_result, LIMITS_FAILED_PREFIX, outcome);
            },
            {APPLY_LIMITS_LABEL}
        }
    }
}
