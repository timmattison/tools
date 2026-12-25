//! The annotation panel of the properties sidebar: the presets, a form to add,
//! edit, and remove annotations, and the list of the annotations of the
//! project. The menu of the kinds selects a text or a highlight, and the form
//! shows only the fields of that kind.
//!
//! The start of an annotation is a time on the timeline before the filters,
//! from a text field, like the time of a chapter. The panel does not read the
//! playhead, because the playhead is a time of the edited recording. A drag of
//! the bar of an annotation on the timeline also changes its start or its
//! duration, and an open edit of that annotation takes the new times (see
//! `Form::for_annotations`).

use dioxus::prelude::*;

use super::chapters::{edit_document, report};
use super::history::keep_keys_in_field;
use super::Document;
use crate::annotation::{
    AnnotationContent, AnnotationMarker, AnnotationPosition, AnnotationPreset, AnnotationShape,
    AnnotationStyle, AnnotationText, AnnotationTransition, ArrowDirection, HexColor, Highlight,
};
use crate::editor::Edit;
use crate::format::{format_clock, parse_clock};
use crate::types::Seconds;

/// The heading of the panel.
const ANNOTATIONS_HEADING: &str = "Annotations";
/// The label of the row of preset buttons.
const PRESETS_LABEL: &str = "Presets";
/// The label of the start field.
const START_LABEL: &str = "Start";
/// The example in the start field.
const TIME_PLACEHOLDER: &str = "1:23.5";
/// The label of the duration field.
const DURATION_LABEL: &str = "Duration";
/// The label of the menu of the kinds.
const KIND_LABEL: &str = "Kind";
/// The label of the text field, and the name of a text in the menu of the kinds.
const TEXT_LABEL: &str = "Text";
/// The label of the position menu.
const POSITION_LABEL: &str = "Position";
/// The menu text and the value of the band above the terminal.
const ABOVE_LABEL: &str = "Above";
const VALUE_ABOVE: &str = "above";
/// The menu text and the value of the band below the terminal.
const BELOW_LABEL: &str = "Below";
const VALUE_BELOW: &str = "below";
/// The menu text and the value of the box over the terminal.
const OVERLAY_LABEL: &str = "Overlay";
const VALUE_OVERLAY: &str = "overlay";
/// The label of the row field.
const ROW_LABEL: &str = "Row";
/// The label of the column field.
const COLUMN_LABEL: &str = "Column";
/// The labels of the fields of a region. The last row and the last column are
/// in the region.
const FIRST_ROW_LABEL: &str = "First row";
const LAST_ROW_LABEL: &str = "Last row";
const FIRST_COLUMN_LABEL: &str = "First column";
const LAST_COLUMN_LABEL: &str = "Last column";
/// The label of the direction menu of an arrow.
const DIRECTION_LABEL: &str = "Direction";
/// The label of the color field of a box and of an arrow.
const COLOR_LABEL: &str = "Color";
/// The label of the background color field.
const BACKGROUND_LABEL: &str = "Background";
/// The label of the text color field.
const FOREGROUND_LABEL: &str = "Text color";
/// The label of the font scale field.
const FONT_SCALE_LABEL: &str = "Font scale";
/// The label of the corner radius field.
const CORNER_RADIUS_LABEL: &str = "Corner radius";
/// The label of the transition menu.
const TRANSITION_LABEL: &str = "Transition";
/// The menu text and the value of an annotation that appears at once.
const INSTANT_LABEL: &str = "Instant";
const VALUE_INSTANT: &str = "instant";
/// The menu text and the value of an annotation that fades.
const FADE_LABEL: &str = "Fade";
const VALUE_FADE: &str = "fade";
/// The label of the fade time field.
const FADE_TIME_LABEL: &str = "Fade time";
/// The text of the button that adds an annotation.
const ADD_LABEL: &str = "Add Annotation";
/// The text of the button that saves the annotation that is edited.
const SAVE_LABEL: &str = "Save Annotation";
/// The text of the button that ends an edit.
const CANCEL_LABEL: &str = "Cancel";
/// The text of a project with no annotation.
const NO_ANNOTATIONS: &str = "No annotations yet";
/// The name of a highlight that dims each row outside a range.
const ROWS_LABEL: &str = "Row range";
/// The name of a highlight that draws a border around a region.
const BOX_LABEL: &str = "Box";
/// The name of a highlight that points at a cell.
const ARROW_LABEL: &str = "Arrow";
/// The place of a band above the terminal, as the list says it.
const PLACE_ABOVE: &str = "above";
/// The place of a band below the terminal, as the list says it.
const PLACE_BELOW: &str = "below";
/// The note on an annotation that starts at the end of the timeline or later.
/// The render drops such an annotation.
const AFTER_THE_END: &str = "after the end";
/// The text of the button that edits an annotation.
const EDIT_LABEL: &str = "Edit";
/// The text of the button that removes an annotation.
const REMOVE_LABEL: &str = "Remove";
/// The notice of the export bar for a video, which draws no highlight.
const VIDEO_NOTICE: &str = "A video does not show the highlights. Export a web page to show them.";
/// The start of the message for an annotation change that failed, in this panel
/// and on the timeline.
pub(super) const FAILED_PREFIX: &str = "Failed to change the annotations";
/// The duration of a new annotation, in the text of the field.
const DEFAULT_DURATION: &str = "3";
/// The reason for a duration of 0.
const DURATION_ZERO: &str = "the duration is not above 0";

