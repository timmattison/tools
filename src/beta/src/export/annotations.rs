//! The annotations of a video: text in a box over the terminal for a time.

use ab_glyph::PxScale;
use image::{Rgb, RgbImage, Rgba, RgbaImage};
use imageproc::drawing::draw_text_mut;
use unicode_width::UnicodeWidthChar;

use super::layout::{pixel_coord, to_pixels, FrameLayout, CELL_HEIGHT, CELL_WIDTH, TEXT_SIZE};
use super::video::FontManager;
use crate::{Annotation, AnnotationPosition, AnnotationTransition};

/// The space to the left and to the right of the text, in units of the
/// annotation text size, as in the CSS of the web export.
const PADDING_X: f64 = 0.6;

/// The space above and below the text, in units of the annotation text size.
const PADDING_Y: f64 = 0.2;

/// The annotations of one video.
///
/// Give the times to [`draw`](Self::draw) in ascending order. The layer keeps
/// the image of an annotation only from its first draw to its end, thus the
/// memory does not grow with the number of annotations.
pub struct AnnotationLayer {
    items: Vec<Item>,
}

impl AnnotationLayer {
    /// The layer of `annotations` over a terminal of `columns` and `rows`.
    ///
    /// Like the web export, it skips an annotation whose start is below 0 or
    /// whose duration is not above 0.
    pub fn new(annotations: &[Annotation], columns: u16, rows: u16) -> Self {
        let items = annotations
            .iter()
            .filter(|note| note.start >= 0.0 && note.duration > 0.0)
            .filter_map(|note| Item::new(note, columns, rows))
            .collect();
        Self { items }
    }

    /// Draws onto `frame` each annotation that shows at `time`. A later
    /// annotation goes over an earlier one. `text_color` is the color of a
    /// text whose own color is not `#rrggbb`.
    pub fn draw(
        &mut self,
        frame: &mut RgbImage,
        time: f64,
        layout: &FrameLayout,
        fonts: &mut FontManager,
        text_color: (u8, u8, u8),
    ) {
        for item in &mut self.items {
            let opacity = opacity(&item.annotation, time);
            if opacity <= 0.0 {
                item.image = None;
                continue;
            }
            let (left, top) = item.origin(layout);
            let image = match item.image.take() {
                Some(image) => image,
                None => item.paint(fonts, text_color),
            };
            blend(frame, &image, (left, top), opacity);
            item.image = Some(image);
        }
    }
}

/// One annotation, with its text in lines.
struct Item {
    annotation: Annotation,
    /// The cell of the top-left corner of the box, as a column and a row.
    cell: (usize, usize),
    lines: Vec<String>,
    /// The size of the box, in pixels.
    width: f64,
    height: f64,
    /// The image of the box and its text, from its first draw to its end. Its
    /// colors are premultiplied by its alpha.
    image: Option<RgbaImage>,
}

impl Item {
    fn new(annotation: &Annotation, columns: u16, rows: u16) -> Option<Self> {
        let AnnotationPosition::Overlay { row, column } = annotation.position else {
            return None;
        };
        let cell = (
            usize::from(column.min(columns.saturating_sub(1))),
            usize::from(row.min(rows.saturating_sub(1))),
        );
        let lines: Vec<String> = annotation.text.lines().map(String::from).collect();
        let widest = lines.iter().map(|line| columns_of(line)).max().unwrap_or(0);
        let em = f64::from(TEXT_SIZE);
        let width = widest as f64 * f64::from(CELL_WIDTH) + 2.0 * PADDING_X * em;
        let height = lines.len() as f64 * f64::from(CELL_HEIGHT) + 2.0 * PADDING_Y * em;
        Some(Self {
            annotation: annotation.clone(),
            cell,
            lines,
            width,
            height,
            image: None,
        })
    }

    /// The top-left pixel of the box in a frame.
    fn origin(&self, layout: &FrameLayout) -> (u32, u32) {
        let (column, row) = self.cell;
        let cell = layout.cell(column, row);
        (cell.left, cell.top)
    }

    /// Draws the box and its text at full opacity.
    fn paint(&self, fonts: &mut FontManager, text_color: (u8, u8, u8)) -> RgbaImage {
        let style = &self.annotation.style;
        let mut image = RgbaImage::new(to_pixels(self.width), to_pixels(self.height));
        if let Some((red, green, blue)) = parse_color(&style.background) {
            for pixel in image.pixels_mut() {
                *pixel = Rgba([red, green, blue, u8::MAX]);
            }
        }

        let (red, green, blue) = parse_color(&style.foreground).unwrap_or(text_color);
        let em = f64::from(TEXT_SIZE);
        // The text is in the middle of its line.
        let first_top = PADDING_Y * em + (f64::from(CELL_HEIGHT) - em) / 2.0;
        for (index, line) in self.lines.iter().enumerate() {
            let top = first_top + index as f64 * f64::from(CELL_HEIGHT);
            let mut column = 0;
            for ch in line.chars() {
                let left = PADDING_X * em + column as f64 * f64::from(CELL_WIDTH);
                column += ch.width().unwrap_or(0);
                if ch.is_whitespace() {
                    continue;
                }
                // The premultiplied color of the text at full alpha is the
                // color itself, thus the glyph coverage gives a correct blend.
                draw_text_mut(
                    &mut image,
                    Rgba([red, green, blue, u8::MAX]),
                    pixel_coord(to_pixels(left)),
                    pixel_coord(to_pixels(top)),
                    PxScale::from(TEXT_SIZE),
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

/// Rounds a color value to a channel.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, and a blend of two channels is from 0 to 255"
)]
fn to_channel(value: f64) -> u8 {
    value.round() as u8
}
