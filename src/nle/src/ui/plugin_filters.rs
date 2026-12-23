//! The Plugin Filters panel of the properties panel. Issue #810.

use dioxus::prelude::*;

use super::plugins::Plugins;
use super::Document;

/// The Plugin Filters panel. `on_result` gets the outcome of each edit.
#[component]
pub(super) fn PluginFiltersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    rsx! {}
}