/// What the annotation of the form shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KindChoice {
    Text,
    Rows,
    Box,
    Arrow,
}

/// Each kind of the menu, with its value and its text.
const KINDS: [(KindChoice, &str, &str); 4] = [
    (KindChoice::Text, "text", TEXT_LABEL),
    (KindChoice::Rows, "rows", ROWS_LABEL),
    (KindChoice::Box, "box", BOX_LABEL),
    (KindChoice::Arrow, "arrow", ARROW_LABEL),
];

/// Each direction of the menu, with its text. `direction_text` gives its value.
const DIRECTIONS: [(ArrowDirection, &str); 4] = [
    (ArrowDirection::Up, "Up"),
    (ArrowDirection::Down, "Down"),
    (ArrowDirection::Left, "Left"),
    (ArrowDirection::Right, "Right"),
];

/// Where the form puts the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PositionChoice {
    Above,
    Below,
    Overlay,
}

/// How the form makes the annotation appear and go away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TransitionChoice {
    Instant,
    Fade,
}

/// The text of the annotation form, and the marker that the form edits.
#[derive(Clone, Debug, PartialEq)]
struct Form {
    start: String,
    duration: String,
    kind: KindChoice,
    text: String,
    position: PositionChoice,
    /// The row and the column of the cell of an overlay text or of an arrow.
    row: String,
    column: String,
    /// The region of a row range or of a box.
    first_row: String,
    last_row: String,
    first_column: String,
    last_column: String,
    direction: ArrowDirection,
    /// The color of a box or of an arrow.
    color: String,
    background: String,
    foreground: String,
    font_scale: String,
    corner_radius: String,
    transition: TransitionChoice,
    fade: String,
    /// The marker that the form edits, as the project held it when Edit put it
    /// in the form or when the form took its new times. `None` when the form
    /// adds a marker.
    target: Option<AnnotationMarker>,
}

impl Default for Form {
    /// The form of a new annotation: the look of the callout box, a duration
    /// of 3 s, and no start and no text. The fields that the callout box does
    /// not show have the look of the arrow pointer and a small region, thus each
    /// kind starts with good fields.
    fn default() -> Self {
        let mut form = Self {
            start: String::new(),
            duration: DEFAULT_DURATION.to_owned(),
            kind: KindChoice::Text,
            text: String::new(),
            position: PositionChoice::Overlay,
            row: String::new(),
            column: String::new(),
            first_row: "1".to_owned(),
            last_row: "3".to_owned(),
            first_column: "2".to_owned(),
            last_column: "20".to_owned(),
            direction: ArrowDirection::Left,
            color: String::new(),
            background: String::new(),
            foreground: String::new(),
            font_scale: String::new(),
            corner_radius: String::new(),
            transition: TransitionChoice::Instant,
            fade: String::new(),
            target: None,
        };
        form.apply_preset(AnnotationPreset::ArrowPointer);
        form.apply_preset(AnnotationPreset::CalloutBox);
        form
    }
}

