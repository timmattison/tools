//! The filter plugins: it makes a filter of the pipeline from a plugin folder.
//!
//! The crate `nle-plugins` reads the manifest and runs the component. This
//! module changes the types of the pipeline into the types of the plugin API,
//! and back. A plugin is thus a filter like a built-in filter: the region, the
//! checks of the times, the shift, and the sort stay in the pipeline.

use std::path::Path;
use std::sync::Arc;

use nle_plugins::{abi, Host, Limits, LoadError, Manifest, Plugin, PluginLog};

use crate::pipeline::{
    FilterFn, InPlaceFilterFn, Knot, Mark, RegionView, Span, SpanContext, SpanFilterFn,
};
use crate::types::{Event, EventType};

#[cfg(test)]
mod tests;

/// The filter of a plugin, in the form that its manifest names. The registry
/// takes it with the function of the form.
#[derive(Clone)]
pub enum PluginFilter {
    /// The event form, for `FilterRegistry::register`.
    Events(Arc<FilterFn>),
    /// The in-place form, for `FilterRegistry::register_in_place`.
    InPlace(Arc<InPlaceFilterFn>),
    /// The span form, for `FilterRegistry::register_span`.
    Span(Arc<SpanFilterFn>),
}

/// A plugin that the editor loaded.
#[derive(Clone)]
pub struct LoadedPlugin {
    /// The manifest of the plugin.
    pub manifest: Manifest,
    /// What the plugin wrote, over all of its calls.
    pub log: PluginLog,
    /// The filter. An error of it names the plugin, its version, and the cause.
    pub filter: PluginFilter,
}

/// Loads the filter plugin in `folder`. Each call of its filter gets `limits`.
///
/// # Errors
///
/// Gives a [`LoadError`] when the manifest breaks a rule, when the plugin is not
/// a filter, or when its component does not agree with the plugin API.
pub fn load(host: &Host, folder: &Path, limits: Limits) -> Result<LoadedPlugin, LoadError> {
    let plugin = host.load(folder, limits)?;
    Ok(LoadedPlugin {
        manifest: plugin.manifest().clone(),
        log: plugin.log().clone(),
        filter: filter(plugin),
    })
}

/// The filter that calls `plugin`.
fn filter(plugin: Plugin) -> PluginFilter {
    let not_yet = || "the editor runs no plugin yet".to_owned();
    match plugin {
        Plugin::Filter(_) => PluginFilter::Events(Arc::new(move |_, _| Err(not_yet()))),
        Plugin::InPlaceFilter(_) => PluginFilter::InPlace(Arc::new(move |_, _, _| Err(not_yet()))),
        Plugin::SpanFilter(_) => PluginFilter::Span(Arc::new(move |_, _, _| Err(not_yet()))),
    }
}

/// The events of the pipeline as the events of the plugin API.
fn to_plugin(events: &[Event]) -> Vec<abi::Event> {
    events.iter().cloned().map(Into::into).collect()
}

/// The events of the plugin API as the events of the pipeline.
fn from_plugin(events: Vec<abi::Event>) -> Vec<Event> {
    events.into_iter().map(Into::into).collect()
}

impl From<Event> for abi::Event {
    fn from(event: Event) -> Self {
        Self {
            time: event.time,
            kind: match event.event_type {
                EventType::Output => abi::EventKind::Output,
                EventType::Input => abi::EventKind::Input,
            },
            data: event.data,
        }
    }
}

impl From<abi::Event> for Event {
    fn from(event: abi::Event) -> Self {
        Self {
            time: event.time,
            event_type: match event.kind {
                abi::EventKind::Output => EventType::Output,
                abi::EventKind::Input => EventType::Input,
            },
            data: event.data,
        }
    }
}

impl From<RegionView> for abi::RegionView {
    fn from(region: RegionView) -> Self {
        Self {
            length: region.length,
            open: region.open,
        }
    }
}

impl From<Span> for abi::Span {
    fn from(span: Span) -> Self {
        Self {
            events: span.events.into_iter().map(Into::into).collect(),
            length: span.length,
            marks: span
                .marks
                .into_iter()
                .map(|Mark { time, label }| abi::Mark { time, label })
                .collect(),
            knots: span
                .knots
                .into_iter()
                .map(|Knot { before, after }| abi::Knot { before, after })
                .collect(),
        }
    }
}

impl From<abi::Span> for Span {
    fn from(span: abi::Span) -> Self {
        Self {
            events: from_plugin(span.events),
            length: span.length,
            marks: span
                .marks
                .into_iter()
                .map(|abi::Mark { time, label }| Mark { time, label })
                .collect(),
            knots: span
                .knots
                .into_iter()
                .map(|abi::Knot { before, after }| Knot { before, after })
                .collect(),
        }
    }
}

impl From<SpanContext<'_>> for abi::SpanContext {
    fn from(context: SpanContext<'_>) -> Self {
        Self {
            before: to_plugin(context.before),
            after: to_plugin(context.after),
            size: abi::TerminalSize {
                width: context.size.width,
                height: context.size.height,
            },
            screen_rewritten: context.screen_rewritten,
        }
    }
}
