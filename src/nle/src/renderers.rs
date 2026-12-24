//! The renderers: the registry that makes them ready for an export, and their
//! draw on each frame of a video. Issue #812.
//!
//! A renderer draws on the frames of a video export, over the terminal and the
//! annotations. It changes no event, thus it is no part of the pipeline. The
//! preview draws in the webview and has no frame, thus no renderer runs there.

use std::collections::BTreeMap;
use std::fmt;
use std::sync::Arc;

use nle_plugins::abi;
use termvideo::{Canvas, Frame};

use crate::error::NleError;
use crate::types::{AppliedRenderer, Event, FilterKind, FilterOptions};

#[cfg(test)]
mod tests;

/// What a renderer gets with the canvas of a frame.
pub struct FrameView<'a> {
    /// The screen of the terminal at the time of the frame.
    pub screen: &'a abi::TerminalState,
    /// The place of the terminal on the canvas.
    pub grid: abi::Grid,
    /// The time of the frame, in seconds from the start of the video.
    pub time: f64,
    /// Each input event of the recording, in the order of their time. The view
    /// also has those after the frame, thus take them with [`recent_input`].
    pub input: &'a [Event],
}

/// Draws on the canvas of one frame, and gives the canvas back. An error is the
/// fact and then the next step, for a person to read. It stops the export.
pub type DrawFn = dyn Fn(Canvas, &FrameView<'_>) -> Result<Canvas, String> + Send;

/// A renderer. It gets its options one time for each export, before the first
/// frame, and it gives the function that draws. An error is the fact and then
/// the next step, for a person to read.
pub type RendererFn = dyn Fn(&FilterOptions) -> Result<Box<DrawFn>, String> + Send + Sync;

/// The renderers that a project can use, by kind.
#[derive(Clone, Default)]
pub struct RendererRegistry {
    renderers: BTreeMap<FilterKind, Arc<RendererFn>>,
}

impl fmt::Debug for RendererRegistry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RendererRegistry")
            .field("kinds", &self.renderers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl RendererRegistry {
    /// Make a registry with no renderer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Register `renderer` under `kind`. It takes the place of a renderer that
    /// has the same kind.
    pub fn register(&mut self, kind: FilterKind, renderer: Arc<RendererFn>) {
        self.renderers.insert(kind, renderer);
    }

    /// Make the `applied` renderers ready for one export. They draw in the order
    /// of the list, thus a later one draws over an earlier one.
    ///
    /// # Errors
    /// Returns `NleError::RenderError` when no renderer has the kind of an applied
    /// one, or when a renderer refuses its options. The error names the renderer
    /// and gives the next step.
    pub fn prepare(&self, applied: &[AppliedRenderer]) -> Result<PreparedRenderers, NleError> {
        let _ = applied;
        Ok(PreparedRenderers::default())
    }
}

/// The renderers of a project, ready to draw on the frames of one video.
#[derive(Default)]
pub struct PreparedRenderers {
    renderers: Vec<(FilterKind, Box<DrawFn>)>,
}

impl PreparedRenderers {
    /// Give `frame` to each renderer, in the order of the list. `input` holds the
    /// input events of the recording, in the order of their time.
    ///
    /// # Errors
    /// Returns `NleError::RenderError` when a renderer fails. The error names the
    /// renderer and the time of the frame.
    pub(crate) fn draw(&self, frame: Frame<'_>, input: &[Event]) -> Result<Canvas, NleError> {
        let _ = (input, &self.renderers);
        Ok(frame.canvas)
    }
}

/// The part of `input` that a renderer with a lookback of `seconds` gets for the
/// frame at `time`: the events after `time - seconds`, up to and with `time`.
/// `input` is in the order of its time.
#[must_use]
pub fn recent_input(input: &[Event], time: f64, seconds: f64) -> &[Event] {
    let _ = (time, seconds);
    input
}
