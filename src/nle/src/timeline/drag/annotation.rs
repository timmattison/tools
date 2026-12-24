//! The drag of the bar of an annotation on the timeline: the time span that
//! the pointer gives the annotation, and the edit of the drop.
//!
//! The drag has the rules of the drag of a clip: the press and its threshold
//! (`Press`), the grips (`Grip`), and the snap targets. A drag of the body
//! moves the start of the annotation and keeps its duration. A drag of the
//! handle at the right edge changes the duration and keeps the start. The left
//! edge has no handle, thus a press on it moves the bar.

use super::{
    has_handles, nearest, same_time, snap, snap_targets, whole_millisecond, Frame, Grip, Point,
    Press, MIN_TRIM_WIDTH,
};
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

/// The two ends of a timeline that the bar of an annotation can meet. They
/// differ only when a clip ends the part of a longer clip that plays.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BarEnds {
    /// The end of the clips that play (`splice::timeline_end`), in seconds.
    /// The render drops an annotation that starts there or later, thus a drag
    /// stops there.
    played: f64,
    /// The end of the last clip (`EditProject::duration`), in seconds. The
    /// window cannot scroll past it, thus it cuts the bar of an annotation
    /// that ends later.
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

    /// The time of the right edge of the bar of an annotation with `span`: the
    /// end of the annotation, or the end of the last clip when that is earlier.
    #[must_use]
    pub fn right_edge(self, span: Span) -> f64 {
        span.end().min(self.shown)
    }

    /// Whether the bar of an annotation with `span` has a handle at its right
    /// edge in the window of `frame`: the part of the bar before the end of the
    /// clips that play is as wide as a block of a clip that has handles
    /// (`has_handles`), because a drag of the edge stops at that end. An
    /// annotation that starts at that end or later has none, because no
    /// duration puts it into the timeline.
    #[must_use]
    pub fn has_handle(self, span: Span, frame: Frame) -> bool {
        has_handles(width_until(self.played, span, frame))
    }

    /// The width in pixels of the bar of an annotation with `span` in the
    /// window of `frame`, with the parts that are outside the window.
    fn width(self, span: Span, frame: Frame) -> f64 {
        width_until(self.shown, span, frame)
    }
}

/// The width in pixels, in the window of `frame`, of the part of the bar of an
/// annotation with `span` that is before `end` seconds. It is zero or less for
/// a bar that starts at `end` or later.
fn width_until(end: f64, span: Span, frame: Frame) -> f64 {
    // The difference of the start and the end has a rounding error, and the
    // duration has none.
    span.duration.min(end - span.start) * frame.pixels_per_second()
}

/// The one time of an annotation that a drag changes. A drag holds no other
/// time, thus the other time is always the one that the project holds now.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    /// No time: the gripped point is at its time at the press.
    Nothing,
    /// The start, for a drag of the body.
    Start(f64),
    /// The duration, for a drag of the handle at the right edge.
    Duration(f64),
}

impl Change {
    /// The time span `held` with this change.
    fn of(self, held: Span) -> Span {
        match self {
            Self::Nothing => held,
            Self::Start(start) => Span { start, ..held },
            Self::Duration(duration) => Span { duration, ..held },
        }
    }
}

/// The annotation `annotation` of `project`, or `None` when the project does
/// not have it.
fn marker_of(project: &EditProject, annotation: AnnotationId) -> Option<&AnnotationMarker> {
    project
        .annotations
        .iter()
        .find(|known| known.id == annotation)
}

/// A press of the pointer on the bar of an annotation, and the drag that it
/// starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnnotationDrag {
    /// The annotation that the press is on.
    annotation: AnnotationId,
    /// The part of the bar that the press is on: `Grip::Body`, or `Grip::End`
    /// for the handle at the right edge.
    grip: Grip,
    /// The time of the gripped point at the press, in seconds: the start of
    /// the annotation for the body, and the right edge of the bar for the
    /// handle.
    gripped: f64,
    /// The press on the gripped point.
    press: Press,
    /// The time that the drag changes, or `None` while the press is a click.
    change: Option<Change>,
}

