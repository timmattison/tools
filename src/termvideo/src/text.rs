//! The draw of one line of text in the columns of a terminal.

use image::Pixel;
use imageproc::definitions::Clamp;
use imageproc::drawing::{draw_text_mut, Canvas};
use unicode_width::UnicodeWidthChar;

use crate::layout::text_scale;
use crate::video::FontManager;

/// Draws `line` onto `target`, and clips it to `target`. The top-left corner of
/// the first column is at `(left, top)`. Each column is `column_width` pixels
/// wide, and the text has `size` pixels.
///
/// A wide character has two columns. Whitespace draws nothing. A control
/// character draws nothing and has no column.
pub(crate) fn draw_line<C>(
    target: &mut C,
    fonts: &mut FontManager,
    line: &str,
    (left, top): (f64, i32),
    (column_width, size): (f64, f64),
    color: C::Pixel,
) where
    C: Canvas,
    <C::Pixel as Pixel>::Subpixel: Into<f32> + Clamp<f32>,
{
    let right_edge = f64::from(target.width());
    let mut column = 0;
    for ch in line.chars() {
        let place = left + column as f64 * column_width;
        // Each character from here on is to the right of the target.
        if place >= right_edge {
            break;
        }
        column += ch.width().unwrap_or(0);
        // A glyph is not wider than 2 sizes, thus one that starts farther to the
        // left does not show.
        if ch.is_whitespace() || ch.is_control() || place < -2.0 * size {
            continue;
        }
        draw_text_mut(
            target,
            color,
            to_coord(place),
            top,
            text_scale(size),
            fonts.get_best_font_for_char(ch),
            ch.encode_utf8(&mut [0; 4]),
        );
    }
}

/// Rounds an offset to a whole pixel.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the float cast saturates, and an offset that is too large is outside each frame"
)]
fn to_coord(offset: f64) -> i32 {
    offset.round() as i32
}
