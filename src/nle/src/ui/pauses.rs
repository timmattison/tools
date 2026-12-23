//! The pause tool of the timeline. A click on the timeline while the tool is
//! on puts a pause at the time of the click.

use dioxus::prelude::*;

use super::history::keep_keys_in_field;
use super::{edit_document, Document};
use crate::timeline::insert_pause;
use crate::types::Seconds;

/// The heading of the pause panel.
const PAUSES_HEADING: &str = "Pauses";
/// The hint of the pause panel.
const PAUSES_HINT: &str = "Turn on the Pause Tool of the timeline, and click the time of the pause. The new pause gets this duration.";
/// The label of the field for the duration of the next pause.
const PAUSE_DURATION_LABEL: &str = "Pause duration (s)";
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
    pub(super) fn toggle(mut self) {
        self.on.toggle();
    }

    /// Turns the tool off. A tool that is off already gets no write, so
    /// nothing renders again.
    pub(super) fn turn_off(mut self) {
        if *self.on.peek() {
            self.on.set(false);
        }
    }

    /// The next pause gets the duration `text`, in seconds.
    pub(super) fn set_duration(mut self, text: String) {
        self.duration.set(text);
    }

    /// Puts a pause at `click`, a time of the project timeline, into the
    /// project of the open document, as one edit (see
    /// `crate::timeline::insert_pause`). The tool gives the pause its duration.
    /// With no open document, nothing changes and the answer is `Ok`.
    ///
    /// # Errors
    /// Returns the reason when the duration is not a time, when `click` is past
    /// the end of the edited recording, and when the engine refuses the edit.
    pub(super) fn place(
        self,
        loaded: Signal<Option<Document>>,
        click: Seconds,
    ) -> Result<(), String> {
        let duration = pause_duration(&self.duration.peek())?;
        let edit = loaded
            .peek()
            .as_ref()
            .map(|open| insert_pause(&open.editor, click, duration));
        let Some(edit) = edit else {
            return Ok(());
        };
        edit_document(loaded, |_| edit)
    }
}

/// The pause panel: the field for the duration of the next pause of the pause
/// tool.
#[component]
pub(super) fn PausesPanel(pause_tool: PauseTool) -> Element {
    let duration = pause_tool.duration;
    rsx! {
        div { class: "edit-panel",
            h3 { {PAUSES_HEADING} }
            p { class: "edit-hint", {PAUSES_HINT} }
            label { class: "edit-field",
                {PAUSE_DURATION_LABEL}
                input {
                    r#type: "number",
                    step: "any",
                    min: "0",
                    value: "{duration}",
                    oninput: move |_| {},
                    onkeydown: keep_keys_in_field,
                }
            }
        }
    }
}

/// The duration of a pause that `text` gives, in seconds.
///
/// # Errors
/// Returns the reason when `text` is not a number, and when the number is not a
/// time: a time is finite and not below zero.
fn pause_duration(text: &str) -> Result<Seconds, String> {
    let number: f64 = text
        .trim()
        .parse()
        .map_err(|_| "the duration is not a number".to_owned())?;
    Seconds::new(number).map_err(|failure| failure.to_string())
}
