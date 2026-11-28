//! The annotation panel of the properties sidebar: the presets, a form to add,
//! edit, and remove annotations, and the list of the annotations of the
//! project.
//!
//! The start of an annotation is a time on the timeline before the filters,
//! from a text field, like the time of a chapter. The panel does not read the
//! playhead, because the playhead is a time of the edited recording.

use crate::annotation::{AnnotationContent, AnnotationMarker, AnnotationPreset};
use crate::types::Seconds;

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
    fn default() -> Self {
        Self {
            start: String::new(),
            duration: String::new(),
            text: String::new(),
            position: PositionChoice::Above,
            row: String::new(),
            column: String::new(),
            background: String::new(),
            foreground: String::new(),
            font_scale: String::new(),
            corner_radius: String::new(),
            transition: TransitionChoice::Instant,
            fade: String::new(),
            target: None,
        }
    }
}

impl Form {
    /// Puts the look of `preset` in the form.
    fn apply_preset(&mut self, _preset: AnnotationPreset) {}

    /// The form of `marker`, with `marker` as its target.
    fn from_marker(marker: &AnnotationMarker) -> Self {
        Self {
            target: Some(marker.clone()),
            ..Self::default()
        }
    }

    /// Reads the start, the duration, and the content from the fields.
    fn read(&self) -> Result<(Seconds, Seconds, AnnotationContent), String> {
        Err(String::new())
    }

    /// The form as it is for a project with these `annotations`.
    fn for_annotations(&self, _annotations: &[AnnotationMarker]) -> Self {
        self.clone()
    }
}

#[cfg(test)]
mod tests;