/// Parses `text` as a number, or gives the message that names the `field`.
fn number(field: &str, text: &str) -> Result<f64, String> {
    text.trim()
        .parse::<f64>()
        .map_err(|_| format!("the {field} \"{text}\" is not a number"))
}

/// Parses `text` as a row or a column, or gives the message that names the
/// `field`.
fn cell(field: &str, text: &str) -> Result<u16, String> {
    text.trim()
        .parse::<u16>()
        .map_err(|_| format!("the {field} \"{text}\" is not a whole number from 0 to 65535"))
}

impl Form {
    /// Puts the kind of `content`, its look or its highlight, and its transition
    /// in the form. The start, the duration, the text, and the target stay. A
    /// field that `content` does not have, for example the row of a band or the
    /// fade of an instant annotation, keeps its text.
    fn fill_look(&mut self, content: &AnnotationContent) {
        match &content.shape {
            AnnotationShape::Text(text) => self.fill_text_look(text),
            AnnotationShape::Highlight { highlight } => self.fill_highlight(*highlight),
        }
        match content.transition {
            AnnotationTransition::Instant => self.transition = TransitionChoice::Instant,
            AnnotationTransition::Fade { seconds } => {
                self.transition = TransitionChoice::Fade;
                self.fade = format!("{seconds}");
            }
        }
    }

    /// Puts the position and the style of `text` in the form, but not its words.
    fn fill_text_look(&mut self, text: &AnnotationText) {
        self.kind = KindChoice::Text;
        match text.position {
            AnnotationPosition::Above => self.position = PositionChoice::Above,
            AnnotationPosition::Below => self.position = PositionChoice::Below,
            AnnotationPosition::Overlay { row, column } => {
                self.position = PositionChoice::Overlay;
                self.row = format!("{row}");
                self.column = format!("{column}");
            }
        }
        self.background = text.style.background.to_css();
        self.foreground = text.style.foreground.to_css();
        self.font_scale = format!("{}", text.style.font_scale);
        self.corner_radius = format!("{}", text.style.corner_radius);
    }

    /// Puts `highlight` in the form.
    fn fill_highlight(&mut self, highlight: Highlight) {
        match highlight {
            Highlight::Rows {
                first_row,
                last_row,
            } => {
                self.kind = KindChoice::Rows;
                self.first_row = format!("{first_row}");
                self.last_row = format!("{last_row}");
            }
            Highlight::Box {
                first_row,
                last_row,
                first_column,
                last_column,
                color,
            } => {
                self.kind = KindChoice::Box;
                self.first_row = format!("{first_row}");
                self.last_row = format!("{last_row}");
                self.first_column = format!("{first_column}");
                self.last_column = format!("{last_column}");
                self.color = color.to_css();
            }
            Highlight::Arrow {
                row,
                column,
                direction,
                color,
            } => {
                self.kind = KindChoice::Arrow;
                self.row = format!("{row}");
                self.column = format!("{column}");
                self.direction = direction;
                self.color = color.to_css();
            }
        }
    }

    /// Puts the look of `preset` in the form. The start, the duration, the
    /// text, and the target stay.
    fn apply_preset(&mut self, preset: AnnotationPreset) {
        self.fill_look(&preset.content(String::new()));
    }

    /// Puts the start and the duration of `marker` in the form, and makes
    /// `marker` the target. The other fields stay.
    fn take_times(&mut self, marker: &AnnotationMarker) {
        self.start = format!("{}", marker.start.get());
        self.duration = format!("{}", marker.duration.get());
        self.target = Some(marker.clone());
    }

    /// The form of `marker`, with `marker` as its target.
    fn from_marker(marker: &AnnotationMarker) -> Self {
        let mut form = Self::default();
        if let AnnotationShape::Text(text) = &marker.content.shape {
            form.text.clone_from(&text.text);
        }
        form.take_times(marker);
        form.fill_look(&marker.content);
        form
    }

