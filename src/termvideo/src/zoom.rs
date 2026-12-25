//! A zoom is a time when the view of a recording moves into a region of the
//! terminal, and the cells outside the region become dim.
//!
//! Only the web export shows a zoom. The rules of its view are in the JavaScript
//! of the page (`ZoomLayer` in `src/beta/src/export/web.rs`) and in
//! `specs/2026-12-24-nle-zoom-design.md`.

use serde::{Deserialize, Serialize};

/// A zoom of a recording: the view moves into `region` at `start`, and it is
/// back at the full screen after `duration` seconds.
///
/// `beta` does not check the values. A player limits each one at the draw.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Zoom {
    /// The time in seconds from the start of the recording when the view starts
    /// to move.
    pub start: f64,
    /// The time in seconds from the start of the zoom until the view is back at
    /// the full screen. It holds the two transitions.
    pub duration: f64,
    /// The largest scale of the terminal, from 1 to 8. A region that does not fit
    /// into the view at this scale gets a smaller one.
    pub level: f64,
    /// The cells that stay clear.
    pub region: ZoomRegion,
    /// The length in seconds of the move into the region, and of the move back.
    /// Each move lasts at most half the `duration`.
    pub transition_duration: f64,
}

/// The region of a zoom. Row 0 is the top row, and column 0 is the left column.
/// The last row and the last column are in the region.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ZoomRegion {
    /// The top row.
    pub first_row: u16,
    /// The bottom row.
    pub last_row: u16,
    /// The left column.
    pub first_column: u16,
    /// The right column.
    pub last_column: u16,
}
