//! The plugins: it makes a filter of the pipeline, an analyzer, or a renderer from
//! a plugin folder.
//!
//! The crate `nle-plugins` reads the manifest and runs the component. This
//! module changes the types of the editor into the types of the plugin API, and
//! back. A filter plugin is thus a filter like a built-in filter: the region, the
//! checks of the times, the shift, and the sort stay in the pipeline.

use std::path::Path;
use std::sync::Arc;

use nle_plugins::{
    abi, ComponentFile, Host, Limits, LoadError, Manifest, Plugin, PluginFolder, PluginLog,
};

use crate::analysis::{Analysis, AnalyzerFn, Metric};
use crate::pipeline::{
    FilterFn, FilterRegistry, InPlaceFilterFn, Knot, Mark, RegionView, Span, SpanContext,
    SpanFilterFn,
};
use crate::renderers::{recent_input, FrameView, RendererFn};
use crate::types::{Event, EventType, FilterKind, FilterOptions};

pub mod development;
pub mod directory;
#[cfg(test)]
pub(crate) mod fixtures;
pub mod install;
pub mod store;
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

impl PluginFilter {
    /// Registers the filter in `registry` under `kind`, with the function of its
    /// form.
    pub fn register(&self, registry: &mut FilterRegistry, kind: FilterKind) {
        match self {
            Self::Events(filter) => {
                let filter = Arc::clone(filter);
                registry.register(kind, move |events, options| filter(events, options));
            }
            Self::InPlace(filter) => {
                let filter = Arc::clone(filter);
                registry.register_in_place(kind, move |events, region, options| {
                    filter(events, region, options)
                });
            }
            Self::Span(filter) => {
                let filter = Arc::clone(filter);
                registry.register_span(kind, move |span, context, options| {
                    filter(span, context, options)
                });
            }
        }
    }
}

/// The work of a plugin, by its type.
#[derive(Clone)]
pub enum PluginWork {
    /// It changes the events of a region.
    Filter(PluginFilter),
    /// It reads the edited recording.
    Analyzer(Arc<AnalyzerFn>),
    /// It draws on the frames of a video.
    Renderer(Arc<RendererFn>),
}

/// A plugin that the editor loaded.
#[derive(Clone)]
pub struct LoadedPlugin {
    /// The manifest of the plugin.
    pub manifest: Manifest,
    /// What the plugin wrote, over its load and all of its calls.
    pub log: PluginLog,
    /// The function that calls the plugin. An error of it names the plugin, its
    /// version, and the cause.
    pub work: PluginWork,
}

/// Loads the plugin in `folder`. Each call of the plugin gets `limits`.
///
/// # Errors
///
/// Gives a [`LoadError`] when the manifest breaks a rule, when the host does not
/// run the type of the plugin, or when its component does not agree with the
/// plugin API.
pub fn load(host: &Host, folder: &Path, limits: Limits) -> Result<LoadedPlugin, LoadError> {
    load_folder(host, &PluginFolder::open(folder)?, limits)
}

/// Loads the plugin in `folder`, whose manifest is open already.
fn load_folder(
    host: &Host,
    folder: &PluginFolder,
    limits: Limits,
) -> Result<LoadedPlugin, LoadError> {
    host.load_folder(folder, limits).map(loaded)
}

/// Loads the plugin of `manifest` from the bytes of `component`, which the
/// caller read before. Each call of the plugin gets `limits`.
fn load_component(
    host: &Host,
    manifest: &Manifest,
    component: &ComponentFile,
    limits: Limits,
) -> Result<LoadedPlugin, LoadError> {
    host.load_read(manifest, component, limits).map(loaded)
}

/// What the editor keeps of `plugin`.
fn loaded(plugin: Plugin) -> LoadedPlugin {
    LoadedPlugin {
        manifest: plugin.manifest().clone(),
        log: plugin.log().clone(),
        work: work(plugin),
    }
}

/// The function that calls `plugin`.
fn work(plugin: Plugin) -> PluginWork {
    PluginWork::Filter(match plugin {
        Plugin::Analyzer(plugin) => {
            return PluginWork::Analyzer(Arc::new(move |events, options| {
                plugin
                    .analyze(&to_plugin(events), options.as_object())
                    .map(Into::into)
                    .map_err(|error| error.to_string())
            }))
        }
        Plugin::Renderer(plugin) => {
            return PluginWork::Renderer(Arc::new(move |options: &FilterOptions| {
                let renderer = plugin
                    .prepare(options.as_object())
                    .map_err(|error| error.to_string())?;
                Ok(Box::new(move |canvas, view: &FrameView<'_>| {
                    let recent = recent_input(view.input, view.time, renderer.lookback_seconds());
                    let context = abi::RenderContext {
                        time: view.time,
                        grid: view.grid,
                        recent_input: to_plugin(recent),
                    };
                    renderer
                        .render(canvas, view.screen, &context)
                        .map_err(|error| error.to_string())
                }))
            }))
        }
        Plugin::Filter(plugin) => PluginFilter::Events(Arc::new(move |events, options| {
            plugin
                .apply(&to_plugin(events), options.as_object())
                .map(from_plugin)
                .map_err(|error| error.to_string())
        })),
        Plugin::InPlaceFilter(plugin) => {
            PluginFilter::InPlace(Arc::new(move |events, region, options| {
                plugin
                    .apply(&to_plugin(events), region.into(), options.as_object())
                    .map(from_plugin)
                    .map_err(|error| error.to_string())
            }))
        }
        Plugin::SpanFilter(plugin) => {
            PluginFilter::Span(Arc::new(move |span, context, options| {
                plugin
                    .apply(&span.into(), &context.into(), options.as_object())
                    .map(Into::into)
                    .map_err(|error| error.to_string())
            }))
        }
    })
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

impl From<abi::Mark> for Mark {
    fn from(abi::Mark { time, label }: abi::Mark) -> Self {
        Self { time, label }
    }
}

impl From<abi::Span> for Span {
    fn from(span: abi::Span) -> Self {
        Self {
            events: from_plugin(span.events),
            length: span.length,
            marks: span.marks.into_iter().map(Into::into).collect(),
            knots: span
                .knots
                .into_iter()
                .map(|abi::Knot { before, after }| Knot { before, after })
                .collect(),
        }
    }
}

impl From<abi::Analysis> for Analysis {
    fn from(analysis: abi::Analysis) -> Self {
        Self {
            marks: analysis.marks.into_iter().map(Into::into).collect(),
            metrics: analysis
                .metrics
                .into_iter()
                .map(|abi::Metric { name, value, unit }| Metric { name, value, unit })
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