    /// Reads the start, the duration, and the content from the fields. Only the
    /// fields of the kind count, and the fade time counts only for a fade.
    ///
    /// # Errors
    /// Returns the message of the first field that is not good, or the message
    /// of `AnnotationContent::check`.
    fn read(&self) -> Result<(Seconds, Seconds, AnnotationContent), String> {
        let start = parse_clock(&self.start)?;
        let duration = parse_clock(&self.duration)?;
        if duration.get() <= 0.0 {
            return Err(DURATION_ZERO.to_owned());
        }
        let shape = match self.kind {
            KindChoice::Text => AnnotationShape::Text(self.read_text()?),
            KindChoice::Rows => AnnotationShape::Highlight {
                highlight: Highlight::Rows {
                    first_row: cell("first row", &self.first_row)?,
                    last_row: cell("last row", &self.last_row)?,
                },
            },
            KindChoice::Box => AnnotationShape::Highlight {
                highlight: Highlight::Box {
                    first_row: cell("first row", &self.first_row)?,
                    last_row: cell("last row", &self.last_row)?,
                    first_column: cell("first column", &self.first_column)?,
                    last_column: cell("last column", &self.last_column)?,
                    color: HexColor::parse(&self.color)?,
                },
            },
            KindChoice::Arrow => AnnotationShape::Highlight {
                highlight: Highlight::Arrow {
                    row: cell("row", &self.row)?,
                    column: cell("column", &self.column)?,
                    direction: self.direction,
                    color: HexColor::parse(&self.color)?,
                },
            },
        };
        let transition = match self.transition {
            TransitionChoice::Instant => AnnotationTransition::Instant,
            TransitionChoice::Fade => AnnotationTransition::Fade {
                seconds: number("fade time", &self.fade)?,
            },
        };
        let content = AnnotationContent { shape, transition };
        content.check()?;
        Ok((start, duration, content))
    }

    /// Reads the text and its look from the fields. The text loses the white
    /// space at its ends. The row and the column count only for an overlay.
    ///
    /// # Errors
    /// Returns the message of the first field that is not good.
    fn read_text(&self) -> Result<AnnotationText, String> {
        let position = match self.position {
            PositionChoice::Above => AnnotationPosition::Above,
            PositionChoice::Below => AnnotationPosition::Below,
            PositionChoice::Overlay => AnnotationPosition::Overlay {
                row: cell("row", &self.row)?,
                column: cell("column", &self.column)?,
            },
        };
        Ok(AnnotationText {
            text: self.text.trim().to_owned(),
            position,
            style: AnnotationStyle {
                background: HexColor::parse(&self.background)?,
                foreground: HexColor::parse(&self.foreground)?,
                font_scale: number("font scale", &self.font_scale)?,
                corner_radius: number("corner radius", &self.corner_radius)?,
            },
        })
    }

    /// The form as it is for a project with these `annotations`.
    ///
    /// A drag of the bar on the timeline changes the start or the duration of
    /// the marker, and not its content. Then the edit stays open: the form
    /// takes the start and the duration of the marker, and it keeps the other
    /// fields that the person typed. An undo or a redo of a drag does the same.
    ///
    /// An undo or a redo can also remove the marker, change its content, or
    /// give its id to a different marker. Thus a form whose marker the project
    /// holds with a different content, or does not hold, is the default form.
    /// The panel does not keep that default form, thus a change that gives back
    /// the exact marker gives back this form too.
    fn for_annotations(&self, annotations: &[AnnotationMarker]) -> Self {
        let Some(target) = &self.target else {
            return self.clone();
        };
        let same =
            |known: &&AnnotationMarker| known.id == target.id && known.content == target.content;
        match annotations.iter().find(same) {
            None => Self::default(),
            Some(marker) if marker == target => self.clone(),
            Some(marker) => {
                let mut form = self.clone();
                form.take_times(marker);
                form
            }
        }
    }
}

/// The form as the panel shows it for the project now.
fn current_form(form: Signal<Form>, loaded: Signal<Option<Document>>) -> Form {
    let document = loaded.read();
    let annotations = document
        .as_ref()
        .map_or(&[][..], |open| &open.editor.project().annotations[..]);
    form.read().for_annotations(annotations)
}

