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

/// The limits of the font scale, as in the web export.
const FONT_SCALES: (f64, f64) = (0.25, 4.0);

/// The limits of the corner radius, as in the web export.
const CORNER_RADII: (f64, f64) = (0.0, 2.0);

/// The annotations of one video.
///
/// Give the times to [`draw`](Self::draw) in ascending order. The layer keeps
/// the image of an annotation only from its first draw to its end, thus the
/// memory does not grow with the number of annotations.
pub struct AnnotationLayer {
    items: Vec<Item>,
}

impl AnnotationLayer {
    /// The layer of `annotations`.
    ///
    /// Like the web export, it skips an annotation whose start is below 0 or
    /// whose duration is not above 0.
    pub fn new(annotations: &[Annotation]) -> Self {
        let items = annotations
            .iter()
            .filter(|note| note.start >= 0.0 && note.duration > 0.0)
            .map(|note| Item {
                annotation: note.clone(),
                text: TextBox::new(note),
                image: None,
            })
            .collect();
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
    /// The image of the box and its text, from its first draw to its end. Its
    /// colors are premultiplied by its alpha.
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
    fn new(annotation: &Annotation) -> Self {
        let place = match annotation.position {
            AnnotationPosition::Above => Place::Above,
            AnnotationPosition::Below => Place::Below,
            AnnotationPosition::Overlay { row, column } => Place::Cell { column, row },
        };
        let lines: Vec<String> = annotation.text.lines().map(String::from).collect();
        let widest = lines.iter().map(|line| columns_of(line)).max().unwrap_or(0);
        let (smallest, largest) = FONT_SCALES;
        let font_scale = annotation.style.font_scale.clamp(smallest, largest);
        let width = widest as f64 * f64::from(CELL_WIDTH) + 2.0 * PADDING_X * TEXT_SIZE;
        let height = lines.len() as f64 * f64::from(CELL_HEIGHT) + 2.0 * PADDING_Y * TEXT_SIZE;
        Self {
            place,
            lines,
            font_scale,
            width: width * font_scale,
            height: height * font_scale,
        }
    }

    /// Draws the box and its text at full opacity, into an image of `width`
    /// and `height` pixels. `scale` is the scale of the frame.
    fn paint(
        &self,
        (width, height): (u32, u32),
        scale: f64,
        style: &AnnotationStyle,
        fonts: &mut FontManager,
        text_color: (u8, u8, u8),
    ) -> RgbaImage {
        // Each length below is at the terminal text size.
        let scale = scale * self.font_scale;
        let mut image = RgbaImage::new(width, height);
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
                    pixel_coord(to_pixels(top * scale)),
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
/// from 0 to 1. The box fills an image of `width` and `height` pixels. The
/// `radius` of its corners is at most half its shorter side.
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

/// Rounds a color value to a channel.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the float cast saturates, and a blend of two channels is from 0 to 255"
)]
fn to_channel(value: f64) -> u8 {
    value.round() as u8
}
