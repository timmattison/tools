//! The two charts of one host, drawn into a pixel buffer.
//!
//! The status item shows them in the menu bar, and [`crate::matrix`] shows them
//! on an LED matrix. In the menu bar, each chart is as high as the status bar,
//! in whole points.
//!
//! Each chart has a frame. The two charts share one border, with no gap. The
//! first chart shows the CPU share. The second chart shows the memory in use, in
//! the color of the pressure level. The [`Layout`] tells where the second chart
//! is: on the right of the first one, or below it for `glance --matrix --wide`.
//! All of the other rules are the same in the two layouts.
//!
//! Each sample is one point wide. The [`Geometry`] holds the layout and the
//! number of columns inside the frame of each chart: 32 in the status item. A
//! chart shows that number of the newest samples, with the newest at the right
//! edge.
//!
//! Two rows of text lie at the top of the interior ([`Geometry::text_areas`]). The
//! load average of the host is at the left edge of the top row, inside the CPU
//! chart. The label, which is the name of the host, is in the row below. It crosses
//! the two charts when they are side by side, and only the CPU chart when it is
//! above the memory chart. The shell gets the glyphs of the two texts from AppKit,
//! and the matrix gets them from [`crate::font`].
//!
//! - [`Pixmap::paint_label`] paints the name. Where the name crosses a column or a
//!   frame, its ink is black or white, whichever contrasts more with the pixel
//!   behind it.
//! - [`Pixmap::paint_load`] paints the load in green, yellow, or red. Where a column
//!   is behind the load, the text is black on a box in that color.
//!
//! The drawing is pure arithmetic on a plain buffer, so a test reads each
//! pixel and AppKit only has to show the bytes.
//!
//! All sizes in the layout are in points. Each point is `scale` pixels wide
//! and high.

use std::fmt;
use std::num::{NonZeroU16, NonZeroUsize};
use std::ops::Range;

use crate::history::History;
use crate::load::LoadLevel;
use crate::pressure::Level;
use crate::sample::Sample;

/// A color: non-premultiplied sRGB and alpha.
pub type Rgba = [u8; 4];

/// The color of an empty pixel.
pub const TRANSPARENT: Rgba = [0, 0, 0, 0];
/// The color of the CPU system share. It is red.
pub const SYSTEM: Rgba = [255, 59, 48, 255];
/// The color of the CPU user share. It is blue.
pub const USER: Rgba = [10, 132, 255, 255];
/// The color of the memory column at normal pressure. It is green.
pub const NORMAL: Rgba = [52, 199, 89, 255];
/// The color of the memory column at warn pressure. It is orange.
pub const WARN: Rgba = [255, 149, 0, 255];
/// The color of the memory column at critical pressure. It is red.
pub const CRITICAL: Rgba = [255, 59, 48, 255];
/// The color of the memory column at a level that this tool does not know. It is gray.
pub const UNKNOWN: Rgba = [142, 142, 147, 255];

/// The color of a load that is near the number of cores. It is yellow. The colors
/// of the other two levels are [`NORMAL`] and [`CRITICAL`].
pub const LOAD_NEAR: Rgba = [255, 204, 0, 255];

/// The color of the load text on a light bar when the load is below the number of
/// cores. It is a dark green. [`NORMAL`] is too weak for text on a light bar, and so
/// are the colors of the other two levels.
const LOAD_BELOW_ON_LIGHT: Rgba = [36, 138, 61, 255];
/// The color of the load text on a light bar when the load is near the number of
/// cores. It is a dark yellow.
const LOAD_NEAR_ON_LIGHT: Rgba = [178, 134, 0, 255];
/// The color of the load text on a light bar when the load is above the number of
/// cores. It is a dark red.
const LOAD_ABOVE_ON_LIGHT: Rgba = [215, 0, 21, 255];
/// The color of the load text on a box. It is black.
const LOAD_ON_BOX: Rgba = [0, 0, 0, 255];

/// The label color in the light appearance. It is black at 85%.
const LABEL_LIGHT: Rgba = [0, 0, 0, 217];
/// The label color in the dark appearance. It is white at 85%.
const LABEL_DARK: Rgba = [255, 255, 255, 217];
/// The menu bar in the light appearance, for the choice of the ink of the
/// label. It is white.
const BAR_LIGHT: Rgba = [255, 255, 255, 255];
/// The menu bar in the dark appearance, for the choice of the ink of the
/// label. It is black.
const BAR_DARK: Rgba = [0, 0, 0, 255];

/// The width of the frame of each chart, in points.
pub const FRAME_POINTS: u32 = 1;
/// The empty space on the left and on the right of the load text, inside the frame
/// of the CPU chart, in points. It is also the margin of the box of the load text.
const LOAD_MARGIN_POINTS: u32 = 1;
/// The number of columns of each chart of the status item. With one shared
/// border, the image is 67 points wide, and the label gets 65 points between
/// the two outer frames. That holds a host name such as `M4-Pro-Mac-Mini`
/// (62.7 points in the label font) with no ellipsis.
const STATUS_ITEM_COLUMNS: NonZeroU16 = NonZeroU16::new(32).unwrap();

/// The number of bytes of one pixel.
const BYTES_PER_PIXEL: usize = 4;
/// The largest percentage.
const PERCENT_MAX: u32 = 100;
/// Half of the largest percentage. It rounds the memory height to the nearest row.
const PERCENT_HALF: u32 = 50;

/// The appearance of the menu bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Appearance {
    /// Dark text on a light bar.
    Light,
    /// Light text on a dark bar.
    Dark,
}

impl Appearance {
    /// The label color of the appearance. The label takes it over an empty
    /// pixel, and the frame of [`render`] takes it everywhere.
    #[must_use]
    pub fn label(self) -> Rgba {
        match self {
            Appearance::Light => LABEL_LIGHT,
            Appearance::Dark => LABEL_DARK,
        }
    }

    /// The color of the frame that [`render`] draws: the label color of the
    /// appearance.
    #[must_use]
    pub fn frame(self) -> Rgba {
        self.label()
    }

    /// The color of the menu bar behind the image, as far as the choice of
    /// the ink of the label needs it.
    ///
    /// The real bar is translucent. But a light bar is nearer to white than
    /// to black, and a dark bar is nearer to black than to white, so white
    /// and black give the same choice.
    fn bar(self) -> Rgba {
        match self {
            Appearance::Light => BAR_LIGHT,
            Appearance::Dark => BAR_DARK,
        }
    }
}

/// The reason that a geometry is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeometryError {
    /// The height is below `Geometry::MIN_HEIGHT_POINTS`.
    HeightTooSmall {
        /// The height that the caller gave, in points.
        height_points: u32,
    },
    /// The scale is 0.
    ZeroScale,
}

impl fmt::Display for GeometryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GeometryError::HeightTooSmall { height_points } => write!(
                f,
                "the height of {height_points} points is below the minimum of {} points",
                Geometry::MIN_HEIGHT_POINTS
            ),
            GeometryError::ZeroScale => write!(f, "the scale must be at least 1"),
        }
    }
}

impl std::error::Error for GeometryError {}

/// How the two charts of one host lie in the image. In each layout, the two
/// charts share one border.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// The CPU chart is on the left, and the memory chart is on the right.
    SideBySide,
    /// The CPU chart is at the top, and the memory chart is below it. Each chart
    /// is as wide as the image.
    Wide,
}

/// How a text lies in its [`TextArea`] when the area is wider than the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alignment {
    /// The text starts at the left edge of the area.
    Left,
    /// The text is in the center of the area.
    Center,
}

/// The place of one row of text in the image, in points from the top left corner of
/// the image. A text that is wider than its area ends in an ellipsis.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextArea {
    /// The left edge.
    pub left: u32,
    /// The top edge.
    pub top: u32,
    /// The width.
    pub width: u32,
    /// The height: one line of text.
    pub height: u32,
    /// Where the text is in the area.
    pub alignment: Alignment,
}

/// The places of the two texts of an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextAreas {
    /// The place of the load, at the left edge of the top row of the CPU chart. It is
    /// `None` when a chart is too low for two rows of text.
    pub load: Option<TextArea>,
    /// The place of the label, the name of the host. It is the row below the load,
    /// also when no load shows. When a chart has only one row, it is that row.
    ///
    /// It goes from one outer frame of the image to the other. Thus the name never
    /// covers an outer frame, and it crosses the shared border of two charts that are
    /// side by side.
    pub name: TextArea,
}

/// The layout of the charts, the height of each chart in points, the columns of
/// each chart, the pixels per point, and the height of a line of text.
///
/// The size of the image comes from the size of each chart and from the layout.
/// The width comes from the columns, and it does not depend on the height.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Geometry {
    layout: Layout,
    height_points: u32,
    columns: NonZeroU16,
    scale: u32,
    text_line_points: Option<u32>,
}

impl Geometry {
    /// The smallest height. A frame, one row, and a frame.
    pub const MIN_HEIGHT_POINTS: u32 = 3;

    /// Makes a geometry without text, with the charts side by side.
    /// [`Geometry::with_layout`] changes the layout, and
    /// [`Geometry::with_text_line`] adds the text.
    ///
    /// The height is the height of each chart. Each chart has `columns` columns
    /// inside its frame.
    ///
    /// # Errors
    ///
    /// Returns an error if the height is below `MIN_HEIGHT_POINTS` or the scale is 0.
    pub const fn new(
        height_points: u32,
        columns: NonZeroU16,
        scale: u32,
    ) -> Result<Geometry, GeometryError> {
        if height_points < Self::MIN_HEIGHT_POINTS {
            return Err(GeometryError::HeightTooSmall { height_points });
        }
        if scale == 0 {
            return Err(GeometryError::ZeroScale);
        }
        Ok(Geometry {
            layout: Layout::SideBySide,
            height_points,
            columns,
            scale,
            text_line_points: None,
        })
    }

    /// Gives the same charts in the layout `layout`. The size of each chart does
    /// not change, so the size of the image changes.
    #[must_use]
    pub const fn with_layout(self, layout: Layout) -> Geometry {
        Geometry { layout, ..self }
    }

    /// Gives the same charts with rows of text that are `line_points` high. If the
    /// interior of a chart is lower than one row, there is no text. The text does
    /// not change the size of the charts.
    #[must_use]
    pub const fn with_text_line(self, line_points: u32) -> Geometry {
        let fits = line_points <= self.interior_height_points();
        Geometry {
            text_line_points: if fits { Some(line_points) } else { None },
            ..self
        }
    }

