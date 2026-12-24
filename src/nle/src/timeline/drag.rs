//! The drag of a clip and of the bar of an annotation on the timeline: the
//! move that tells a drag from a click, the place that the pointer gives the
//! clip or the annotation, and the edit of the drop. The functions are pure, so
//! a test needs no webview.
//!
//! `Drag` is the drag that the view holds: a `ClipDrag`, or an
//! `AnnotationDrag`, whose rules are in `annotation`. The rest of this text is
//! about the drag of a clip.
//!
//! A press is on a part of the block of the clip (`Grip`). A drag of the body
//! moves the clip, and a drag of the handle at an edge trims that edge. Both
//! use the same threshold and the same snap targets.
//!
//! A drag of the body has one of two kinds (`DragKind`). A move drag snaps
//! the edges of the clip to the targets near them, and its drop gives one
//! `Edit::MoveClip`. A reorder drag does not snap. It marks the new place of
//! the clip in the play order of its track (`Insertion`), and its drop gives
//! one `Edit::ReorderClip`.
//!
//! During a move or a reorder, the view changes only the style of the clip:
//! `ClipDrag::offset` gives the move of its block. During a trim,
//! `ClipDrag::trimmed_block` gives the block. The drop gives one edit to the
//! engine (`ClipDrag::drop_edit`): `Edit::MoveClip` for a move,
//! `Edit::ReorderClip` for a reorder, `Edit::TrimClip` for the end, and
//! `Edit::TrimClipStart` for the start. Thus one undo puts the clip back. The
//! rules come from
//! `specs/2026-11-26-nle-timeline-research.md`: the threshold and the snap
//! distance of Remotion Studio, and the snap targets that a clip needs to join
//! the end of another clip.

use super::{whole_millisecond, whole_number, Frame};
use crate::annotation::AnnotationId;
use crate::editor::Edit;
use crate::error::NleError;
use crate::types::{Clip, ClipId, EditProject, Seconds};

mod annotation;
pub use annotation::{AnnotationDrag, BarEnds, Span};

/// The distance in pixels that the pointer moves from the press before a
/// press on a clip or on the bar of an annotation starts a drag. A shorter move
/// is a click, and it moves nothing. Remotion Studio starts a trim after the same distance.
pub const DRAG_THRESHOLD: f64 = 4.0;
/// The distance in pixels within which an edge of a moved clip or of a moved
/// bar snaps to a target. Remotion Studio snaps within the same distance.
pub const SNAP_DISTANCE: f64 = 10.0;
/// The height of one track of the view, in pixels. The view gives each track
/// this height, so a vertical move of the pointer counts in tracks.
pub const TRACK_HEIGHT: f64 = 40.0;

/// The width in pixels of the trim handle at each edge of the block of a clip,
/// and of the handle at the right edge of the bar of an annotation.
pub const HANDLE_WIDTH: f64 = 8.0;
/// The narrowest block, in pixels, that has trim handles: a handle at each
/// edge, and the width of one handle between them for a press that moves the
/// clip. A trim stops at this width, thus a trimmed block keeps its handles.
/// The bar of an annotation has the same smallest width.
pub const MIN_TRIM_WIDTH: f64 = 3.0 * HANDLE_WIDTH;

/// The largest difference, in seconds, between two times that a drag takes as
/// the same time. It holds the rounding error of the arithmetic of a drag, and
/// it is far below the millisecond of the grid.
const ROUNDING: f64 = 1e-9;

/// The part of the block of a clip, or of the bar of an annotation, that a
/// press is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// The body of the block or of the bar. A drag moves the clip or the
    /// annotation.
    Body,
    /// The handle at the left edge. A drag trims the start of the clip. The
    /// bar of an annotation has no such handle.
    Start,
    /// The handle at the right edge. A drag trims the end of the clip, or
    /// changes the duration of the annotation.
    End,
}

