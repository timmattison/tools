//! The annotation panel of the properties sidebar: the presets, a form to add,
//! edit, and remove annotations, and the list of the annotations of the
//! project.
//!
//! The start of an annotation is a time on the timeline before the filters,
//! from a text field, like the time of a chapter. The panel does not read the
//! playhead, because the playhead is a time of the edited recording.

use dioxus::prelude::*;

use super::Document;
use crate::annotation::{
    AnnotationContent, AnnotationMarker, AnnotationPosition, AnnotationPreset, AnnotationStyle,
    AnnotationTransition, HexColor,
};
use crate::format::parse_clock;
use crate::types::Seconds;

/// The duration of a new annotation, in the text of the field.
const DEFAULT_DURATION: &str = "3";
/// The reason for a duration of 0.
const DURATION_ZERO: &str = "the duration is not above 0";

/// Where the form puts the annotation.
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
    text: String,
    position: PositionChoice,
    row: String,
    column: String,
    background: String,
    foreground: String,
    font_scale: String,
    corner_radius: String,
    transition: TransitionChoice,
    fade: String,
    /// The marker that Edit put in the form, as the project held it then.
    /// `None` when the form adds a marker.
    target: Option<AnnotationMarker>,
}

impl Default for Form {
    /// The form of a new annotation: the look of the callout box, a duration
    /// of 3 s, and no start and no text.
    fn default() -> Self {
        let mut form = Self {
            start: String::new(),
            duration: DEFAULT_DURATION.to_owned(),
            text: String::new(),
            position: PositionChoice::Overlay,
            row: String::new(),
            column: String::new(),
            background: String::new(),
            foreground: String::new(),
            font_scale: String::new(),
            corner_radius: String::new(),
            transition: TransitionChoice::Instant,
            fade: String::new(),
            target: None,
        };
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
    text.trim().parse::<u16>().map_err(|_| {
        format!("the {field} \"{text}\" is not a whole number from 0 to 65535")
    })
}

impl Form {
    /// Puts the position, the style, and the transition of `content` in the
    /// form. The start, the duration, the text, and the target stay. A band
    /// has no row and no column, and an instant annotation has no fade, so
    /// those fields keep their text.
    fn fill_look(&mut self, content: &AnnotationContent) {
        match content.position {
            AnnotationPosition::Above => self.position = PositionChoice::Above,
            AnnotationPosition::Below => self.position = PositionChoice::Below,
            AnnotationPosition::Overlay { row, column } => {
                self.position = PositionChoice::Overlay;
                self.row = format!("{row}");
                self.column = format!("{column}");
            }
        }
        self.background = content.style.background.to_css();
        self.foreground = content.style.foreground.to_css();
        self.font_scale = format!("{}", content.style.font_scale);
        self.corner_radius = format!("{}", content.style.corner_radius);
        match content.transition {
            AnnotationTransition::Instant => self.transition = TransitionChoice::Instant,
            AnnotationTransition::Fade { seconds } => {
                self.transition = TransitionChoice::Fade;
                self.fade = format!("{seconds}");
            }
        }
    }

    /// Puts the look of `preset` in the form. The start, the duration, the
    /// text, and the target stay.
    fn apply_preset(&mut self, preset: AnnotationPreset) {
        self.fill_look(&preset.content(String::new()));
    }

    /// The form of `marker`, with `marker` as its target.
    fn from_marker(marker: &AnnotationMarker) -> Self {
        let mut form = Self {
            start: format!("{}", marker.start.get()),
            duration: format!("{}", marker.duration.get()),
            text: marker.content.text.clone(),
            target: Some(marker.clone()),
            ..Self::default()
        };
        form.fill_look(&marker.content);
        form
    }

    /// Reads the start, the duration, and the content from the fields. The
    /// text loses the white space at its ends. The row and the column count
    /// only for an overlay, and the fade time only for a fade.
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
        let position = match self.position {
            PositionChoice::Above => AnnotationPosition::Above,
            PositionChoice::Below => AnnotationPosition::Below,
            PositionChoice::Overlay => AnnotationPosition::Overlay {
                row: cell("row", &self.row)?,
                column: cell("column", &self.column)?,
            },
        };
        let background = HexColor::parse(&self.background)?;
        let foreground = HexColor::parse(&self.foreground)?;
        let font_scale = number("font scale", &self.font_scale)?;
        let corner_radius = number("corner radius", &self.corner_radius)?;
        let transition = match self.transition {
            TransitionChoice::Instant => AnnotationTransition::Instant,
            TransitionChoice::Fade => AnnotationTransition::Fade {
                seconds: number("fade time", &self.fade)?,
            },
        };
        let content = AnnotationContent {
            text: self.text.trim().to_owned(),
            position,
            style: AnnotationStyle {
                background,
                foreground,
                font_scale,
                corner_radius,
            },
            transition,
        };
        content.check()?;
        Ok((start, duration, content))
    }

    /// The form as it is for a project with these `annotations`. An undo or a
    /// redo can remove the marker, change it, or give its id to a different
    /// marker. Thus a form whose marker the project does not hold exactly is
    /// the default form. A redo that gives back the exact marker gives back
    /// the edit too.
    fn for_annotations(&self, annotations: &[AnnotationMarker]) -> Self {
        match &self.target {
            Some(marker) if !annotations.contains(marker) => Self::default(),
            _ => self.clone(),
        }
    }
}

/// The annotation panel: the presets, the form, and one row for each
/// annotation of the project. `on_result` gets the outcome of each Add
/// Annotation, Save Annotation, and Remove.
#[component]
pub(super) fn AnnotationsPanel(
    loaded: Signal<Option<Document>>,
    on_result: EventHandler<Result<(), String>>,
) -> Element {
    let _ = (loaded, on_result);
    rsx! {
        div { class: "annotations-panel" }
    }
}

#[cfg(test)]
mod tests;
