//! The geometry of a video frame: where the terminal and its cells go.

use ab_glyph::PxScale;

/// The number of pixels for one unit of the frame design. The frames are at 4
/// times the design size, for sharp text.
const SCALE: u32 = 4;

/// The width of a cell, in pixels: 0.25 units tighter than the design.
pub const CELL_WIDTH: u32 = 6 * SCALE - 1;

/// The height of a cell, in pixels: 0.25 units looser than the design.
pub const CELL_HEIGHT: u32 = 13 * SCALE + 1;

/// The size of the terminal text, in pixels.
pub const TEXT_SIZE: f32 = 12.0 * SCALE as f32;

/// The space to the left of the terminal and above it, in pixels.
const MARGIN: u32 = 20 * SCALE;

/// The sum of the two margins of each axis, in pixels.
const MARGINS: u32 = 80 * SCALE;

/// The thickness of an underline, in pixels.
const UNDERLINE_HEIGHT: u32 = SCALE;

/// The distance from the top of an underline to the bottom of its cell.
const UNDERLINE_RISE: u32 = 2 * SCALE;

/// A box of pixels in a frame. The right and the bottom are not in the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelBox {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

/// Where each part of a video frame goes. Each frame of a video has the same
/// layout.
#[derive(Debug, Clone, Copy)]
pub struct FrameLayout {
    width: u32,
    height: u32,
}

impl FrameLayout {
    /// The layout of the frames of a terminal of `columns` and `rows`. A
    /// `resolution` sets the size of the frame, and the terminal keeps its size.
    pub fn new(columns: u16, rows: u16, resolution: Option<(u32, u32)>) -> Self {
        let (width, height) = resolution.unwrap_or((
            u32::from(columns) * CELL_WIDTH + MARGINS,
            u32::from(rows) * CELL_HEIGHT + MARGINS,
        ));
        Self { width, height }
    }

    /// The width and the height of the frame, in pixels.
    pub fn size(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    /// The size of the terminal text.
    pub fn text_size(&self) -> PxScale {
        PxScale::from(TEXT_SIZE)
    }

    /// The box of the cell at `column` and `row`. It can be outside the frame.
    pub fn cell(&self, column: usize, row: usize) -> PixelBox {
        let left = cell_offset(column, CELL_WIDTH);
        let top = cell_offset(row, CELL_HEIGHT);
        PixelBox {
            left,
            top,
            right: left + CELL_WIDTH,
            bottom: top + CELL_HEIGHT,
        }
    }

    /// The box of the underline of the cell at `column` and `row`.
    pub fn underline(&self, column: usize, row: usize) -> PixelBox {
        let cell = self.cell(column, row);
        let top = cell.bottom - UNDERLINE_RISE;
        PixelBox {
            top,
            bottom: top + UNDERLINE_HEIGHT,
            ..cell
        }
    }
}

/// The pixel offset of the leading edge of the cell at grid index `index`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a grid index comes from the u16 terminal size of the recording, so it fits in u32"
)]
fn cell_offset(index: usize, cell_size: u32) -> u32 {
    MARGIN + index as u32 * cell_size
}

/// Rounds a length to whole pixels.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, and no length is below zero"
)]
pub fn to_pixels(length: f64) -> u32 {
    length.round() as u32
}

/// Converts a pixel offset into the signed coordinate that the `imageproc`
/// calls take. An offset above `i32::MAX` gives `i32::MAX`, which is outside
/// each frame.
pub fn pixel_coord(offset: u32) -> i32 {
    i32::try_from(offset).unwrap_or(i32::MAX)
}