impl Grip {
    /// The part of a block of `width` pixels that a press `x` pixels from its
    /// left edge is on. A block with handles has the start handle for the
    /// first `HANDLE_WIDTH` pixels, the end handle for the last
    /// `HANDLE_WIDTH` pixels, and the body between them. A block with no
    /// handles is all body. A value that is not a number gives the body.
    #[must_use]
    pub fn at(x: f64, width: f64) -> Self {
        if !has_handles(width) || x.is_nan() {
            Self::Body
        } else if x < HANDLE_WIDTH {
            Self::Start
        } else if x >= width - HANDLE_WIDTH {
            Self::End
        } else {
            Self::Body
        }
    }
}

/// Whether a block of `width` pixels has a trim handle at each edge: the
/// width is `MIN_TRIM_WIDTH` or more. A width that is not a number has none.
#[must_use]
pub fn has_handles(width: f64) -> bool {
    width >= MIN_TRIM_WIDTH
}

/// The clip of the track `track` of `project` whose block is at `x` pixels
/// from the left edge of the window of `frame`. `track` is the index of the
/// track in the timeline of the project, from 0. A block holds its first
/// pixel, but not the pixel after its end. Where the blocks of two clips
/// overlap, the answer is the last one in the list of the clips of the track,
/// because the view draws the blocks in that order. The answer is `None` when
/// no block of the track is at `x`, and when the project has no such track.
#[must_use]
pub fn clip_at(project: &EditProject, track: usize, x: f64, frame: Frame) -> Option<ClipId> {
    let time = frame.time_at(x);
    project
        .timeline
        .get(track)?
        .clips
        .iter()
        .rev()
        .filter_map(|id| project.clips.iter().find(|clip| clip.id == *id))
        .find(|clip| clip.timeline_offset.get() <= time && time < clip.timeline_end())
        .map(|clip| clip.id)
}

/// The range of the source that a trim gives its clip, and the start of the
/// clip on the timeline, in seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Trim {
    /// The start within the source.
    pub in_point: f64,
    /// The end within the source.
    pub out_point: f64,
    /// The start of the clip on the timeline.
    pub start: f64,
}

/// The block of a clip during its trim, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrimmedBlock {
    /// The left edge of the block, from time zero.
    pub left: f64,
    /// The width of the block.
    pub width: f64,
    /// The move to the right of the content of the block, which keeps the
    /// content at its time on the timeline.
    pub shift: f64,
}

/// A place of the pointer, in pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// The place from the left edge of the window of the timeline.
    pub x: f64,
    /// The place from the top, in any coordinates that do not move during the
    /// drag. Only the vertical move from the press counts.
    pub y: f64,
}

/// Where a drag puts its clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placement {
    /// The index of the track in the timeline of the project, from 0.
    pub track: usize,
    /// The start of the clip on the timeline, in seconds.
    pub start: f64,
}

/// What a drag of the body of a block does with its clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    /// The drag moves the clip in time or to another track. The drop gives
    /// one `Edit::MoveClip`. A drag of a trim handle trims the clip instead
    /// (`Grip`).
    Move,
    /// The drag puts the clip at a new place in the play order of its track.
    /// The drop gives one `Edit::ReorderClip`. The whole block is its body,
    /// so a press on a trim handle reorders too.
    Reorder,
}

/// The new place that a reorder drag marks for its clip.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Insertion {
    /// The index of the track in the timeline of the project, from 0.
    pub track: usize,
    /// The new place of the clip in the play order of the track, from 0. It
    /// is the `index` of `Edit::ReorderClip`.
    pub index: usize,
    /// The time on the timeline of the insertion mark, in seconds.
    pub time: f64,
}

/// The press of the pointer that a drag starts from. The drag of a clip and the
/// drag of an annotation both use it, so both have one threshold and one way to
/// keep the gripped point under the pointer.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Press {
    /// The place of the pointer at the press.
    at: Point,
    /// The time from the gripped point to the pointer at the press, in
    /// seconds. The gripped point keeps this time from the pointer.
    grab: f64,
}

