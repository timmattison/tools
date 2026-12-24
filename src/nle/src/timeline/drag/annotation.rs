//! The drag of the bar of an annotation on the timeline: the time span that
//! the pointer gives the annotation, and the edit of the drop.
//!
//! The drag has the rules of the drag of a clip: the press and its threshold
//! (`Press`), the grips (`Grip`), and the snap targets. A drag of the body
//! moves the start of the annotation and keeps its duration.

use super::{same_time, snap, snap_targets, Frame, Grip, Point, Press};
use crate::annotation::{AnnotationId, AnnotationMarker};
use crate::editor::{missing_annotation, Edit};
use crate::error::NleError;
use crate::splice::timeline_end;
use crate::types::{EditProject, Seconds};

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

/// The two ends of a timeline that the bar of an annotation can meet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarEnds {
    /// The end of the clips that play (`splice::timeline_end`), in seconds.
    played: f64,
    /// The end of the last clip (`EditProject::duration`), in seconds.
    shown: f64,
}

impl BarEnds {
    /// The ends of the timeline of `project`.
    #[must_use]
    pub fn of(project: &EditProject) -> Self {
        Self {
            played: timeline_end(project),
            shown: project.duration(),
        }
    }

    /// The time of the right edge of the bar of an annotation with `span`.
    #[must_use]
    pub fn right_edge(self, span: Span) -> f64 {
        span.end()
    }

    /// Whether the bar of an annotation with `span` has a handle at its right
    /// edge in the window of `frame`.
    #[must_use]
    pub fn has_handle(self, _span: Span, _frame: Frame) -> bool {
        false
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
    ///
    /// The drag starts at the threshold of the drag of a clip, and then it
    /// stays a drag. The annotation keeps the time of the press under the
    /// pointer, and it keeps its duration. Its start and its end snap to the
    /// targets that a moved clip snaps to, and a start that snaps to no target
    /// goes to the same grid. A place that is not finite changes nothing.
    ///
    /// The whole bar stays in the timeline: the start stops at zero, and the
    /// end stops at the end of the timeline (`splice::timeline_end`), because
    /// the render drops an annotation that starts there or later. A bar that
    /// passed that end before the drag goes wholly into the timeline too. A bar
    /// that is longer than the timeline goes to zero.
    #[must_use]
    pub fn follow(
        self,
        pointer: Point,
        frame: Frame,
        project: &EditProject,
        playhead: f64,
    ) -> Self {
        let started = self.span.is_some() || self.press.starts(pointer);
        if !started {
            return self;
        }
        let Some(time) = self.press.gripped_at(pointer, frame) else {
            return self;
        };
        let targets = snap_targets(project, None, playhead);
        let Span { start, duration } = self.origin;
        let last_start = (timeline_end(project) - duration).max(0.0);
        let snapped = snap(
            time.clamp(0.0, last_start),
            duration,
            &targets,
            start,
            frame.pixels_per_second(),
        );
        Self {
            span: Some(Span {
                start: snapped.clamp(0.0, last_start),
                duration,
            }),
            ..self
        }
    }

    /// The edit of a drop of the annotation on `project`: one
    /// `Edit::UpdateAnnotation` with the time span of the drag, so one undo
    /// puts the annotation back. The content is the content that `project`
    /// holds now. The answer is `None` while the press is a click, and for a
    /// drag back to the start at the press.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project does not have the
    /// annotation, and `NleError::InvalidTime` when the start or the duration
    /// is not a valid time.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        let Some(span) = self.span else {
            return Ok(None);
        };
        if same_time(span.start, self.origin.start) {
            return Ok(None);
        }
        let marker = project
            .annotations
            .iter()
            .find(|known| known.id == self.annotation)
            .ok_or_else(|| missing_annotation(self.annotation))?;
        Ok(Some(Edit::UpdateAnnotation {
            annotation: AnnotationMarker {
                start: Seconds::new(span.start)?,
                duration: Seconds::new(span.duration)?,
                ..marker.clone()
            },
        }))
    }
}