    /// Makes the geometry of the status bar of the screen, with the 32 columns
    /// of the status item in each chart.
    ///
    /// The inputs are `NSStatusBar.thickness`, `NSScreen.backingScaleFactor`,
    /// and the line height of the text. The line height is `None` when there is no
    /// text. The scale is the backing scale rounded, and at least 1.
    ///
    /// The height of the charts is the whole points of the thickness, and at
    /// least `MIN_HEIGHT_POINTS`. An input that is not finite gives the
    /// minimum. The text does not change the height.
    ///
    /// The height of a row of text is the line height rounded up to whole points. A
    /// line height that is not finite or not above 0 gives no text.
    #[must_use]
    pub fn from_status_bar(
        thickness_points: f64,
        backing_scale: f64,
        line_height_points: Option<f64>,
    ) -> Geometry {
        let height_points = whole_number(thickness_points.floor()).max(Self::MIN_HEIGHT_POINTS);
        let scale = whole_number(backing_scale.round()).max(1);
        let charts = Geometry {
            layout: Layout::SideBySide,
            height_points,
            columns: STATUS_ITEM_COLUMNS,
            scale,
            text_line_points: None,
        };
        line_height_points
            .filter(|line_height| line_height.is_finite() && *line_height > 0.0)
            .map_or(charts, |line_height| {
                charts.with_text_line(whole_number(line_height.ceil()))
            })
    }

    /// The top left corner of the CPU chart and of the memory chart, in points.
    ///
    /// The memory chart starts on the last border of the CPU chart, so the two
    /// charts share that border. This function is the one place that reads the
    /// layout.
    fn chart_corners(self) -> [Corner; 2] {
        let cpu = Corner { left: 0, top: 0 };
        let memory = match self.layout {
            Layout::SideBySide => Corner {
                left: self.chart_width_points() - FRAME_POINTS,
                ..cpu
            },
            Layout::Wide => Corner {
                top: self.height_points - FRAME_POINTS,
                ..cpu
            },
        };
        [cpu, memory]
    }

    /// The width of the whole image in points. The image ends at the right edge
    /// of the memory chart.
    #[must_use]
    pub fn image_width_points(self) -> u32 {
        let [_, memory] = self.chart_corners();
        memory.left + self.chart_width_points()
    }

    /// The height of the whole image in points. The image ends at the bottom edge
    /// of the memory chart.
    #[must_use]
    pub fn image_height_points(self) -> u32 {
        let [_, memory] = self.chart_corners();
        memory.top + self.height_points
    }

    /// The number of columns inside each frame, thus the number of samples
    /// that each chart shows. It does not depend on the height.
    #[must_use]
    pub fn columns(self) -> NonZeroUsize {
        self.columns.into()
    }

    /// The width of one chart in points: its columns and the frame on each side.
    fn chart_width_points(self) -> u32 {
        u32::from(self.columns.get()) + 2 * FRAME_POINTS
    }

    /// The height of the interior of each chart, inside its frame, in points.
    const fn interior_height_points(self) -> u32 {
        self.height_points - 2 * FRAME_POINTS
    }

    /// The places of the load and of the label. It is `None` when there is no text.
    #[must_use]
    pub fn text_areas(self) -> Option<TextAreas> {
        let height = self.text_line_points?;
        let top_row = TextArea {
            left: FRAME_POINTS + LOAD_MARGIN_POINTS,
            top: FRAME_POINTS,
            width: u32::from(self.columns.get()).saturating_sub(2 * LOAD_MARGIN_POINTS),
            height,
            alignment: Alignment::Left,
        };
        let load = (height <= self.interior_height_points() / 2).then_some(top_row);
        let name = TextArea {
            left: FRAME_POINTS,
            top: load.map_or(FRAME_POINTS, |load| load.top + load.height),
            width: self.image_width_points() - 2 * FRAME_POINTS,
            height,
            alignment: Alignment::Center,
        };
        Some(TextAreas { load, name })
    }

    /// The height of each chart in points. Side by side, it is also the height of
    /// the image.
    #[must_use]
    pub fn height_points(self) -> u32 {
        self.height_points
    }

    /// The number of pixels of one point.
    #[must_use]
    pub fn scale(self) -> u32 {
        self.scale
    }
}

/// The top left corner of one chart in the image, in points.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Corner {
    left: u32,
    top: u32,
}

/// Converts a number that is already whole into a `u32`.
///
/// A value that is not finite gives 0. A negative value gives 0, and a value
/// above `u32::MAX` gives `u32::MAX`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is finite and clamped into the range of u32 first"
)]
fn whole_number(value: f64) -> u32 {
    if value.is_finite() {
        value.clamp(0.0, f64::from(u32::MAX)) as u32
    } else {
        0
    }
}

/// The number of rows that a fraction of `rows` fills: `round(fraction * rows)`,
/// clamped to `0..=rows`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the value is rounded and clamped to 0..=rows first, and rows is a u32"
)]
fn rows_of_fraction(fraction: f64, rows: u32) -> u32 {
    let filled = (fraction * f64::from(rows)).round();
    if filled.is_nan() {
        0
    } else {
        filled.clamp(0.0, f64::from(rows)) as u32
    }
}

/// An RGBA image. Row 0 is at the top. Each pixel has 4 bytes. Rows have no padding.
#[derive(Debug, Clone)]
pub struct Pixmap {
    width: u32,
    height: u32,
    scale: u32,
    bytes: Vec<u8>,
}

impl Pixmap {
    /// Makes an empty image of the given size in points.
    fn empty(width_points: u32, height_points: u32, scale: u32) -> Pixmap {
        let width = width_points * scale;
        let height = height_points * scale;
        let length = usize::try_from(u64::from(width) * u64::from(height))
            .map_or(0, |pixels| pixels * BYTES_PER_PIXEL);
        Pixmap {
            width,
            height,
            scale,
            bytes: vec![0; length],
        }
    }

    /// The byte offset of a pixel that is inside of the image.
    fn offset(&self, x: u32, y: u32) -> usize {
        let index = u64::from(y) * u64::from(self.width) + u64::from(x);
        usize::try_from(index).map_or(usize::MAX, |pixels| pixels.saturating_mul(BYTES_PER_PIXEL))
    }

    /// Paints a rectangle in pixels. The caller keeps it inside of the image.
    fn fill(&mut self, left: u32, top: u32, width: u32, height: u32, color: Rgba) {
        for y in top..top + height {
            for x in left..left + width {
                let offset = self.offset(x, y);
                self.bytes[offset..offset + BYTES_PER_PIXEL].copy_from_slice(&color);
            }
        }
    }

    /// The width in pixels.
    #[must_use]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height in pixels.
    #[must_use]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The width in points.
    #[must_use]
    pub fn width_points(&self) -> u32 {
        self.width / self.scale
    }

    /// The height in points.
    #[must_use]
    pub fn height_points(&self) -> u32 {
        self.height / self.scale
    }

    /// The color of one pixel.
    ///
    /// # Panics
    ///
    /// Panics if the pixel is outside of the image.
    #[must_use]
    pub fn pixel(&self, x: u32, y: u32) -> Rgba {
        assert!(
            x < self.width && y < self.height,
            "pixel ({x}, {y}) is outside of the {}x{} image",
            self.width,
            self.height
        );
        let offset = self.offset(x, y);
        let mut color = TRANSPARENT;
        color.copy_from_slice(&self.bytes[offset..offset + BYTES_PER_PIXEL]);
        color
    }

    /// The bytes of the image, for the AppKit shell.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// The bytes of the image with each color channel multiplied by its alpha.
    ///
    /// Each product rounds to the nearest whole value. AppKit draws into a
    /// bitmap only when its alpha is premultiplied.
    #[must_use]
    pub fn premultiplied_bytes(&self) -> Vec<u8> {
        self.bytes
            .as_chunks::<BYTES_PER_PIXEL>()
            .0
            .iter()
            .flat_map(|&[red, green, blue, alpha]| {
                [
                    premultiply(red, alpha),
                    premultiply(green, alpha),
                    premultiply(blue, alpha),
                    alpha,
                ]
            })
            .collect()
    }

    /// Paints the glyphs of the label on the bar of `appearance`.
    ///
    /// The ink of each pixel is black or white, whichever has the larger WCAG
    /// contrast with the pixel as it shows on the bar. Over an empty pixel,
    /// that is the label color of `appearance`. Over a column, it is black in
    /// both appearances.
    ///
    /// Each pixel takes its ink at the share of its alpha that the coverage of
    /// the glyphs in that ink gives, over the color that the pixel had. A
    /// pixel with a coverage of 0 keeps its color.
    ///
    /// # Errors
    ///
    /// Returns [`SizeMismatch`] when the glyphs are not the size of the image
    /// in pixels. The image then stays as it was.
    pub fn paint_label(
        &mut self,
        glyphs: &Glyphs,
        appearance: Appearance,
    ) -> Result<(), SizeMismatch> {
        self.refuse_other_size(glyphs)?;
        let pixels = self.bytes.as_chunks_mut::<BYTES_PER_PIXEL>().0;
        for (index, pixel) in pixels.iter_mut().enumerate() {
            let covered =
                |ink: Appearance| glyphs.coverage(ink).values.get(index).copied().unwrap_or(0);
            if covered(Appearance::Light) == 0 && covered(Appearance::Dark) == 0 {
                continue;
            }
            let ink = ink_over(*pixel, appearance);
            let amount = covered(ink);
            if amount > 0 {
                *pixel = blend(ink.label(), amount, *pixel);
            }
        }
        Ok(())
    }

    /// Paints the glyphs of the load text, whose place is `area`, in the colors of
    /// `level` on the bar of `appearance`.
    ///
    /// Over an empty pixel, the glyphs have the color of the level. Where a CPU
    /// column is behind the text, the pixel shows a box in the color of the level,
    /// and the glyphs on the box are black. So the color also shows when columns
    /// cover all of the text. The box is the rectangle of the ink with a margin of
    /// one point. It stays inside the row of the load and inside the frame.
    ///
    /// The alpha of a pixel tells whether a column is behind the text. The ink rule
    /// of [`Pixmap::paint_label`] cannot tell it: on a light bar, that ink is black
    /// over a column and over an empty pixel.
    ///
    /// # Errors
    ///
    /// Returns [`SizeMismatch`] when the glyphs are not the size of the image
    /// in pixels. The image then stays as it was.
    pub fn paint_load(
        &mut self,
        glyphs: &Glyphs,
        level: LoadLevel,
        appearance: Appearance,
        area: TextArea,
    ) -> Result<(), SizeMismatch> {
        self.refuse_other_size(glyphs)?;
        let Some((columns, rows)) = self.load_box(glyphs, area) else {
            return Ok(());
        };
        for y in rows {
            for x in columns.clone() {
                let covered = |ink: Appearance| glyphs.coverage(ink).at(x, y);
                let [.., alpha] = self.pixel(x, y);
                let color = if alpha == 0 {
                    let text = load_text_color(level, appearance);
                    blend(text, covered(appearance), TRANSPARENT)
                } else {
                    let black = covered(Appearance::Light);
                    blend(LOAD_ON_BOX, black, load_box_color(level))
                };
                self.fill(x, y, 1, 1, color);
            }
        }
        Ok(())
    }