impl Press {
    /// The press at `pointer`, in the window of `frame`, on a point at
    /// `gripped` seconds on the timeline.
    fn new(pointer: Point, frame: Frame, gripped: f64) -> Self {
        Self {
            at: pointer,
            grab: frame.time_at(pointer.x) - gripped,
        }
    }

    /// Whether a move of the pointer to `pointer` starts the drag: the pointer
    /// is `DRAG_THRESHOLD` pixels or more from the press. A distance that is
    /// not a number is no move.
    fn starts(self, pointer: Point) -> bool {
        (pointer.x - self.at.x).hypot(pointer.y - self.at.y) >= DRAG_THRESHOLD
    }

    /// The time that the pointer at `pointer` gives the gripped point, in the
    /// window of `frame`, or `None` for a place that is not finite.
    fn gripped_at(self, pointer: Point, frame: Frame) -> Option<f64> {
        let time = frame.time_at(pointer.x) - self.grab;
        time.is_finite().then_some(time)
    }
}

/// A press of the pointer on a clip, and the drag that it starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipDrag {
    /// The clip that the press is on.
    clip: ClipId,
    /// The track and the start of the clip at the press.
    origin: Placement,
    /// The part of the block that the press is on.
    grip: Grip,
    /// The length of the clip on the timeline, in seconds.
    length: f64,
    /// The start of the range of the source at the press, in seconds.
    in_point: f64,
    /// The end of the range of the source at the press, in seconds.
    out_point: f64,
    /// The duration of the source, in seconds.
    source_duration: f64,
    /// The press. Its gripped point is the start of the clip for the body and
    /// the start handle, and its end for the end handle.
    press: Press,
    /// What the drag does to the clip, or `None` while the press is a click.
    change: Option<Change>,
    /// What a drag of the body does with the clip.
    kind: DragKind,
    /// The new place that a reorder drag marks, or `None`.
    insertion: Option<Insertion>,
}

/// What a started drag does to its clip.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    /// The drag puts the clip at a place: the place of a move, or the place of
    /// the block during a reorder.
    Move(Placement),
    /// The drag trims the clip.
    Trim(Trim),
}

impl ClipDrag {
    /// The press of the pointer at `pointer` on the part `grip` of the block of
    /// the clip `clip` of `project`, in the window of `frame`. `kind` tells
    /// what a drag of the body does with the clip. A reorder drag takes the
    /// whole block as its body, so an Alt press on a handle reorders the clip
    /// and trims nothing. The clip keeps the time of the press under the
    /// pointer: its start for the body and the start handle, and its end for
    /// the end handle. The answer is `None` when no track of the project holds
    /// the clip.
    #[must_use]
    pub fn press(
        project: &EditProject,
        clip: ClipId,
        grip: Grip,
        pointer: Point,
        frame: Frame,
        kind: DragKind,
    ) -> Option<Self> {
        let track = project
            .timeline
            .iter()
            .position(|track| track.clips.contains(&clip))?;
        let found = project.clips.iter().find(|known| known.id == clip)?;
        let start = found.timeline_offset.get();
        let length = found.out_point.get() - found.in_point.get();
        let grip = match kind {
            DragKind::Move => grip,
            DragKind::Reorder => Grip::Body,
        };
        let gripped = gripped_edge(grip, start, length);
        Some(Self {
            clip,
            origin: Placement { track, start },
            grip,
            length,
            in_point: found.in_point.get(),
            out_point: found.out_point.get(),
            source_duration: found.source.duration,
            press: Press::new(pointer, frame, gripped),
            change: None,
            kind,
            insertion: None,
        })
    }

    /// The press of the pointer at `pointer` on the block of the clip `clip`
    /// of `project`, in the window of `frame`. The part of the block that the
    /// pointer is on gives the grip (`Grip::at`), then the press is the same
    /// as `press`, with `kind`. The answer is `None` when no track of the
    /// project holds the clip.
    #[must_use]
    pub fn press_at(
        project: &EditProject,
        clip: ClipId,
        pointer: Point,
        frame: Frame,
        kind: DragKind,
    ) -> Option<Self> {
        let found = project.clips.iter().find(|known| known.id == clip)?;
        let start = found.timeline_offset.get();
        let length = found.out_point.get() - found.in_point.get();
        let grip = Grip::at(
            pointer.x - frame.x_of(start),
            length * frame.pixels_per_second(),
        );
        Self::press(project, clip, grip, pointer, frame, kind)
    }

