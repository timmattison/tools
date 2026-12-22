//! The geometry of a video frame: where the terminal, its cells, and the
//! annotations go.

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

/// The space above and below the annotation box of a band, in pixels.
const BAND_GAP: f64 = 5.0 * SCALE as f64;

/// The place of an annotation box in a frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// In the band above the terminal.
    Above,
    /// In the band below the terminal.
    Below,
    /// Over the terminal, with the top-left corner of the box on this cell. A
    /// cell outside the terminal gives the last column or the last row.
    Cell { column: u16, row: u16 },
}

/// The height of the tallest annotation box in the band above the terminal and
/// in the band below it, in pixels. A height of 0 gives no band.
#[derive(Debug, Clone, Copy, Default)]
pub struct Bands {
    pub above: f64,
    pub below: f64,
}

/// A box of pixels in a frame. The right and the bottom are not in the box.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PixelBox {
    pub left: u32,
    pub top: u32,
    pub right: u32,
    pub bottom: u32,
}

impl PixelBox {
    /// The pixels of a box from its exact offset and size.
    fn new(left: f64, top: f64, width: f64, height: f64) -> Self {
        Self {
            left: to_pixels(left),
            top: to_pixels(top),
            right: to_pixels(left + width),
            bottom: to_pixels(top + height),
        }
    }

    /// The width and the height of the box.
    pub fn size(&self) -> (u32, u32) {
        (
            self.right.saturating_sub(self.left),
            self.bottom.saturating_sub(self.top),
        )
    }
}

/// Where each part of a video frame goes. Each frame of a video has the same
/// layout.
///
/// From top to bottom, a frame holds the margin, the band above, the terminal,
/// the band below, and the margin.
#[derive(Debug, Clone, Copy)]
pub struct FrameLayout {
    columns: u16,
    rows: u16,
    bands: Bands,
    width: u32,
    height: u32,
}

impl FrameLayout {
    /// The layout of the frames of a terminal of `columns` and `rows` with
    /// `bands`. A `resolution` sets the size of the frame, and the terminal
    /// keeps its size.
    pub fn new(columns: u16, rows: u16, bands: Bands, resolution: Option<(u32, u32)>) -> Self {
        let (width, height) = resolution.unwrap_or_else(|| {
            let height = f64::from(rows) * f64::from(CELL_HEIGHT)
                + f64::from(MARGINS)
                + band_height(bands.above)
                + band_height(bands.below);
            (u32::from(columns) * CELL_WIDTH + MARGINS, to_pixels(height))
        });
        Self {
            columns,
            rows,
            bands,
            width,
            height,
        }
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
        let left = terminal_x(column as f64);
        let top = self.terminal_y(row as f64);
        PixelBox::new(left, top, f64::from(CELL_WIDTH), f64::from(CELL_HEIGHT))
    }

    /// The box of an annotation of `width` and `height` pixels at `place`. A
    /// box in a band is in the middle of the terminal, and it is as tall as the
    /// tallest box of its band, as in the web export.
    pub fn annotation(&self, place: Place, width: f64, height: f64) -> PixelBox {
        let middle = terminal_x(f64::from(self.columns) / 2.0);
        let left = (middle - width / 2.0).max(0.0);
        match place {
            Place::Above => {
                PixelBox::new(left, f64::from(MARGIN) + BAND_GAP, width, self.bands.above)
            }
            Place::Below => {
                let top = self.terminal_y(f64::from(self.rows)) + BAND_GAP;
                PixelBox::new(left, top, width, self.bands.below)
            }
            Place::Cell { column, row } => PixelBox::new(
                terminal_x(f64::from(column.min(self.columns.saturating_sub(1)))),
                self.terminal_y(f64::from(row.min(self.rows.saturating_sub(1)))),
                width,
                height,
            ),
        }
    }

    /// The vertical offset of the top of the terminal row `row`.
    fn terminal_y(&self, row: f64) -> f64 {
        f64::from(MARGIN) + band_height(self.bands.above) + row * f64::from(CELL_HEIGHT)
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

/// The horizontal offset of the left of the terminal column `column`.
fn terminal_x(column: f64) -> f64 {
    f64::from(MARGIN) + column * f64::from(CELL_WIDTH)
}

/// The height of a band whose tallest box has the height `tallest`.
fn band_height(tallest: f64) -> f64 {
    if tallest > 0.0 {
        tallest + 2.0 * BAND_GAP
    } else {
        0.0
    }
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
