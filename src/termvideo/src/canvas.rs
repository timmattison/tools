//! The canvas of a frame: what a hook of the export draws on.

use std::ops::Range;

use anyhow::{ensure, Result};
use image::{GrayImage, Luma, Rgb, RgbImage};

use crate::annotation::columns_of;
use crate::layout::{CELL_WIDTH, TEXT_SIZE};
use crate::text::draw_line;
use crate::video::FontManager;

/// The largest size of a text on a canvas, in pixels.
pub const MAX_TEXT_SIZE: f64 = 1_000.0;

/// The largest number of characters of one text on a canvas.
pub const MAX_TEXT_CHARS: usize = 1_000;

/// The bytes of one pixel that [`Canvas::read_pixels`] gives and that
/// [`Canvas::write_pixels`] takes: red, green, blue, and alpha.
const PIXEL_BYTES: usize = 4;

/// The size of a text for which a bold line is 1 pixel thicker. The host has no
/// bold font, thus a bold text is the text two times, at two places.
const BOLD_UNIT: f64 = 24.0;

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

    /// The columns and the rows of the area that are in a frame of `width` and
    /// `height` pixels.
    fn clip(self, width: u32, height: u32) -> (Range<u32>, Range<u32>) {
        (
            clip_side(self.x, self.width, width),
            clip_side(self.y, self.height, height),
        )
    }

    /// The places of the pixels of the area that are in a frame of `width` and
    /// `height` pixels, row by row. Each one comes with the range of its bytes in
    /// the bytes of the full area.
    fn places(self, width: u32, height: u32) -> impl Iterator<Item = (u32, u32, Range<usize>)> {
        let row_length = usize::try_from(self.width).unwrap_or(usize::MAX);
        let (columns, rows) = self.clip(width, height);
        rows.flat_map(move |y| {
            let row = distance(self.y, y).saturating_mul(row_length);
            columns.clone().map(move |x| {
                let index = row.saturating_add(distance(self.x, x));
                let start = index.saturating_mul(PIXEL_BYTES);
                (x, y, start..start.saturating_add(PIXEL_BYTES))
            })
        })
    }
}

/// The part from 0 to `limit` of the `length` pixels that start at `start`.
fn clip_side(start: i32, length: u32, limit: u32) -> Range<u32> {
    let start = i64::from(start);
    let inside = |place: i64| u32::try_from(place.max(0)).map_or(limit, |place| place.min(limit));
    inside(start)..inside(start.saturating_add(i64::from(length)))
}

/// The distance from `start` to `place`, which is not before `start`.
fn distance(start: i32, place: u32) -> usize {
    usize::try_from(i64::from(place) - i64::from(start)).unwrap_or(usize::MAX)
}

/// The number of pixels in `side`.
fn length_of(side: &Range<u32>) -> u32 {
    side.end.saturating_sub(side.start)
}

/// An area that holds each pixel of the line `text` at `(x, y)`. `size` is the
/// size of the text. The columns are the sum of the columns of each character, as
/// in [`draw_line`]. A glyph can leave the columns of its character, thus the area
/// has a margin of `size` on each side.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, and the limits of a text keep each length small"
)]
fn line_area(x: i32, y: i32, text: &str, column_width: f64, size: f64) -> Area {
    let margin = size.ceil();
    Area {
        x: x.saturating_sub(margin as i32),
        y: y.saturating_sub(margin as i32),
        width: (columns_of(text) as f64 * column_width + 2.0 * margin).ceil() as u32,
        height: (3.0 * margin) as u32,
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
        let count = area.byte_count();
        if count > max_bytes {
            return None;
        }
        let mut bytes = vec![0; count];
        for (x, y, range) in area.places(self.width(), self.height()) {
            let pixel = self.image.get_pixel_checked(x, y);
            if let (Some(Rgb([red, green, blue])), Some(target)) = (pixel, bytes.get_mut(range)) {
                target.copy_from_slice(&[*red, *green, *blue, u8::MAX]);
            }
        }
        Some(bytes)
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
        let count = area.byte_count();
        ensure!(
            pixels.len() == count,
            "a box of {} x {} px got {} bytes. Give {count} bytes: 4 for each pixel of the box, \
             also for a pixel outside the frame.",
            area.width,
            area.height,
            pixels.len()
        );
        for (x, y, range) in area.places(self.width(), self.height()) {
            if let Some(&[red, green, blue, alpha]) = pixels.get(range) {
                let color = Color {
                    red,
                    green,
                    blue,
                    alpha,
                };
                self.blend(x, y, color, u8::MAX);
            }
        }
        Ok(())
    }

    /// Blends `color` onto each pixel of `area` with its alpha.
    pub fn fill(&mut self, area: Area, color: Color) {
        for (x, y, _) in area.places(self.width(), self.height()) {
            self.blend(x, y, color, u8::MAX);
        }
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
        let TextStyle { size, color, bold } = style;
        ensure!(
            size > 0.0 && size <= MAX_TEXT_SIZE,
            "the size of a text is {size} px. Give a size above 0 px and at most \
             {MAX_TEXT_SIZE} px."
        );
        ensure!(
            text.chars().nth(MAX_TEXT_CHARS).is_none(),
            "a text has more than {MAX_TEXT_CHARS} characters. Give at most {MAX_TEXT_CHARS} \
             characters for each line."
        );

        // The text goes onto a mask first. Thus a pixel that two characters
        // cover, or that a bold character covers two times, blends one time.
        let column_width = size * f64::from(CELL_WIDTH) / TEXT_SIZE;
        let bold_step = (size / BOLD_UNIT).round().max(1.0);
        let (columns, rows) =
            line_area(x, y, text, column_width, size + bold_step).clip(self.width(), self.height());
        // The draw of a glyph overflows for a row that is far from the frame.
        if columns.is_empty() || rows.is_empty() {
            return Ok(());
        }
        let mut mask = GrayImage::new(length_of(&columns), length_of(&rows));
        let left = f64::from(x) - f64::from(columns.start);
        let Ok(top) = i32::try_from(i64::from(y) - i64::from(rows.start)) else {
            return Ok(());
        };
        let steps: &[f64] = if bold { &[0.0, bold_step] } else { &[0.0] };
        for step in steps {
            draw_line(
                &mut mask,
                &mut self.fonts,
                text,
                (left + step, top),
                (column_width, size),
                Luma([u8::MAX]),
            );
        }
        for (x, y, Luma([coverage])) in mask.enumerate_pixels() {
            let (x, y) = (
                columns.start.saturating_add(x),
                rows.start.saturating_add(y),
            );
            self.blend(x, y, color, *coverage);
        }
        Ok(())
    }

    /// Mixes `color` into the pixel at `(x, y)`. `coverage` is the part of the
    /// pixel that the color covers, and 255 is all of it.
    fn blend(&mut self, x: u32, y: u32, color: Color, coverage: u8) {
        const FULL: u32 = u8::MAX as u32 * u8::MAX as u32;
        let Some(Rgb(pixel)) = self.image.get_pixel_mut_checked(x, y) else {
            return;
        };
        let opacity = u32::from(color.alpha) * u32::from(coverage);
        for (target, source) in pixel.iter_mut().zip([color.red, color.green, color.blue]) {
            let sum = u32::from(source) * opacity + u32::from(*target) * (FULL - opacity);
            *target = u8::try_from((sum + FULL / 2) / FULL).unwrap_or(u8::MAX);
        }
    }
}

#[cfg(test)]
mod tests;
