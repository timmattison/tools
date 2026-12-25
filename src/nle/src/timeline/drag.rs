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
//! use the same threshold and the same snap targets. A press for a reorder has
//! the whole block as its body.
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
//! `Edit::TrimClipStart` for the start. Thus one undo puts the clip back.
//!
//! A move and a trim hold only where the pointer puts the gripped edge. The
//! block and the drop calculate the snap, the stops, and the edit from the
//! project at each use, with the same functions. Thus after an undo during the
//! drag, the drop puts the clip where its block shows, in the same window and
//! with the same playhead. The release moves the pointer again
//! (`ClipDrag::follow`), thus it reads a window or a playhead that the undo
//! changed. A trim changes only the gripped edge. A move puts the clip at a
//! whole place, the track and the start.
//!
//! The rules come from
//! `specs/2026-11-26-nle-timeline-research.md`: the threshold and the snap
//! distance of Remotion Studio, and the snap targets that a clip needs to join
//! the end of another clip.

use super::{whole_millisecond, whole_number, Frame};
use crate::annotation::AnnotationId;
use crate::editor::{missing_clip, Edit};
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
/// The largest difference, in pixels, between the width of a block and
/// `MIN_TRIM_WIDTH` that is a rounding error of the arithmetic of a drag. It is
/// not below `ROUNDING` at the largest zoom (1000 px each second), and no
/// person can see it.
const WIDTH_ROUNDING: f64 = 1e-6;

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
/// width is `MIN_TRIM_WIDTH` or more, or less than that by no more than
/// `WIDTH_ROUNDING`. Thus a block that a trim leaves at the smallest width
/// keeps its handles. A width that is not a number has none.
#[must_use]
pub fn has_handles(width: f64) -> bool {
    width >= MIN_TRIM_WIDTH - WIDTH_ROUNDING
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

    /// Where the pointer at `pointer` puts the gripped point, in the window of
    /// `frame`, with the playhead at `playhead` seconds. The answer is `None`
    /// for a place that is not finite.
    fn gripped_at(self, pointer: Point, frame: Frame, playhead: f64) -> Option<Pointed> {
        let time = frame.time_at(pointer.x) - self.grab;
        time.is_finite().then_some(Pointed {
            time,
            playhead,
            pixels_per_second: frame.pixels_per_second(),
        })
    }
}

/// Where the pointer puts the gripped point of a started drag. It holds no time
/// that a calculation with the project gives, because an undo during the drag
/// can change the project.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pointed {
    /// The time that the pointer gives the gripped point, before the snap and
    /// the stops, in seconds.
    time: f64,
    /// The playhead, a target of the snap, in seconds.
    playhead: f64,
    /// The zoom of the window. It gives the snap distance and the smallest
    /// width in seconds.
    pixels_per_second: f64,
}

/// A clip as a project holds it now.
#[derive(Clone, Copy)]
struct Held<'a> {
    /// The clip.
    clip: &'a Clip,
    /// Its track and its start.
    place: Placement,
}

impl<'a> Held<'a> {
    /// The clip `clip` of `project`, or `None` when no track of the project
    /// holds it.
    fn find(project: &'a EditProject, clip: ClipId) -> Option<Self> {
        let track = project
            .timeline
            .iter()
            .position(|track| track.clips.contains(&clip))?;
        let found = project.clips.iter().find(|known| known.id == clip)?;
        Some(Self {
            clip: found,
            place: Placement {
                track,
                start: found.timeline_offset.get(),
            },
        })
    }

    /// The length of the clip on the timeline, in seconds.
    fn length(self) -> f64 {
        self.clip.out_point.get() - self.clip.in_point.get()
    }

    /// The time of the edge that `grip` holds: the start of the clip for the
    /// body and the start handle, and its end for the end handle.
    fn edge(self, grip: Grip) -> f64 {
        match grip {
            Grip::End => self.clip.timeline_end(),
            Grip::Start | Grip::Body => self.place.start,
        }
    }

    /// The range of the source and the start of the clip, as a trim that
    /// changes nothing.
    fn trim(self) -> Trim {
        Trim {
            in_point: self.clip.in_point.get(),
            out_point: self.clip.out_point.get(),
            start: self.place.start,
        }
    }
}