    /// The clip that the press is on.
    #[must_use]
    pub fn clip(&self) -> ClipId {
        self.clip
    }

    /// The part of the block that the press is on.
    #[must_use]
    pub fn grip(&self) -> Grip {
        self.grip
    }

    /// The trim that the drag gives the clip, or `None` for a press on the
    /// body and while the press is a click.
    #[must_use]
    pub fn trim(&self) -> Option<Trim> {
        match self.change? {
            Change::Trim(trim) => Some(trim),
            Change::Move(_) => None,
        }
    }

    /// The block of the clip during a trim, at `pixels_per_second`, or `None`
    /// for a press on the body and while the press is a click.
    #[must_use]
    pub fn trimmed_block(&self, pixels_per_second: f64) -> Option<TrimmedBlock> {
        let trim = self.trim()?;
        Some(TrimmedBlock {
            left: trim.start * pixels_per_second,
            width: (trim.out_point - trim.in_point) * pixels_per_second,
            shift: (self.origin.start - trim.start) * pixels_per_second,
        })
    }

    /// Where the drag puts the clip, or `None` while the press is a click, and
    /// for a trim.
    #[must_use]
    pub fn placement(&self) -> Option<Placement> {
        match self.change? {
            Change::Move(placement) => Some(placement),
            Change::Trim(_) => None,
        }
    }

    /// What the drag does with the clip.
    #[must_use]
    pub fn kind(&self) -> DragKind {
        self.kind
    }

    /// The new place that a reorder drag marks, or `None` while the press is
    /// a click, for a move drag or a trim, and when the drop gives no reorder.
    #[must_use]
    pub fn insertion(&self) -> Option<Insertion> {
        self.insertion
    }