/// One row of the list: a marker, and whether it starts at the end of the
/// timeline or later.
struct Row {
    marker: AnnotationMarker,
    /// Whether the start is at the end of the timeline or later, where the
    /// render drops the annotation.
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
        .annotations_in_order()
        .into_iter()
        .map(|marker| Row {
            marker: marker.clone(),
            late: marker.start.get() >= end,
        })
        .collect()
}

/// The label of an annotation that shows `shape`, for the list: the first line
/// of its text that is not blank, with no white space around it, or the kind of
/// its highlight. A text that passes `AnnotationContent::check` always has such
/// a line.
fn label_of(shape: &AnnotationShape) -> &str {
    match shape {
        AnnotationShape::Text(text) => text
            .text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or_default(),
        AnnotationShape::Highlight { highlight } => match highlight {
            Highlight::Rows { .. } => ROWS_LABEL,
            Highlight::Box { .. } => BOX_LABEL,
            Highlight::Arrow { .. } => ARROW_LABEL,
        },
    }
}

/// The label of an annotation that shows `shape`, for its bar on the timeline.
/// It is the label of the list. A highlight has no text that tells it from
/// another one, thus its label also gives its place.
pub(super) fn bar_label_of(shape: &AnnotationShape) -> String {
    let label = label_of(shape);
    match shape {
        AnnotationShape::Text(_) => label.to_owned(),
        AnnotationShape::Highlight { .. } => format!("{label}: {}", place_text(shape)),
    }
}

/// The way that an arrow points, as the list says it.
fn direction_text(direction: ArrowDirection) -> &'static str {
    match direction {
        ArrowDirection::Up => "up",
        ArrowDirection::Down => "down",
        ArrowDirection::Left => "left",
        ArrowDirection::Right => "right",
    }
}

/// The place of an annotation that shows `shape`, as the list says it.
fn place_text(shape: &AnnotationShape) -> String {
    match *shape {
        AnnotationShape::Text(AnnotationText { ref position, .. }) => match position {
            AnnotationPosition::Above => PLACE_ABOVE.to_owned(),
            AnnotationPosition::Below => PLACE_BELOW.to_owned(),
            AnnotationPosition::Overlay { row, column } => format!("row {row}, column {column}"),
        },
        AnnotationShape::Highlight { highlight } => match highlight {
            Highlight::Rows {
                first_row,
                last_row,
            } => format!("rows {first_row} to {last_row}"),
            Highlight::Box {
                first_row,
                last_row,
                first_column,
                last_column,
                ..
            } => format!("rows {first_row} to {last_row}, columns {first_column} to {last_column}"),
            Highlight::Arrow {
                row,
                column,
                direction,
                ..
            } => format!(
                "points {} at row {row}, column {column}",
                direction_text(direction)
            ),
        },
    }
}

/// The notice of the export bar for a video. It shows nothing for a project with
/// no highlight.
#[component]
pub(super) fn VideoNotice(loaded: Signal<Option<Document>>) -> Element {
    let has_highlight = loaded.read().as_ref().is_some_and(|open| {
        let annotations = &open.editor.project().annotations;
        annotations
            .iter()
            .any(|entry| matches!(entry.content.shape, AnnotationShape::Highlight { .. }))
    });
    rsx! {
        if has_highlight {
            span { class: "export-notice", role: "status", {VIDEO_NOTICE} }
        }
    }
}