/// A press of the pointer on a clip, and the drag that it starts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClipDrag {
    /// The clip that the press is on.
    clip: ClipId,
    /// The index of the track of the clip at the press. The pointer was on
    /// that track, thus a vertical move counts from it.
    track: usize,
    /// The part of the block that the press is on, or `Grip::Body` for a
    /// reorder.
    grip: Grip,
    /// The time of the gripped edge at the press, in seconds: the start of the
    /// clip for the body and the start handle, and its end for the end handle.
    gripped: f64,
    /// The press on the gripped edge.
    press: Press,
    /// What the drag does to the clip, or `None` while the press is a click.
    change: Option<Change>,
    /// What a drag of the body does with the clip.
    kind: DragKind,
    /// The new place that a reorder drag marks, or `None`.
    insertion: Option<Insertion>,
}

/// What a started drag holds about its clip. It holds no result of a snap or
/// of a stop for a move or a trim, because `ClipDrag` calculates each one from
/// the project at each use.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Change {
    /// A move or a trim: where the pointer puts the gripped edge.
    To {
        /// The time that the pointer gives the edge, and what the snap needs.
        pointed: Pointed,
        /// The vertical move of the pointer from the press, in whole tracks. A
        /// trim does not read it.
        rows: i64,
    },
    /// A reorder: the place of the block.
    Reorder(Placement),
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
        let held = Held::find(project, clip)?;
        let grip = match kind {
            DragKind::Move => grip,
            DragKind::Reorder => Grip::Body,
        };
        let gripped = held.edge(grip);
        Some(Self {
            clip,
            track: held.place.track,
            grip,
            gripped,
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
        let held = Held::find(project, clip)?;
        let grip = Grip::at(
            pointer.x - frame.x_of(held.place.start),
            held.length() * frame.pixels_per_second(),
        );
        Self::press(project, clip, grip, pointer, frame, kind)
    }

    /// The clip that the press is on.
    #[must_use]
    pub fn clip(&self) -> ClipId {
        self.clip
    }

    /// The part of the block that the press is on, or `Grip::Body` for a
    /// reorder.
    #[must_use]
    pub fn grip(&self) -> Grip {
        self.grip
    }

    /// The trim that the drag gives the clip as `project` holds it now, or
    /// `None` for a press on the body, while the press is a click, and for a
    /// clip that the project does not have. An edge that the snap leaves at its
    /// time at the press changes nothing.
    #[must_use]
    pub fn trim(&self, project: &EditProject) -> Option<Trim> {
        if self.grip == Grip::Body {
            return None;
        }
        let Change::To { pointed, .. } = self.change? else {
            return None;
        };
        let held = Held::find(project, self.clip)?;
        Some(self.trim_at(pointed, held, project))
    }

    /// The trim of a pointer at `pointed` for the clip `held` of `project`. The
    /// edge snaps to the targets of `project`.
    fn trim_at(&self, pointed: Pointed, held: Held<'_>, project: &EditProject) -> Trim {
        let targets = snap_targets(project, Some(self.clip), pointed.playhead);
        let edge = nearest(
            targets.iter().copied(),
            pointed.time,
            self.gripped,
            pointed.pixels_per_second,
        );
        if same_time(edge, self.gripped) {
            held.trim()
        } else {
            self.trim_to(held, edge, MIN_TRIM_WIDTH / pointed.pixels_per_second)
        }
    }

    /// The placement of a move of a pointer at `pointed`, `rows` tracks down,
    /// for the clip `held` of `project`. The track is one of the tracks of
    /// `project`, and the start snaps to its targets. A start that stays at its
    /// time at the press, on the track of the press, gives the place that
    /// `project` holds.
    fn move_at(
        &self,
        pointed: Pointed,
        rows: i64,
        held: Held<'_>,
        project: &EditProject,
    ) -> Placement {
        let track = self.track_at(rows, project.timeline.len());
        let targets = snap_targets(project, Some(self.clip), pointed.playhead);
        let start = snap(
            pointed.time.max(0.0),
            held.length(),
            &targets,
            self.gripped,
            pointed.pixels_per_second,
        );
        if track == self.track && same_time(start, self.gripped) {
            held.place
        } else {
            Placement { track, start }
        }
    }

    /// The block of the clip of `project` during a trim, at
    /// `pixels_per_second`, or `None` where `trim` gives no trim.
    #[must_use]
    pub fn trimmed_block(
        &self,
        project: &EditProject,
        pixels_per_second: f64,
    ) -> Option<TrimmedBlock> {
        let trim = self.trim(project)?;
        let held = Held::find(project, self.clip)?;
        Some(TrimmedBlock {
            left: trim.start * pixels_per_second,
            width: (trim.out_point - trim.in_point) * pixels_per_second,
            shift: (held.place.start - trim.start) * pixels_per_second,
        })
    }

    /// Where the drag puts the clip of `project`, or `None` while the press is
    /// a click, for a trim, and for a move of a clip that the project does not
    /// have. A reorder gives the place of its block.
    #[must_use]
    pub fn placement(&self, project: &EditProject) -> Option<Placement> {
        match self.change? {
            Change::Reorder(placement) => Some(placement),
            Change::To { pointed, rows } if self.grip == Grip::Body => {
                let held = Held::find(project, self.clip)?;
                Some(self.move_at(pointed, rows, held, project))
            }
            Change::To { .. } => None,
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
    /// nothing, and so does a move for a clip that the project does not have.
    ///
    /// For a move and a trim, the drag holds only where the pointer puts the
    /// gripped edge. `placement`, `trim` and `drop_edit` calculate the snap from
    /// the project that they get.
    ///
    /// A move drag snaps an edge of the clip to the nearest target within
    /// `SNAP_DISTANCE` pixels: time zero, the playhead, or the start or the
    /// end of each other clip on each track. A start that snaps to no target
    /// goes to the nearest whole millisecond, or to its start at the press
    /// when that is as near. A drag that leaves the start at its time and on
    /// its track at the press changes nothing. Thus a return of the pointer to
    /// the press leaves the clip where the project holds it.
    ///
    /// A reorder drag does not snap. Its start is on a whole millisecond. It
    /// marks an insertion when the clip is on its own track and its new place
    /// in the play order differs from its place now (see `new_place`).
    ///
    /// A move drag from a handle trims an edge instead. The edge keeps the time
    /// of the press under the pointer, and it snaps to the same targets as a
    /// moved edge. An edge that snaps to no target goes to the same grid, with
    /// its time at the press. An edge at its time at the press changes nothing,
    /// and a vertical move changes nothing. The trim stops at the source: the
    /// out point at its duration, and the in point at zero. A trim of the start
    /// stops at time zero of the timeline too. It leaves the clip at least
    /// `MIN_TRIM_WIDTH` pixels long, or its own width when that is shorter.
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
        let Some(pointed) = self.press.gripped_at(pointer, frame, playhead) else {
            return self;
        };
        let Some(held) = Held::find(project, self.clip) else {
            return self;
        };
        let rows =
            whole_number(((pointer.y - self.press.at.y) / TRACK_HEIGHT).round()).unwrap_or(0);
        match self.kind {
            DragKind::Move => Self {
                change: Some(Change::To { pointed, rows }),
                ..self
            },
            DragKind::Reorder => {
                let placement = Placement {
                    track: self.track_at(rows, project.timeline.len()),
                    start: whole_millisecond(pointed.time.max(0.0)),
                };
                let insertion = if placement.track == held.place.track {
                    self.new_place(project, held, placement.start)
                } else {
                    None
                };
                Self {
                    change: Some(Change::Reorder(placement)),
                    insertion,
                    ..self
                }
            }
        }
    }

    /// The new place of the clip in the play order of its track when the drag
    /// puts its start at `start`, or `None` when that is the place of the
    /// clip now. `held` is the clip as `project` holds it now.
    ///
    /// The middle of a clip is its start plus half its length. The front
    /// edge of the dragged clip is its end when its start is at or right of
    /// the start that the project holds, else its start. The index is the count
    /// of the other clips whose middle is before the front edge. To the right,
    /// the index is never less than the place now, and to the left, never more.
    /// Thus a drag never moves the clip against its direction, and each order
    /// is reachable, also a swap of a clip that lies inside another. On a
    /// track with overlap, the index can change at the threshold of the drag.
    /// The mark is at the start of the clip that the dragged clip goes
    /// before, or at the end of the last other clip when it goes last.
    fn new_place(&self, project: &EditProject, held: Held<'_>, start: f64) -> Option<Insertion> {
        let track = project.timeline.get(held.place.track)?;
        let played = project.track_order(track);
        let from = played.iter().position(|clip| clip.id == self.clip)?;
        let others: Vec<_> = played.iter().filter(|clip| clip.id != self.clip).collect();
        let before = |edge: f64| others.iter().filter(|clip| middle_of(clip) < edge).count();
        let index = if start >= held.place.start {
            from.max(before(start + held.length()))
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
            track: held.place.track,
            index,
            time,
        })
    }

    /// The trim that puts the gripped edge of `held` at `edge` seconds on the
    /// timeline. The times of the trim come from the times that the clip holds
    /// now, thus only the gripped edge changes. The bounds are in the space of
    /// the source, so a trim that reaches the end or the start of the source
    /// gives its duration or zero exactly. The clip keeps at least
    /// `min_length` seconds, or its own length when that is shorter, and a
    /// trim of the start stops at time zero of the timeline.
    fn trim_to(&self, held: Held<'_>, edge: f64, min_length: f64) -> Trim {
        let now = held.trim();
        let moved = now.in_point + (edge - now.start);
        match self.grip {
            Grip::Start => {
                let low = (now.in_point - now.start).max(0.0);
                let high = (now.out_point - min_length).max(now.in_point);
                let in_point = moved.max(low).min(high);
                Trim {
                    in_point,
                    start: (now.start + (in_point - now.in_point)).max(0.0),
                    ..now
                }
            }
            Grip::End | Grip::Body => {
                let low = (now.in_point + min_length).min(now.out_point);
                let high = held.clip.source.duration.max(now.out_point);
                Trim {
                    out_point: moved.max(low).min(high),
                    ..now
                }
            }
        }
    }

    /// The index of the track that a vertical move of `rows` tracks from the
    /// press puts the clip on, in a timeline of `tracks` tracks: the track of
    /// the press, moved by `rows`, held to the tracks there are.
    fn track_at(&self, rows: i64, tracks: usize) -> usize {
        let last = tracks.saturating_sub(1);
        let origin = i64::try_from(self.track).unwrap_or(i64::MAX);
        let track = origin.saturating_add(rows).max(0);
        usize::try_from(track).map_or(last, |track| track.min(last))
    }

    /// The move of the block of the clip from the place that `project` holds
    /// now, in pixels at `pixels_per_second`: to the right, then down. The
    /// answer is `None` while the press is a click, for a trim, and for a
    /// clip that the project does not have.
    #[must_use]
    pub fn offset(&self, project: &EditProject, pixels_per_second: f64) -> Option<(f64, f64)> {
        let placement = self.placement(project)?;
        let held = Held::find(project, self.clip)?;
        let tracks = placement.track as f64 - held.place.track as f64;
        Some((
            (placement.start - held.place.start) * pixels_per_second,
            tracks * TRACK_HEIGHT,
        ))
    }

    /// The edit of a drop of the clip on `project`. For a move drag, a press
    /// on the body gives one `Edit::MoveClip` to the placement. A press on the
    /// end handle gives one `Edit::TrimClip`, and a press on the start handle
    /// gives one `Edit::TrimClipStart`, each calculated from `project` as
    /// `placement` and `trim` calculate them, so the edit agrees with the
    /// block. For a reorder drag, it is one `Edit::ReorderClip` to the index of
    /// the insertion. Each is one edit, so one undo puts the clip back. The
    /// answer is `None` while the press is a click. For a move or a trim, it is
    /// also `None` when the drag leaves the gripped edge at its time and on its
    /// track at the press, and when it gives the clip what `project` holds now,
    /// because an edit that changes nothing clears the redo. Two times are the
    /// same when they differ by no more than the rounding error of the
    /// arithmetic (`ROUNDING`). For a reorder drag, it is also `None` when the
    /// drag marks no insertion.
    ///
    /// # Errors
    /// Returns `NleError::EditError` when a move or a trim finds no clip in
    /// the project, and `NleError::InvalidTime` when the start or a point of
    /// the trim is not a valid time.
    pub fn drop_edit(&self, project: &EditProject) -> Result<Option<Edit>, NleError> {
        if self.kind == DragKind::Reorder {
            return Ok(self.insertion.map(|place| Edit::ReorderClip {
                id: self.clip,
                index: place.index,
            }));
        }
        let Some(Change::To { pointed, rows }) = self.change else {
            return Ok(None);
        };
        let held = Held::find(project, self.clip).ok_or_else(|| missing_clip(self.clip))?;
        if self.grip == Grip::Body {
            self.move_edit(held, self.move_at(pointed, rows, held, project), project)
        } else {
            self.trim_edit(held, self.trim_at(pointed, held, project))
        }
    }

    /// The `Edit::MoveClip` that puts the clip at `placement`, or `None` when
    /// `held` is on that track, with a start within `ROUNDING` of that start.
    fn move_edit(
        &self,
        held: Held<'_>,
        placement: Placement,
        project: &EditProject,
    ) -> Result<Option<Edit>, NleError> {
        if placement.track == held.place.track && same_time(placement.start, held.place.start) {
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

    /// The edit that gives the clip `trim`, or `None` when the in point and
    /// the out point of `trim` are within `ROUNDING` of those of `held`. The
    /// start of the clip moves only with its in point.
    fn trim_edit(&self, held: Held<'_>, trim: Trim) -> Result<Option<Edit>, NleError> {
        let now = held.trim();
        if same_time(trim.in_point, now.in_point) && same_time(trim.out_point, now.out_point) {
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
