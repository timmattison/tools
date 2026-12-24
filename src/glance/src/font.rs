//! The bitmap font of the two texts on an LED matrix.
//!
//! The status item gets the glyphs of its texts from AppKit. A matrix has one
//! pixel for each point, and it can run on a host with no AppKit. So this module
//! holds its own font: each glyph is 3 pixels wide and 5 pixels high, with one
//! empty column between two glyphs. The two cases of a letter have one shape.
//!
//! [`glyphs`] places the load or the name of a host in its row of text, and gives its
//! glyphs. [`Pixmap::paint_load`](crate::chart::Pixmap::paint_load) and
//! [`Pixmap::paint_label`](crate::chart::Pixmap::paint_label) then choose the color
//! of each pixel, as they do in the menu bar.

use crate::chart::{Alignment, Glyphs, TextArea};

/// The width of each glyph, in pixels.
const GLYPH_WIDTH: u32 = 3;
/// The height of each glyph, in pixels.
const GLYPH_HEIGHT: u32 = 5;

/// The width of the empty column between two glyphs, in pixels. It is also the height
/// of the empty row above and below the glyphs in a row of text.
const GAP: u32 = 1;
/// The height of a row of text, in pixels. One empty row divides the glyphs from the
/// frame. Without it, the top bar of a `T` joins the frame.
pub const LINE_HEIGHT: u32 = GLYPH_HEIGHT + 2 * GAP;
/// The number of pixels from the left edge of one glyph to the left edge of the
/// next one.
const ADVANCE: u32 = GLYPH_WIDTH + GAP;

/// The rows of one glyph, from the top. In each row, bit 2 is the left column,
/// and bit 0 is the right column.
type Shape = [u8; GLYPH_HEIGHT as usize];

/// The shape of a character that the font does not have: a full box.
const BOX: Shape = [0b111; GLYPH_HEIGHT as usize];
/// The shape at the end of a text that is too long: two dots.
const ELLIPSIS: Shape = [0b000, 0b000, 0b000, 0b000, 0b101];

/// The shape of a character. The two cases of a letter have one shape, and a
/// character that the font does not have is a [`BOX`].
///
/// `O`, `U`, `S`, and `B` have cut corners, and `0`, `5`, and `8` have square
/// corners. Thus each of these letters is different from its digit.
const fn shape(character: char) -> Shape {
    match character.to_ascii_uppercase() {
        'A' => [0b010, 0b101, 0b111, 0b101, 0b101],
        'B' => [0b110, 0b101, 0b110, 0b101, 0b110],
        'C' => [0b011, 0b100, 0b100, 0b100, 0b011],
        'D' => [0b110, 0b101, 0b101, 0b101, 0b110],
        'E' => [0b111, 0b100, 0b110, 0b100, 0b111],
        'F' => [0b111, 0b100, 0b110, 0b100, 0b100],
        'G' => [0b011, 0b100, 0b101, 0b101, 0b011],
        'H' => [0b101, 0b101, 0b111, 0b101, 0b101],
        'I' => [0b111, 0b010, 0b010, 0b010, 0b111],
        'J' => [0b001, 0b001, 0b001, 0b101, 0b010],
        'K' => [0b101, 0b101, 0b110, 0b101, 0b101],
        'L' => [0b100, 0b100, 0b100, 0b100, 0b111],
        'M' => [0b101, 0b111, 0b111, 0b101, 0b101],
        'N' => [0b110, 0b101, 0b101, 0b101, 0b101],
        'O' => [0b010, 0b101, 0b101, 0b101, 0b010],
        'P' => [0b110, 0b101, 0b110, 0b100, 0b100],
        'Q' => [0b010, 0b101, 0b101, 0b111, 0b011],
        'R' => [0b110, 0b101, 0b110, 0b101, 0b101],
        'S' => [0b011, 0b100, 0b010, 0b001, 0b110],
        'T' => [0b111, 0b010, 0b010, 0b010, 0b010],
        'U' => [0b101, 0b101, 0b101, 0b101, 0b010],
        'V' => [0b101, 0b101, 0b101, 0b010, 0b010],
        'W' => [0b101, 0b101, 0b111, 0b111, 0b101],
        'X' => [0b101, 0b101, 0b010, 0b101, 0b101],
        'Y' => [0b101, 0b101, 0b010, 0b010, 0b010],
        'Z' => [0b111, 0b001, 0b010, 0b100, 0b111],
        '0' => [0b111, 0b101, 0b101, 0b101, 0b111],
        '1' => [0b010, 0b110, 0b010, 0b010, 0b111],
        '2' => [0b111, 0b001, 0b111, 0b100, 0b111],
        '3' => [0b111, 0b001, 0b111, 0b001, 0b111],
        '4' => [0b101, 0b101, 0b111, 0b001, 0b001],
        '5' => [0b111, 0b100, 0b111, 0b001, 0b111],
        '6' => [0b111, 0b100, 0b111, 0b101, 0b111],
        '7' => [0b111, 0b001, 0b001, 0b001, 0b001],
        '8' => [0b111, 0b101, 0b111, 0b101, 0b111],
        '9' => [0b111, 0b101, 0b111, 0b001, 0b111],
        '.' => [0b000, 0b000, 0b000, 0b000, 0b010],
        '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
        '_' => [0b000, 0b000, 0b000, 0b000, 0b111],
        '@' => [0b010, 0b101, 0b111, 0b100, 0b011],
        _ => BOX,
    }
}

