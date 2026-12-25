//! The zoom panel of the properties sidebar: a form to add, edit, and remove
//! zooms, and the list of the zooms of the project.
//!
//! The start of a zoom is a time on the timeline before the filters, from a text
//! field, like the start of an annotation. The preview shows no zoom, thus the
//! panel names the cells of the region with numbers.

use dioxus::prelude::*;

use super::annotations::{
    cell, number, region_text, AFTER_THE_END, CANCEL_LABEL, DURATION_LABEL, DURATION_ZERO,
    EDIT_LABEL, FIRST_COLUMN_LABEL, FIRST_ROW_LABEL, LAST_COLUMN_LABEL, LAST_ROW_LABEL,
    REMOVE_LABEL, START_LABEL, TIME_PLACEHOLDER,
};
use super::chapters::{edit_document, report};
use super::history::keep_keys_in_field;
use super::Document;
use crate::editor::Edit;
use crate::format::{format_clock, parse_clock};
use crate::types::Seconds;
use crate::zoom::{ZoomContent, ZoomMarker, ZoomRegion, MAX_LEVEL, MIN_LEVEL};

/// The heading of the panel.
const ZOOMS_HEADING: &str = "Zooms";
/// The label of the level field.
const LEVEL_LABEL: &str = "Level";
/// The label of the field for the time of the move in and of the move back.
const TRANSITION_LABEL: &str = "Transition time";
/// The text of the button that adds a zoom.
const ADD_LABEL: &str = "Add Zoom";
/// The text of the button that saves the zoom in edit.
const SAVE_LABEL: &str = "Save Zoom";
/// The text of the list with no zoom.
const NO_ZOOMS: &str = "No zooms yet";
/// The start of the message for a zoom change that failed.
const FAILED_PREFIX: &str = "Failed to change the zooms";

/// The text of the zoom form, and the marker that the form edits.
#[derive(Clone, Debug, PartialEq)]
struct Form {
    start: String,
    duration: String,
    level: String,
    first_row: String,
    last_row: String,
    first_column: String,
    last_column: String,
    transition: String,
    /// The marker that the form edits, as the project held it when Edit put it
    /// in the form. `None` when the form adds a marker.
    target: Option<ZoomMarker>,
}

impl Default for Form {
    /// The form of a new zoom, with no start. At level 2, the view shows half the
    /// columns and half the rows. Thus the region is the top left quarter of a
    /// screen of 80x24 cells.
    fn default() -> Self {
        Self {
            start: String::new(),
            duration: "3".to_owned(),
            level: "2".to_owned(),
            first_row: "0".to_owned(),
            last_row: "11".to_owned(),
            first_column: "0".to_owned(),
            last_column: "39".to_owned(),
            transition: "0.5".to_owned(),
            target: None,
        }
    }
}

impl Form {
    /// The form of `marker`, with `marker` as its target.
    fn from_marker(marker: &ZoomMarker) -> Self {
        let ZoomContent {
            level,
            region,
            transition_duration,
        } = &marker.content;
        Self {
            start: format!("{}", marker.start.get()),
            duration: format!("{}", marker.duration.get()),
            level: format!("{level}"),
            first_row: format!("{}", region.first_row),
            last_row: format!("{}", region.last_row),
            first_column: format!("{}", region.first_column),
            last_column: format!("{}", region.last_column),
            transition: format!("{}", transition_duration.get()),
            target: Some(marker.clone()),
        }
    }

    /// Reads the start, the duration, and the content from the fields.
    ///
    /// # Errors
    /// Returns the message of the first field that is not good, or the message
    /// of `ZoomContent::check`.
    fn read(&self) -> Result<(Seconds, Seconds, ZoomContent), String> {
        let start = parse_clock(&self.start)?;
        let duration = parse_clock(&self.duration)?;
        if duration.get() <= 0.0 {
            return Err(DURATION_ZERO.to_owned());
        }
        let level = number("level", &self.level)?;
        let region = ZoomRegion {
            first_row: cell("first row", &self.first_row)?,
            last_row: cell("last row", &self.last_row)?,
            first_column: cell("first column", &self.first_column)?,
            last_column: cell("last column", &self.last_column)?,
        };
        let transition = number("transition time", &self.transition)?;
        let content = ZoomContent {
            level,
            region,
            transition_duration: Seconds::new(transition).map_err(|_| {
                format!("the transition time {transition} s is not a time of 0 s or more")
            })?,
        };
        content.check()?;
        Ok((start, duration, content))
    }

    /// The form as it is for a project with these `zooms`.
    ///
    /// An undo or a redo can remove the marker, change it, or give its id to a
    /// different marker. Thus a form whose exact marker the project does not hold
    /// is the default form. The panel does not keep that default form, thus a
    /// change that gives back the exact marker gives back this form too.
    fn for_zooms(&self, zooms: &[ZoomMarker]) -> Self {
        match &self.target {
            Some(target) if !zooms.contains(target) => Self::default(),
            _ => self.clone(),
        }
    }
}

/// The form as the panel shows it for the project now.
fn current_form(form: Signal<Form>, loaded: Signal<Option<Document>>) -> Form {
    let document = loaded.read();
    let zooms = document
        .as_ref()
        .map_or(&[][..], |open| &open.editor.project().zooms[..]);
    form.read().for_zooms(zooms)
}

/// One row of the list: a marker, and whether it starts at the end of the
/// timeline or later, where the render drops the zoom.
struct Row {
    marker: ZoomMarker,
    late: bool,
}

