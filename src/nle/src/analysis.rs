//! The analyzers: the registry that runs them, and what they give. Issue #811.
//!
//! An analyzer reads the edited recording after a render, and it gives marks
//! and metrics. It changes no event, thus it is no part of the pipeline, and a
//! failure of it changes nothing in the render, the preview, or the export.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::pipeline::Mark;
use crate::plugins::directory::{plugin_of, KIND_PREFIX};
use crate::types::{AppliedAnalyzer, Event, FilterKind, FilterOptions};

#[cfg(test)]
mod tests;

/// The most marks, and the most metrics, that one analyzer gives. The window
/// draws an element for each one, thus an answer with no limit stops it.
pub const MAX_ANSWER_ITEMS: usize = 10_000;

/// A number that an analyzer measured in the edited recording.
#[derive(Debug, Clone, PartialEq)]
pub struct Metric {
    /// What the number is, for example "Longest pause".
    pub name: String,
    /// The number.
    pub value: f64,
    /// The unit of the number, for example "s". `None` for a count.
    pub unit: Option<String>,
}

/// What one analyzer gives for one edited recording.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Analysis {
    /// The places that the analyzer marks, in its own order. The times are those
    /// of the edited recording.
    pub marks: Vec<Mark>,
    /// The numbers that the analyzer measured, in its own order.
    pub metrics: Vec<Metric>,
}

/// An analyzer. It gets the events of the edited recording and its options. An
/// error is the fact and then the next step, for a person to read.
pub type AnalyzerFn = dyn Fn(&[Event], &FilterOptions) -> Result<Analysis, String> + Send + Sync;

/// The analyzers that a project can use, by kind.
#[derive(Clone, Default)]
pub struct AnalyzerRegistry {
    analyzers: BTreeMap<FilterKind, Arc<AnalyzerFn>>,
}

impl fmt::Debug for AnalyzerRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("AnalyzerRegistry")
            .field("kinds", &self.analyzers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl AnalyzerRegistry {
    /// Make a registry with no analyzer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `analyzer` under `kind`. It takes the place of an analyzer that
    /// has the same kind.
    pub fn register(&mut self, kind: FilterKind, analyzer: Arc<AnalyzerFn>) {
        self.analyzers.insert(kind, analyzer);
    }

    /// Run each of the `applied` analyzers on the `events` of the edited
    /// recording. There is one outcome for each analyzer, in the same order.
    ///
    /// An analyzer that fails does not stop the others. Its outcome is the
    /// reason, with the next step. These are failures too:
    ///
    /// - No analyzer has the kind. Its plugin is not loaded, or the kind names no
    ///   plugin.
    /// - The time of a mark is not finite or is below zero.
    /// - The value of a metric is not finite.
    /// - There are more than [`MAX_ANSWER_ITEMS`] marks or metrics.
    #[must_use]
    pub fn run(
        &self,
        events: &[Event],
        applied: &[AppliedAnalyzer],
    ) -> Vec<Result<Analysis, String>> {
        applied
            .iter()
            .map(|analyzer| {
                let run = self
                    .analyzers
                    .get(&analyzer.kind)
                    .ok_or_else(|| not_loaded(&analyzer.kind))?;
                run(events, &analyzer.options).and_then(checked)
            })
            .collect()
    }
}

/// The reason for an analyzer whose `kind` is not in the registry.
fn not_loaded(kind: &FilterKind) -> String {
    match plugin_of(kind) {
        Some(name) => format!(
            "no analyzer plugin `{name}` is loaded. Put its folder into the plugins directory and \
             start the editor again, or remove the analyzer."
        ),
        None => format!(
            "the kind `{}` names no plugin, because it has no prefix `{KIND_PREFIX}`. Remove the \
             analyzer. If its plugin is loaded, add it again.",
            kind.as_str()
        ),
    }
}

/// The `analysis` as it is, or the reason why the window cannot show it.
fn checked(analysis: Analysis) -> Result<Analysis, String> {
    for (count, items) in [
        (analysis.marks.len(), "markers"),
        (analysis.metrics.len(), "metrics"),
    ] {
        if count > MAX_ANSWER_ITEMS {
            return Err(format!(
                "the analyzer gave {count} {items}, and the most is {MAX_ANSWER_ITEMS}. Change \
                 its options to get fewer, or tell the author of the plugin."
            ));
        }
    }
    if let Some(Mark { time, .. }) = analysis
        .marks
        .iter()
        .find(|mark| !(mark.time.is_finite() && mark.time >= 0.0))
    {
        return Err(format!(
            "the analyzer gave a marker at {time} s. A time must be finite and not below zero. \
             Tell the author of the plugin."
        ));
    }
    let values = analysis.metrics.iter().map(|metric| metric.value);
    if let Some((place, value)) = (1..).zip(values).find(|(_, value)| !value.is_finite()) {
        let count = analysis.metrics.len();
        return Err(format!(
            "the analyzer gave the value {value} for metric {place} of {count}. A value must \
             be finite. Tell the author of the plugin."
        ));
    }
    Ok(analysis)
}