    /// The columns and the rows of the box of the load text, in pixels: the rectangle
    /// of the ink of `glyphs` in `area`, with its margin. It is `None` when the area
    /// has no ink.
    ///
    /// The margin on the left and on the right of `area` is inside the frame. The
    /// rows of the box stay in the rows of `area`, because the frame is above them
    /// and the row of the name is below them.
    fn load_box(&self, glyphs: &Glyphs, area: TextArea) -> Option<(Range<u32>, Range<u32>)> {
        let margin = LOAD_MARGIN_POINTS * self.scale;
        let left = (area.left * self.scale).saturating_sub(margin);
        let right = ((area.left + area.width) * self.scale + margin).min(self.width);
        let top = area.top * self.scale;
        let bottom = ((area.top + area.height) * self.scale).min(self.height);

        let mut ink = (top..bottom)
            .flat_map(|y| (left..right).map(move |x| (x, y)))
            .filter(|&(x, y)| {
                [Appearance::Light, Appearance::Dark]
                    .into_iter()
                    .any(|ink| glyphs.coverage(ink).at(x, y) > 0)
            });
        let (x, y) = ink.next()?;
        let (columns, rows) = ink.fold((x..x + 1, y..y + 1), |(columns, rows), (x, y)| {
            (
                columns.start.min(x)..columns.end.max(x + 1),
                rows.start.min(y)..rows.end.max(y + 1),
            )
        });
        let with_margin = |ink: Range<u32>, first: u32, end: u32| {
            ink.start.saturating_sub(margin).max(first)..(ink.end + margin).min(end)
        };
        Some((
            with_margin(columns, left, right),
            with_margin(rows, top, bottom),
        ))
    }

    /// Refuses glyphs that are not the size of the image in pixels.
    fn refuse_other_size(&self, glyphs: &Glyphs) -> Result<(), SizeMismatch> {
        let image = (self.width, self.height);
        if glyphs.size() == image {
            Ok(())
        } else {
            Err(SizeMismatch {
                image,
                glyphs: glyphs.size(),
            })
        }
    }
}

/// How much the glyphs of a text cover each pixel of an image, from 0 for
/// none to 255 for all. Row 0 is at the top. Rows have no padding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Coverage {
    width: u32,
    height: u32,
    values: Vec<u8>,
}

impl Coverage {
    /// Makes the coverage of an image of `width` by `height` pixels.
    ///
    /// Returns `None` when `values` does not hold exactly one value for each
    /// pixel.
    #[must_use]
    pub fn new(width: u32, height: u32, values: Vec<u8>) -> Option<Coverage> {
        let pixels = usize::try_from(u64::from(width) * u64::from(height)).ok()?;
        (values.len() == pixels).then_some(Coverage {
            width,
            height,
            values,
        })
    }

    /// The coverage of the pixel in the column `x` and the row `y`. It is 0 outside
    /// of the image.
    fn at(&self, x: u32, y: u32) -> u8 {
        if x >= self.width {
            return 0;
        }
        usize::try_from(u64::from(y) * u64::from(self.width) + u64::from(x))
            .ok()
            .and_then(|index| self.values.get(index).copied())
            .unwrap_or(0)
    }
}

/// The glyphs of a text: how much they cover each pixel in the label color
/// of each appearance. They come from AppKit, or from a
/// [bitmap font](Glyphs::bitmap).
///
/// AppKit draws white text a little bolder than black text, so the same text
/// covers more of each pixel in white, the label color of the dark
/// appearance. [`Pixmap::paint_label`] takes the coverage of the ink that it
/// paints, so each ink looks as AppKit draws it. [`Pixmap::paint_load`] takes the
/// coverage in black for its dark inks, and in white for its light ones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Glyphs {
    /// The coverage in the label color of the light appearance.
    light: Coverage,
    /// The coverage in the label color of the dark appearance.
    dark: Coverage,
}

impl Glyphs {
    /// Pairs the coverage in the label color of the light appearance with the
    /// coverage in the label color of the dark appearance.
    ///
    /// Returns `None` when the two coverages are not the same size.
    #[must_use]
    pub fn new(light: Coverage, dark: Coverage) -> Option<Glyphs> {
        ((light.width, light.height) == (dark.width, dark.height)).then_some(Glyphs { light, dark })
    }

    /// The glyphs of a bitmap font on an image of `width` by `height` pixels.
    ///
    /// The glyphs cover each pixel completely when `covers` gives `true` for
    /// its column and its row, and not at all when it gives `false`. A bitmap
    /// has the same shape in black and in white, so both inks get the same
    /// coverage.
    #[must_use]
    pub fn bitmap(width: u32, height: u32, covers: impl Fn(u32, u32) -> bool) -> Glyphs {
        let covers = &covers;
        let values = (0..height)
            .flat_map(|y| (0..width).map(move |x| if covers(x, y) { u8::MAX } else { 0 }))
            .collect();
        let coverage = Coverage {
            width,
            height,
            values,
        };
        Glyphs {
            light: coverage.clone(),
            dark: coverage,
        }
    }

    /// The width and the height of the glyphs, in pixels.
    fn size(&self) -> (u32, u32) {
        (self.light.width, self.light.height)
    }

    /// The coverage of the glyphs in the label color of `appearance`.
    fn coverage(&self, appearance: Appearance) -> &Coverage {
        match appearance {
            Appearance::Light => &self.light,
            Appearance::Dark => &self.dark,
        }
    }
}

/// The reason that [`Pixmap::paint_label`] and [`Pixmap::paint_load`] refuse the
/// glyphs: they are not the size of the image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeMismatch {
    /// The width and the height of the image, in pixels.
    pub image: (u32, u32),
    /// The width and the height of the glyphs, in pixels.
    pub glyphs: (u32, u32),
}

impl fmt::Display for SizeMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (image_width, image_height) = self.image;
        let (glyphs_width, glyphs_height) = self.glyphs;
        write!(
            f,
            "the glyphs are {glyphs_width}x{glyphs_height} pixels, \
             but the image is {image_width}x{image_height} pixels"
        )
    }
}

impl std::error::Error for SizeMismatch {}

/// The color of a pixel after `ink` covers the share `coverage` of it, over
/// the color `behind`.
///
/// This is the "source over" rule on colors whose alpha is not premultiplied.
/// The coverage scales the alpha of the ink. Each channel rounds to the
/// nearest whole value.
fn blend(ink: Rgba, coverage: u8, behind: Rgba) -> Rgba {
    let unit = f64::from(u8::MAX);
    let [ink_red, ink_green, ink_blue, ink_alpha] = ink;
    let [behind_red, behind_green, behind_blue, behind_alpha] = behind;
    let ink_weight = f64::from(ink_alpha) / unit * f64::from(coverage) / unit;
    let behind_weight = f64::from(behind_alpha) / unit * (1.0 - ink_weight);
    let alpha = ink_weight + behind_weight;
    if alpha <= 0.0 {
        return TRANSPARENT;
    }
    let mix = |ink: u8, behind: u8| {
        to_channel((f64::from(ink) * ink_weight + f64::from(behind) * behind_weight) / alpha)
    };
    [
        mix(ink_red, behind_red),
        mix(ink_green, behind_green),
        mix(ink_blue, behind_blue),
        to_channel(alpha * unit),
    ]
}

/// A channel value from 0 to 255, rounded to the nearest whole value.
fn to_channel(value: f64) -> u8 {
    u8::try_from(whole_number(value.round())).unwrap_or(u8::MAX)
}

/// The weights of the red, green, and blue channels in the relative
/// luminance of WCAG 2.
const LUMINANCE_WEIGHTS: [f64; 3] = [0.2126, 0.7152, 0.0722];
/// The flare that WCAG 2 adds to each luminance in a contrast ratio.
const CONTRAST_FLARE: f64 = 0.05;
/// The largest sRGB value, from 0 to 1, on the linear part of the sRGB curve.
const SRGB_LINEAR_LIMIT: f64 = 0.040_45;
/// The slope of the linear part of the sRGB curve.
const SRGB_LINEAR_SLOPE: f64 = 12.92;
/// The offset of the power part of the sRGB curve.
const SRGB_OFFSET: f64 = 0.055;
/// The exponent of the power part of the sRGB curve.
const SRGB_EXPONENT: f64 = 2.4;

/// The relative luminance of the color of an opaque pixel, from 0 for black
/// to 1 for white, as WCAG 2 gives it. The alpha is not used.
fn relative_luminance([red, green, blue, _]: Rgba) -> f64 {
    let linear = |channel: u8| {
        let value = f64::from(channel) / f64::from(u8::MAX);
        if value <= SRGB_LINEAR_LIMIT {
            value / SRGB_LINEAR_SLOPE
        } else {
            ((value + SRGB_OFFSET) / (1.0 + SRGB_OFFSET)).powf(SRGB_EXPONENT)
        }
    };
    let [red_weight, green_weight, blue_weight] = LUMINANCE_WEIGHTS;
    red_weight * linear(red) + green_weight * linear(green) + blue_weight * linear(blue)
}

/// The ink of the label over `behind`: the appearance whose label color
/// contrasts more with `behind` as it shows on the bar of `appearance`.
///
/// The label color of the light appearance is black, and the label color of
/// the dark appearance is white. The contrast is the ratio of WCAG 2. Over an
/// empty pixel, the bar itself is behind the label, so the ink is the label
/// color of `appearance`.
fn ink_over(behind: Rgba, appearance: Appearance) -> Appearance {
    let shown = relative_luminance(blend(behind, u8::MAX, appearance.bar())) + CONTRAST_FLARE;
    let white = 1.0 + CONTRAST_FLARE;
    let black = CONTRAST_FLARE;
    if white / shown > shown / black {
        Appearance::Dark
    } else {
        Appearance::Light
    }
}

/// One color channel multiplied by its alpha, rounded to the nearest value.
fn premultiply(channel: u8, alpha: u8) -> u8 {
    let full = u16::from(u8::MAX);
    let product = (u16::from(channel) * u16::from(alpha) + full / 2) / full;
    u8::try_from(product).unwrap_or(u8::MAX)
}

/// The color of the memory column at a pressure level.
fn level_color(level: Level) -> Rgba {
    match level {
        Level::Normal => NORMAL,
        Level::Warn => WARN,
        Level::Critical => CRITICAL,
        Level::Unknown(_) => UNKNOWN,
    }
}

/// The color of the box of the load text at a level.
fn load_box_color(level: LoadLevel) -> Rgba {
    match level {
        LoadLevel::Below => NORMAL,
        LoadLevel::Near => LOAD_NEAR,
        LoadLevel::Above => CRITICAL,
    }
}