    /// The drag after a move of the pointer to `pointer`, in the window of
    /// `frame`, on `project`, with the playhead at `playhead` seconds.
    ///
    /// The drag starts when the pointer is `DRAG_THRESHOLD` pixels or more
    /// from the press, and then it stays a drag. The clip keeps the time of
    /// the press under the pointer, and its start stops at zero. A vertical
    /// move of half a track or more moves the clip to the next track, and the
    /// first and the last track hold it. A place that is not finite changes
    /// nothing.
    ///
    /// A move drag snaps an edge of the clip to the nearest target within
    /// `SNAP_DISTANCE` pixels: time zero, the playhead, or the start or the
    /// end of each other clip on each track. A start that snaps to no target
    /// goes to the nearest whole millisecond, or to its start at the press
    /// when that is as near. Thus a return of the pointer to the press puts
    /// the clip back at its place.
    ///
    /// A reorder drag does not snap. Its start is on a whole millisecond. It
    /// marks an insertion when the clip is on its own track and its new place
    /// in the play order differs from its place now (see `new_place`).
    ///
    /// A press on a handle trims an edge instead. The edge keeps the time of
    /// the press under the pointer, and it snaps to the same targets as a
    /// moved edge. An edge that snaps to no target goes to the same grid, with
    /// its time at the press. A vertical move changes nothing. The trim stops
    /// at the source: the out point at its duration, and the in point at zero.
    /// A trim of the start stops at time zero of the timeline too. It leaves
    /// the clip at least `MIN_TRIM_WIDTH` pixels long, or its own width when
    /// that is shorter.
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
        let Some(start) = self.press.gripped_at(pointer, frame) else {
            return self;
        };
        if self.grip != Grip::Body {
            let targets = snap_targets(project, Some(self.clip), playhead);
            let pixels_per_second = frame.pixels_per_second();
            let origin = gripped_edge(self.grip, self.origin.start, self.length);
            let edge = nearest(targets.iter().copied(), start, origin, pixels_per_second);
            return Self {
                change: Some(Change::Trim(self.trim_to(edge, pixels_per_second))),
                ..self
            };
        }
        let track = self.track_at(pointer, project.timeline.len());
        match self.kind {
            DragKind::Move => {
                let targets = snap_targets(project, Some(self.clip), playhead);
                Self {
                    change: Some(Change::Move(Placement {
                        track,
                        start: snap(
                            start.max(0.0),
                            self.length,
                            &targets,
                            self.origin.start,
                            frame.pixels_per_second(),
                        ),
                    })),
                    ..self
                }
            }
            DragKind::Reorder => {
                let placement = Placement {
                    track,
                    start: whole_millisecond(start.max(0.0)),
                };
                let insertion = if track == self.origin.track {
                    self.new_place(project, placement.start)
                } else {
                    None
                };
                Self {
                    change: Some(Change::Move(placement)),
                    insertion,
                    ..self
                }
            }
        }
    }

    /// The new place of the clip in the play order of its track when the drag
    /// puts its start at `start`, or `None` when that is the place of the
    /// clip now.
    ///
    /// The middle of a clip is its start plus half its length. The front
    /// edge of the dragged clip is its end when its start is at or right of
    /// its start at the press, else its start. The index is the count of the
    /// other clips whose middle is before the front edge. To the right, the
    /// index is never less than the place now, and to the left, never more.
    /// Thus a drag never moves the clip against its direction, and each order
    /// is reachable, also a swap of a clip that lies inside another. On a
    /// track with overlap, the index can change at the threshold of the drag.
    /// The mark is at the start of the clip that the dragged clip goes
    /// before, or at the end of the last other clip when it goes last.
    fn new_place(&self, project: &EditProject, start: f64) -> Option<Insertion> {
        let track = project.timeline.get(self.origin.track)?;
        let played = project.track_order(track);
        let from = played.iter().position(|clip| clip.id == self.clip)?;
        let others: Vec<_> = played.iter().filter(|clip| clip.id != self.clip).collect();
        let before = |edge: f64| others.iter().filter(|clip| middle_of(clip) < edge).count();
        let index = if start >= self.origin.start {
            from.max(before(start + self.length))
        } else {
            from.min(before(start))
        };
        if index == from {
            return None;
        }
        let time = others.get(index).map_or_else(
            || {
                others.last().map_or(0.0, |clip| {
                    clip.timeline_offset.get() + (clip.out_point.get() - clip.in_point.get())
                })
            },
            |clip| clip.timeline_offset.get(),
        );
        Some(Insertion {
            track: self.origin.track,
            index,
            time,
        })
    }

    /// The trim that puts the gripped edge of the clip at `edge` seconds on
    /// the timeline, at a zoom of `pixels_per_second`. The bounds are in the
    /// space of the source, so a trim that reaches the end or the start of
    /// the source gives its duration or zero exactly. The clip keeps at least
    /// `MIN_TRIM_WIDTH` pixels, or its own width when that is shorter, and a
    /// trim of the start stops at time zero of the timeline.
    fn trim_to(&self, edge: f64, pixels_per_second: f64) -> Trim {
        let min_length = MIN_TRIM_WIDTH / pixels_per_second;
        let moved = self.in_point + (edge - self.origin.start);
        match self.grip {
            Grip::Start => {
                let low = (self.in_point - self.origin.start).max(0.0);
                let high = (self.out_point - min_length).max(self.in_point);
                let in_point = moved.max(low).min(high);
                Trim {
                    in_point,
                    out_point: self.out_point,
                    start: (self.origin.start + (in_point - self.in_point)).max(0.0),
                }
            }
            Grip::End | Grip::Body => {
                let low = (self.in_point + min_length).min(self.out_point);
                let high = self.source_duration.max(self.out_point);
                Trim {
                    in_point: self.in_point,
                    out_point: moved.max(low).min(high),
                    start: self.origin.start,
                }
            }
        }
    }

    /// The index of the track that a move of the pointer to `pointer` puts
    /// the clip on, in a timeline of `tracks` tracks: the track of the press,
    /// moved by the vertical move in whole tracks, held to the tracks there
    /// are.
    fn track_at(&self, pointer: Point, tracks: usize) -> usize {
        let last = tracks.saturating_sub(1);
        let rows =
            whole_number(((pointer.y - self.press.at.y) / TRACK_HEIGHT).round()).unwrap_or(0);
        let origin = i64::try_from(self.origin.track).unwrap_or(i64::MAX);
        let track = origin.saturating_add(rows).max(0);
        usize::try_from(track).map_or(last, |track| track.min(last))
    }

    /// The move of the block of the clip from its place, in pixels at
    /// `pixels_per_second`: to the right, then down. The answer is `None`
    /// while the press is a click, and for a trim.
    #[must_use]
    pub fn offset(&self, pixels_per_second: f64) -> Option<(f64, f64)> {
        let placement = self.placement()?;
        let tracks = placement.track as f64 - self.origin.track as f64;
        Some((
            (placement.start - self.origin.start) * pixels_per_second,
            tracks * TRACK_HEIGHT,
        ))
    }

    /// The edit of a drop of the clip on `project`. For a move drag, a press
    /// on the body gives one `Edit::MoveClip` to the placement. A press on the
    /// end handle gives one `Edit::TrimClip`, and a press on the start handle
    /// gives one `Edit::TrimClipStart`. For a reorder drag, it is one
    /// `Edit::ReorderClip` to the index of the insertion. Each is one edit, so
    /// one undo puts the clip back. The answer is `None` while the press is a
    /// click, and for a placement on the track of the press, or a trim, that
    /// changes no time of the clip by more than the rounding error of the
    /// arithmetic (`ROUNDING`). It is also `None` for a move or a trim that
    /// gives the clip what `project` holds now. An undo during the drag can
    /// cause this case, and an edit that changes nothing clears the redo of
    /// that undo. For a reorder drag, it is also `None` when the drag marks no
    /// insertion.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project has no track at the
    /// index of the placement, and `NleError::InvalidTime` when the start or
    /// a point of the trim is not a valid time.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        if self.kind == DragKind::Reorder {
            return Ok(self.insertion.map(|place| Edit::ReorderClip {
                id: self.clip,
                index: place.index,
            }));
        }
        let edit = match self.change {
            None => None,
            Some(Change::Move(placement)) => self.move_edit(placement, project)?,
            Some(Change::Trim(trim)) => self.trim_edit(trim)?,
        };
        Ok(edit.filter(|edit| !self.is_held(edit, project)))
    }

    /// Whether the clip of the drag in `project` already holds each value that
    /// `edit` writes, within `ROUNDING` for a time. It compares no other value
    /// of the clip. The answer is `false` when `project` does not have the
    /// clip, thus the engine refuses the edit, and for an edit that no move
    /// and no trim gives.
    fn is_held(&self, edit: &Edit, project: &EditProject) -> bool {
        let Some(clip) = project.clips.iter().find(|clip| clip.id == self.clip) else {
            return false;
        };
        let holds = |held: Seconds, written: Seconds| same_time(held.get(), written.get());
        match edit {
            Edit::MoveClip {
                track,
                timeline_offset,
                ..
            } => {
                holds(clip.timeline_offset, *timeline_offset)
                    && project
                        .timeline
                        .iter()
                        .any(|held| held.id == *track && held.clips.contains(&self.clip))
            }
            Edit::TrimClip {
                in_point,
                out_point,
                ..
            } => holds(clip.in_point, *in_point) && holds(clip.out_point, *out_point),
            Edit::TrimClipStart {
                in_point,
                timeline_offset,
                ..
            } => holds(clip.in_point, *in_point) && holds(clip.timeline_offset, *timeline_offset),
            _ => false,
        }
    }

    /// The `Edit::MoveClip` that puts the clip at `placement`, or `None` for
    /// the track of the press and a start within `ROUNDING` of its start.
    fn move_edit(
        &self,
        placement: Placement,
        project: &EditProject,
    ) -> Result<Option<Edit>, NleError> {
        if placement.track == self.origin.track && same_time(placement.start, self.origin.start) {
            return Ok(None);
        }
        let track = project
            .timeline
            .get(placement.track)
            .ok_or_else(|| {
                NleError::EditError(format!(
                    "the timeline has no track {}",
                    placement.track.saturating_add(1)
                ))
            })?
            .id;
        Ok(Some(Edit::MoveClip {
            id: self.clip,
            track,
            timeline_offset: Seconds::new(placement.start)?,
        }))
    }

    /// The edit that gives the clip `trim`, or `None` when each time of `trim`
    /// is within `ROUNDING` of the clip at the press.
    fn trim_edit(&self, trim: Trim) -> Result<Option<Edit>, NleError> {
        if same_time(trim.in_point, self.in_point)
            && same_time(trim.out_point, self.out_point)
            && same_time(trim.start, self.origin.start)
        {
            return Ok(None);
        }
        Ok(Some(match self.grip {
            Grip::Start => Edit::TrimClipStart {
                id: self.clip,
                in_point: Seconds::new(trim.in_point)?,
                timeline_offset: Seconds::new(trim.start)?,
            },
            Grip::End | Grip::Body => Edit::TrimClip {
                id: self.clip,
                in_point: Seconds::new(trim.in_point)?,
                out_point: Seconds::new(trim.out_point)?,
            },
        }))
    }
}

