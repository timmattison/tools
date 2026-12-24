//! The pause tool of the timeline, and the pause panel of the properties
//! panel. A click on the timeline while the tool is on puts a pause at the time
//! of the click, with the duration that the panel holds. The panel also changes
//! the duration of each pause of the project, and removes it. Each change is one
//! edit of the project, so one undo takes it back. The math of the times is in
//! `crate::timeline`.

use dioxus::prelude::*;

use super::history::keep_keys_in_field;
use super::{edit_document, report, Document, REMOVE_LABEL};
use crate::editor::{Edit, Editor};
use crate::error::NleError;
use crate::format::format_clock;
use crate::timeline::{insert_pause, pause_marks, remove_pause, resize_pause, PauseMark};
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
/// The start of the message for a new duration of a pause that does not apply.
const CHANGE_PAUSE_FAILED_PREFIX: &str = "Failed to change the pause";
/// The start of the message for a pause that the engine does not remove.
const REMOVE_PAUSE_FAILED_PREFIX: &str = "Failed to remove the pause";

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
/// tool, and one row for each pause of the project, in the order of their
/// times. A row has a field that changes the duration of its pause, and a
/// Remove button. Each change and each Remove is one edit, and `on_result` gets
/// its outcome.
#[component]
pub(super) fn PausesPanel(
    loaded: Signal<Option<Document>>,
    pause_tool: PauseTool,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let duration = pause_tool.duration;
    // A refused text changes no pause, so nothing else renders the panel again.
    // The panel reads this count, and each refusal changes it. The render then
    // gives the field the duration of its pause again.
    let mut refusals = use_signal(|| 0_u64);
    let _ = refusals.read();
    let marks = loaded
        .read()
        .as_ref()
        .map(|open| pause_marks(&open.editor))
        .unwrap_or_default();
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
                    oninput: move |event| pause_tool.set_duration(event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            for mark in marks {
                div { class: "edit-row", key: "{mark.index}",
                    label { class: "edit-field",
                        {pause_label(&mark)}
                        input {
                            r#type: "number",
                            step: "any",
                            min: "0",
                            value: "{mark.duration.get()}",
                            onchange: move |event| {
                                let outcome = change_duration(loaded, mark.index, &event.value());
                                if outcome.is_err() {
                                    refusals.with_mut(|count| *count = count.wrapping_add(1));
                                }
                                report(on_result, CHANGE_PAUSE_FAILED_PREFIX, outcome);
                            },
                            onkeydown: keep_keys_in_field,
                        }
                    }
                    button {
                        onclick: move |_| {
                            let outcome = remove(loaded, mark.index);
                            report(on_result, REMOVE_PAUSE_FAILED_PREFIX, outcome);
                        },
                        {REMOVE_LABEL}
                    }
                }
            }
        }
    }
}

/// The label of the field of the pause `mark`: its time, as the timeline shows
/// it. A pause of a project that does not render has no time. The label of the
/// pause that the render refuses says that it is past the end.
fn pause_label(mark: &PauseMark) -> String {
    if mark.past_end {
        return "Pause past the end, duration (s)".to_owned();
    }
    mark.time.map_or_else(
        || "Pause, duration (s)".to_owned(),
        |time| format!("Pause at {}, duration (s)", format_clock(time, true)),
    )
}

/// Gives the pause at `index` in the filters of the project the duration
/// `text`, in seconds, as one edit. A duration that the pause has already makes
/// no edit, so no empty undo step appears.
///
/// # Errors
/// Returns the reason when `text` is not a time, and when the engine refuses
/// the edit.
fn change_duration(
    loaded: Signal<Option<Document>>,
    index: usize,
    text: &str,
) -> Result<(), String> {
    let duration = pause_duration(text)?;
    let edit = pause_edit(loaded, |editor| resize_pause(editor, index, duration))?;
    edit.map_or(Ok(()), |edit| edit_document(loaded, |_| Ok(edit)))
}

/// Removes the pause at `index` in the filters of the project, as one edit.
/// When the project renders, the engine refuses a removal after which the
/// project does not render. When the project does not render already, the
/// removal applies with no render check, because else two pauses past the end
/// of the recording hold each other in the project. `remove_pause` refuses a
/// removal that can move a later pause. With no open document, or no edit,
/// nothing changes and the answer is `Ok`.
///
/// # Errors
/// Returns the reason when the edit cannot be made, and when the engine
/// refuses the edit.
fn remove(loaded: Signal<Option<Document>>, index: usize) -> Result<(), String> {
    // Each `peek` guard ends with its statement, because the edit takes a
    // write borrow.
    let renders = loaded
        .peek()
        .as_ref()
        .is_some_and(|open| open.editor.rendered_stages().is_ok());
    let Some(edit) = pause_edit(loaded, |editor| remove_pause(editor, index))? else {
        return Ok(());
    };
    if renders {
        edit_document(loaded, |_| Ok(edit))
    } else {
        super::chapters::edit_document(loaded, |_| edit)
    }
}

/// The edit that `edit_of` gives for the editor of the open document. It
/// applies nothing. It gives `None` with no open document, or when `edit_of`
/// gives no edit.
///
/// # Errors
/// Returns the reason when `edit_of` fails.
fn pause_edit(
    loaded: Signal<Option<Document>>,
    edit_of: impl FnOnce(&Editor) -> Result<Option<Edit>, NleError>,
) -> Result<Option<Edit>, String> {
    loaded
        .peek()
        .as_ref()
        .map_or(Ok(None), |open| edit_of(&open.editor))
        .map_err(|failure| failure.to_string())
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
