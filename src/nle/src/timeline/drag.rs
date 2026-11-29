//! The drag of a clip on the timeline: the move that tells a drag from a
//! click, the place that the pointer gives the clip, and the edit of the
//! drop. The functions are pure, so a test needs no webview.
//!
//! A drag has one of two kinds (`DragKind`). A move drag snaps the edges of
//! the clip to the targets near them, and its drop gives one `Edit::MoveClip`.
//! A reorder drag does not snap. It marks the new place of the clip in the
//! play order of its track (`Insertion`), and its drop gives one
//! `Edit::ReorderClip`. During a drag, the view changes only the style of the
//! clip: `ClipDrag::offset` gives the move of its block. One edit at the drop
//! means that one undo puts the clip back. The rules come from
//! `specs/2026-11-26-nle-timeline-research.md`: the threshold and the snap
//! distance of Remotion Studio, and the snap targets that a clip needs to join
//! the end of another clip.

use super::{whole_millisecond, whole_number, Frame};
use crate::editor::Edit;
use crate::error::NleError;
use crate::types::{Clip, ClipId, EditProject, Seconds};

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

/// What a drag does with its clip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DragKind {
    /// The drag moves the clip in time or to another track. The drop gives
    /// one `Edit::MoveClip`.
    Move,
    /// The drag puts the clip at a new place in the play order of its track.
    /// The drop gives one `Edit::ReorderClip`.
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

/// A press of the pointer on a clip, and the drag that it starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipDrag {
    /// The clip that the press is on.
    clip: ClipId,
    /// The track and the start of the clip at the press.
    origin: Placement,
    /// The length of the clip on the timeline, in seconds.
    length: f64,
    /// The place of the pointer at the press.
    press: Point,
    /// The time from the start of the clip to the pointer at the press, in
    /// seconds. The clip keeps this time under the pointer.
    grab: f64,
    /// Where the drag puts the clip, or `None` while the press is a click.
    placement: Option<Placement>,
    /// What the drag does with the clip.
    kind: DragKind,
    /// The new place that a reorder drag marks, or `None`.
    insertion: Option<Insertion>,
}

impl ClipDrag {
    /// The press of the pointer at `pointer` on the clip `clip` of `project`,
    /// in the window of `frame`. The answer is `None` when no track of the
    /// project holds the clip. `kind` tells what the drag does with the clip.
    #[must_use]
    pub fn press(
        project: &EditProject,
        clip: ClipId,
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
        Some(Self {
            clip,
            origin: Placement { track, start },
            length: found.out_point.get() - found.in_point.get(),
            press: pointer,
            grab: frame.time_at(pointer.x) - start,
            placement: None,
            kind,
            insertion: None,
        })
    }

    /// The clip that the press is on.
    #[must_use]
    pub fn clip(&self) -> ClipId {
        self.clip
    }

    /// Where the drag puts the clip, or `None` while the press is a click.
    #[must_use]
    pub fn placement(&self) -> Option<Placement> {
        self.placement
    }

    /// What the drag does with the clip.
    #[must_use]
    pub fn kind(&self) -> DragKind {
        self.kind
    }

    /// The new place that a reorder drag marks, or `None` while the press is
    /// a click, for a move drag, and when the drop gives no reorder.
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
    /// is on a whole millisecond.
    ///
    /// A reorder drag does not snap. Its start is on a whole millisecond. It
    /// marks an insertion when the clip is on its own track and its new place
    /// in the play order differs from its place now (see `new_place`).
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
        let started = self.placement.is_some() || distance >= DRAG_THRESHOLD;
        if !started {
            return self;
        }
        let start = frame.time_at(pointer.x) - self.grab;
        if !start.is_finite() {
            return self;
        }
        let track = self.track_at(pointer, project.timeline.len());
        match self.kind {
            DragKind::Move => {
                let targets = snap_targets(project, self.clip, playhead);
                Self {
                    placement: Some(Placement {
                        track,
                        start: snap(
                            start.max(0.0),
                            self.length,
                            &targets,
                            frame.pixels_per_second(),
                        ),
                    }),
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
                    placement: Some(placement),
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
    /// its start at the press, else its start. The index changes only for the
    /// middles that the front edge passes between the press and now. To the
    /// right, the clip goes after the last other clip whose middle the end
    /// passes. To the left, it goes before the first other clip whose middle
    /// the start passes. If the edge passes no middle, the clip keeps its
    /// place. Thus a track with no overlap gives the same index as a count
    /// of the middles before the edge.
    /// The mark is at the start of the clip that the dragged clip goes
    /// before, or at the end of the last other clip when it goes last.
    fn new_place(&self, project: &EditProject, start: f64) -> Option<Insertion> {
        let track = project.timeline.get(self.origin.track)?;
        let played = project.track_order(track);
        let from = played.iter().position(|clip| clip.id == self.clip)?;
        let others: Vec<_> = played.iter().filter(|clip| clip.id != self.clip).collect();
        let index = if start >= self.origin.start {
            let was = self.origin.start + self.length;
            let now = start + self.length;
            others
                .iter()
                .rposition(|clip| (was..now).contains(&middle_of(clip)))
                .map_or(from, |last| from.max(last.saturating_add(1)))
        } else {
            others
                .iter()
                .position(|clip| (start..self.origin.start).contains(&middle_of(clip)))
                .map_or(from, |first| from.min(first))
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
    /// while the press is a click.
    #[must_use]
    pub fn offset(&self, pixels_per_second: f64) -> Option<(f64, f64)> {
        let placement = self.placement?;
        let tracks = placement.track as f64 - self.origin.track as f64;
        Some((
            (placement.start - self.origin.start) * pixels_per_second,
            tracks * TRACK_HEIGHT,
        ))
    }

    /// The edit of a drop of the clip on `project`. For a move drag, it is
    /// one `Edit::MoveClip` to the placement. The answer is `None` while the
    /// press is a click, and for a placement at the track and the start of
    /// the press. For a reorder drag, it is one `Edit::ReorderClip` to the
    /// index of the insertion. The answer is `None` while the press is a
    /// click, and when the drag marks no insertion.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when the project has no track at the
    /// index of the placement, and `NleError::InvalidTime` when the start is
    /// not a valid time.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        if self.kind == DragKind::Reorder {
            return Ok(self.insertion.map(|place| Edit::ReorderClip {
                id: self.clip,
                index: place.index,
            }));
        }
        let Some(placement) = self.placement else {
            return Ok(None);
        };
        if placement == self.origin {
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

/// The start of a clip of `length` seconds that the pointer puts at `start`,
/// at a zoom of `pixels_per_second`: the nearest start within
/// `SNAP_DISTANCE` pixels that puts the start or the end of the clip on one
/// of `targets`, else `start` on a whole millisecond. On a tie, the first
/// target wins.
///
/// `start` is at least zero, and zero is a target. Thus a start below zero
/// is never the nearest start.
fn snap(start: f64, length: f64, targets: &[f64], pixels_per_second: f64) -> f64 {
    targets
        .iter()
        .flat_map(|&target| [target, target - length])
        .map(|candidate| (candidate, (candidate - start).abs() * pixels_per_second))
        .filter(|(_, pixels)| *pixels <= SNAP_DISTANCE)
        .min_by(|(_, a), (_, b)| a.total_cmp(b))
        .map_or_else(|| whole_millisecond(start), |(candidate, _)| candidate)
}

/// The middle of `clip` on the timeline: its start plus half its length.
fn middle_of(clip: &Clip) -> f64 {
    clip.timeline_offset.get() + (clip.out_point.get() - clip.in_point.get()) / 2.0
}

#[cfg(test)]
mod tests;
