//! The drag of a clip on the timeline: the move that tells a drag from a
//! click, the place that the pointer gives the clip, the snap of its edges to
//! the targets near them, and the edit of the drop. The functions are pure,
//! so a test needs no webview.
//!
//! A press is on a part of the block of the clip (`Grip`). A drag of the body
//! moves the clip, and a drag of the handle at an edge trims that edge. Both
//! use the same threshold and the same snap targets.
//!
//! During a move, the view changes only the style of the clip:
//! `ClipDrag::offset` gives the move of its block. During a trim,
//! `ClipDrag::trimmed_block` gives the block. The drop gives one edit to the
//! engine (`ClipDrag::drop_edit`): `Edit::MoveClip` for a move,
//! `Edit::TrimClip` for the end, and `Edit::TrimClipStart` for the start. Thus
//! one undo puts the clip back. The rules come from
//! `specs/2026-11-26-nle-timeline-research.md`: the threshold and the snap
//! distance of Remotion Studio, and the snap targets that a clip needs to join
//! the end of another clip.

use super::{whole_millisecond, whole_number, Frame};
use crate::editor::Edit;
use crate::error::NleError;
use crate::types::{ClipId, EditProject, Seconds};

/// The distance in pixels that the pointer moves from the press before a
/// press on a clip starts a drag. A shorter move is a click, and it moves
/// nothing. Remotion Studio starts a trim after the same distance.
pub const DRAG_THRESHOLD: f64 = 4.0;
/// The distance in pixels within which an edge of a moved clip snaps to a
/// target. Remotion Studio snaps within the same distance.
pub const SNAP_DISTANCE: f64 = 10.0;
/// The height of one track of the view, in pixels. The view gives each track
/// this height, so a vertical move of the pointer counts in tracks.
pub const TRACK_HEIGHT: f64 = 40.0;

/// The width in pixels of the trim handle at each edge of the block of a clip.
pub const HANDLE_WIDTH: f64 = 8.0;
/// The narrowest block, in pixels, that has trim handles: a handle at each
/// edge, and the width of one handle between them for a press that moves the
/// clip. A trim stops at this width, thus a trimmed block keeps its handles.
pub const MIN_TRIM_WIDTH: f64 = 3.0 * HANDLE_WIDTH;

/// The largest difference, in seconds, between two times that a drop takes as
/// the same time. It holds the rounding error of the arithmetic of a drag, and
/// it is far below the millisecond of the grid.
const ROUNDING: f64 = 1e-9;

/// The part of the block of a clip that a press is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Grip {
    /// The body of the block. A drag moves the clip.
    Body,
    /// The handle at the left edge. A drag trims the start of the clip.
    Start,
    /// The handle at the right edge. A drag trims the end of the clip.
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
    /// The place of the pointer at the press.
    press: Point,
    /// The time from the gripped point to the pointer at the press, in
    /// seconds: the start of the clip for the body and the start handle, and
    /// its end for the end handle. The clip keeps this time under the pointer.
    grab: f64,
    /// What the drag does to the clip, or `None` while the press is a click.
    change: Option<Change>,
}

/// What a started drag does to its clip.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    /// The drag puts the clip at a place.
    Move(Placement),
    /// The drag trims the clip.
    Trim(Trim),
}

impl ClipDrag {
    /// The press of the pointer at `pointer` on the part `grip` of the block of
    /// the clip `clip` of `project`, in the window of `frame`. The clip keeps
    /// the time of the press under the pointer: its start for the body and the
    /// start handle, and its end for the end handle. The answer is `None` when
    /// no track of the project holds the clip.
    #[must_use]
    pub fn press(
        project: &EditProject,
        clip: ClipId,
        grip: Grip,
        pointer: Point,
        frame: Frame,
    ) -> Option<Self> {
        let track = project
            .timeline
            .iter()
            .position(|track| track.clips.contains(&clip))?;
        let found = project.clips.iter().find(|known| known.id == clip)?;
        let start = found.timeline_offset.get();
        let length = found.out_point.get() - found.in_point.get();
        let gripped = gripped_edge(grip, start, length);
        Some(Self {
            clip,
            origin: Placement { track, start },
            grip,
            length,
            in_point: found.in_point.get(),
            out_point: found.out_point.get(),
            source_duration: found.source.duration,
            press: pointer,
            grab: frame.time_at(pointer.x) - gripped,
            change: None,
        })
    }

