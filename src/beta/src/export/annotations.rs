//! The annotations of a video: text in a box over or beside the terminal for a
//! time.

use image::{Rgb, RgbImage, Rgba, RgbaImage};
use imageproc::drawing::draw_text_mut;
use unicode_width::UnicodeWidthChar;

use super::layout::{
    pixel_coord, text_scale, to_pixels, Bands, FrameLayout, Place, CELL_HEIGHT, CELL_WIDTH,
    TEXT_SIZE,
};
use super::video::FontManager;
use crate::{Annotation, AnnotationPosition, AnnotationStyle, AnnotationTransition};

/// The space to the left and to the right of the text, in units of the
/// annotation text size, as in the CSS of the web export.
const PADDING_X: f64 = 0.6;

/// The space above and below the text, in units of the annotation text size.
const PADDING_Y: f64 = 0.2;

/// The number of columns from one tab stop to the next.
const TAB_STOP: usize = 8;

/// The limits of the font scale, as in the web export.
const FONT_SCALES: (f64, f64) = (0.25, 4.0);

/// The limits of the corner radius, as in the web export.
const CORNER_RADII: (f64, f64) = (0.0, 2.0);

/// The largest frame height that an MP4 and a GIF can store, in pixels.
const MAX_FRAME_HEIGHT: u32 = 65_535;

/// The largest area of a picture that FFmpeg opens, in pixels. FFmpeg adds
/// [`AREA_PADDING`] to the width and to the height before it multiplies them.
const MAX_PADDED_AREA: u32 = i32::MAX.unsigned_abs() / 8;

/// See [`MAX_PADDED_AREA`].
const AREA_PADDING: u32 = 128;

/// The annotations of one video.
///
/// Give the times to [`draw`](Self::draw) in ascending order. The layer keeps
/// the image of an annotation only from its first draw to its end, thus the
/// memory does not grow with the number of annotations.
pub struct AnnotationLayer {
    items: Vec<Item>,
}

impl AnnotationLayer {
    /// The layer of `annotations` for a terminal of `columns` and `rows`.
    ///
    /// Like the web export, it skips an annotation whose start is below 0 or
    /// whose duration is not above 0, and an overlay annotation goes over the
    /// annotations of the bands.
    pub fn new(annotations: &[Annotation], columns: u16, rows: u16) -> Self {
        let mut items: Vec<Item> = annotations
            .iter()
            .filter(|note| note.start >= 0.0 && note.duration > 0.0)
            .map(|note| Item {
                annotation: note.clone(),
                text: TextBox::new(note, columns, rows),
                image: None,
            })
            .collect();
        // The sort is stable, thus a later annotation stays over an earlier one.
        items.sort_by_key(|item| matches!(item.text.place, Place::Cell { .. }));
        Self { items }
    }

    /// The heights of the bands that the annotations need. They count each
    /// annotation at each time, thus the frame size stays the same.
    pub fn bands(&self) -> Bands {
        let tallest = |place: Place| {
            self.items
                .iter()
                .filter(|item| item.text.place == place)
                .map(|item| item.text.height)
                .fold(0.0, f64::max)
        };
        Bands {
            above: tallest(Place::Above),
            below: tallest(Place::Below),
        }
    }

    /// Refuses a frame of `layout` that the bands make higher than an MP4 or a
    /// GIF can have, and names the highest annotation of the bands. `layout`
    /// must be at the natural size. It accepts a frame whose terminal is too
    /// high without the bands, because an annotation is not the cause.
    pub fn check_frame_height(&self, layout: &FrameLayout) -> anyhow::Result<()> {
        let (width, height) = layout.size();
        let max_height = max_frame_height(width);
        if height <= max_height || layout.height_without_bands() > MAX_FRAME_HEIGHT {
            return Ok(());
        }
        let highest = self
            .items
            .iter()
            .filter(|item| matches!(item.text.place, Place::Above | Place::Below))
            .max_by(|one, other| one.text.height.total_cmp(&other.text.height));
        let Some(Item {
            annotation, text, ..
        }) = highest
        else {
            return Ok(());
        };
        let side = if text.place == Place::Above {
            "above"
        } else {
            "below"
        };
        anyhow::bail!(
            "The frame of the video is {height} px high, and an MP4 or a GIF that is {width} px \
             wide can have at most {max_height} px. The annotation at {} s {side} the terminal \
             has {} lines of text. Make its text shorter, or make its font_scale smaller.",
            annotation.start,
            text.lines.len()
        )
    }