/// What a press of the pointer on the timeline can drag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// The clip whose block the press is on.
    Clip(ClipId),
    /// The annotation whose bar the press is on.
    Annotation(AnnotationId),
}

/// A press of the pointer on a clip or on the bar of an annotation, and the
/// drag that it starts. The view holds one such drag at a time, and it gives
/// each drag the same moves, the same ways to stop, and one edit at the drop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Drag {
    /// The press is on the block of a clip.
    Clip(ClipDrag),
    /// The press is on the bar of an annotation.
    Annotation(AnnotationDrag),
}

impl Drag {
    /// The press of the pointer at `pointer` on `target` of `project`, in the
    /// window of `frame`. `kind` tells what a drag of the body of a clip does,
    /// and an annotation does not read it. The answer is `None` when no track
    /// of the project holds the clip, and when the project does not have the
    /// annotation.
    #[must_use]
    pub fn press_at(
        project: &EditProject,
        target: Target,
        pointer: Point,
        frame: Frame,
        kind: DragKind,
    ) -> Option<Self> {
        match target {
            Target::Clip(clip) => {
                ClipDrag::press_at(project, clip, pointer, frame, kind).map(Self::Clip)
            }
            Target::Annotation(annotation) => {
                AnnotationDrag::press_at(project, annotation, pointer, frame).map(Self::Annotation)
            }
        }
    }

