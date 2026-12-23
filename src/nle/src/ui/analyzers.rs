//! The analyzers of the window: their run after each render, and the Analyzers
//! panel. Issue #811.

use std::sync::Arc;

use dioxus::prelude::*;

use super::plugins::Plugins;
use super::Document;
use crate::analysis::{AnalyzerRegistry, Metric};
use crate::pipeline::Mark;

/// The analyses of the render of the open document. A copy is the same state.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Analyses;

/// The analyses of the document in `loaded`.
pub(super) fn use_analyses(
    _loaded: Signal<Option<Document>>,
    _analyzers: impl Fn() -> Option<Arc<AnalyzerRegistry>> + 'static,
) -> Analyses {
    Analyses
}

impl Analyses {
    /// Each marker of the edited recording, with the name of its plugin.
    pub(super) fn markers(self) -> Vec<(String, Mark)> {
        Vec::new()
    }
}

/// The value of `metric` with its unit.
fn metric_text(_metric: &Metric) -> String {
    String::new()
}

/// The Analyzers panel.
#[component]
pub(super) fn AnalyzersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    analyses: Analyses,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let _ = (loaded, plugins, analyses, on_result);
    rsx! {}
}

#[cfg(test)]
mod tests;