    /// Draws onto `frame` each annotation that shows at `time`. `text_color`
    /// is the color of a text whose own color is not `#rrggbb`.
    pub fn draw(
        &mut self,
        frame: &mut RgbImage,
        time: f64,
        layout: &FrameLayout,
        fonts: &mut FontManager,
        text_color: (u8, u8, u8),
    ) {
        for Item {
            annotation,
            text,
            image,
        } in &mut self.items
        {
            let opacity = opacity(annotation, time);
            if opacity <= 0.0 {
                *image = None;
                continue;
            }
            let area = layout.annotation(text.place, text.width, text.height);
            let image = image.get_or_insert_with(|| {
                text.paint(
                    area.size(),
                    layout.visible_size(area),
                    layout.scale(),
                    &annotation.style,
                    fonts,
                    text_color,
                )
            });
            blend(frame, image, (area.left, area.top), opacity);
        }
    }
}

/// One annotation of a video.
struct Item {
    annotation: Annotation,
    text: TextBox,
    /// The image of the part of the box that is in the frame, with its text,
    /// from its first draw to its end. Its colors are premultiplied by its
    /// alpha.
    image: Option<RgbaImage>,
}

/// The box of an annotation, with its text in lines.
struct TextBox {
    place: Place,
    lines: Vec<String>,
    /// The size of the annotation text, as a multiple of the terminal text size.
    font_scale: f64,
    /// The size of the box, in pixels.
    width: f64,
    height: f64,
}

impl TextBox {
    /// Lays out the text of `annotation` for a terminal of `columns` and `rows`.
    ///
    /// A cell outside the terminal gives the last column or the last row. The
    /// text wraps at the right edge of the terminal. When the longest word does
    /// not fit there, the text wraps at the width of that word, but at most at
    /// the right edge of the frame.
    fn new(annotation: &Annotation, columns: u16, rows: u16) -> Self {
        let place = match annotation.position {
            AnnotationPosition::Above => Place::Above,
            AnnotationPosition::Below => Place::Below,
            AnnotationPosition::Overlay { row, column } => Place::Cell {
                column: column.min(columns.saturating_sub(1)),
                row: row.min(rows.saturating_sub(1)),
            },
        };
        let (smallest, largest) = FONT_SCALES;
        let font_scale = annotation.style.font_scale.clamp(smallest, largest);
        let padding = 2.0 * PADDING_X * TEXT_SIZE;

        let text: Vec<Vec<String>> = annotation.text.lines().map(units).collect();
        let longest_word = text.iter().flatten().map(|unit| columns_of(unit)).max();
        let columns_in =
            |width: f64| whole_columns((width / font_scale - padding) / f64::from(CELL_WIDTH));
        let (to_terminal_edge, to_frame_edge) = place.free_widths(columns);
        let limit = longest_word
            .unwrap_or(0)
            .min(columns_in(to_frame_edge))
            .max(columns_in(to_terminal_edge));
        let lines: Vec<String> = text.iter().flat_map(|line| wrap(line, limit)).collect();

        let widest = lines.iter().map(|line| columns_of(line)).max().unwrap_or(0);
        let width = widest as f64 * f64::from(CELL_WIDTH) + padding;
        let height = lines.len() as f64 * f64::from(CELL_HEIGHT) + 2.0 * PADDING_Y * TEXT_SIZE;
        Self {
            place,
            lines,
            font_scale,
            width: width * font_scale,
            height: height * font_scale,
        }
    }

    /// Draws the box and its text at full opacity, into an image of
    /// `visible` pixels. This is the top-left part of the box, whose full size
    /// is `width` and `height` pixels. The corners are the corners of the full
    /// box. `scale` is the scale of the frame.
    fn paint(
        &self,
        (width, height): (u32, u32),
        visible: (u32, u32),
        scale: f64,
        style: &AnnotationStyle,
        fonts: &mut FontManager,
        text_color: (u8, u8, u8),
    ) -> RgbaImage {
        // Each length below is at the terminal text size.
        let scale = scale * self.font_scale;
        let mut image = RgbaImage::new(visible.0, visible.1);
        if let Some((red, green, blue)) = parse_color(&style.background) {
            let (smallest, largest) = CORNER_RADII;
            let radius = style.corner_radius.clamp(smallest, largest) * TEXT_SIZE * scale;
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                let coverage = rounded_box_coverage((x, y), (width, height), radius);
                *pixel = Rgba(
                    [red, green, blue, u8::MAX]
                        .map(|channel| to_channel(f64::from(channel) * coverage)),
                );
            }
        }