/// The color of the load text over an empty pixel, on the bar of `appearance`. On a
/// dark bar, it is the color of the box.
fn load_text_color(level: LoadLevel, appearance: Appearance) -> Rgba {
    match (appearance, level) {
        (Appearance::Dark, level) => load_box_color(level),
        (Appearance::Light, LoadLevel::Below) => LOAD_BELOW_ON_LIGHT,
        (Appearance::Light, LoadLevel::Near) => LOAD_NEAR_ON_LIGHT,
        (Appearance::Light, LoadLevel::Above) => LOAD_ABOVE_ON_LIGHT,
    }
}

/// The number of rows of the memory column: `round(percent * rows / 100)`.
fn memory_rows(percent_in_use: u8, rows: u32) -> u32 {
    (u32::from(percent_in_use) * rows + PERCENT_HALF) / PERCENT_MAX
}

/// Draws the two charts of the history.
///
/// The image is `Geometry::image_width_points` wide and
/// `Geometry::image_height_points` high. The [`Layout`] of the geometry gives the
/// place of each chart. Each chart has a frame on its outer rows and columns, and
/// the two charts share the border between them.
///
/// Each chart has `Geometry::columns` columns inside of its frame, and it shows
/// that number of the newest samples. The newest sample sits in the rightmost
/// column. A column that has no sample yet stays empty. The capacity of the
/// history does not change the width of the image.
///
/// The function draws no text. The caller paints it into the rows of
/// `Geometry::text_areas`.
#[must_use]
pub fn render(history: &History<Sample>, geometry: Geometry, appearance: Appearance) -> Pixmap {
    render_with_frame(history, geometry, appearance.frame())
}