    /// The drag of a clip, or `None` for the drag of an annotation.
    #[must_use]
    pub fn clip(self) -> Option<ClipDrag> {
        match self {
            Self::Clip(drag) => Some(drag),
            Self::Annotation(_) => None,
        }
    }

    /// The drag of an annotation, or `None` for the drag of a clip.
    #[must_use]
    pub fn annotation(self) -> Option<AnnotationDrag> {
        match self {
            Self::Clip(_) => None,
            Self::Annotation(drag) => Some(drag),
        }
    }

    /// The drag after a move of the pointer to `pointer`, in the window of
    /// `frame`, on `project`, with the playhead at `playhead` seconds. See
    /// `ClipDrag::follow` and `AnnotationDrag::follow`.
    #[must_use]
    pub fn follow(
        self,
        pointer: Point,
        frame: Frame,
        project: &EditProject,
        playhead: f64,
    ) -> Self {
        match self {
            Self::Clip(drag) => Self::Clip(drag.follow(pointer, frame, project, playhead)),
            Self::Annotation(drag) => {
                Self::Annotation(drag.follow(pointer, frame, project, playhead))
            }
        }
    }

    /// The one edit of a drop on `project`, or `None` for a drop that changes
    /// nothing. See `ClipDrag::drop_edit` and `AnnotationDrag::drop_edit`.
    ///
    /// # Errors
    /// Returns the errors of `ClipDrag::drop_edit` and
    /// `AnnotationDrag::drop_edit`.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        match self {
            Self::Clip(drag) => drag.drop_edit(project),
            Self::Annotation(drag) => drag.drop_edit(project),
        }
    }
}