        let (red, green, blue) = parse_color(&style.foreground).unwrap_or(text_color);
        // The text is in the middle of its line.
        let first_top = PADDING_Y * TEXT_SIZE + (f64::from(CELL_HEIGHT) - TEXT_SIZE) / 2.0;
        for (index, line) in self.lines.iter().enumerate() {
            let top = first_top + index as f64 * f64::from(CELL_HEIGHT);
            let line_top = pixel_coord(to_pixels(top * scale));
            // This line and each line after it are below the image.
            if line_top >= pixel_coord(visible.1) {
                break;
            }
            let mut column = 0;
            for ch in line.chars() {
                let left = PADDING_X * TEXT_SIZE + column as f64 * f64::from(CELL_WIDTH);
                column += ch.width().unwrap_or(0);
                if ch.is_whitespace() {
                    continue;
                }
                // The premultiplied color of the text at full alpha is the
                // color itself, thus the glyph coverage gives a correct blend.
                draw_text_mut(
                    &mut image,
                    Rgba([red, green, blue, u8::MAX]),
                    pixel_coord(to_pixels(left * scale)),
                    line_top,
                    text_scale(TEXT_SIZE * scale),
                    fonts.get_best_font_for_char(ch),
                    ch.encode_utf8(&mut [0; 4]),
                );
            }
        }
        image
    }
}

/// The opacity of `annotation` at `time`, from 0 to 1.
///
/// The rule is the rule of `annotationOpacity` in the web export: 0 outside
/// the time of the annotation, 1 for an instant transition, and a ramp at each
/// end for a fade. Each ramp lasts at most half the duration, thus each
/// annotation reaches full opacity.
fn opacity(annotation: &Annotation, time: f64) -> f64 {
    let end = annotation.start + annotation.duration;
    if !(annotation.start..end).contains(&time) {
        return 0.0;
    }
    let AnnotationTransition::Fade { seconds } = annotation.transition else {
        return 1.0;
    };
    let ramp = seconds.min(annotation.duration / 2.0);
    if ramp <= 0.0 {
        return 1.0;
    }
    ((time - annotation.start) / ramp)
        .min((end - time) / ramp)
        .min(1.0)
}

/// Splits one line of text into the units that a wrap keeps together: a space,
/// a wide character, or a word of other characters. As in a browser, a word
/// also ends after a hyphen, by the rule of [`breaks_after_hyphen`].
///
/// A tab becomes the spaces up to the next tab stop. Each other control
/// character and each character with no width, for example a combining accent,
/// is not in a unit, because the terminal of the video does not show it either.
fn units(line: &str) -> Vec<String> {
    let mut units: Vec<String> = Vec::new();
    let mut columns = 0;
    let mut in_word = false;
    for ch in line.chars() {
        if ch == '\t' {
            let spaces = TAB_STOP - columns % TAB_STOP;
            units.extend(std::iter::repeat_n(String::from(' '), spaces));
            columns += spaces;
            in_word = false;
            continue;
        }
        let width = ch.width().unwrap_or(0);
        if width == 0 {
            continue;
        }
        let is_word = width == 1 && ch != ' ';
        match units.last_mut() {
            Some(word) if in_word && is_word && !breaks_after_hyphen(word, ch) => word.push(ch),
            _ => units.push(String::from(ch)),
        }
        in_word = is_word;
        columns += width;
    }
    units
}

/// Tells if a line can end between `word` and `next`, the character directly
/// after it: after one hyphen between a letter or a digit and a letter. Thus
/// `--release`, `-5`, and `2026-12-22` stay whole.
fn breaks_after_hyphen(word: &str, next: char) -> bool {
    let before = word.strip_suffix('-');
    next.is_alphabetic() && before.is_some_and(|text| text.ends_with(char::is_alphanumeric))
}

