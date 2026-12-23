//! The selection of a region of the timeline: a start and an end in project
//! time, and the drag of the pointer on an empty area of a track that selects
//! it. The types are pure, so a test needs no webview.
//!
//! The keys `i` and `o` set the start and the end at the playhead
//! (`Selection::with_start` and `Selection::with_end`). A drag selects the
//! region between the time of the press and the time of the pointer
//! (`RegionDrag`). The speed panel and the fast-forward panel take their start
//! and their end from the region, through the time map of the render.

use std::sync::atomic::{AtomicU64, Ordering};

use super::{Frame, DRAG_THRESHOLD};
use crate::types::Seconds;

/// A region of the timeline that a person selected: a start and an end in
/// project time, before the filters. The start is never after the end. A
/// region with no length is a valid selection.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selection {
    /// The start of the region.
    start: Seconds,
    /// The end of the region.
    end: Seconds,
}

impl Selection {
    /// The region between `a` and `b`, in either order.
    #[must_use]
    pub fn between(a: Seconds, b: Seconds) -> Self {
        if a <= b {
            Self { start: a, end: b }
        } else {
            Self { start: b, end: a }
        }
    }

    /// The start of the region.
    #[must_use]
    pub fn start(self) -> Seconds {
        self.start
    }

    /// The end of the region.
    #[must_use]
    pub fn end(self) -> Seconds {
        self.end
    }

    /// The selection after the key `i` with the playhead at `at`. The region
    /// starts at `at`. When `current` is a selection whose end is at or after
    /// `at`, the region keeps that end. Else the region ends at
    /// `timeline_end`, or at `at` when `at` is after `timeline_end`.
    #[must_use]
    pub fn with_start(current: Option<Self>, at: Seconds, timeline_end: Seconds) -> Self {
        let end = match current {
            Some(selection) if selection.end >= at => selection.end,
            _ if at > timeline_end => at,
            _ => timeline_end,
        };
        Self { start: at, end }
    }

    /// The selection after the key `o` with the playhead at `at`. The region
    /// ends at `at`. When `current` is a selection whose start is at or
    /// before `at`, the region keeps that start. Else the region starts at
    /// zero.
    #[must_use]
    pub fn with_end(current: Option<Self>, at: Seconds) -> Self {
        let start = match current {
            Some(selection) if selection.start <= at => selection.start,
            _ => Seconds::ZERO,
        };
        Self { start, end: at }
    }
}

/// The identity of the next selection that a person makes.
static NEXT_SELECTION: AtomicU64 = AtomicU64::new(0);

/// A selection that a person made: its region and its identity. The identity
/// tells one selection from another of the same region. A second selection of
/// the same region, for example a second press of the key `i`, is a new
/// selection. The cancel of a drag puts back a copy of the old one, which is
/// equal to it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Selected {
    /// The region that the person selected.
    region: Selection,
    /// The identity of this selection.
    id: u64,
}

impl Selected {
    /// A new selection of `region`. It is not equal to any selection that
    /// was made before, also one of the same region.
    #[must_use]
    pub fn new(region: Selection) -> Self {
        Self {
            region,
            id: NEXT_SELECTION.fetch_add(1, Ordering::Relaxed),
        }
    }

    /// The region that the person selected.
    #[must_use]
    pub fn region(self) -> Selection {
        self.region
    }
}

/// The time that a place seeks on `frame`, for a project of `duration`
/// seconds. A place that is not finite seeks time zero.
fn seek_seconds(x: f64, frame: Frame, duration: f64) -> Seconds {
    Seconds::new(frame.seek_time(x, duration)).unwrap_or(Seconds::ZERO)
}

/// A press of the pointer on an empty area of a track, and the region that
/// its drag selects. The press is a click until the pointer moves
/// `DRAG_THRESHOLD` pixels or more to the side. A click selects nothing. After
/// that move the drag selects until the release, also when the pointer comes
/// back nearer than the threshold.
///
/// The anchor is a time, not a place, thus a scroll of the window during the
/// drag keeps the anchor at its time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RegionDrag {
    /// The place of the pointer at the press, from the left edge of the window.
    press_x: f64,
    /// The time that the press seeks.
    anchor: Seconds,
    /// The selection before the press.
    before: Option<Selected>,
    /// The region of the drag, or `None` while the press is a click.
    region: Option<Selection>,
}

impl RegionDrag {
    /// A press `x` pixels from the left edge of the window of `frame`, on a
    /// project of `duration` seconds, when `before` is the selection. The
    /// anchor of the drag is the time that the press seeks:
    /// `frame.seek_time(x, duration)`.
    #[must_use]
    pub fn press(x: f64, frame: Frame, duration: f64, before: Option<Selected>) -> Self {
        Self {
            press_x: x,
            anchor: seek_seconds(x, frame, duration),
            before,
            region: None,
        }
    }

    /// The time that the press seeks, and one end of the region of the drag.
    #[must_use]
    pub fn anchor(self) -> Seconds {
        self.anchor
    }

    /// The selection before the press. A cancel of the drag puts it back.
    #[must_use]
    pub fn before(self) -> Option<Selected> {
        self.before
    }

    /// The drag after a move of the pointer to `x` pixels from the left edge
    /// of the window of `frame`. The drag starts when the pointer is
    /// `DRAG_THRESHOLD` pixels or more from the place of the press, and then
    /// it stays a drag. The region is between the anchor and the time that
    /// the pointer seeks, on the `frame` that the move gives. A place that is
    /// not finite seeks time zero.
    #[must_use]
    pub fn follow(self, x: f64, frame: Frame, duration: f64) -> Self {
        // A distance that is not a number is no move.
        let started = self.region.is_some() || (x - self.press_x).abs() >= DRAG_THRESHOLD;
        if !started {
            return self;
        }
        let region = Selection::between(self.anchor, seek_seconds(x, frame, duration));
        Self {
            region: Some(region),
            ..self
        }
    }

    /// The region that the drag selects, or `None` while the press is a
    /// click.
    #[must_use]
    pub fn selection(self) -> Option<Selection> {
        self.region
    }
}

#[cfg(test)]
mod tests;