/// Whether `shape` has ink in its column `x` and its row `y`.
fn has_ink(shape: Shape, x: u32, y: u32) -> bool {
    let row = usize::try_from(y).ok().and_then(|y| shape.get(y));
    row.is_some_and(|row| x < GLYPH_WIDTH && (row >> (GLYPH_WIDTH - 1 - x)) & 1 == 1)
}

/// The shapes of `text` that fit into `room` pixels. A text that does not fit
/// loses its end, and its last shape is the [`ELLIPSIS`].
fn shapes_that_fit(text: &str, room: u32) -> Vec<Shape> {
    // The last glyph needs no gap after it.
    let most = usize::try_from((room + GAP) / ADVANCE).unwrap_or(usize::MAX);
    let mut shapes: Vec<Shape> = text.chars().take(most).map(shape).collect();
    if text.chars().nth(most).is_some() {
        if let Some(last) = shapes.last_mut() {
            *last = ELLIPSIS;
        }
    }
    shapes
}

/// Gives the glyphs of `text` in `area`, for an image of `width` by `height` pixels
/// that has one pixel for each point.
///
/// One empty row divides the glyphs from the top of the area. A text that is too long
/// for the area ends in an ellipsis. An area that is lower than [`LINE_HEIGHT`] gets
/// no glyphs.
#[must_use]
pub fn glyphs(text: &str, width: u32, height: u32, area: TextArea) -> Glyphs {
    let shapes = if area.height < LINE_HEIGHT {
        Vec::new()
    } else {
        shapes_that_fit(text, area.width)
    };
    let count = u32::try_from(shapes.len()).unwrap_or(u32::MAX);
    let text_width = (count * ADVANCE).saturating_sub(GAP);
    let left = match area.alignment {
        Alignment::Left => area.left,
        Alignment::Center => area.left + (area.width - text_width) / 2,
    };
    let top = area.top + GAP;
    Glyphs::bitmap(width, height, |x, y| {
        let (Some(x), Some(y)) = (x.checked_sub(left), y.checked_sub(top)) else {
            return false;
        };
        usize::try_from(x / ADVANCE)
            .ok()
            .and_then(|index| shapes.get(index))
            .is_some_and(|shape| has_ink(*shape, x % ADVANCE, y))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::TextAreas;
    use crate::chart::{render, Appearance, Geometry, Layout, Pixmap, TRANSPARENT, USER};
    use crate::connection::Destination;
    use crate::cpu::{CpuShare, Ticks};
    use crate::history::History;
    use crate::pressure::Pressure;
    use crate::sample::Sample;
    use std::collections::{BTreeSet, HashMap};
    use std::num::NonZeroU16;

    /// The width of the image of the matrix: two charts of 30 columns.
    const WIDTH: u32 = 63;
    /// The height of the lowest band of the matrix.
    const HEIGHT: u32 = 21;
    /// The number of pixels from one glyph to the next one.
    const STEP: usize = 4;
    /// The top row of the glyphs of the load: below the frame and one empty row.
    const LOAD_TOP: u32 = 2;
    /// The top row of the glyphs of the name: below the row of the load, which is 7
    /// pixels high, and one empty row.
    const NAME_TOP: u32 = 9;
    /// The marks that the font has.
    const MARKS: [char; 4] = ['.', '-', '_', '@'];
    /// The host name that must fit: 15 characters.
    const LONGEST: &str = "M4-Pro-Mac-Mini";

    /// Two charts side by side, as in a band of the matrix.
    fn band(height: u32) -> Geometry {
        let columns = NonZeroU16::new(30).unwrap();
        let charts = Geometry::new(height, columns, 1).unwrap();
        charts.with_text_line(LINE_HEIGHT)
    }

    /// Two charts one above the other, as with `--wide`.
    fn wide_band() -> Geometry {
        let charts = Geometry::new(32, NonZeroU16::new(62).unwrap(), 1).unwrap();
        let charts = charts.with_text_line(LINE_HEIGHT);
        charts.with_layout(Layout::Wide)
    }

    /// The charts of `samples` with no text.
    fn charts(geometry: Geometry, samples: &[Sample]) -> Pixmap {
        let mut history = History::new(geometry.columns());
        for sample in samples {
            history.push(*sample);
        }
        render(&history, geometry, Appearance::Dark)
    }

    /// `on` with `text` in `area`, in the ink of the label.
    fn paint(text: &str, on: &Pixmap, area: TextArea) -> Pixmap {
        let mut painted = on.clone();
        let glyphs = glyphs(text, on.width(), on.height(), area);
        painted
            .paint_label(&glyphs, Appearance::Dark)
            .expect("the glyphs have the size of the image");
        painted
    }

    /// The pixels that the name changes on empty charts, as columns and rows.
    fn ink(name: &str, height: u32) -> BTreeSet<(u32, u32)> {
        ink_at(name, band(height), |areas| Some(areas.name))
    }

    /// The pixels that `text` changes on the empty charts of `geometry`, in the place
    /// that `area` picks. A geometry with no such place has no text.
    fn ink_at(
        text: &str,
        geometry: Geometry,
        area: impl Fn(TextAreas) -> Option<TextArea>,
    ) -> BTreeSet<(u32, u32)> {
        let Some(area) = geometry.text_areas().and_then(area) else {
            return BTreeSet::new();
        };
        let plain = charts(geometry, &[]);
        let painted = paint(text, &plain, area);
        (0..plain.height())
            .flat_map(|y| (0..plain.width()).map(move |x| (x, y)))
            .filter(|&(x, y)| painted.pixel(x, y) != plain.pixel(x, y))
            .collect()
    }

    /// The pixels of `shapes` in the row of the name, when the first one starts at the
    /// column `left`.
    fn pixels_of(shapes: &[Shape], left: u32) -> BTreeSet<(u32, u32)> {
        pixels_at(shapes, left, NAME_TOP)
    }

    /// The pixels of `shapes` when the first one starts at the column `left` and the
    /// row `top`.
    fn pixels_at(shapes: &[Shape], left: u32, top: u32) -> BTreeSet<(u32, u32)> {
        let mut pixels = BTreeSet::new();
        for (start, rows) in (left..).step_by(STEP).zip(shapes) {
            for (y, row) in (top..).zip(rows) {
                for (x, bit) in (start..).zip([0b100, 0b010, 0b001]) {
                    if row & bit != 0 {
                        pixels.insert((x, y));
                    }
                }
            }
        }
        pixels
    }

    #[test]
    fn each_byte_that_a_lock_file_name_keeps_has_a_glyph() {
        let kept: Vec<u8> = (0..=u8::MAX)
            .filter(|byte| Destination::lock_file_keeps(*byte))
            .collect();
        assert_eq!(kept.len(), 26 + 10 + MARKS.len());
        for byte in kept {
            let character = char::from(byte);
            assert_ne!(shape(character), BOX, "{character:?}");
        }
    }

    #[test]
    fn no_two_letters_digits_or_marks_have_the_same_glyph() {
        let mut seen = HashMap::from([(BOX, "the box".to_owned())]);
        seen.insert(ELLIPSIS, "the ellipsis".to_owned());
        for character in ('a'..='z').chain('0'..='9').chain(MARKS) {
            if let Some(other) = seen.insert(shape(character), character.to_string()) {
                panic!("{character:?} has the glyph of {other}");
            }
        }
    }

    /// A host name mixes letters and digits, so one pixel is not sufficient to
    /// tell them apart.
    #[test]
    fn a_letter_and_a_digit_differ_in_more_than_one_pixel() {
        for letter in 'a'..='z' {
            for digit in '0'..='9' {
                let rows = shape(letter).into_iter().zip(shape(digit));
                let pixels: u32 = rows.map(|(a, b)| (a ^ b).count_ones()).sum();
                assert!(pixels > 1, "{letter} and {digit}: {pixels}");
            }
        }
    }

    #[test]
    fn each_glyph_has_ink_only_in_its_three_columns() {
        for character in ('a'..='z').chain('0'..='9').chain(MARKS) {
            let rows = shape(character);
            assert!(rows.iter().any(|row| *row != 0), "{character:?} is empty");
            assert!(rows.iter().all(|row| *row <= 0b111), "{character:?}");
        }
    }

    #[test]
    fn the_two_cases_of_a_letter_have_one_glyph() {
        for letter in 'a'..='z' {
            assert_eq!(shape(letter), shape(letter.to_ascii_uppercase()));
            assert_ne!(shape(letter), BOX, "{letter:?}");
        }
    }

    #[test]
    fn a_character_that_the_font_does_not_have_shows_as_a_box() {
        for character in [' ', '%', '/', 'é', '日', '🎉', '\u{FFFD}'] {
            assert_eq!(shape(character), BOX, "{character:?}");
        }
        // One box for each character, not one for each byte.
        assert_eq!(ink("日本", HEIGHT), pixels_of(&[BOX; 2], 28));
    }

    /// 15 glyphs are 59 pixels wide, so 1 of the 61 pixels between the outer
    /// frames stays empty on each side.
    #[test]
    fn a_name_of_15_characters_has_no_ellipsis() {
        assert_eq!(LONGEST.chars().count(), 15);
        let shapes: Vec<Shape> = LONGEST.chars().map(shape).collect();
        assert_eq!(ink(LONGEST, HEIGHT), pixels_of(&shapes, 2));
    }

    #[test]
    fn a_name_of_16_characters_ends_in_the_ellipsis() {
        let name = format!("{LONGEST}2");
        let mut shapes: Vec<Shape> = LONGEST.chars().take(14).map(shape).collect();
        shapes.push(ELLIPSIS);
        assert_eq!(ink(&name, HEIGHT), pixels_of(&shapes, 2));
    }

    /// The wide image has 62 pixels between the outer frames, and 16 glyphs need
    /// 63. So the longest name is the same as on the other images: 1 pixel stays
    /// empty on the left of its 59 pixels, and 2 on the right.
    #[test]
    fn a_wide_image_holds_a_name_of_15_characters_and_not_one_of_16() {
        let ink = |name| ink_at(name, wide_band(), |areas| Some(areas.name));
        let mut shapes: Vec<Shape> = LONGEST.chars().map(shape).collect();
        assert_eq!(ink(LONGEST), pixels_of(&shapes, 2));
        shapes[14] = ELLIPSIS;
        let longer = format!("{LONGEST}2");
        assert_eq!(ink(&longer), pixels_of(&shapes, 2));
    }

    /// The columns 0 and 1 are the frame and one empty column.
    #[test]
    fn the_load_starts_at_the_left_edge_of_the_top_row() {
        let shapes: Vec<Shape> = "3.42".chars().map(shape).collect();
        for geometry in [band(64), band(32), band(HEIGHT), wide_band()] {
            assert_eq!(
                ink_at("3.42", geometry, |areas| areas.load),
                pixels_at(&shapes, 2, LOAD_TOP),
                "{geometry:?}"
            );
        }
    }

    /// 28 pixels hold 7 glyphs, and the load of a wide image has 60 pixels.
    #[test]
    fn a_load_that_is_too_long_for_the_cpu_chart_ends_in_the_ellipsis() {
        const LONG: &str = "12345.67";
        let all: Vec<Shape> = LONG.chars().map(shape).collect();
        let wide = ink_at(LONG, wide_band(), |areas| areas.load);
        assert_eq!(wide, pixels_at(&all, 2, LOAD_TOP));

        let mut cut = all[..6].to_vec();
        cut.push(ELLIPSIS);
        let narrow = ink_at(LONG, band(HEIGHT), |areas| areas.load);
        assert_eq!(narrow, pixels_at(&cut, 2, LOAD_TOP));
        assert!(narrow.iter().all(|&(x, _)| x < 30), "{narrow:?}");
    }

    #[test]
    fn an_area_lower_than_a_line_gets_no_glyphs() {
        let area = |height| TextArea {
            left: 1,
            top: 1,
            width: 30,
            height,
            alignment: Alignment::Left,
        };
        let none = Glyphs::bitmap(WIDTH, HEIGHT, |_, _| false);
        assert_eq!(glyphs("8", WIDTH, HEIGHT, area(LINE_HEIGHT - 1)), none);
        assert_ne!(glyphs("8", WIDTH, HEIGHT, area(LINE_HEIGHT)), none);
    }

    /// One glyph is 3 of the 61 pixels, so it has 29 pixels on each side.
    #[test]
    fn a_short_name_is_centered_between_the_outer_frames() {
        assert_eq!(ink("m", HEIGHT), pixels_of(&[shape('m')], 1 + 29));
        let shapes: Vec<Shape> = "m1-ts".chars().map(shape).collect();
        assert_eq!(ink("m1-ts", HEIGHT), pixels_of(&shapes, 1 + 21));
    }

    #[test]
    fn the_name_never_goes_outside_the_outer_frames() {
        for height in [3, 8, 9, 15, 16, HEIGHT, 32, 64] {
            for length in 0..=40 {
                let name = "8".repeat(length);
                for (x, y) in ink(&name, height) {
                    let inside = (1..WIDTH - 1).contains(&x) && (1..height - 1).contains(&y);
                    assert!(inside, "{length} characters, height {height}: ({x}, {y})");
                }
            }
        }
        assert!(!ink("8", 9).is_empty(), "a height of 9 holds the name");
        assert!(ink("8", 8).is_empty(), "a height of 8 is too low");
        assert!(ink("", HEIGHT).is_empty(), "an empty name has no glyph");
    }

    /// The left half of the name crosses full columns, and the right half
    /// crosses empty pixels.
    #[test]
    fn the_name_is_black_over_a_column_and_white_over_an_empty_pixel() {
        let full_cpu_and_no_memory = Sample {
            cpu: CpuShare::between(
                Ticks::default(),
                Ticks {
                    user: 100,
                    ..Ticks::default()
                },
            ),
            pressure: Pressure::from_raw(1, 100),
            load: None,
        };
        let plain = charts(band(HEIGHT), &[full_cpu_and_no_memory; 30]);
        let area = band(HEIGHT).text_areas().expect("two rows of text").name;
        let painted = paint(LONGEST, &plain, area);
        // The first glyph is an M: ink at the left, over the CPU columns.
        assert_eq!(plain.pixel(2, NAME_TOP), USER);
        let [red, green, blue, alpha] = painted.pixel(2, NAME_TOP);
        assert_eq!(alpha, u8::MAX);
        assert!(red < 40 && green < 40 && blue < 40, "{red} {green} {blue}");
        // The last glyph is an I: ink in its top row, over the empty chart.
        assert_eq!(plain.pixel(58, NAME_TOP), TRANSPARENT);
        assert_eq!(painted.pixel(58, NAME_TOP), Appearance::Dark.label());
    }
}