/// The times that a dragged edge snaps to: zero, `playhead`, and the start and
/// the end of each clip of `project` but `moved`, the clip that the drag moves.
/// The drag of an annotation moves no clip, thus it gives `None`. Each clip of
/// a valid project is on one track, so these are the clip edges of each track.
fn snap_targets(project: &EditProject, moved: Option<ClipId>, playhead: f64) -> Vec<f64> {
    let edges = project
        .clips
        .iter()
        .filter(|clip| Some(clip.id) != moved)
        .flat_map(|clip| {
            let start = clip.timeline_offset.get();
            [start, start + (clip.out_point.get() - clip.in_point.get())]
        });
    [0.0, playhead].into_iter().chain(edges).collect()
}

/// The time of the gripped edge of a clip that starts at `start` and is
/// `length` seconds long: its start for the body and the start handle, and its
/// end for the end handle.
fn gripped_edge(grip: Grip, start: f64, length: f64) -> f64 {
    match grip {
        Grip::Body | Grip::Start => start,
        Grip::End => start + length,
    }
}

/// The start of a clip or an annotation of `length` seconds that the pointer
/// puts at `start`, at a zoom of `pixels_per_second`: the nearest start within
/// `SNAP_DISTANCE` pixels that puts its start or its end on one of `targets`,
/// else the grid time of `start` (`on_grid`) with `origin`, its start at the
/// press. On a tie, the first target wins.
///
/// `start` is at least zero, and zero is a target. Thus a start below zero
/// is never the nearest start.
fn snap(start: f64, length: f64, targets: &[f64], origin: f64, pixels_per_second: f64) -> f64 {
    nearest(
        targets.iter().flat_map(|&target| [target, target - length]),
        start,
        origin,
        pixels_per_second,
    )
}

/// The candidate nearest to `time` that is within `SNAP_DISTANCE` pixels at a
/// zoom of `pixels_per_second`, else the grid time of `time` (`on_grid`) with
/// `origin`. On a tie, the first candidate wins. Each move and each change of
/// an edge snap through this function.
fn nearest(
    candidates: impl Iterator<Item = f64>,
    time: f64,
    origin: f64,
    pixels_per_second: f64,
) -> f64 {
    candidates
        .map(|candidate| (candidate, (candidate - time).abs() * pixels_per_second))
        .filter(|(_, pixels)| *pixels <= SNAP_DISTANCE)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or_else(|| on_grid(time, origin), |(candidate, _)| candidate)
}

/// The time that an edge at `time` goes to when it snaps to no target: the
/// nearest whole millisecond, or `origin`, the time of the same edge at the
/// press, when that is as near. Thus a return of the pointer to the press
/// gives `origin`, also when `origin` is not on a whole millisecond.
fn on_grid(time: f64, origin: f64) -> f64 {
    let millisecond = whole_millisecond(time);
    if (time - origin).abs() <= (time - millisecond).abs() {
        origin
    } else {
        millisecond
    }
}

/// Whether a drag takes the times `a` and `b`, in seconds, as the same: they
/// differ by `ROUNDING` or less. A time that is not a number is the same as
/// no other time.
fn same_time(a: f64, b: f64) -> bool {
    (a - b).abs() <= ROUNDING
}

/// The middle of `clip` on the timeline: its start plus half its length.
fn middle_of(clip: &Clip) -> f64 {
    clip.timeline_offset.get() + (clip.out_point.get() - clip.in_point.get()) / 2.0
}

#[cfg(test)]
mod tests;
