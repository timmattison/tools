//! The loaded plugins, one type for each form of a filter, one for an analyzer,
//! and one for a renderer.

use serde_json::{Map, Value};
use termvideo::Canvas;
use wasmtime::component::Resource;
use wasmtime::Store;

use crate::abi::analyzer::AnalyzerPluginPre;
use crate::abi::filter::FilterPluginPre;
use crate::abi::in_place_filter::InPlaceFilterPluginPre;
use crate::abi::renderer::RendererPluginPre;
use crate::abi::span_filter::SpanFilterPluginPre;
use crate::abi::{
    types, Analysis, Event, RegionView, RenderContext, Span, SpanContext, TerminalState,
};
use crate::error::{CallError, CallFailure};
use crate::log::PluginLog;
use crate::manifest::Manifest;
use crate::sandbox::{CallState, Sandbox};

/// What the plugins of each form have.
#[derive(Clone)]
pub(crate) struct Loaded {
    manifest: Manifest,
    sandbox: Sandbox,
    log: PluginLog,
}

impl Loaded {
    pub(crate) fn new(manifest: Manifest, sandbox: Sandbox) -> Self {
        Self {
            manifest,
            sandbox,
            log: PluginLog::default(),
        }
    }

    /// The log of the plugin, over its load and all of its calls.
    pub(crate) fn log(&self) -> &PluginLog {
        &self.log
    }

    /// Runs `body` in the sandbox, with the log of this plugin.
    pub(crate) fn run<R: Send>(
        &self,
        body: impl FnOnce(&mut Store<CallState>) -> wasmtime::Result<R> + Send,
    ) -> Result<R, CallFailure> {
        self.sandbox.run(&self.log, body)
    }

    /// The typed values of the options that the project sets, one for each
    /// option of the manifest.
    fn typed(&self, options: &Map<String, Value>) -> Result<Vec<types::OptionEntry>, CallError> {
        let entries = self.manifest.typed_options(options)?;
        Ok(entries.into_iter().map(Into::into).collect())
    }

    /// Calls the function of the plugin: `body` gets a new store and the typed
    /// options, and it gives the answer of the plugin.
    fn call<R: Send>(
        &self,
        options: &Map<String, Value>,
        body: impl FnOnce(
                &mut Store<CallState>,
                &[types::OptionEntry],
            ) -> wasmtime::Result<Result<R, String>>
            + Send,
    ) -> Result<R, CallError> {
        let entries = self.typed(options)?;
        self.answer(|store| body(store, &entries))
    }

    /// Runs `body`, which gives the answer of the plugin. An error names the
    /// plugin.
    fn answer<R: Send>(
        &self,
        body: impl FnOnce(&mut Store<CallState>) -> wasmtime::Result<Result<R, String>> + Send,
    ) -> Result<R, CallError> {
        self.run(body)
            .and_then(|answer| answer.map_err(CallFailure::Answer))
            .map_err(|failure| CallError::Call {
                plugin: self.manifest.name().clone(),
                version: self.manifest.version().clone(),
                plugin_type: self.manifest.plugin_type(),
                failure,
            })
    }
}

/// A plugin of the event form. A clone is the same plugin, with the same log.
#[derive(Clone)]
pub struct FilterPlugin {
    loaded: Loaded,
    pre: FilterPluginPre<CallState>,
}

impl FilterPlugin {
    pub(crate) fn new(loaded: Loaded, pre: FilterPluginPre<CallState>) -> Self {
        Self { loaded, pre }
    }

    /// Runs the filter over the events of a region. The interface `filter` of
    /// the WIT package gives the rules. `options` is the options that the
    /// project sets.
    ///
    /// # Errors
    ///
    /// Gives a [`CallError`] when the options do not agree with the manifest,
    /// when the plugin answers an error, or when the call fails.
    pub fn apply(
        &self,
        events: &[Event],
        options: &Map<String, Value>,
    ) -> Result<Vec<Event>, CallError> {
        self.loaded.call(options, |store, options| {
            let plugin = self.pre.instantiate(&mut *store)?;
            plugin
                .nle_plugin_filter()
                .call_apply(store, events, options)
        })
    }
}

/// A plugin of the in-place form. A clone is the same plugin, with the same log.
#[derive(Clone)]
pub struct InPlaceFilterPlugin {
    loaded: Loaded,
    pre: InPlaceFilterPluginPre<CallState>,
}

impl InPlaceFilterPlugin {
    pub(crate) fn new(loaded: Loaded, pre: InPlaceFilterPluginPre<CallState>) -> Self {
        Self { loaded, pre }
    }

    /// Runs the filter over the events of `region`. The interface
    /// `in-place-filter` of the WIT package gives the rules. `options` is the
    /// options that the project sets.
    ///
    /// # Errors
    ///
    /// Gives a [`CallError`] when the options do not agree with the manifest,
    /// when the plugin answers an error, or when the call fails.
    pub fn apply(
        &self,
        events: &[Event],
        region: RegionView,
        options: &Map<String, Value>,
    ) -> Result<Vec<Event>, CallError> {
        self.loaded.call(options, |store, options| {
            let plugin = self.pre.instantiate(&mut *store)?;
            plugin
                .nle_plugin_in_place_filter()
                .call_apply(store, events, region, options)
        })
    }
}

/// A plugin of the span form. A clone is the same plugin, with the same log.
#[derive(Clone)]
pub struct SpanFilterPlugin {
    loaded: Loaded,
    pre: SpanFilterPluginPre<CallState>,
}