/// The annotation panel: the presets, the form, and one row for each
/// annotation of the project. `on_result` gets the outcome of each Add
/// Annotation, Save Annotation, and Remove. A preset, Edit, and Cancel change
/// no project, so they send nothing.
#[component]
pub(super) fn AnnotationsPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let mut form = use_signal(Form::default);
    // The new times of a drag go into the form itself. Thus an undo cannot
    // give back a time that a person typed before the drag.
    use_effect(move || {
        let next = current_form(form, loaded);
        if next.target.is_some() && next.target != form.peek().target {
            form.set(next);
        }
    });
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
    // The field of a row or of a column.
    let cell_field = move |label: &'static str, value: &str, set: fn(&mut Form, String)| {
        rsx! {
            label { class: "annotation-field",
                {label}
                input {
                    r#type: "number",
                    min: "0",
                    value: "{value}",
                    oninput: move |event| change(set, event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
        }
    };
    let color_field = move |label: &'static str, value: &str, set: fn(&mut Form, String)| {
        rsx! {
            label { class: "annotation-field",
                {label}
                input {
                    r#type: "color",
                    value: "{value}",
                    oninput: move |event| change(set, event.value()),
                }
            }
        }
    };
    let is_region = matches!(shown.kind, KindChoice::Rows | KindChoice::Box);
    let has_color = matches!(shown.kind, KindChoice::Box | KindChoice::Arrow);
    rsx! {
        div { class: "annotations-panel",
            h3 { {ANNOTATIONS_HEADING} }
            div { class: "annotation-presets",
                {PRESETS_LABEL}
                for preset in AnnotationPreset::ALL {
                    button {
                        onclick: move |_| {
                            let mut next = current_form(form, loaded);
                            next.apply_preset(preset);
                            form.set(next);
                        },
                        {preset.label()}
                    }
                }
            }
            label { class: "annotation-field",
                {START_LABEL}
                input {
                    r#type: "text",
                    placeholder: TIME_PLACEHOLDER,
                    value: "{shown.start}",
                    oninput: move |event| change(|f, v| f.start = v, event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "annotation-field",
                {DURATION_LABEL}
                input {
                    r#type: "text",
                    value: "{shown.duration}",
                    oninput: move |event| change(|f, v| f.duration = v, event.value()),
                    onkeydown: keep_keys_in_field,
                }
            }
            label { class: "annotation-field",
                {KIND_LABEL}
                select {
                    oninput: move |event| {
                        change(
                            |f, v| {
                                f.kind = KINDS
                                    .into_iter()
                                    .find(|(_, value, _)| *value == v)
                                    .map_or(KindChoice::Text, |(kind, ..)| kind);
                            },
                            event.value(),
                        );
                    },
                    for (kind , value , label) in KINDS {
                        option { value, selected: shown.kind == kind, {label} }
                    }
                }
            }
            if shown.kind == KindChoice::Text {
                label { class: "annotation-field",
                    {TEXT_LABEL}
                    textarea {
                        value: "{shown.text}",
                        oninput: move |event| change(|f, v| f.text = v, event.value()),
                        onkeydown: keep_keys_in_field,
                    }
                }
                label { class: "annotation-field",
                    {POSITION_LABEL}
                    select {
                        oninput: move |event| {
                            change(
                                |f, v| {
                                    f.position = match v.as_str() {
                                        VALUE_ABOVE => PositionChoice::Above,
                                        VALUE_BELOW => PositionChoice::Below,
                                        _ => PositionChoice::Overlay,
                                    };
                                },
                                event.value(),
                            );
                        },
                        option {
                            value: VALUE_ABOVE,
                            selected: shown.position == PositionChoice::Above,
                            {ABOVE_LABEL}
                        }
                        option {
                            value: VALUE_BELOW,
                            selected: shown.position == PositionChoice::Below,
                            {BELOW_LABEL}
                        }
                        option {
                            value: VALUE_OVERLAY,
                            selected: shown.position == PositionChoice::Overlay,
                            {OVERLAY_LABEL}
                        }
                    }
                }
                if shown.position == PositionChoice::Overlay {
                    {cell_field(ROW_LABEL, &shown.row, |f, v| f.row = v)}
                    {cell_field(COLUMN_LABEL, &shown.column, |f, v| f.column = v)}
                }
                {color_field(BACKGROUND_LABEL, &shown.background, |f, v| f.background = v)}
                {color_field(FOREGROUND_LABEL, &shown.foreground, |f, v| f.foreground = v)}
                label { class: "annotation-field",
                    {FONT_SCALE_LABEL}
                    input {
                        r#type: "number",
                        min: "0.25",
                        max: "4",
                        step: "0.05",
                        value: "{shown.font_scale}",
                        oninput: move |event| change(|f, v| f.font_scale = v, event.value()),
                        onkeydown: keep_keys_in_field,
                    }
                }
                label { class: "annotation-field",
                    {CORNER_RADIUS_LABEL}
                    input {
                        r#type: "number",
                        min: "0",
                        max: "2",
                        step: "0.1",
                        value: "{shown.corner_radius}",
                        oninput: move |event| change(|f, v| f.corner_radius = v, event.value()),
                        onkeydown: keep_keys_in_field,
                    }
                }
            }
            if is_region {
                {cell_field(FIRST_ROW_LABEL, &shown.first_row, |f, v| f.first_row = v)}
                {cell_field(LAST_ROW_LABEL, &shown.last_row, |f, v| f.last_row = v)}
            }
            if shown.kind == KindChoice::Box {
                {cell_field(FIRST_COLUMN_LABEL, &shown.first_column, |f, v| f.first_column = v)}
                {cell_field(LAST_COLUMN_LABEL, &shown.last_column, |f, v| f.last_column = v)}
            }
            if shown.kind == KindChoice::Arrow {
                {cell_field(ROW_LABEL, &shown.row, |f, v| f.row = v)}
                {cell_field(COLUMN_LABEL, &shown.column, |f, v| f.column = v)}
                label { class: "annotation-field",
                    {DIRECTION_LABEL}
                    select {
                        oninput: move |event| {
                            change(
                                |f, v| {
                                    f.direction = DIRECTIONS
                                        .into_iter()
                                        .find(|(direction, _)| direction_text(*direction) == v)
                                        .map_or(ArrowDirection::Left, |(direction, _)| direction);
                                },
                                event.value(),
                            );
                        },
                        for (direction , label) in DIRECTIONS {
                            option {
                                value: direction_text(direction),
                                selected: shown.direction == direction,
                                {label}
                            }
                        }
                    }
                }
            }
            if has_color {
                {color_field(COLOR_LABEL, &shown.color, |f, v| f.color = v)}
            }
            label { class: "annotation-field",
                {TRANSITION_LABEL}
                select {
                    oninput: move |event| {
                        change(
                            |f, v| {
                                f.transition = if v == VALUE_FADE {
                                    TransitionChoice::Fade
                                } else {
                                    TransitionChoice::Instant
                                };
                            },
                            event.value(),
                        );
                    },
                    option {
                        value: VALUE_INSTANT,
                        selected: shown.transition == TransitionChoice::Instant,
                        {INSTANT_LABEL}
                    }
                    option {
                        value: VALUE_FADE,
                        selected: shown.transition == TransitionChoice::Fade,
                        {FADE_LABEL}
                    }
                }
            }
            if shown.transition == TransitionChoice::Fade {
                label { class: "annotation-field",
                    {FADE_TIME_LABEL}
                    input {
                        r#type: "number",
                        min: "0",
                        step: "0.05",
                        value: "{shown.fade}",
                        oninput: move |event| change(|f, v| f.fade = v, event.value()),
                        onkeydown: keep_keys_in_field,
                    }
                }
            }
            button {
                onclick: move |_| {
                    let current = current_form(form, loaded);
                    let outcome = current.read().and_then(|(start, duration, content)| {
                        let target = current.target.as_ref().map(|marker| marker.id);
                        edit_document(loaded, |project| {
                            let annotation = AnnotationMarker {
                                id: target.unwrap_or_else(|| project.next_annotation_id()),
                                start,
                                duration,
                                content,
                            };
                            if target.is_some() {
                                Edit::UpdateAnnotation { annotation }
                            } else {
                                Edit::AddAnnotation { annotation }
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
                p { class: "placeholder", {NO_ANNOTATIONS} }
            }
            for row in rows {
                div { class: "annotation-row", key: "{row.marker.id.0}",
                    span { class: "annotation-time",
                        {format_clock(row.marker.start.get(), true)}
                    }
                    span { class: "annotation-text", {label_of(&row.marker.content.shape)} }
                    span { class: "annotation-place", {place_text(&row.marker.content.shape)} }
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
                            let outcome = edit_document(loaded, |_| Edit::RemoveAnnotation { id });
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
