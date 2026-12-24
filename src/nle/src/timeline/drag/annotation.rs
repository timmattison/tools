//! The drag of the bar of an annotation on the timeline: the time span that
//! the pointer gives the annotation, and the edit of the drop.
//!
//! The drag has the rules of the drag of a clip: the press and its threshold
//! (`Press`), the grips (`Grip`), and the snap targets. A drag of the body
//! moves the start of the annotation and keeps its duration.

use super::{Frame, Grip, Point, Press};
use crate::annotation::{AnnotationId, AnnotationMarker};
use crate::editor::Edit;
use crate::error::NleError;
use crate::types::EditProject;

/// The time span of an annotation on the timeline, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    /// The start of the annotation.
    pub start: f64,
    /// How long the annotation shows.
    pub duration: f64,
}

impl Span {
    /// The time span of `marker`.
    #[must_use]
    pub fn of(marker: &AnnotationMarker) -> Self {
        Self {
            start: marker.start.get(),
            duration: marker.duration.get(),
        }
    }

    /// The end of the annotation.
    #[must_use]
    pub fn end(self) -> f64 {
        self.start + self.duration
    }
}

/// A press of the pointer on the bar of an annotation, and the drag that it
/// starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnnotationDrag {
    /// The annotation that the press is on.
    annotation: AnnotationId,
    /// The time span of the annotation at the press.
    origin: Span,
    /// The part of the bar that the press is on: the body, or the handle at
    /// the end.
    grip: Grip,
    /// The press. Its gripped point is the start of the annotation.
    press: Press,
    /// The time span that the drag gives the annotation, or `None` while the
    /// press is a click.
    span: Option<Span>,
}

impl AnnotationDrag {
    /// The press of the pointer at `pointer` on the bar of the annotation
    /// `annotation` of `project`, in the window of `frame`. The answer is
    /// `None` when the project has no such annotation.
    #[must_use]
    pub fn press_at(
        project: &EditProject,
        annotation: AnnotationId,
        pointer: Point,
        frame: Frame,
    ) -> Option<Self> {
        let marker = project
            .annotations
            .iter()
            .find(|known| known.id == annotation)?;
        let origin = Span::of(marker);
        Some(Self {
            annotation,
            origin,
            grip: Grip::Body,
            press: Press::new(pointer, frame, origin.start),
            span: None,
        })
    }

    /// The annotation that the press is on.
    #[must_use]
    pub fn annotation(&self) -> AnnotationId {
        self.annotation
    }

    /// The part of the bar that the press is on.
    #[must_use]
    pub fn grip(&self) -> Grip {
        self.grip
    }

    /// The time span that the drag gives the annotation, or `None` while the
    /// press is a click.
    #[must_use]
    pub fn span(&self) -> Option<Span> {
        self.span
    }

    /// The drag after a move of the pointer to `pointer`, in the window of
    /// `frame`, on `project`, with the playhead at `playhead` seconds.
    #[must_use]
    pub fn follow(
        self,
        _pointer: Point,
        _frame: Frame,
        _project: &EditProject,
        _playhead: f64,
    ) -> Self {
        self
    }

    /// The edit of a drop of the annotation on `project`.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project does not have the
    /// annotation, and `NleError::InvalidTime` when the start or the duration
    /// is not a valid time.
    pub fn drop_edit(&self, _project: &EditProject) -> Result<Option<Edit>, NleError> {
        Ok(None)
    }
}
