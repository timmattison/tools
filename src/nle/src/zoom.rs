//! A zoom is a time when the view of a player moves into a region of the
//! terminal, and the cells outside the region become dim.
//!
//! `specs/2026-12-24-nle-zoom-design.md` holds the rules of the view. This
//! module holds only the data of a zoom, because the preview shows none.

use serde::{Deserialize, Serialize};

use crate::annotation::check_order;
use crate::types::Seconds;

/// The smallest level of a zoom. It does not scale the terminal, and it only
/// makes the cells outside the region dim.
pub const MIN_LEVEL: f64 = 1.0;
/// The largest level of a zoom.
pub const MAX_LEVEL: f64 = 8.0;

/// The identifier of a zoom marker. It is unique within one project.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ZoomId(pub u64);

/// The cells that a zoom shows. Row 0 is the top row, and column 0 is the left
/// column. The last row and the last column are in the region.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZoomRegion {
    /// The top row of the region.
    pub first_row: u16,
    /// The bottom row of the region.
    pub last_row: u16,
    /// The left column of the region.
    pub first_column: u16,
    /// The right column of the region.
    pub last_column: u16,
}

/// What a zoom shows, and how fast the view moves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZoomContent {
    /// The largest scale of the terminal, from `MIN_LEVEL` to `MAX_LEVEL`. A
    /// player uses a smaller scale when the region does not fit into the view.
    pub level: f64,
    /// The cells that stay clear.
    pub region: ZoomRegion,
    /// The length of the move into the region, and of the move back. A player
    /// uses at most half the duration of the zoom for each move.
    pub transition_duration: Seconds,
}

/// A zoom marker: the project form of a zoom.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ZoomMarker {
    /// The identifier of the marker.
    pub id: ZoomId,
    /// The start on the timeline, before the filters, like the time of a
    /// chapter marker.
    pub start: Seconds,
    /// The time from the start until the view is back at the full screen. It is
    /// above 0, and it holds the two moves.
    pub duration: Seconds,
    /// What the zoom shows.
    #[serde(flatten)]
    pub content: ZoomContent,
}

/// A zoom in a rendered recording. Its times are in seconds from the start of
/// the recording.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Zoom {
    /// When the view starts to move.
    pub start: f64,
    /// The time from the start until the view is back at the full screen.
    pub duration: f64,
    /// What the zoom shows.
    #[serde(flatten)]
    pub content: ZoomContent,
}

impl ZoomContent {
    /// Check the rules of a zoom, in order: the level is from `MIN_LEVEL` to
    /// `MAX_LEVEL`; the region does not end before it starts, its rows first and
    /// then its columns.
    ///
    /// # Errors
    /// Returns a message for the first broken rule.
    pub fn check(&self) -> Result<(), String> {
        let level = self.level;
        // A NaN is outside the range too.
        if !(MIN_LEVEL..=MAX_LEVEL).contains(&level) {
            return Err(format!(
                "the zoom level {level} is not from {MIN_LEVEL} to {MAX_LEVEL}"
            ));
        }
        let region = self.region;
        check_order("row", region.first_row, region.last_row)?;
        check_order("column", region.first_column, region.last_column)
    }
}

#[cfg(test)]
mod tests;