/// Puts the `units` of one line of text into lines of at most `limit` columns.
///
/// A line ends between two units. A unit that is wider than `limit` breaks
/// between its characters, and each line holds at least one character. As in
/// CSS, the spaces at a line end that the wrap makes are not in the line.
fn wrap(units: &[String], limit: usize) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut used = 0;
    for unit in units {
        if unit == " " {
            if used < limit {
                line.push(' ');
                used += 1;
            }
            continue;
        }
        let pieces: Vec<String> = if columns_of(unit) > limit {
            unit.chars().map(String::from).collect()
        } else {
            vec![unit.clone()]
        };
        for piece in pieces {
            let width = columns_of(&piece);
            if used > 0 && used + width > limit {
                let full = std::mem::take(&mut line);
                lines.push(full.trim_end_matches(' ').to_string());
                used = 0;
            }
            line.push_str(&piece);
            used += width;
        }
    }
    lines.push(line);
    lines
}

/// The number of terminal columns of `text`.
fn columns_of(text: &str) -> usize {
    text.chars().filter_map(UnicodeWidthChar::width).sum()
}

/// Reads a color in the form `#rrggbb`. Another form gives `None`.
fn parse_color(text: &str) -> Option<(u8, u8, u8)> {
    let digits = text.strip_prefix('#')?;
    if digits.len() != 6 || !digits.bytes().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let [_, red, green, blue] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some((red, green, blue))
}

/// The part of the pixel at `(x, y)` that a box with round corners covers,
/// from 0 to 1. The box has `width` and `height` pixels, and it starts at
/// `(0, 0)`. The `radius` of its corners is at most half its shorter side.
fn rounded_box_coverage((x, y): (u32, u32), (width, height): (u32, u32), radius: f64) -> f64 {
    let radius = radius.min(f64::from(width.min(height)) / 2.0);
    // How far the middle of the pixel is in the corner part of one axis.
    let into_corner = |position: u32, length: u32| {
        let middle = f64::from(position) + 0.5;
        (radius - middle)
            .max(middle - (f64::from(length) - radius))
            .max(0.0)
    };
    let distance = into_corner(x, width).hypot(into_corner(y, height));
    if distance > 0.0 {
        (radius - distance + 0.5).clamp(0.0, 1.0)
    } else {
        1.0
    }
}

/// Draws `image`, whose colors are premultiplied by its alpha, onto `frame` at
/// `opacity`. The part outside the frame is not drawn.
fn blend(frame: &mut RgbImage, image: &RgbaImage, (left, top): (u32, u32), opacity: f64) {
    for (x, y, source) in image.enumerate_pixels() {
        let Some(target) =
            frame.get_pixel_mut_checked(left.saturating_add(x), top.saturating_add(y))
        else {
            continue;
        };
        let Rgba([red, green, blue, alpha]) = *source;
        let rest = 1.0 - f64::from(alpha) / f64::from(u8::MAX) * opacity;
        let mix = |source: u8, target: u8| {
            to_channel(f64::from(source) * opacity + f64::from(target) * rest)
        };
        let Rgb([old_red, old_green, old_blue]) = *target;
        *target = Rgb([
            mix(red, old_red),
            mix(green, old_green),
            mix(blue, old_blue),
        ]);
    }
}

/// The largest height of a frame of `width` pixels in an MP4 and in a GIF.
fn max_frame_height(width: u32) -> u32 {
    let padded_height = MAX_PADDED_AREA / width.saturating_add(AREA_PADDING);
    MAX_FRAME_HEIGHT.min(padded_height.saturating_sub(AREA_PADDING))
}

/// The number of whole columns in a width of `columns` columns.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, thus a width below zero gives no column"
)]
fn whole_columns(columns: f64) -> usize {
    columns.floor() as usize
}