    /// The press of the pointer at `pointer` on the block of the clip `clip`
    /// of `project`, in the window of `frame`. The part of the block that the
    /// pointer is on gives the grip (`Grip::at`), then the press is the same
    /// as `press`. The answer is `None` when no track of the project holds the
    /// clip.
    #[must_use]
    pub fn press_at(
        project: &EditProject,
        clip: ClipId,
        pointer: Point,
        frame: Frame,
    ) -> Option<Self> {
        let found = project.clips.iter().find(|known| known.id == clip)?;
        let start = found.timeline_offset.get();
        let length = found.out_point.get() - found.in_point.get();
        let grip = Grip::at(
            pointer.x - frame.x_of(start),
            length * frame.pixels_per_second(),
        );
        Self::press(project, clip, grip, pointer, frame)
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

    /// The drag after a move of the pointer to `pointer`, in the window of
    /// `frame`, on `project`, with the playhead at `playhead` seconds.
    ///
    /// The drag starts when the pointer is `DRAG_THRESHOLD` pixels or more
    /// from the press, and then it stays a drag. The clip keeps the time of
    /// the press under the pointer, and its start stops at zero. Then an edge
    /// of the clip snaps to the nearest target within `SNAP_DISTANCE` pixels:
    /// time zero, the playhead, or the start or the end of each other clip on
    /// each track. A start that snaps to no target goes to the nearest whole
    /// millisecond, or to its start at the press when that is as near. Thus a
    /// return of the pointer to the press puts the clip back at its place.
    /// A vertical move of half a track or more moves the clip to the next
    /// track, and the first and the last track hold it. A place that is not
    /// finite changes nothing.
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
        let distance = (pointer.x - self.press.x).hypot(pointer.y - self.press.y);
        // A distance that is not a number is no move.
        let started = self.change.is_some() || distance >= DRAG_THRESHOLD;
        if !started {
            return self;
        }
        let start = frame.time_at(pointer.x) - self.grab;
        if !start.is_finite() {
            return self;
        }
        let targets = snap_targets(project, self.clip, playhead);
        if self.grip != Grip::Body {
            let pixels_per_second = frame.pixels_per_second();
            let origin = gripped_edge(self.grip, self.origin.start, self.length);
            let edge = nearest(targets.iter().copied(), start, origin, pixels_per_second);
            return Self {
                change: Some(Change::Trim(self.trim_to(edge, pixels_per_second))),
                ..self
            };
        }
        Self {
            change: Some(Change::Move(Placement {
                track: self.track_at(pointer, project.timeline.len()),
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
        let rows = whole_number(((pointer.y - self.press.y) / TRACK_HEIGHT).round()).unwrap_or(0);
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

    /// The edit of a drop of the clip on `project`. A press on the body
    /// gives one `Edit::MoveClip` to the placement. A press on the end handle
    /// gives one `Edit::TrimClip`, and a press on the start handle gives one
    /// `Edit::TrimClipStart`. Each is one edit, so one undo puts the clip
    /// back. The answer is `None` while the press is a click, and for a
    /// placement on the track of the press, or a trim, that changes no time
    /// of the clip by more than the rounding error of the arithmetic
    /// (`ROUNDING`).
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project has no track at the
    /// index of the placement, and `NleError::InvalidTime` when the start or
    /// a point of the trim is not a valid time.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        match self.change {
            None => Ok(None),
            Some(Change::Move(placement)) => self.move_edit(placement, project),
            Some(Change::Trim(trim)) => self.trim_edit(trim),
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

/// The times that an edge of the clip `moved` of `project` snaps to: zero,
/// `playhead`, and the start and the end of each other clip. Each clip of a
/// valid project is on one track, so these are the clip edges of each track.
fn snap_targets(project: &EditProject, moved: ClipId, playhead: f64) -> Vec<f64> {
    let edges = project
        .clips
        .iter()
        .filter(|clip| clip.id != moved)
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

/// The start of a clip of `length` seconds that the pointer puts at `start`,
/// at a zoom of `pixels_per_second`: the nearest start within
/// `SNAP_DISTANCE` pixels that puts the start or the end of the clip on one
/// of `targets`, else the grid time of `start` (`on_grid`) with `origin`, the
/// start of the clip at the press. On a tie, the first target wins.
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
/// `origin`. On a tie, the first candidate wins. The move of a clip and the
/// trim of an edge both snap through this function.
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

/// Whether a drop takes the times `a` and `b`, in seconds, as the same: they
/// differ by `ROUNDING` or less. A time that is not a number is the same as
/// no other time.
fn same_time(a: f64, b: f64) -> bool {
    (a - b).abs() <= ROUNDING
}

#[cfg(test)]
mod tests;