impl SpanFilterPlugin {
    pub(crate) fn new(loaded: Loaded, pre: SpanFilterPluginPre<CallState>) -> Self {
        Self { loaded, pre }
    }

    /// Runs the filter over `region`. The interface `span-filter` of the WIT
    /// package gives the rules. `options` is the options that the project
    /// sets.
    ///
    /// # Errors
    ///
    /// Gives a [`CallError`] when the options do not agree with the manifest,
    /// when the plugin answers an error, or when the call fails.
    pub fn apply(
        &self,
        region: &Span,
        context: &SpanContext,
        options: &Map<String, Value>,
    ) -> Result<Span, CallError> {
        self.loaded.call(options, |store, options| {
            let plugin = self.pre.instantiate(&mut *store)?;
            plugin
                .nle_plugin_span_filter()
                .call_apply(store, region, context, options)
        })
    }
}

/// An analyzer plugin. A clone is the same plugin, with the same log.
#[derive(Clone)]
pub struct AnalyzerPlugin {
    loaded: Loaded,
    pre: AnalyzerPluginPre<CallState>,
}

impl AnalyzerPlugin {
    pub(crate) fn new(loaded: Loaded, pre: AnalyzerPluginPre<CallState>) -> Self {
        Self { loaded, pre }
    }

    /// Runs the analyzer over the events of the whole timeline. The interface
    /// `analyzer` of the WIT package gives the rules. `options` is the options
    /// that the project sets.
    ///
    /// # Errors
    ///
    /// Gives a [`CallError`] when the options do not agree with the manifest,
    /// when the plugin answers an error, or when the call fails.
    pub fn analyze(
        &self,
        events: &[Event],
        options: &Map<String, Value>,
    ) -> Result<Analysis, CallError> {
        self.loaded.call(options, |store, options| {
            let plugin = self.pre.instantiate(&mut *store)?;
            plugin
                .nle_plugin_analyzer()
                .call_analyze(store, events, options)
        })
    }
}

/// A renderer plugin. A clone is the same plugin, with the same log.
#[derive(Clone)]
pub struct RendererPlugin {
    loaded: Loaded,
    pre: RendererPluginPre<CallState>,
}

impl RendererPlugin {
    pub(crate) fn new(loaded: Loaded, pre: RendererPluginPre<CallState>) -> Self {
        Self { loaded, pre }
    }

    /// Gives the renderer the options that the project sets. An export calls it
    /// before the first frame, thus a wrong option does not stop an export in the
    /// middle of a video.
    ///
    /// # Errors
    ///
    /// Gives a [`CallError`] when the options do not agree with the manifest.
    pub fn prepare(&self, options: &Map<String, Value>) -> Result<PreparedRenderer, CallError> {
        Ok(PreparedRenderer {
            plugin: self.clone(),
            options: self.loaded.typed(options)?,
        })
    }
}

/// A renderer plugin with its options, which draws on the frames of a video.
pub struct PreparedRenderer {
    plugin: RendererPlugin,
    options: Vec<types::OptionEntry>,
}

impl PreparedRenderer {
    /// Draws on `canvas`, which holds the frame of `context` and `state`, and
    /// gives the canvas back. The interface `renderer` of the WIT package gives
    /// the rules.
    ///
    /// # Errors
    ///
    /// Gives a [`CallError`] when the plugin answers an error, or when the call
    /// fails. The canvas is then gone.
    pub fn render(
        &self,
        canvas: Canvas,
        state: &TerminalState,
        context: &RenderContext,
    ) -> Result<Canvas, CallError> {
        let RendererPlugin { loaded, pre } = &self.plugin;
        loaded.answer(|store| {
            let plugin = pre.instantiate(&mut *store)?;
            let frame = store.data_mut().put_frame(canvas)?;
            // The plugin borrows the frame, thus the host still owns it after the
            // call.
            let borrowed = Resource::new_borrow(frame.rep());
            let answer = plugin.nle_plugin_renderer().call_render(
                &mut *store,
                state,
                borrowed,
                context,
                &self.options,
            )?;
            let canvas = store.data_mut().take_frame(frame)?;
            Ok(answer.map(|()| canvas))
        })
    }

    /// The seconds of input before a frame that the plugin asks for in its
    /// manifest.
    #[must_use]
    pub fn lookback_seconds(&self) -> f64 {
        self.plugin.loaded.manifest.lookback_seconds()
    }
}

/// A loaded plugin, by its type.
#[derive(Clone)]
pub enum Plugin {
    /// A filter of the event form.
    Filter(FilterPlugin),
    /// A filter of the in-place form.
    InPlaceFilter(InPlaceFilterPlugin),
    /// A filter of the span form.
    SpanFilter(SpanFilterPlugin),
    /// An analyzer.
    Analyzer(AnalyzerPlugin),
    /// A renderer.
    Renderer(RendererPlugin),
}

impl Plugin {
    fn loaded(&self) -> &Loaded {
        match self {
            Self::Filter(plugin) => &plugin.loaded,
            Self::InPlaceFilter(plugin) => &plugin.loaded,
            Self::SpanFilter(plugin) => &plugin.loaded,
            Self::Analyzer(plugin) => &plugin.loaded,
            Self::Renderer(plugin) => &plugin.loaded,
        }
    }

    /// The manifest of the plugin.
    #[must_use]
    pub fn manifest(&self) -> &Manifest {
        &self.loaded().manifest
    }

    /// The log of the plugin, over its load and all of its calls.
    #[must_use]
    pub fn log(&self) -> &PluginLog {
        self.loaded().log()
    }
}
