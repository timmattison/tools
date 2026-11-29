//! The selection of a region of the timeline: a start and an end in project
//! time, and the drag of the pointer on an empty area of a track that selects
//! it. The types are pure, so a test needs no webview.
//!
//! The keys `i` and `o` set the start and the end at the playhead
//! (`Selection::with_start` and `Selection::with_end`). A drag selects the
//! region between the time of the press and the time of the pointer
//! (`RegionDrag`). A later issue reads the region as a start and an end in
//! seconds.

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

#[cfg(test)]
mod tests;