/// Draws the two charts of the history as [`render`] does, with each frame in
/// the color `frame`.
#[must_use]
pub fn render_with_frame(history: &History<Sample>, geometry: Geometry, frame: Rgba) -> Pixmap {
    let scale = geometry.scale;
    let height = geometry.height_points;
    let width = geometry.chart_width_points();
    let columns = u32::from(geometry.columns.get());
    let mut pixmap = Pixmap::empty(
        geometry.image_width_points(),
        geometry.image_height_points(),
        scale,
    );

    let rows = (height - 2 * FRAME_POINTS) * scale;
    let corners = geometry.chart_corners();

    for Corner { left, top } in corners {
        pixmap.fill(
            left * scale,
            top * scale,
            width * scale,
            height * scale,
            frame,
        );
        pixmap.fill(
            (left + FRAME_POINTS) * scale,
            (top + FRAME_POINTS) * scale,
            columns * scale,
            rows,
            TRANSPARENT,
        );
    }

    let shown = history.len().min(geometry.columns().get());
    let skipped = history.len() - shown;
    let count = u32::try_from(shown).unwrap_or(columns);
    for (position, item) in (0..count).zip(history.iter().skip(skipped)) {
        let slot = columns - count + position;
        // The left edge of the column in each chart, and the row below its last one.
        let [(cpu_x, cpu_bottom), (memory_x, memory_bottom)] = corners.map(|chart| {
            let left = (chart.left + FRAME_POINTS + slot) * scale;
            let bottom = (chart.top + FRAME_POINTS) * scale + rows;
            (left, bottom)
        });

        let system_rows = rows_of_fraction(item.cpu.system(), rows);
        let busy_rows = rows_of_fraction(item.cpu.system() + item.cpu.user(), rows);
        pixmap.fill(cpu_x, cpu_bottom - system_rows, scale, system_rows, SYSTEM);
        pixmap.fill(
            cpu_x,
            cpu_bottom - busy_rows,
            scale,
            busy_rows - system_rows,
            USER,
        );

        let used_rows = memory_rows(item.pressure.percent_in_use(), rows);
        pixmap.fill(
            memory_x,
            memory_bottom - used_rows,
            scale,
            used_rows,
            level_color(item.pressure.level()),
        );
    }
    pixmap
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{CpuShare, Ticks};
    use crate::pressure::Pressure;

    /// The scales that each pixel test runs at.
    const SCALES: [u32; 2] = [1, 2];
    /// The height of the charts in the tests, in points. The interior is 20 points high.
    const HEIGHT: u32 = 22;
    /// The number of columns inside each frame. It does not depend on the height.
    const COLUMNS: usize = 32;
    /// The columns of the status item, as a geometry takes them.
    const STATUS_ITEM: NonZeroU16 = NonZeroU16::new(32).unwrap();
    /// The width of the image in points: two charts of 34 points that share one border.
    const IMAGE_WIDTH: u32 = 67;
    /// The line height of the 7-point system font on the Mac of the author.
    /// The label is 9 points high.
    const LINE_HEIGHT: f64 = 8.24;
    /// The index of the CPU chart.
    const CPU_CHART: u32 = 0;
    /// The index of the memory chart.
    const MEMORY_CHART: u32 = 1;
    /// The raw kernel values of the pressure levels.
    const LEVEL_NORMAL: i32 = 1;
    const LEVEL_WARN: i32 = 2;
    const LEVEL_UNKNOWN: i32 = 3;
    const LEVEL_CRITICAL: i32 = 4;
    /// A free percentage of 0 means that all of the memory is in use.
    const ALL_IN_USE: i32 = 0;

    #[test]
    fn the_premultiplied_bytes_scale_each_channel_by_its_alpha() {
        let colors: [(Rgba, Rgba); 5] = [
            (TRANSPARENT, TRANSPARENT),
            (USER, USER),
            (Appearance::Light.frame(), [0, 0, 0, 217]),
            (Appearance::Dark.frame(), [217, 217, 217, 217]),
            // 1 * 128 / 255 is 0.502, which rounds to 1 and truncates to 0.
            ([255, 1, 128, 128], [128, 1, 64, 128]),
        ];
        let width = u32::try_from(colors.len()).unwrap();
        let mut pixmap = Pixmap::empty(width, 1, 1);
        for (x, (color, _)) in (0..width).zip(colors) {
            pixmap.fill(x, 0, 1, 1, color);
        }
        let expected: Vec<u8> = colors.iter().flat_map(|(_, product)| *product).collect();
        assert_eq!(pixmap.premultiplied_bytes(), expected);
        assert_eq!(pixmap.bytes().len(), expected.len());
    }

    fn capacity(columns: usize) -> NonZeroUsize {
        NonZeroUsize::new(columns).unwrap()
    }

    fn geometry(scale: u32) -> Geometry {
        Geometry::new(HEIGHT, STATUS_ITEM, scale).unwrap()
    }

    /// Builds a sample from the ticks of one interval and the raw pressure.
    fn sample(system: u32, user: u32, idle: u32, level: i32, free: i32) -> Sample {
        let ticks = Ticks {
            user,
            system,
            idle,
            nice: 0,
        };
        Sample {
            cpu: CpuShare::between(Ticks::default(), ticks),
            pressure: Pressure::from_raw(level, free),
            load: None,
        }
    }

    fn history_of(columns: usize, samples: &[Sample]) -> History<Sample> {
        let mut history = History::new(capacity(columns));
        for item in samples {
            history.push(*item);
        }
        history
    }

    /// The number of rows of the interior at the scale.
    fn rows(scale: u32) -> u32 {
        (HEIGHT - 2 * FRAME_POINTS) * scale
    }

    /// The x pixel of the left edge of a slot, from the layout rules. The
    /// memory chart starts on the right border of the CPU chart.
    fn slot_x(chart: u32, slot: usize, scale: u32) -> u32 {
        let slot = u32::try_from(slot).unwrap();
        let columns = u32::try_from(COLUMNS).unwrap();
        (chart * (columns + FRAME_POINTS) + FRAME_POINTS + slot) * scale
    }

    /// The colors of one column, from the bottom row of the interior up.
    /// Each of the `scale` pixels of a row must have the same color.
    fn column(pixmap: &Pixmap, chart: u32, slot: usize, scale: u32) -> Vec<Rgba> {
        let x0 = slot_x(chart, slot, scale);
        let bottom = (HEIGHT - FRAME_POINTS) * scale;
        (0..rows(scale))
            .map(|row| {
                let y = bottom - 1 - row;
                let color = pixmap.pixel(x0, y);
                for dx in 0..scale {
                    assert_eq!(pixmap.pixel(x0 + dx, y), color, "row {row} dx {dx}");
                }
                color
            })
            .collect()
    }

    /// A column made of runs of colors, from the bottom up.
    fn stack(runs: &[(Rgba, u32)]) -> Vec<Rgba> {
        runs.iter()
            .flat_map(|(color, count)| {
                std::iter::repeat_n(*color, usize::try_from(*count).unwrap())
            })
            .collect()
    }

    fn empty_column(scale: u32) -> Vec<Rgba> {
        stack(&[(TRANSPARENT, rows(scale))])
    }

    fn full_column(color: Rgba, scale: u32) -> Vec<Rgba> {
        stack(&[(color, rows(scale))])
    }

    #[test]
    fn the_image_is_two_charts_that_share_one_border() {
        for scale in SCALES {
            let geometry = Geometry::from_status_bar(22.0, f64::from(scale), Some(LINE_HEIGHT));
            assert_eq!(geometry.height_points(), 22);
            assert_eq!(geometry.image_height_points(), 22);
            assert_eq!(geometry.image_width_points(), IMAGE_WIDTH);
            assert_eq!(geometry.columns().get(), COLUMNS);

            let pixmap = render(&history_of(COLUMNS, &[]), geometry, Appearance::Light);
            assert_eq!(pixmap.width_points(), IMAGE_WIDTH);
            assert_eq!(pixmap.height_points(), 22);
            assert_eq!(pixmap.width(), IMAGE_WIDTH * scale);
            assert_eq!(pixmap.height(), 22 * scale);
            let expected = usize::try_from(pixmap.width() * pixmap.height() * 4).unwrap();
            assert_eq!(pixmap.bytes().len(), expected);
        }
    }

    /// The two charts overlap on one column of the frame. Thus the border
    /// between the two interiors is one frame wide, and there is no gap.
    #[test]
    fn each_chart_is_framed_with_no_margin_and_one_shared_border() {
        assert_ne!(Appearance::Light.frame(), Appearance::Dark.frame());
        let history = history_of(COLUMNS, &[]);
        for scale in SCALES {
            let geometry = Geometry::from_status_bar(22.0, f64::from(scale), Some(LINE_HEIGHT));
            for appearance in [Appearance::Light, Appearance::Dark] {
                let pixmap = render(&history, geometry, appearance);
                assert_eq!(pixmap.width_points(), IMAGE_WIDTH);
                assert_eq!(pixmap.height_points(), 22);
                let height = 22 * scale;
                let width = 34 * scale;
                let frame = FRAME_POINTS * scale;
                for chart in [CPU_CHART, MEMORY_CHART] {
                    let left = chart * (width - frame);
                    for y in 0..height {
                        for x in left..left + width {
                            let on_edge = x < left + frame
                                || x >= left + width - frame
                                || y < frame
                                || y >= height - frame;
                            let expected = if on_edge {
                                appearance.frame()
                            } else {
                                TRANSPARENT
                            };
                            assert_eq!(pixmap.pixel(x, y), expected, "chart {chart} ({x}, {y})");
                        }
                    }
                }
            }
        }
    }

    /// Renders one sample in the newest slot and gives the CPU column.
    fn cpu_column_of(item: Sample, scale: u32) -> Vec<Rgba> {
        let history = history_of(COLUMNS, &[item]);
        let pixmap = render(&history, geometry(scale), Appearance::Light);
        column(&pixmap, CPU_CHART, COLUMNS - 1, scale)
    }

    /// Renders one sample in the newest slot and gives the memory column.
    fn memory_column_of(item: Sample, scale: u32) -> Vec<Rgba> {
        let history = history_of(COLUMNS, &[item]);
        let pixmap = render(&history, geometry(scale), Appearance::Light);
        column(&pixmap, MEMORY_CHART, COLUMNS - 1, scale)
    }

    #[test]
    fn an_idle_cpu_gives_an_empty_column() {
        for scale in SCALES {
            let column = cpu_column_of(sample(0, 0, 100, LEVEL_NORMAL, 100), scale);
            assert_eq!(column, empty_column(scale));
        }
    }

    #[test]
    fn a_full_system_share_gives_a_full_system_column() {
        for scale in SCALES {
            let column = cpu_column_of(sample(100, 0, 0, LEVEL_NORMAL, 100), scale);
            assert_eq!(column, full_column(SYSTEM, scale));
        }
    }

    #[test]
    fn a_full_user_share_gives_a_full_user_column() {
        for scale in SCALES {
            let column = cpu_column_of(sample(0, 100, 0, LEVEL_NORMAL, 100), scale);
            assert_eq!(column, full_column(USER, scale));
        }
    }

    #[test]
    fn the_cpu_column_stacks_system_below_user() {
        for scale in SCALES {
            let column = cpu_column_of(sample(25, 50, 25, LEVEL_NORMAL, 100), scale);
            let quarter = rows(scale) / 4;
            assert_eq!(quarter, 5 * scale);
            let expected = stack(&[
                (SYSTEM, quarter),
                (USER, 2 * quarter),
                (TRANSPARENT, quarter),
            ]);
            assert_eq!(column, expected);
        }
    }

    #[test]
    fn each_pressure_level_gives_its_color() {
        let cases = [
            (LEVEL_NORMAL, NORMAL),
            (LEVEL_WARN, WARN),
            (LEVEL_CRITICAL, CRITICAL),
        ];
        for scale in SCALES {
            for (level, color) in cases {
                let column = memory_column_of(sample(0, 0, 100, level, ALL_IN_USE), scale);
                assert_eq!(column, full_column(color, scale), "level {level}");
            }
        }
    }

    #[test]
    fn an_unknown_level_is_gray_and_never_normal() {
        for scale in SCALES {
            let column = memory_column_of(sample(0, 0, 100, LEVEL_UNKNOWN, ALL_IN_USE), scale);
            assert_eq!(column, full_column(UNKNOWN, scale));
            assert_ne!(UNKNOWN, NORMAL);
        }
    }

    #[test]
    fn the_memory_height_follows_the_percentage_in_use() {
        for scale in SCALES {
            let column = memory_column_of(sample(0, 0, 100, LEVEL_NORMAL, 50), scale);
            let half = rows(scale) / 2;
            assert_eq!(column, stack(&[(NORMAL, half), (TRANSPARENT, half)]));
        }
    }

    /// Three samples of distinct shapes.
    fn three_samples() -> [Sample; 3] {
        [
            sample(100, 0, 0, LEVEL_NORMAL, 0),
            sample(0, 100, 0, LEVEL_WARN, 0),
            sample(0, 0, 100, LEVEL_CRITICAL, 0),
        ]
    }

    #[test]
    fn a_partial_history_fills_the_slots_from_the_right_edge() {
        for scale in SCALES {
            let history = history_of(COLUMNS, &three_samples());
            let pixmap = render(&history, geometry(scale), Appearance::Light);
            let cpu = |slot| column(&pixmap, CPU_CHART, slot, scale);
            let memory = |slot| column(&pixmap, MEMORY_CHART, slot, scale);
            assert_eq!(cpu(29), full_column(SYSTEM, scale));
            assert_eq!(cpu(30), full_column(USER, scale));
            assert_eq!(cpu(31), empty_column(scale));
            assert_eq!(cpu(28), empty_column(scale));
            assert_eq!(memory(29), full_column(NORMAL, scale));
            assert_eq!(memory(30), full_column(WARN, scale));
            assert_eq!(memory(31), full_column(CRITICAL, scale));
            assert_eq!(memory(28), empty_column(scale));
        }
    }

    #[test]
    fn a_history_that_wraps_shows_the_last_samples() {
        const SMALL: usize = 3;
        for scale in SCALES {
            let samples = [
                sample(100, 0, 0, LEVEL_NORMAL, 0),
                sample(0, 100, 0, LEVEL_WARN, 0),
                sample(0, 0, 100, LEVEL_CRITICAL, 0),
                sample(100, 0, 0, LEVEL_UNKNOWN, 0),
            ];
            let history = history_of(SMALL, &samples);
            let pixmap = render(&history, geometry(scale), Appearance::Light);
            assert_eq!(
                pixmap.width_points(),
                IMAGE_WIDTH,
                "the columns come from the geometry"
            );
            let cpu = |slot| column(&pixmap, CPU_CHART, slot, scale);
            let memory = |slot| column(&pixmap, MEMORY_CHART, slot, scale);
            assert_eq!(cpu(28), empty_column(scale));
            assert_eq!(cpu(29), full_column(USER, scale));
            assert_eq!(cpu(30), empty_column(scale));
            assert_eq!(cpu(31), full_column(SYSTEM, scale));
            assert_eq!(memory(28), empty_column(scale));
            assert_eq!(memory(29), full_column(WARN, scale));
            assert_eq!(memory(30), full_column(CRITICAL, scale));
            assert_eq!(memory(31), full_column(UNKNOWN, scale));
        }
    }

    #[test]
    fn a_history_longer_than_the_columns_shows_only_the_newest_samples() {
        const LONG: usize = 40;
        for scale in SCALES {
            let idle = sample(0, 0, 100, LEVEL_NORMAL, 100);
            let mut samples = vec![sample(0, 100, 0, LEVEL_NORMAL, 100); 8];
            samples.push(sample(100, 0, 0, LEVEL_NORMAL, 100));
            samples.extend(std::iter::repeat_n(idle, 30));
            samples.push(sample(100, 0, 0, LEVEL_NORMAL, 100));
            assert_eq!(samples.len(), LONG);
            let history = history_of(LONG, &samples);
            let pixmap = render(&history, geometry(scale), Appearance::Light);
            assert_eq!(
                pixmap.width_points(),
                IMAGE_WIDTH,
                "the columns come from the geometry"
            );
            let cpu = |slot| column(&pixmap, CPU_CHART, slot, scale);
            assert_eq!(cpu(0), full_column(SYSTEM, scale));
            assert_eq!(cpu(COLUMNS - 1), full_column(SYSTEM, scale));
            for slot in 1..COLUMNS - 1 {
                assert_eq!(cpu(slot), empty_column(scale), "slot {slot}");
            }
            for y in 0..pixmap.height() {
                for x in 0..pixmap.width() {
                    assert_ne!(pixmap.pixel(x, y), USER, "({x}, {y})");
                }
            }
        }
    }

    #[test]
    fn each_memory_column_keeps_the_color_of_its_own_sample() {
        for scale in SCALES {
            let samples = [
                sample(0, 0, 100, LEVEL_NORMAL, ALL_IN_USE),
                sample(0, 0, 100, LEVEL_CRITICAL, ALL_IN_USE),
            ];
            let history = history_of(COLUMNS, &samples);
            let pixmap = render(&history, geometry(scale), Appearance::Light);
            let older = column(&pixmap, MEMORY_CHART, COLUMNS - 2, scale);
            let newer = column(&pixmap, MEMORY_CHART, COLUMNS - 1, scale);
            assert_eq!(older, full_column(NORMAL, scale));
            assert_eq!(newer, full_column(CRITICAL, scale));
        }
    }

    #[test]
    fn the_geometry_refuses_a_height_below_the_minimum_and_a_scale_of_zero() {
        assert_eq!(
            Geometry::new(2, STATUS_ITEM, 1),
            Err(GeometryError::HeightTooSmall { height_points: 2 })
        );
        assert_eq!(
            Geometry::new(3, STATUS_ITEM, 0),
            Err(GeometryError::ZeroScale)
        );
        let accepted = Geometry::new(3, STATUS_ITEM, 1).unwrap();
        assert_eq!(accepted.height_points(), 3);
        assert_eq!(accepted.scale(), 1);
        assert!(!GeometryError::ZeroScale.to_string().is_empty());
        assert!(!GeometryError::HeightTooSmall { height_points: 2 }
            .to_string()
            .is_empty());
    }

    #[test]
    fn the_height_is_the_thickness_floored() {
        let cases = [
            ((22.0, 2.0), (22, 2)),
            ((24.0, 1.0), (24, 1)),
            ((22.0, 1.5), (22, 2)),
            ((22.9, 2.0), (22, 2)),
            ((2.0, 2.0), (3, 2)),
            ((f64::NAN, f64::NAN), (3, 1)),
            ((f64::INFINITY, 0.0), (3, 1)),
        ];
        for ((thickness, backing), (height, scale)) in cases {
            let geometry = Geometry::from_status_bar(thickness, backing, None);
            assert_eq!(
                (geometry.height_points(), geometry.scale()),
                (height, scale),
                "thickness {thickness}, backing {backing}"
            );
        }
        let labeled = Geometry::from_status_bar(22.0, 2.0, Some(LINE_HEIGHT));
        assert_eq!(labeled.height_points(), 22);
    }

    /// The thicknesses of the status bar in the label tests.
    const THICKNESSES: [f64; 2] = [22.0, 24.0];

    /// The place of the load: the left edge, the top row, and the width.
    fn load_area(left: u32, top: u32, width: u32, height: u32) -> TextArea {
        TextArea {
            left,
            top,
            width,
            height,
            alignment: Alignment::Left,
        }
    }

    /// The place of the name of the host.
    fn name_area(left: u32, top: u32, width: u32, height: u32) -> TextArea {
        TextArea {
            alignment: Alignment::Center,
            ..load_area(left, top, width, height)
        }
    }

    /// The interior of the CPU chart is the columns 1 to 32, and one empty column
    /// is on each side of the load. The name has the 65 columns between the two
    /// outer frames.
    #[test]
    fn the_load_is_in_the_top_row_of_the_cpu_chart_and_the_name_is_in_the_row_below() {
        for thickness in THICKNESSES {
            for scale in [1.0, 2.0] {
                let geometry = Geometry::from_status_bar(thickness, scale, Some(LINE_HEIGHT));
                assert_eq!(
                    geometry.text_areas(),
                    Some(TextAreas {
                        load: Some(load_area(2, 1, 30, 9)),
                        name: name_area(1, 10, 65, 9),
                    }),
                    "thickness {thickness}"
                );
            }
        }
    }

    #[test]
    fn the_two_text_rows_of_a_wide_image_are_in_the_cpu_chart() {
        let geometry = wide_geometry(1).with_text_line(7);
        assert_eq!(
            geometry.text_areas(),
            Some(TextAreas {
                load: Some(load_area(2, 1, 60, 7)),
                name: name_area(1, 8, 62, 7),
            })
        );
    }

    /// The interior needs 18 points for two rows of 9 points.
    #[test]
    fn a_bar_that_is_too_thin_for_two_text_rows_has_only_the_name_in_the_top_row() {
        for thickness in [11.0, 19.0, 19.9] {
            let geometry = Geometry::from_status_bar(thickness, 2.0, Some(LINE_HEIGHT));
            assert_eq!(
                geometry.text_areas(),
                Some(TextAreas {
                    load: None,
                    name: name_area(1, 1, 65, 9),
                }),
                "thickness {thickness}"
            );
        }
        let enough = Geometry::from_status_bar(20.0, 2.0, Some(LINE_HEIGHT));
        let areas = enough.text_areas().expect("a bar with text");
        assert_eq!(areas.load, Some(load_area(2, 1, 30, 9)));
        assert_eq!(areas.name, name_area(1, 10, 65, 9));
    }

    #[test]
    fn a_chart_with_one_column_has_no_room_for_the_load() {
        let geometry = Geometry::new(HEIGHT, NonZeroU16::MIN, 1).unwrap();
        let areas = geometry.with_text_line(9).text_areas().expect("text");
        assert_eq!(areas.load.map(|area| area.width), Some(0));
    }

    #[test]
    fn a_text_row_is_the_line_height_rounded_up() {
        let height = |line_height| {
            let geometry = Geometry::from_status_bar(22.0, 2.0, Some(line_height));
            geometry.text_areas().map(|areas| areas.name.height)
        };
        assert_eq!(height(8.0), Some(8));
        assert_eq!(height(8.01), Some(9));
    }

    #[test]
    fn a_line_height_that_is_not_usable_gives_no_text() {
        for line_height in [f64::NAN, f64::INFINITY, 0.0, -1.0] {
            for thickness in THICKNESSES {
                let geometry = Geometry::from_status_bar(thickness, 2.0, Some(line_height));
                assert_eq!(geometry, Geometry::from_status_bar(thickness, 2.0, None));
                assert_eq!(geometry.text_areas(), None);
            }
        }
    }

    #[test]
    fn an_interior_lower_than_the_line_height_gives_no_text() {
        let thin = Geometry::from_status_bar(10.0, 2.0, Some(LINE_HEIGHT));
        assert_eq!(thin.text_areas(), None);
        let enough = Geometry::from_status_bar(11.0, 2.0, Some(LINE_HEIGHT));
        assert!(enough.text_areas().is_some());
    }

    #[test]
    fn the_columns_and_the_width_do_not_depend_on_the_height() {
        for height in [3, 22, 24, 37] {
            let geometry = Geometry::new(height, STATUS_ITEM, 1).unwrap();
            assert_eq!(geometry.columns().get(), COLUMNS, "height {height}");
            assert_eq!(
                geometry.image_width_points(),
                IMAGE_WIDTH,
                "height {height}"
            );
        }
        let tall = Geometry::from_status_bar(37.0, 2.0, Some(LINE_HEIGHT));
        assert_eq!(tall.columns().get(), COLUMNS);
        assert_eq!(tall.image_width_points(), IMAGE_WIDTH);
    }

    /// Two charts of `columns` columns, each in a frame, with one shared border:
    /// `2 * (columns + 2) - 1` points.
    #[test]
    fn the_width_of_the_image_comes_from_the_columns_of_the_geometry() {
        for (columns, width) in [(1, 5), (30, 63), (32, IMAGE_WIDTH), (100, 203)] {
            let columns = NonZeroU16::new(columns).unwrap();
            let geometry = Geometry::new(HEIGHT, columns, 1).unwrap();
            assert_eq!(geometry.columns(), columns.into(), "{columns} columns");
            assert_eq!(geometry.image_width_points(), width, "{columns} columns");
            let pixmap = render(&history_of(COLUMNS, &[]), geometry, Appearance::Dark);
            assert_eq!(pixmap.width(), width, "{columns} columns");
        }
    }

    /// The newest sample is at the right edge of each chart, and the frame of
    /// each chart goes around the columns of the geometry.
    #[test]
    fn a_geometry_of_30_columns_shows_the_30_newest_samples() {
        const NARROW: u32 = 30;
        let geometry = Geometry::new(HEIGHT, NonZeroU16::new(30).unwrap(), 1).unwrap();
        // The oldest two samples do not fit. Each one is all red.
        let mut samples = vec![sample(100, 0, 0, LEVEL_CRITICAL, ALL_IN_USE); 2];
        samples.extend([sample(0, 100, 0, LEVEL_NORMAL, ALL_IN_USE); 30]);
        let pixmap = render(&history_of(COLUMNS, &samples), geometry, Appearance::Dark);
        let row: Vec<Rgba> = (0..pixmap.width()).map(|x| pixmap.pixel(x, 1)).collect();
        let frame = Appearance::Dark.frame();
        let expected = stack(&[
            (frame, 1),
            (USER, NARROW),
            (frame, 1),
            (NORMAL, NARROW),
            (frame, 1),
        ]);
        assert_eq!(row, expected);
    }

    #[test]
    fn a_frame_color_changes_each_pixel_of_the_frame_and_no_column() {
        let samples = [sample(25, 50, 25, LEVEL_WARN, 50); 3];
        let history = history_of(COLUMNS, &samples);
        for scale in SCALES {
            let plain = render(&history, geometry(scale), Appearance::Dark);
            let colored = render_with_frame(&history, geometry(scale), CRITICAL);
            assert_eq!(colored.width(), plain.width());
            assert_eq!(colored.height(), plain.height());
            for y in 0..plain.height() {
                for x in 0..plain.width() {
                    let before = plain.pixel(x, y);
                    let expected = if before == Appearance::Dark.frame() {
                        CRITICAL
                    } else {
                        before
                    };
                    assert_eq!(colored.pixel(x, y), expected, "({x}, {y})");
                }
            }
        }
    }

    /// The geometry of the wide picture of the matrix: two charts of 32 rows and
    /// 64 columns with their frames, one above the other.
    fn wide_geometry(scale: u32) -> Geometry {
        let columns = NonZeroU16::new(62).unwrap();
        let side_by_side = Geometry::new(32, columns, scale).unwrap();
        side_by_side.with_layout(Layout::Wide)
    }

    #[test]
    fn a_wide_image_is_as_wide_as_one_chart_and_two_charts_high() {
        for scale in SCALES {
            let geometry = wide_geometry(scale);
            assert_eq!(geometry.columns().get(), 62);
            assert_eq!(geometry.height_points(), 32);
            assert_eq!(geometry.image_width_points(), 64);
            assert_eq!(geometry.image_height_points(), 63);
            let pixmap = render(&history_of(62, &[]), geometry, Appearance::Dark);
            assert_eq!((pixmap.width_points(), pixmap.height_points()), (64, 63));
            assert_eq!((pixmap.width(), pixmap.height()), (64 * scale, 63 * scale));
        }
    }

    /// The percentages of one sample, and the color of its pressure level.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    struct Shares {
        system: u32,
        user: u32,
        in_use: u32,
        level: (i32, Rgba),
    }

    /// Shares that are all different. Each share of the CPU is an even number, so
    /// no height of a CPU column is halfway between two rows.
    fn different_shares(count: u32) -> Vec<Shares> {
        const LEVELS: [(i32, Rgba); 3] = [
            (LEVEL_NORMAL, NORMAL),
            (LEVEL_WARN, WARN),
            (LEVEL_CRITICAL, CRITICAL),
        ];
        let shares: Vec<_> = (0..count)
            .zip(LEVELS.into_iter().cycle())
            .map(|(step, level)| Shares {
                system: 2 * (step * 3 % 20),
                user: 2 * (step * 7 % 30),
                in_use: 100 - step * 11 % 100,
                level,
            })
            .collect();
        for (index, one) in shares.iter().enumerate() {
            assert!(!shares[..index].contains(one), "{one:?} occurs two times");
        }
        shares
    }

    fn history_of_shares(shares: &[Shares]) -> History<Sample> {
        let samples = shares.iter().map(|one| {
            let idle = 100 - one.system - one.user;
            let free = i32::try_from(100 - one.in_use).unwrap();
            sample(one.system, one.user, idle, one.level.0, free)
        });
        history_of(shares.len().max(1), &samples.collect::<Vec<_>>())
    }

    /// The color of the pixel `(x, y)` of the wide picture of `shares`, from the
    /// rules of the layout: the borders are the rows 0, 31, and 62 and the columns
    /// 0 and 63, and the newest sample is in the column 62 of each chart.
    fn wide_pixel(shares: &[Shares], frame: Rgba, (x, y): (u32, u32), scale: u32) -> Rgba {
        let (column, row) = (x / scale, y / scale);
        if [0, 63].contains(&column) || [0, 31, 62].contains(&row) {
            return frame;
        }
        let age = usize::try_from(62 - column).unwrap();
        let Some(one) = shares.iter().rev().nth(age) else {
            return TRANSPARENT;
        };
        let filled = |percent: u32| (percent * 30 * scale + 50) / 100;
        let rows_below = |border: u32| border * scale - 1 - y;
        if row < 31 {
            match rows_below(31) {
                below if below < filled(one.system) => SYSTEM,
                below if below < filled(one.system + one.user) => USER,
                _ => TRANSPARENT,
            }
        } else if rows_below(62) < filled(one.in_use) {
            one.level.1
        } else {
            TRANSPARENT
        }
    }

    /// With 0 samples, the charts are empty. With 1 sample, only the column 62 has
    /// ink. Of 70 samples, the charts show the newest 62. The color of the frame
    /// changes no column.
    #[test]
    fn a_wide_image_has_the_cpu_chart_above_the_memory_chart() {
        for scale in SCALES {
            for count in [0, 1, 2, 62, 70] {
                let shares = different_shares(count);
                let history = history_of_shares(&shares);
                for frame in [Appearance::Dark.frame(), CRITICAL] {
                    let pixmap = render_with_frame(&history, wide_geometry(scale), frame);
                    assert_eq!((pixmap.width(), pixmap.height()), (64 * scale, 63 * scale));
                    for y in 0..pixmap.height() {
                        for x in 0..pixmap.width() {
                            assert_eq!(
                                pixmap.pixel(x, y),
                                wide_pixel(&shares, frame, (x, y), scale),
                                "{count} samples, scale {scale}, ({x}, {y})"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn geometry_new_has_no_text() {
        let geometry = Geometry::new(22, STATUS_ITEM, 2).unwrap();
        assert_eq!(geometry.text_areas(), None);
    }

    #[test]
    fn the_label_color_is_the_frame_color_of_each_appearance() {
        assert_ne!(Appearance::Light.label(), Appearance::Dark.label());
        for appearance in [Appearance::Light, Appearance::Dark] {
            assert_eq!(appearance.label(), appearance.frame());
        }
    }

    /// The two appearances of the menu bar.
    const APPEARANCES: [Appearance; 2] = [Appearance::Light, Appearance::Dark];
    /// A pixel that the glyphs cover completely.
    const FULL: u8 = 255;
    /// A pixel that the glyphs cover by half.
    const HALF: u8 = 128;
    /// A pixel that the glyphs do not touch.
    const NONE: u8 = 0;

    /// An image of one row of pixels, in the given colors, at a scale of 1.
    fn row_of(colors: &[Rgba]) -> Pixmap {
        let width = u32::try_from(colors.len()).unwrap();
        let mut pixmap = Pixmap::empty(width, 1, 1);
        for (x, color) in (0..width).zip(colors) {
            pixmap.fill(x, 0, 1, 1, *color);
        }
        pixmap
    }

    /// The coverage of an image of one row of pixels.
    fn row_coverage(values: &[u8]) -> Coverage {
        let width = u32::try_from(values.len()).unwrap();
        Coverage::new(width, 1, values.to_vec()).expect("one value for each pixel")
    }

    /// Glyphs that cover each pixel by the same share in both inks.
    fn same_in_both_inks(coverage: Coverage) -> Glyphs {
        Glyphs::new(coverage.clone(), coverage).expect("two coverages of one size")
    }

    /// The glyphs of an image of one row of pixels, the same in both inks.
    fn row_glyphs(values: &[u8]) -> Glyphs {
        same_in_both_inks(row_coverage(values))
    }

    /// The colors of an image of one row of pixels.
    fn row_pixels(pixmap: &Pixmap) -> Vec<Rgba> {
        (0..pixmap.width()).map(|x| pixmap.pixel(x, 0)).collect()
    }

    #[test]
    fn a_coverage_needs_exactly_one_value_for_each_pixel() {
        assert!(Coverage::new(2, 2, vec![NONE; 3]).is_none());
        assert!(Coverage::new(2, 2, vec![NONE; 5]).is_none());
        assert!(Coverage::new(2, 2, vec![NONE; 4]).is_some());
        assert!(Coverage::new(0, 0, Vec::new()).is_some());
    }

    #[test]
    fn a_fully_covered_empty_pixel_takes_the_label_color_of_the_appearance() {
        for appearance in APPEARANCES {
            let mut pixmap = row_of(&[TRANSPARENT]);
            pixmap
                .paint_label(&row_glyphs(&[FULL]), appearance)
                .unwrap();
            assert_eq!(pixmap.pixel(0, 0), appearance.label(), "{appearance:?}");
        }
    }

    /// Half of the coverage gives half of the alpha of the label color.
    /// 217 * 128 / 255 is 108.9, which rounds to 109.
    #[test]
    fn a_partly_covered_empty_pixel_takes_part_of_the_alpha_of_the_label_color() {
        let cases = [
            (Appearance::Light, [0, 0, 0, 109]),
            (Appearance::Dark, [255, 255, 255, 109]),
        ];
        for (appearance, expected) in cases {
            let mut pixmap = row_of(&[TRANSPARENT]);
            pixmap
                .paint_label(&row_glyphs(&[HALF]), appearance)
                .unwrap();
            assert_eq!(pixmap.pixel(0, 0), expected, "{appearance:?}");
        }
    }

    #[test]
    fn a_pixel_that_the_glyphs_do_not_cover_keeps_its_color() {
        let colors = [
            TRANSPARENT,
            SYSTEM,
            USER,
            NORMAL,
            WARN,
            UNKNOWN,
            Appearance::Light.frame(),
            Appearance::Dark.frame(),
        ];
        for appearance in APPEARANCES {
            let mut pixmap = row_of(&colors);
            pixmap
                .paint_label(&row_glyphs(&[NONE; 8]), appearance)
                .unwrap();
            assert_eq!(row_pixels(&pixmap), colors, "{appearance:?}");
        }
    }

    /// The coverage goes row by row from the top left, like the image.
    #[test]
    fn the_coverage_lies_on_the_image_row_by_row_from_the_top_left() {
        let mut pixmap = Pixmap::empty(2, 2, 1);
        let coverage = Coverage::new(2, 2, vec![FULL, NONE, NONE, FULL]).unwrap();
        pixmap
            .paint_label(&same_in_both_inks(coverage), Appearance::Dark)
            .unwrap();
        let label = Appearance::Dark.label();
        assert_eq!(pixmap.pixel(0, 0), label);
        assert_eq!(pixmap.pixel(1, 0), TRANSPARENT);
        assert_eq!(pixmap.pixel(0, 1), TRANSPARENT);
        assert_eq!(pixmap.pixel(1, 1), label);
    }

    #[test]
    fn the_label_refuses_glyphs_of_another_size_and_keeps_the_image() {
        let mut pixmap = row_of(&[TRANSPARENT; 2]);
        let wide = row_glyphs(&[FULL; 3]);
        assert_eq!(
            pixmap.paint_label(&wide, Appearance::Dark),
            Err(SizeMismatch {
                image: (2, 1),
                glyphs: (3, 1),
            })
        );
        // The same number of pixels in a different shape is a different size.
        let tall = same_in_both_inks(Coverage::new(1, 2, vec![FULL; 2]).unwrap());
        assert_eq!(
            pixmap.paint_label(&tall, Appearance::Dark),
            Err(SizeMismatch {
                image: (2, 1),
                glyphs: (1, 2),
            })
        );
        assert_eq!(row_pixels(&pixmap), [TRANSPARENT; 2]);
    }

    #[test]
    fn the_glyphs_need_two_coverages_of_one_size() {
        let two = || row_coverage(&[FULL; 2]);
        assert!(Glyphs::new(two(), row_coverage(&[FULL; 3])).is_none());
        assert!(Glyphs::new(row_coverage(&[FULL; 3]), two()).is_none());
        let tall = Coverage::new(1, 2, vec![FULL; 2]).unwrap();
        assert!(Glyphs::new(two(), tall).is_none());
        assert!(Glyphs::new(two(), two()).is_some());
    }

    /// AppKit draws white text bolder than black text, so the label takes the
    /// coverage of the ink that it paints. Here black covers half of the pixel
    /// and white covers all of it.
    #[test]
    fn the_label_takes_the_coverage_of_the_ink_that_it_paints() {
        let glyphs = Glyphs::new(row_coverage(&[HALF]), row_coverage(&[FULL])).unwrap();
        let cases = [
            (Appearance::Light, [0, 0, 0, 109]),
            (Appearance::Dark, Appearance::Dark.label()),
        ];
        for (appearance, expected) in cases {
            let mut pixmap = row_of(&[TRANSPARENT]);
            pixmap.paint_label(&glyphs, appearance).unwrap();
            assert_eq!(pixmap.pixel(0, 0), expected, "{appearance:?}");
        }
    }

    /// The bitmap covers the pixels of the second column and of the third row.
    #[test]
    fn the_glyphs_of_a_bitmap_cover_a_pixel_completely_or_not_at_all_in_both_inks() {
        let glyphs = Glyphs::bitmap(2, 3, |x, y| x == 1 || y == 2);
        let coverage = Coverage::new(2, 3, vec![NONE, FULL, NONE, FULL, FULL, FULL]).unwrap();
        assert_eq!(glyphs, same_in_both_inks(coverage));
    }

    /// The colors of the columns of the two charts.
    const COLUMN_COLORS: [Rgba; 6] = [SYSTEM, USER, NORMAL, WARN, CRITICAL, UNKNOWN];
    /// The smallest contrast ratio that WCAG 2 accepts for normal text.
    const MIN_CONTRAST: f64 = 4.5;

    /// The color of the menu bar behind the image, as the tests take it: white
    /// in the light appearance, and black in the dark appearance.
    fn bar(appearance: Appearance) -> f64 {
        match appearance {
            Appearance::Light => 1.0,
            Appearance::Dark => 0.0,
        }
    }

    /// The color that a pixel shows over the bar, with each channel from 0 to 1.
    fn shown([red, green, blue, alpha]: Rgba, appearance: Appearance) -> [f64; 3] {
        let unit = f64::from(u8::MAX);
        let alpha = f64::from(alpha) / unit;
        let over =
            |channel: u8| f64::from(channel) / unit * alpha + bar(appearance) * (1.0 - alpha);
        [over(red), over(green), over(blue)]
    }

    /// The relative luminance of a color, as WCAG 2 gives it.
    fn luminance(color: [f64; 3]) -> f64 {
        let linear = |channel: f64| {
            if channel <= 0.04045 {
                channel / 12.92
            } else {
                ((channel + 0.055) / 1.055).powf(2.4)
            }
        };
        let [red, green, blue] = color.map(linear);
        0.2126 * red + 0.7152 * green + 0.0722 * blue
    }

    /// The contrast ratio of two colors, as WCAG 2 gives it.
    fn contrast(left: [f64; 3], right: [f64; 3]) -> f64 {
        let (left, right) = (luminance(left), luminance(right));
        (left.max(right) + 0.05) / (left.min(right) + 0.05)
    }

    /// Where the label crosses a column or a frame, its ink is black or white,
    /// whichever contrasts more with the pixel behind it.
    #[test]
    fn the_label_over_each_column_and_frame_has_a_contrast_of_at_least_4_5_to_1() {
        for appearance in APPEARANCES {
            let mut behind = COLUMN_COLORS.to_vec();
            behind.push(appearance.frame());
            let mut pixmap = row_of(&behind);
            pixmap
                .paint_label(&row_glyphs(&vec![FULL; behind.len()]), appearance)
                .unwrap();
            for (x, color) in (0..).zip(&behind) {
                let ratio = contrast(
                    shown(pixmap.pixel(x, 0), appearance),
                    shown(*color, appearance),
                );
                assert!(
                    ratio >= MIN_CONTRAST,
                    "{appearance:?}: the label over {color:?} has a contrast of {ratio:.2} to 1"
                );
            }
        }
    }

    /// Black contrasts more than white with each color of a column, so the
    /// label over a column takes the label color of the light appearance in
    /// both appearances. Black at 85% over an opaque color keeps 38 / 255 of
    /// each channel, and the pixel stays opaque.
    #[test]
    fn the_label_over_a_column_is_black_at_85_percent_in_each_appearance() {
        let [.., label_alpha] = Appearance::Light.label();
        let rest = u32::from(u8::MAX - label_alpha);
        let kept = |channel: u8| {
            let rounded = (u32::from(channel) * rest + u32::from(u8::MAX) / 2) / u32::from(u8::MAX);
            u8::try_from(rounded).unwrap()
        };
        let expected: Vec<Rgba> = COLUMN_COLORS
            .iter()
            .map(|&[red, green, blue, _]| [kept(red), kept(green), kept(blue), u8::MAX])
            .collect();
        for appearance in APPEARANCES {
            let mut pixmap = row_of(&COLUMN_COLORS);
            pixmap
                .paint_label(&row_glyphs(&[FULL; 6]), appearance)
                .unwrap();
            assert_eq!(row_pixels(&pixmap), expected, "{appearance:?}");
        }
    }

    /// Over a column, the ink is black in both appearances, so the label
    /// takes the coverage of the glyphs in black: the label color of the
    /// light appearance.
    #[test]
    fn the_label_over_a_column_takes_the_coverage_of_the_glyphs_in_black() {
        let black_only = Glyphs::new(row_coverage(&[FULL]), row_coverage(&[NONE])).unwrap();
        let white_only = Glyphs::new(row_coverage(&[NONE]), row_coverage(&[FULL])).unwrap();
        for appearance in APPEARANCES {
            let mut pixmap = row_of(&[USER]);
            pixmap.paint_label(&white_only, appearance).unwrap();
            assert_eq!(pixmap.pixel(0, 0), USER, "{appearance:?}: white only");

            let mut pixmap = row_of(&[USER]);
            pixmap.paint_label(&black_only, appearance).unwrap();
            assert_ne!(pixmap.pixel(0, 0), USER, "{appearance:?}: black only");
        }
    }

    /// Each level of the load, with its color on a dark bar and in the box, and its
    /// color on a light bar.
    const LOAD_COLORS: [(LoadLevel, Rgba, Rgba); 3] = [
        (LoadLevel::Below, [52, 199, 89, 255], [36, 138, 61, 255]),
        (LoadLevel::Near, [255, 204, 0, 255], [178, 134, 0, 255]),
        (LoadLevel::Above, [255, 59, 48, 255], [215, 0, 21, 255]),
    ];
    /// The color of the glyphs on a box.
    const BLACK: Rgba = [0, 0, 0, 255];

    /// The geometry of the load tests: the status item with two rows of text.
    fn load_geometry(scale: u32) -> Geometry {
        Geometry::from_status_bar(22.0, f64::from(scale), Some(LINE_HEIGHT))
    }

    /// Paints a load text on the charts of `count` samples of a CPU at 100%, and
    /// checks each pixel of the image, for each level, appearance, and scale.
    ///
    /// The glyphs of the text are two lines, in the columns 3 and 5 and in the rows 3
    /// to 7, in points. So the box is the columns 2 to 6 and the rows 2 to 8.
    fn assert_load_text(count: usize) {
        let samples = vec![sample(100, 0, 0, LEVEL_CRITICAL, ALL_IN_USE); count];
        let history = history_of(COLUMNS, &samples);
        for scale in SCALES {
            let geometry = load_geometry(scale);
            let area = geometry.text_areas().and_then(|areas| areas.load).unwrap();
            for (appearance, (level, vivid, on_light)) in APPEARANCES
                .into_iter()
                .flat_map(|appearance| LOAD_COLORS.map(|colors| (appearance, colors)))
            {
                let plain = render(&history, geometry, appearance);
                let mut painted = plain.clone();
                let has_ink =
                    |x: u32, y: u32| [3, 5].contains(&(x / scale)) && (3..8).contains(&(y / scale));
                let glyphs = Glyphs::bitmap(plain.width(), plain.height(), has_ink);
                painted
                    .paint_load(&glyphs, level, appearance, area)
                    .unwrap();
                let text = match appearance {
                    Appearance::Light => on_light,
                    Appearance::Dark => vivid,
                };
                for y in 0..plain.height() {
                    for x in 0..plain.width() {
                        let behind = plain.pixel(x, y);
                        let in_box =
                            (2..=6).contains(&(x / scale)) && (2..=8).contains(&(y / scale));
                        let expected = match (has_ink(x, y), in_box, behind) {
                            (true, _, TRANSPARENT) => text,
                            (true, _, _) => BLACK,
                            (false, true, SYSTEM) => vivid,
                            (false, _, behind) => behind,
                        };
                        assert_eq!(
                            painted.pixel(x, y),
                            expected,
                            "{appearance:?}, {level:?}, scale {scale}, ({x}, {y})"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_load_over_an_empty_chart_has_its_own_color_and_no_box() {
        assert_load_text(0);
    }

    #[test]
    fn the_load_over_full_cpu_columns_is_black_on_a_box_in_its_color() {
        assert_load_text(COLUMNS);
    }

    /// The oldest of 29 samples is in the column 4, between the two glyphs.
    #[test]
    fn a_load_with_a_column_behind_one_half_shows_both_forms() {
        assert_load_text(29);
    }

    /// Glyphs that cover all of the image give a box that covers all of the top row
    /// of the CPU chart, and no pixel of a frame, of the name, or of the memory chart.
    #[test]
    fn the_box_of_the_load_stays_in_the_top_row_of_the_cpu_chart() {
        for scale in SCALES {
            let side_by_side = (load_geometry(scale), 9);
            let wide = (wide_geometry(scale).with_text_line(7), 7);
            for (geometry, line) in [side_by_side, wide] {
                let area = geometry.text_areas().and_then(|areas| areas.load).unwrap();
                let columns = geometry.columns().get();
                let samples = vec![sample(100, 0, 0, LEVEL_NORMAL, ALL_IN_USE); columns];
                let history = history_of(columns, &samples);
                for appearance in APPEARANCES {
                    let plain = render(&history, geometry, appearance);
                    let mut painted = plain.clone();
                    let all = Glyphs::bitmap(plain.width(), plain.height(), |_, _| true);
                    painted
                        .paint_load(&all, LoadLevel::Near, appearance, area)
                        .unwrap();
                    let columns = 1..=u32::try_from(columns).unwrap();
                    for y in 0..plain.height() {
                        for x in 0..plain.width() {
                            let inside =
                                columns.contains(&(x / scale)) && (1..=line).contains(&(y / scale));
                            let expected = if inside { BLACK } else { plain.pixel(x, y) };
                            assert_eq!(painted.pixel(x, y), expected, "({x}, {y})");
                        }
                    }
                }
            }
        }
    }

    /// Over an empty pixel, the text is dark on a light bar and light on a dark bar,
    /// so it takes the coverage of the label ink of that bar. On a box, it is black.
    #[test]
    fn the_load_takes_the_coverage_of_the_ink_that_is_nearest_to_its_color() {
        let geometry = load_geometry(1);
        let area = geometry.text_areas().and_then(|areas| areas.load).unwrap();
        let (width, height) = (
            geometry.image_width_points(),
            geometry.image_height_points(),
        );
        let one_pixel = |amount: u8| {
            let mut values = vec![NONE; usize::try_from(width * height).unwrap()];
            values[usize::try_from(4 * width + 4).unwrap()] = amount;
            Coverage::new(width, height, values).unwrap()
        };
        let glyphs = Glyphs::new(one_pixel(FULL), one_pixel(HALF)).unwrap();
        let full = vec![sample(100, 0, 0, LEVEL_NORMAL, ALL_IN_USE); COLUMNS];
        for (samples, appearance, expected) in [
            (&[][..], Appearance::Light, [36, 138, 61, FULL]),
            (&[], Appearance::Dark, [52, 199, 89, HALF]),
            (&full, Appearance::Light, BLACK),
            (&full, Appearance::Dark, BLACK),
        ] {
            let mut pixmap = render(&history_of(COLUMNS, samples), geometry, appearance);
            pixmap
                .paint_load(&glyphs, LoadLevel::Below, appearance, area)
                .unwrap();
            assert_eq!(pixmap.pixel(4, 4), expected, "{appearance:?}");
        }
    }

    #[test]
    fn glyphs_with_no_ink_and_glyphs_of_another_size_paint_no_load() {
        let geometry = load_geometry(1);
        let area = geometry.text_areas().and_then(|areas| areas.load).unwrap();
        let full = vec![sample(100, 0, 0, LEVEL_NORMAL, ALL_IN_USE); COLUMNS];
        let plain = render(&history_of(COLUMNS, &full), geometry, Appearance::Dark);
        let mut painted = plain.clone();
        let (width, height) = (plain.width(), plain.height());
        let empty = Glyphs::bitmap(width, height, |_, _| false);
        let refused = Glyphs::bitmap(width + 1, height, |_, _| true);
        let mut paint =
            |glyphs| painted.paint_load(glyphs, LoadLevel::Above, Appearance::Dark, area);
        assert_eq!(paint(&empty), Ok(()));
        let error = SizeMismatch {
            image: (width, height),
            glyphs: (width + 1, height),
        };
        assert_eq!(paint(&refused), Err(error));
        assert_eq!(painted.bytes(), plain.bytes());
    }

    /// The text on the bar has at least the contrast that WCAG 2 accepts for a graphic,
    /// and the black text on a box has the contrast for normal text.
    #[test]
    fn the_colors_of_the_load_have_sufficient_contrast() {
        const MIN_CONTRAST_ON_THE_BAR: f64 = 3.0;
        for (level, vivid, on_light) in LOAD_COLORS {
            for (appearance, text) in [(Appearance::Light, on_light), (Appearance::Dark, vivid)] {
                assert_eq!(load_text_color(level, appearance), text, "{level:?}");
                let on_bar = contrast(shown(text, appearance), [bar(appearance); 3]);
                assert!(
                    on_bar >= MIN_CONTRAST_ON_THE_BAR,
                    "{level:?}, {appearance:?}: {on_bar:.2} to 1"
                );
                assert_eq!(load_box_color(level), vivid, "{level:?}");
                let on_box = contrast(shown(BLACK, appearance), shown(vivid, appearance));
                assert!(on_box >= MIN_CONTRAST, "{level:?}: {on_box:.2} to 1");
            }
        }
    }
}
