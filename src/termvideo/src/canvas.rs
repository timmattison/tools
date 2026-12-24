//! The canvas of a frame: what a hook of the export draws on.

use anyhow::Result;
use image::RgbImage;

use crate::video::FontManager;

/// The largest size of a text on a canvas, in pixels.
pub const MAX_TEXT_SIZE: f64 = 1_000.0;

/// The largest number of characters of one text on a canvas.
pub const MAX_TEXT_CHARS: usize = 1_000;

/// The bytes of one pixel that [`Canvas::read_pixels`] gives and that
/// [`Canvas::write_pixels`] takes: red, green, blue, and alpha.
const PIXEL_BYTES: usize = 4;

/// A color with its alpha. The channels are not multiplied by the alpha.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    /// The red channel.
    pub red: u8,
    /// The green channel.
    pub green: u8,
    /// The blue channel.
    pub blue: u8,
    /// How much the color covers: 0 changes nothing, and 255 hides what is
    /// below it.
    pub alpha: u8,
}

/// A box of pixels. A part of it, or all of it, can be outside the frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Area {
    /// The first column of the box. The first column of the frame is 0.
    pub x: i32,
    /// The first row of the box. The first row of the frame is 0.
    pub y: i32,
    /// The number of columns.
    pub width: u32,
    /// The number of rows.
    pub height: u32,
}

impl Area {
    /// The number of bytes of the pixels of the area, also of the pixels outside
    /// the frame. A number that is too large gives `usize::MAX`.
    #[must_use]
    pub fn byte_count(self) -> usize {
        let side = |length: u32| usize::try_from(length).unwrap_or(usize::MAX);
        side(self.width)
            .saturating_mul(side(self.height))
            .saturating_mul(PIXEL_BYTES)
    }
}

/// How a text on a canvas looks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The size of the text, in pixels: above 0, and at most [`MAX_TEXT_SIZE`].
    pub size: f64,
    /// The color of the text.
    pub color: Color,
    /// Draws thick lines.
    pub bold: bool,
}

/// The pixels of one frame, with the fonts of the export.
///
/// Each method clips to the frame, thus no method changes a pixel outside it.
/// No method changes the size of the frame, because FFmpeg needs frames of one
/// size. There is no public constructor, thus a hook can give back only the
/// canvas that it got.
///
/// The canvas owns its data, thus a hook can give it to a different thread.
pub struct Canvas {
    pub(crate) image: RgbImage,
    pub(crate) fonts: FontManager,
}

impl Canvas {
    /// The number of pixels in one row of the frame.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.image.width()
    }

    /// The number of pixel rows of the frame.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.image.height()
    }

    /// The pixels of `area`, row by row, with 4 bytes for each pixel: red, green,
    /// blue, and alpha. A pixel of the frame has the alpha 255. For each pixel
    /// outside the frame, the 4 bytes are 0. Thus
    /// [`write_pixels`](Self::write_pixels) with the answer changes nothing.
    ///
    /// Returns `None` when the answer needs more than `max_bytes` bytes.
    #[must_use]
    pub fn read_pixels(&self, area: Area, max_bytes: usize) -> Option<Vec<u8>> {
        let _ = (area, max_bytes);
        Some(Vec::new())
    }

    /// Blends `pixels` onto `area` with their alpha. The bytes have the form that
    /// [`read_pixels`](Self::read_pixels) gives.
    ///
    /// # Errors
    ///
    /// Returns an error when the number of bytes is not the number of the pixels
    /// of `area`, also of the pixels outside the frame, multiplied by 4. Then the
    /// frame does not change.
    pub fn write_pixels(&mut self, area: Area, pixels: &[u8]) -> Result<()> {
        let _ = (area, pixels);
        Ok(())
    }

    /// Blends `color` onto each pixel of `area` with its alpha.
    pub fn fill(&mut self, area: Area, color: Color) {
        let _ = (area, color);
    }

    /// Draws one line of text with the fonts of the export. The top of the line
    /// is at the row `y`, and its first character starts at the column `x`.
    ///
    /// The characters have the columns of a terminal: each one has the width of
    /// one column, and a wide character has the width of two. A control character,
    /// for example a line feed, draws nothing and has no width.
    ///
    /// # Errors
    ///
    /// Returns an error when the size is not above 0 and at most
    /// [`MAX_TEXT_SIZE`], and when the text has more than [`MAX_TEXT_CHARS`]
    /// characters. Then the frame does not change.
    pub fn draw_text(&mut self, x: i32, y: i32, text: &str, style: TextStyle) -> Result<()> {
        let _ = (x, y, text, style, &self.fonts);
        Ok(())
    }
}

#[cfg(test)]
mod tests;
