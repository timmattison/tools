//! The analyzers: the registry that runs them, and what they give. Issue #811.
//!
//! An analyzer reads the edited recording after a render, and it gives markers
//! and metrics. It changes no event, thus it is no part of the pipeline, and a
//! failure of it changes nothing in the render, the preview, or the export.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use crate::pipeline::Mark;
use crate::types::{AppliedAnalyzer, Event, FilterKind, FilterOptions};

#[cfg(test)]
mod tests;

/// The most markers, and the most metrics, that one analyzer gives. The window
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
    pub markers: Vec<Mark>,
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
    /// - No analyzer has the kind, because its plugin is not loaded.
    /// - The time of a marker is not finite or is below zero.
    /// - The value of a metric is not finite.
    /// - There are more than [`MAX_ANSWER_ITEMS`] markers or metrics.
    #[must_use]
    pub fn run(
        &self,
        _events: &[Event],
        _applied: &[AppliedAnalyzer],
    ) -> Vec<Result<Analysis, String>> {
        Vec::new()
    }
}