/// The rows of the open document, in the order of their start. With no open
/// document, there is no row.
fn rows_of(document: Option<&Document>) -> Vec<Row> {
    let Some(open) = document else {
        return Vec::new();
    };
    let project = open.editor.project();
    let end = crate::splice::timeline_end(project);
    project
        .zooms_in_order()
        .into_iter()
        .map(|marker| Row {
            marker: marker.clone(),
            late: marker.start.get() >= end,
        })
        .collect()
}

/// The level of a zoom that shows `content`, as the list and the timeline show
/// it, for example `2x`.
pub(super) fn level_text(content: &ZoomContent) -> String {
    format!("{}x", content.level)
}

/// The region of a zoom that shows `content`, as the list and the timeline show
/// it.
pub(super) fn place_text(content: &ZoomContent) -> String {
    let region = content.region;
    region_text(
        [region.first_row, region.last_row],
        [region.first_column, region.last_column],
    )
}

/// The zoom panel: the form, and one row for each zoom of the project.
/// `on_result` gets the outcome of each Add Zoom, Save Zoom, and Remove. Edit and
/// Cancel change no project, so they send nothing.
#[component]
pub(super) fn ZoomsPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut form = use_signal(Form::default);
    let rows = rows_of(loaded.read().as_ref());
    let shown = current_form(form, loaded);
    let button_label = if shown.target.is_some() {
        SAVE_LABEL
    } else {
        ADD_LABEL
    };
    // Each field changes the form as the project has it now, with one setter.
    let change = move |set: fn(&mut Form, String), value: String| {
        let mut form = form;
        let mut next = current_form(form, loaded);
        set(&mut next, value);
        form.set(next);
    };
    let time_field = move |label: &'static str, value: &str, set: fn(&mut Form, String)| {
        rsx! {
            label { class: "annotation-field",
                {label}
                input {
                    r#type: "text",
                    placeholder: TIME_PLACEHOLDER,
                    value: "{value}",
                    oninput: move |event| change(set, event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
        }
    };
    // A field for a number from `min` to `max`, or with no `max`, from `min` on.
    // The browser steps it by `step`, and `Form::read` does the check of the value.
    let number_field = move |label: &'static str,
                             value: &str,
                             (min, max, step): (f64, Option<f64>, f64),
                             set: fn(&mut Form, String)| {
        rsx! {
            label { class: "annotation-field",
                {label}
                input {
                    r#type: "number",
                    min: "{min}",
                    max: max.map(|max| max.to_string()),
                    step: "{step}",
                    value: "{value}",
                    oninput: move |event| change(set, event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
        }
    };
    let cells = (0.0, None, 1.0);
    rsx! {
        div { class: "zooms-panel",
            h3 { {ZOOMS_HEADING} }
            {time_field(START_LABEL, &shown.start, |f, v| f.start = v)}
            {time_field(DURATION_LABEL, &shown.duration, |f, v| f.duration = v)}
            {number_field(LEVEL_LABEL, &shown.level, (MIN_LEVEL, Some(MAX_LEVEL), 0.25), |f, v| f.level = v)}
            {number_field(FIRST_ROW_LABEL, &shown.first_row, cells, |f, v| f.first_row = v)}
            {number_field(LAST_ROW_LABEL, &shown.last_row, cells, |f, v| f.last_row = v)}
            {number_field(FIRST_COLUMN_LABEL, &shown.first_column, cells, |f, v| f.first_column = v)}
            {number_field(LAST_COLUMN_LABEL, &shown.last_column, cells, |f, v| f.last_column = v)}
            {number_field(TRANSITION_LABEL, &shown.transition, (0.0, None, 0.05), |f, v| f.transition = v)}
            button {
                onclick: move |_| {
                    let current = current_form(form, loaded);
                    let outcome = current.read().and_then(|(start, duration, content)| {
                        let target = current.target.as_ref().map(|marker| marker.id);
                        edit_document(loaded, |project| {
                            let zoom = ZoomMarker {
                                id: target.unwrap_or_else(|| project.next_zoom_id()),
                                start,
                                duration,
                                content,
                            };
                            if target.is_some() {
                                Edit::UpdateZoom { zoom }
                            } else {
                                Edit::AddZoom { zoom }
                            }
                        })
                    });
                    if outcome.is_ok() {
                        form.set(Form::default());
                    }
                    report(on_result, FAILED_PREFIX, outcome);
                },
                {button_label}
            }
            if shown.target.is_some() {
                button {
                    onclick: move |_| form.set(Form::default()),
                    {CANCEL_LABEL}
                }
            }
            if rows.is_empty() {
                p { class: "placeholder", {NO_ZOOMS} }
            }
            for row in rows {
                div { class: "annotation-row", key: "{row.marker.id.0}",
                    span { class: "annotation-time",
                        {format_clock(row.marker.start.get(), true)}
                    }
                    span { class: "annotation-text", {level_text(&row.marker.content)} }
                    span { class: "annotation-place", {place_text(&row.marker.content)} }
                    if row.late {
                        span { class: "annotation-late", {AFTER_THE_END} }
                    }
                    button {
                        onclick: {
                            let marker = row.marker.clone();
                            move |_| form.set(Form::from_marker(&marker))
                        },
                        {EDIT_LABEL}
                    }
                    button {
                        onclick: move |_| {
                            let id = row.marker.id;
                            let was_in_edit = current_form(form, loaded)
                                .target
                                .is_some_and(|marker| marker.id == id);
                            let outcome = edit_document(loaded, |_| Edit::RemoveZoom { id });
                            if outcome.is_ok() && was_in_edit {
                                form.set(Form::default());
                            }
                            report(on_result, FAILED_PREFIX, outcome);
                        },
                        {REMOVE_LABEL}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests;
