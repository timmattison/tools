//! The analyzers of the window: their run after each render, and the Analyzers
//! panel. Issue #811.
//!
//! The analyzers run on a background thread, thus the window does not wait for
//! them. A failure of an analyzer shows in the row of that analyzer. It changes
//! nothing in the render, the preview, or the export, and it stops no other
//! analyzer.

use std::sync::Arc;

use dioxus::prelude::*;
use tokio::sync::Mutex;

use super::plugin_form::{use_panel, PluginList};
use super::plugins::Plugins;
use super::{mark_text, Document};
use crate::analysis::{Analysis, AnalyzerRegistry, Metric};
use crate::commands::run_blocking;
use crate::pipeline::Mark;
use crate::plugins::directory::plugin_of;
use crate::types::{AppliedAnalyzer, Recording};

/// The text below an analyzer while no run is possible.
const WAITING: &str =
    "The analyzers run when the plugins are loaded and the project renders with no error.";
/// The text below an analyzer during a run.
const RUNNING: &str = "The analyzers run now.";
/// The text below an analyzer that gave no metric and no marker.
const FOUND_NOTHING: &str = "The analyzer found nothing.";

/// What one run of the analyzers gets.
#[derive(Clone)]
struct Input {
    /// The edited recording, which is the render of the project.
    recording: Arc<Recording>,
    /// The analyzers of the project.
    applied: Vec<AppliedAnalyzer>,
    registry: Arc<AnalyzerRegistry>,
}

impl PartialEq for Input {
    /// Two inputs are equal when they share one recording and one registry, and
    /// have equal analyzers. Thus a compare never reads the events.
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.recording, &other.recording)
            && Arc::ptr_eq(&self.registry, &other.registry)
            && self.applied == other.applied
    }
}

impl Input {
    /// The input for `document`. The answer is `None` when no run is necessary or
    /// possible: with no document, with no analyzer in the project, while
    /// `analyzers` gives no registry, or when the project does not render.
    fn of(
        document: Option<&Document>,
        analyzers: impl Fn() -> Option<Arc<AnalyzerRegistry>>,
    ) -> Option<Self> {
        let editor = &document?.editor;
        let applied = editor.project().analyzers.clone();
        if applied.is_empty() {
            return None;
        }
        Some(Self {
            registry: analyzers()?,
            recording: editor.render().ok()?,
            applied,
        })
    }

    /// Runs the analyzers. There is one outcome for each one, in their order.
    fn run(&self) -> Vec<Outcome> {
        self.registry.run(&self.recording.events, &self.applied)
    }
}

/// What one analyzer gave, or the reason why it gave nothing.
type Outcome = Result<Analysis, String>;

/// The end of one run.
struct Output {
    /// What the run got. An output is only for this input.
    input: Input,
    /// One outcome for each analyzer of `input`.
    outcomes: Vec<Outcome>,
}

/// The analyses of the render of the open document. A copy is the same state.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Analyses {
    /// The input for the project now.
    input: Memo<Option<Input>>,
    /// The output of the last run that ended.
    output: Signal<Option<Output>>,
}

/// The analyses of the document in `loaded`. The analyzers of the registry that
/// `analyzers` gives run after each render, after each edit of an analyzer, and
/// after each load of the plugins.
///
/// Only one run goes at a time, because each call of a plugin can take much
/// memory. A run that a newer input replaced goes to its end, and its outcomes
/// never show.
pub(super) fn use_analyses(
    loaded: Signal<Option<Document>>,
    analyzers: impl Fn() -> Option<Arc<AnalyzerRegistry>> + 'static,
) -> Analyses {
    let input = use_memo(move || Input::of(loaded.read().as_ref(), &analyzers));
    let mut output = use_signal(|| None::<Output>);
    let turn = use_hook(|| Arc::new(Mutex::new(())));
    // A new input cancels the task of the old one.
    use_resource(move || {
        let input = input();
        let turn = Arc::clone(&turn);
        async move {
            let Some(input) = input else {
                // A write starts a render of each reader, thus it needs a change.
                if output.peek().is_some() {
                    output.set(None);
                }
                return;
            };
            // The thread holds the turn, and not this task, because a cancel does
            // not stop the thread.
            let turn = turn.lock_owned().await;
            let work = input.clone();
            let run = run_blocking(move || {
                let outcomes = work.run();
                drop(turn);
                Ok(outcomes)
            });
            let outcomes = run.await.unwrap_or_else(|error| {
                let reason = format!(
                    "{error}. This is a bug in the editor, and its cause needs a debug session. \
                     No fix is known."
                );
                vec![Err(reason); input.applied.len()]
            });
            output.set(Some(Output { input, outcomes }));
        }
    });
    Analyses { input, output }
}