/// Rounds a color value to a channel.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, and a blend of two channels is from 0 to 255"
)]
fn to_channel(value: f64) -> u8 {
    value.round() as u8
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use image::{RgbImage, RgbaImage};

    use super::AnnotationLayer;
    use crate::export::layout::FrameLayout;
    use crate::export::video::FontManager;
    use crate::{Annotation, AnnotationPosition, AnnotationStyle, AnnotationTransition};

    /// The size of the terminal of each test.
    const COLUMNS: u16 = 20;
    const ROWS: u16 = 6;

    /// An annotation of `lines` lines of text that shows from 0 s to 1 s.
    fn note(lines: usize, position: AnnotationPosition, font_scale: f64) -> Annotation {
        Annotation {
            start: 0.0,
            duration: 1.0,
            text: vec!["x"; lines].join("\n"),
            position,
            style: AnnotationStyle {
                background: String::from("#ffd75f"),
                foreground: String::from("#1e1e1e"),
                font_scale,
                corner_radius: 0.0,
            },
            transition: AnnotationTransition::Instant,
        }
    }

    #[test]
    fn the_image_of_a_box_has_only_the_size_of_its_part_in_the_frame() {
        let last_cell = AnnotationPosition::Overlay {
            row: ROWS - 1,
            column: COLUMNS - 1,
        };
        let mut layer = AnnotationLayer::new(&[note(40, last_cell, 4.0)], COLUMNS, ROWS);
        let layout = FrameLayout::new(COLUMNS, ROWS, layer.bands(), None);
        let font = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/fixtures/fonts/SourceCodePro-Regular.ttf");
        let mut fonts = FontManager::new(Some(&font)).expect("the fixture font loads");
        let mut frame = RgbImage::new(780, 638);

        layer.draw(&mut frame, 0.0, &layout, &mut fonts, (255, 255, 255));

        // The corner of the last cell is at (517, 345).
        let image = layer.items[0].image.as_ref().map(RgbaImage::dimensions);
        assert_eq!(image, Some((263, 293)));
    }

    #[test]
    fn a_band_can_make_the_frame_at_most_65535_px_high() {
        // A frame with a band of 1223 lines is 65516 px high, and one more
        // line gives 65569 px.
        for position in [AnnotationPosition::Above, AnnotationPosition::Below] {
            let passes = |lines| {
                let note = note(lines, position.clone(), 1.0);
                let layer = AnnotationLayer::new(&[note], COLUMNS, ROWS);
                let layout = FrameLayout::new(COLUMNS, ROWS, layer.bands(), None);
                layer.check_frame_height(&layout).is_ok()
            };
            assert_eq!([passes(1223), passes(1224)], [true, false], "{position:?}");
        }
    }

    #[test]
    fn a_wide_terminal_lowers_the_height_that_a_band_can_give_the_frame() {
        // The limits are from FFmpeg 8.0.1: it opens a frame of this height,
        // and it refuses a frame that is 1 px higher.
        for (columns, most_lines, limit) in
            [(158, 1223, 65_535), (159, 1218, 65_264), (200, 987, 53_048)]
        {
            let check = |lines| {
                let note = note(lines, AnnotationPosition::Below, 1.0);
                let layer = AnnotationLayer::new(&[note], columns, ROWS);
                let layout = FrameLayout::new(columns, ROWS, layer.bands(), None);
                layer.check_frame_height(&layout)
            };
            assert!(check(most_lines).is_ok(), "{columns} columns");
            let error = check(most_lines + 1).expect_err("too high").to_string();
            for part in [
                format!("at most {limit} px"),
                format!("below the terminal has {} lines", most_lines + 1),
            ] {
                assert!(error.contains(&part), "{part:?} is not in {error:?}");
            }
        }
    }

    #[test]
    fn the_error_of_a_high_frame_names_the_highest_annotation() {
        use AnnotationPosition::{Above, Below};
        for (upper, lower, expected) in [
            (1000, 900, "above the terminal has 1000 lines"),
            (900, 1000, "below the terminal has 1000 lines"),
        ] {
            let notes = [note(upper, Above, 1.0), note(lower, Below, 1.0)];
            let layer = AnnotationLayer::new(&notes, COLUMNS, ROWS);
            let layout = FrameLayout::new(COLUMNS, ROWS, layer.bands(), None);
            let error = layer.check_frame_height(&layout).expect_err("too high");
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn a_terminal_that_is_too_high_by_itself_is_not_the_fault_of_an_annotation() {
        for (columns, rows) in [(COLUMNS, 1300), (200, 1050)] {
            let note = note(1, AnnotationPosition::Below, 1.0);
            let layer = AnnotationLayer::new(&[note], columns, rows);
            let layout = FrameLayout::new(columns, rows, layer.bands(), None);
            let result = layer.check_frame_height(&layout);
            assert!(result.is_ok(), "{columns}x{rows}: {result:?}");
        }
    }
}
