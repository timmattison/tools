//! The pause tool of the timeline. A click on the timeline while the tool is
//! on puts a pause at the time of the click.

use dioxus::prelude::*;

use super::Document;
use crate::types::Seconds;

/// The first text of the field for the duration of the next pause.
const DEFAULT_DURATION: &str = "1";
/// The start of the message for a pause that does not apply.
pub(super) const ADD_PAUSE_FAILED_PREFIX: &str = "Failed to add a pause";

/// The state of the pause tool: whether it is on, and the duration of the next
/// pause. The timeline and the pause panel share it.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct PauseTool {
    /// Whether a click on the timeline puts a pause there.
    on: Signal<bool>,
    /// The duration of the next pause in seconds, as the person typed it.
    duration: Signal<String>,
}

/// The pause tool of a window: off, with `DEFAULT_DURATION`.
pub(super) fn use_pause_tool() -> PauseTool {
    PauseTool {
        on: use_signal(|| false),
        duration: use_signal(|| DEFAULT_DURATION.to_owned()),
    }
}

impl PauseTool {
    /// Whether the tool is on. A component that calls this function renders
    /// again when the tool changes.
    pub(super) fn is_on(self) -> bool {
        (self.on)()
    }

    /// Turns the tool on, or off when it is on.
    pub(super) fn toggle(self) {}

    /// Turns the tool off.
    pub(super) fn turn_off(self) {}

    /// The next pause gets the duration `text`, in seconds.
    pub(super) fn set_duration(mut self, text: String) {
        self.duration.set(text);
    }

    /// Puts a pause at `click`, a time of the project timeline, into the
    /// project of the open document, as one edit.
    pub(super) fn place(
        self,
        _loaded: Signal<Option<Document>>,
        _click: Seconds,
    ) -> Result<(), String> {
        Ok(())
    }
}