impl Analyses {
    /// Calls `read` with the output for the project now. It gets `None` when no
    /// run of the present input ended.
    fn with_current<T>(self, read: impl FnOnce(Option<&Output>) -> T) -> T {
        let input = self.input.read();
        let output = self.output.read();
        read(
            output
                .as_ref()
                .filter(|output| Some(&output.input) == input.as_ref()),
        )
    }

    /// Each marker of the edited recording, with the name of its plugin. There is
    /// none before the end of the run, and an analyzer that failed gives none.
    pub(super) fn markers(self) -> Vec<(String, Mark)> {
        self.with_current(|output| {
            let Some(Output { input, outcomes }) = output else {
                return Vec::new();
            };
            let analyzers = input.applied.iter().zip(outcomes);
            analyzers
                .filter_map(|(analyzer, outcome)| Some((analyzer, outcome.as_ref().ok()?)))
                .flat_map(|(analyzer, analysis)| {
                    let kind = &analyzer.kind;
                    let name = plugin_of(kind).unwrap_or(kind.as_str());
                    let markers = analysis.markers.iter().cloned();
                    markers.map(|marker| (name.to_owned(), marker))
                })
                .collect()
        })
    }

    /// What the panel shows below the row of the analyzer at `index`.
    fn detail(self, index: usize) -> Element {
        if self.input.read().is_none() {
            return hint(WAITING);
        }
        self.with_current(
            |output| match output.and_then(|output| output.outcomes.get(index)) {
                None => hint(RUNNING),
                Some(Err(reason)) => rsx! {
                    p { class: "plugin-failure plugin-text", role: "status", "{reason}" }
                },
                Some(Ok(analysis)) => analysis_rows(analysis),
            },
        )
    }
}

/// A line of the panel that is no result.
fn hint(text: &str) -> Element {
    rsx! {
        p { class: "edit-hint", role: "status", {text} }
    }
}

/// One row for each metric of `analysis`, then one line for each marker.
fn analysis_rows(analysis: &Analysis) -> Element {
    if analysis.metrics.is_empty() && analysis.markers.is_empty() {
        return hint(FOUND_NOTHING);
    }
    rsx! {
        for (index, metric) in analysis.metrics.iter().enumerate() {
            div { class: "metadata-item", key: "{index}",
                span { class: "metadata-label plugin-text", "{metric.name}" }
                span { class: "metadata-value plugin-text", {metric_text(metric)} }
            }
        }
        if !analysis.markers.is_empty() {
            ul { class: "analyzer-markers",
                for (index, marker) in analysis.markers.iter().enumerate() {
                    li { class: "plugin-text", key: "{index}", {mark_text(marker)} }
                }
            }
        }
    }
}

/// The value of `metric` with its unit. The value has at most three decimals. A
/// value that they cannot show, and a very large one, has an exponent.
fn metric_text(Metric { value, unit, .. }: &Metric) -> String {
    let size = value.abs();
    let number = if size == 0.0 || (0.001..1e12).contains(&size) {
        // The sum with zero removes the sign of a negative zero.
        ((value * 1000.0).round() / 1000.0 + 0.0).to_string()
    } else {
        format!("{value:e}")
    };
    match unit {
        Some(unit) => format!("{number} {unit}"),
        None => number,
    }
}

/// The Analyzers panel: the form of the analyzer plugins, and one row for each
/// analyzer of the project, with its metrics and its markers, or with the reason
/// of its failure. `on_result` gets the outcome of each edit of the project. A
/// failure of an analyzer is no such outcome.
#[component]
pub(super) fn AnalyzersPanel(
    loaded: Signal<Option<Document>>,
    plugins: Plugins,
    analyses: Analyses,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    use_panel(PluginList::Analyzers, loaded, plugins)
        .view(on_result, |index| analyses.detail(index))
}

#[cfg(test)]
mod tests;