impl AnnotationDrag {
    /// The press of the pointer at `pointer` on the bar of the annotation
    /// `annotation` of `project`, in the window of `frame`. The last
    /// `HANDLE_WIDTH` pixels of a bar with a handle (`BarEnds::has_handle`)
    /// grip its right edge, and each other place moves the bar. The answer is
    /// `None` when the project has no such annotation.
    #[must_use]
    pub fn press_at(
        project: &EditProject,
        annotation: AnnotationId,
        pointer: Point,
        frame: Frame,
    ) -> Option<Self> {
        let marker = marker_of(project, annotation)?;
        let origin = Span::of(marker);
        let ends = BarEnds::of(project);
        let x = pointer.x - frame.x_of(origin.start);
        let on_handle =
            ends.has_handle(origin, frame) && Grip::at(x, ends.width(origin, frame)) == Grip::End;
        let (grip, gripped) = if on_handle {
            (Grip::End, ends.right_edge(origin))
        } else {
            (Grip::Body, origin.start)
        };
        Some(Self {
            annotation,
            grip,
            gripped,
            press: Press::new(pointer, frame, gripped),
            change: None,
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

    /// The time span that the drag gives the annotation that the project holds
    /// with the time span `held`, or `None` while the press is a click.
    #[must_use]
    pub fn span(&self, held: Span) -> Option<Span> {
        self.change.map(|change| change.of(held))
    }

    /// The drag after a move of the pointer to `pointer`, in the window of
    /// `frame`, on `project`, with the playhead at `playhead` seconds.
    ///
    /// The drag starts at the threshold of the drag of a clip, and then it
    /// stays a drag. The gripped point keeps the time of the press under the
    /// pointer. A pointer that leaves that point at its time at the press
    /// changes no time. Else a drag of the body moves the start, and a drag of
    /// the handle moves the end (see `moved_to` and `resized_to`). Each snaps
    /// to the targets of the drag of a clip, and a time that snaps to no target
    /// goes to the same grid. A drag of the handle of an annotation that now
    /// starts at the end of the clips that play or later changes no time. A
    /// place that is not finite changes nothing, and so does a `project` that
    /// does not have the annotation.
    #[must_use]
    pub fn follow(
        self,
        pointer: Point,
        frame: Frame,
        project: &EditProject,
        playhead: f64,
    ) -> Self {
        let started = self.change.is_some() || self.press.starts(pointer);
        if !started {
            return self;
        }
        let Some(time) = self.press.gripped_at(pointer, frame) else {
            return self;
        };
        let Some(marker) = marker_of(project, self.annotation) else {
            return self;
        };
        let held = Span::of(marker);
        let targets = snap_targets(project, None, playhead);
        let ends = BarEnds::of(project);
        let pixels_per_second = frame.pixels_per_second();
        // A clamp changes a bar that passes the end of the clips that play,
        // also when the pointer changes no time.
        let change = if same_time(time, self.gripped) {
            Change::Nothing
        } else {
            match self.grip {
                // No duration puts this annotation into the timeline.
                Grip::End if held.start >= ends.played => Change::Nothing,
                Grip::End => {
                    Change::Duration(self.resized_to(time, held, ends, &targets, pixels_per_second))
                }
                Grip::Body | Grip::Start => Change::Start(self.moved_to(
                    time,
                    held,
                    ends.played,
                    &targets,
                    pixels_per_second,
                )),
            }
        };
        // A gripped point that snaps back to its time at the press changes no
        // time too. The end of a bar that passes the window is not the time of
        // its gripped edge, thus the check above answers for that bar.
        let gripped = match change {
            Change::Nothing => None,
            Change::Start(start) => Some(start),
            Change::Duration(duration) => Some(held.start + duration),
        };
        let change = if gripped.is_some_and(|time| same_time(time, self.gripped)) {
            Change::Nothing
        } else {
            change
        };
        Self {
            change: Some(change),
            ..self
        }
    }

    /// The start of a move that the pointer puts at `start`, with the duration
    /// of `held`.
    ///
    /// The whole bar stays in the timeline: the start stops at zero, and the
    /// end stops at `end`, the end of the clips that play. A bar that passed
    /// `end` before the drag goes wholly into the timeline too. A bar that is
    /// longer than the timeline goes to zero.
    fn moved_to(
        self,
        start: f64,
        held: Span,
        end: f64,
        targets: &[f64],
        pixels_per_second: f64,
    ) -> f64 {
        let last_start = (end - held.duration).max(0.0);
        let snapped = snap(
            start.clamp(0.0, last_start),
            held.duration,
            targets,
            self.gripped,
            pixels_per_second,
        );
        without_rounding(snapped.clamp(0.0, last_start))
    }

    /// The duration of a drag of the right edge that the pointer puts at
    /// `edge`, with the start of `held`.
    ///
    /// The bar keeps the smallest width of a trimmed clip (`MIN_TRIM_WIDTH`),
    /// or its own width when that is smaller, thus its duration stays above
    /// zero. The edge stops at the end of the clips that play. The start of
    /// `held` is before that end, thus that stop leaves a duration too.
    fn resized_to(
        self,
        edge: f64,
        held: Span,
        ends: BarEnds,
        targets: &[f64],
        pixels_per_second: f64,
    ) -> f64 {
        let first_end =
            (held.start + MIN_TRIM_WIDTH / pixels_per_second).min(ends.right_edge(held));
        let snapped = nearest(
            targets.iter().copied(),
            edge,
            self.gripped,
            pixels_per_second,
        );
        without_rounding(snapped.max(first_end).min(ends.played) - held.start)
    }

    /// The edit of a drop of the annotation on `project`: one
    /// `Edit::UpdateAnnotation` with the time that the drag changes, so one
    /// undo puts the annotation back. The content and the other time are those
    /// that `project` holds now. The answer is `None` while the press is a
    /// click, for a drag that leaves the gripped point at its time at the
    /// press, and for a drag that gives the annotation the times that `project`
    /// holds now. An undo during the drag can cause the last case, and an edit
    /// that changes nothing clears the redo of that undo.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project does not have the
    /// annotation, and `NleError::InvalidTime` when the start or the duration
    /// is not a valid time.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        let change = match self.change {
            None | Some(Change::Nothing) => return Ok(None),
            Some(change) => change,
        };
        let marker = marker_of(project, self.annotation)
            .ok_or_else(|| missing_annotation(self.annotation))?;
        let held = Span::of(marker);
        let span = change.of(held);
        if same_time(span.start, held.start) && same_time(span.duration, held.duration) {
            return Ok(None);
        }
        Ok(Some(Edit::UpdateAnnotation {
            annotation: AnnotationMarker {
                start: Seconds::new(span.start)?,
                duration: Seconds::new(span.duration)?,
                ..marker.clone()
            },
        }))
    }
}

/// `time` with no rounding error of the arithmetic of a drag: the nearest
/// whole millisecond when it is within `ROUNDING`, else `time`. The form of the
/// annotation panel shows a time as text, thus 12.5 s less 10.2 s must give
/// 2.3 s, and not 2.3000000000000007 s.
fn without_rounding(time: f64) -> f64 {
    let millisecond = whole_millisecond(time);
    if same_time(time, millisecond) {
        millisecond
    } else {
        time
    }
}
