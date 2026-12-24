//! The frame of an LED matrix of 64x64 pixels, with one band for each host.
//!
//! A band is what the status item shows for one host: the CPU chart on the left,
//! the memory chart on the right, and two rows of text at the top. The load of the
//! host is at the left edge of the top row, and the name of the host is in the row
//! below. [`chart`] draws the charts in the dark appearance, and the panel is black
//! where the menu bar shows through. [`font`] gives the glyphs of the two texts.
//!
//! The bands lie in a stack from the top of the panel. One band has 64 rows, each
//! of two bands has 32 rows, and each of three bands has 21 rows. The image of
//! the charts is 63 pixels wide, so the last column of the panel stays black.
//! With three bands, the last row stays black too.
//!
//! A frame of one host can be wide (`--wide`). The CPU chart is then at the top,
//! and the memory chart is below it. Each chart is as wide as the panel, so it
//! shows 62 samples and not 30, but it has 30 rows inside its frame and not 62.
//! The image is 64 pixels wide and 63 pixels high, so the last row of the panel
//! stays black. The two rows of text are over the CPU chart only.
//!
//! The drawing is pure. [`crate::ddp`] turns the bytes of a frame into packets.

use std::fmt;
use std::num::{NonZeroU16, NonZeroUsize};

use crate::chart::{self, Appearance, Geometry, Layout};
use crate::font;
use crate::history::History;
use crate::load::Load;
use crate::sample::Sample;

/// The width and the height of the panel, in pixels.
pub const PANEL_SIDE: usize = 64;

/// The number of bytes of one pixel of a frame: red, green, and blue.
const BYTES_PER_PIXEL: usize = 3;

/// The number of bytes of one row of the panel.
const ROW_BYTES: usize = PANEL_SIDE * BYTES_PER_PIXEL;

/// The number of bytes of one frame.
pub const FRAME_BYTES: usize = PANEL_SIDE * ROW_BYTES;

/// The number of columns of each of two charts side by side, thus the number of
/// samples that a band shows. Two charts of 30 columns are 63 pixels wide with
/// their frames. Two charts of 31 columns are 65 pixels wide, and the panel has
/// 64.
pub const COLUMNS: NonZeroU16 = NonZeroU16::new(30).unwrap();

/// The number of columns of each chart of a wide band. A chart of 62 columns is
/// 64 pixels wide with its frame, as wide as the panel.
const WIDE_COLUMNS: NonZeroU16 = NonZeroU16::new(62).unwrap();

/// The largest number of bands of one frame.
pub const MAX_BANDS: usize = 3;

/// The number of pixels of one point of the charts.
const SCALE: u32 = 1;

/// The geometry of a frame with one band, which uses all 64 rows.
const ONE_BAND: Geometry = band_geometry(64, COLUMNS);
/// The geometry of each of two bands.
const TWO_BANDS: Geometry = band_geometry(32, COLUMNS);
/// The geometry of each of three bands. Row 63 of the panel stays black.
const THREE_BANDS: Geometry = band_geometry(21, COLUMNS);
/// The geometry of a wide band. Two charts of 32 rows share one border, so they
/// use 63 rows, and row 63 of the panel stays black.
const WIDE_BAND: Geometry = band_geometry(32, WIDE_COLUMNS).with_layout(Layout::Wide);

/// The geometry of two charts side by side, each with `rows` rows and with
/// `columns` columns inside its frame, and with the text rows of [`font`]. The
/// compiler calls it, so a number of rows that the charts refuse does not compile.
const fn band_geometry(rows: u32, columns: NonZeroU16) -> Geometry {
    match Geometry::new(rows, columns, SCALE) {
        Ok(geometry) => geometry.with_text_line(font::LINE_HEIGHT),
        Err(_) => panic!("the charts refuse the geometry of a band"),
    }
}

/// The picture of one host.
#[derive(Debug, Clone, Copy)]
pub struct Band<'a> {
    /// The name of the host.
    pub name: &'a str,
    /// The samples of the host. The band shows the newest ones, as many as
    /// [`Bands::columns`] gives.
    pub history: &'a History<Sample>,
    /// The load of the host. With `None`, the band shows no load, and the name stays
    /// in its row.
    pub load: Option<Load>,
    /// The failure mark. A band with the mark has a red frame, and its columns
    /// stay as they are.
    pub failed: bool,
}

/// The reason that a number of bands is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BandCountError {
    /// The number of bands that the caller gave.
    pub count: usize,
}

impl fmt::Display for BandCountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the matrix shows from 1 to {MAX_BANDS} hosts, and {} is not in that range",
            self.count
        )
    }
}

impl std::error::Error for BandCountError {}

/// One item for each band of a frame, from the top: at least one item, and at
/// most [`MAX_BANDS`].
///
/// The items are the hosts of the command line first, and the pictures of a frame
/// last. [`Bands::map`] keeps the number of the items, so the check of the number
/// is in one place, and each frame has a number of bands that the panel can show.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bands<T> {
    items: Vec<T>,
    /// The geometry of each band. It comes from the constructor and from the
    /// number of the items.
    geometry: Geometry,
}

impl<T> Bands<T> {
    /// Takes the items of the bands, from the top.
    ///
    /// # Errors
    ///
    /// Returns an error when there is no item, or when there are more than
    /// [`MAX_BANDS`].
    pub fn new(items: Vec<T>) -> Result<Bands<T>, BandCountError> {
        let geometry = match items.len() {
            1 => ONE_BAND,
            2 => TWO_BANDS,
            3 => THREE_BANDS,
            count => return Err(BandCountError { count }),
        };
        Ok(Bands { items, geometry })
    }

    /// Takes the item of the one band of a wide frame: the CPU chart is above the
    /// memory chart, and each chart is as wide as the panel.
    #[must_use]
    pub fn wide(item: T) -> Bands<T> {
        Bands {
            items: vec![item],
            geometry: WIDE_BAND,
        }
    }

    /// The number of columns of each chart of a band, thus the number of samples
    /// that a band shows. The history of each host must hold that number.
    #[must_use]
    pub fn columns(&self) -> NonZeroUsize {
        self.geometry.columns()
    }

    /// Makes one item from each item, in the same order.
    #[must_use]
    pub fn map<'a, U>(&'a self, make: impl FnMut(&'a T) -> U) -> Bands<U> {
        Bands {
            items: self.items.iter().map(make).collect(),
            geometry: self.geometry,
        }
    }

    /// Gives the items from the top.
    pub fn iter(&self) -> std::slice::Iter<'_, T> {
        self.items.iter()
    }

    /// Gives the items from the top, and lets the caller change them.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, T> {
        self.items.iter_mut()
    }
}

impl<'a, T> IntoIterator for &'a Bands<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut Bands<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// The pixels of the panel: red, green, and blue for each pixel, row by row from
/// the top left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Frame(Vec<u8>);

impl Frame {
    /// Draws the bands.
    #[must_use]
    pub fn draw(bands: &Bands<Band<'_>>) -> Frame {
        let mut rgb = vec![0; FRAME_BYTES];
        let rows = usize::try_from(bands.geometry.image_height_points()).unwrap_or(PANEL_SIDE);
        // The rows below the last band stay black.
        for (band, area) in bands.iter().zip(rgb.chunks_mut(rows * ROW_BYTES)) {
            draw_band(band, bands.geometry, area);
        }
        Frame(rgb)
    }

    /// The bytes of the frame. There are always [`FRAME_BYTES`] of them.
    #[must_use]
    pub fn rgb(&self) -> &[u8] {
        &self.0
    }
}

/// Draws one band into the rows of the panel that `area` holds.
///
/// The multiplication of each color by its alpha gives the color on black. Where
/// the image is narrower than the panel, the last column stays black.
fn draw_band(band: &Band<'_>, geometry: Geometry, area: &mut [u8]) {
    let frame = if band.failed {
        chart::CRITICAL
    } else {
        Appearance::Dark.frame()
    };
    let mut image = chart::render_with_frame(band.history, geometry, frame);
    if let Some(areas) = geometry.text_areas() {
        let (width, height) = (image.width(), image.height());
        // The glyphs take their size from the image, so the image never refuses
        // them.
        let name = font::glyphs(band.name, width, height, areas.name);
        let _ = image.paint_label(&name, Appearance::Dark);
        if let Some((load, area)) = band.load.zip(areas.load) {
            let text = font::glyphs(&load.to_string(), width, height, area);
            let _ = image.paint_load(&text, load.level(), Appearance::Dark, area);
        }
    }

    let on_black = image.premultiplied_bytes();
    let width = usize::try_from(image.width()).unwrap_or(PANEL_SIDE);
    let rows = on_black.as_chunks().0.chunks(width);
    for (source, target) in rows.zip(area.chunks_mut(ROW_BYTES)) {
        for (&[red, green, blue, _], pixel) in source.iter().zip(target.as_chunks_mut().0) {
            *pixel = [red, green, blue];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chart::{Alignment, Layout, Pixmap, Rgba, TextArea, CRITICAL};
    use crate::cpu::{CpuShare, Ticks};
    use crate::pressure::Pressure;
    use std::collections::BTreeSet;
    use std::num::NonZeroU32;

    /// The heights of the bands of 1, 2, and 3 hosts.
    const HEIGHTS: [(usize, u32); 3] = [(1, 64), (2, 32), (3, 21)];
    /// The width of the image of one band.
    const IMAGE_WIDTH: u32 = 63;
    /// A color of the panel.
    type Rgb = [u8; 3];
    /// A pixel of the panel that shows nothing.
    const BLACK: Rgb = [0, 0, 0];

    /// The number of samples that a wide band shows.
    const WIDE_SAMPLES: u32 = 62;

    /// A history of `count` samples that are all different. `seed` makes the
    /// histories of two hosts different. The history can hold the samples of a
    /// wide band.
    fn history(seed: u32, count: u32) -> History<Sample> {
        let mut history = History::new(NonZeroUsize::new(62).unwrap());
        for step in 0..count {
            let user = (step * 7 + seed * 13) % 60;
            let system = (step * 3 + seed * 5) % 40;
            let ticks = Ticks {
                user,
                system,
                idle: 100 - user - system,
                nice: 0,
            };
            let free = i32::try_from((step * 11 + seed * 17) % 100).unwrap();
            let level = [1, 2, 4][usize::try_from(step % 3).unwrap()];
            history.push(Sample {
                cpu: CpuShare::between(Ticks::default(), ticks),
                pressure: Pressure::from_raw(level, free),
                load: None,
            });
        }
        history
    }

    fn pixel(frame: &Frame, x: usize, y: usize) -> Rgb {
        let start = (y * PANEL_SIDE + x) * 3;
        frame.rgb()[start..start + 3].try_into().unwrap()
    }

    /// The color of `color` on a black panel.
    fn on_black([red, green, blue, alpha]: Rgba) -> Rgb {
        [red, green, blue].map(|channel| {
            let share = f64::from(channel) * f64::from(alpha) / 255.0;
            (0..=u8::MAX)
                .find(|value| (f64::from(*value) - share).abs() <= 0.5)
                .unwrap()
        })
    }

    /// The charts that `chart::render` draws for a band of `height` rows.
    fn charts(history: &History<Sample>, height: u32) -> Pixmap {
        let geometry = Geometry::new(height, NonZeroU16::new(30).unwrap(), 1).unwrap();
        chart::render(history, geometry, Appearance::Dark)
    }

    /// Asserts that the panel is black outside of `count` bands of `height`
    /// rows, and that each pixel of each band is the one that `expected` gives
    /// for the band, the column, and the row in the band.
    fn assert_frame(
        frame: &Frame,
        count: usize,
        height: u32,
        expected: impl Fn(usize, u32, u32) -> Rgb,
    ) {
        assert_eq!(frame.rgb().len(), 64 * 64 * 3);
        let height = usize::try_from(height).unwrap();
        for y in 0..64 {
            for x in 0..64 {
                let (band, row) = (y / height, y % height);
                let color = if band < count && x < 63 {
                    let x = u32::try_from(x).unwrap();
                    expected(band, x, u32::try_from(row).unwrap())
                } else {
                    BLACK
                };
                assert_eq!(pixel(frame, x, y), color, "{count} bands, ({x}, {y})");
            }
        }
    }

    /// A band with no name is the image of the menu bar on black. The column
    /// and the row that no band uses are black.
    #[test]
    fn each_band_is_the_image_of_the_charts_on_black() {
        for (count, height) in HEIGHTS {
            let histories: Vec<_> = (0..3).map(|seed| history(seed, 30)).collect();
            let bands = histories.iter().take(count).map(|history| Band {
                name: "",
                history,
                load: None,
                failed: false,
            });
            let frame = Frame::draw(&Bands::new(bands.collect()).unwrap());
            let images: Vec<_> = histories.iter().map(|h| charts(h, height)).collect();
            assert_frame(&frame, count, height, |band, x, y| {
                on_black(images[band].pixel(x, y))
            });
        }
    }

    #[test]
    fn a_band_with_no_sample_shows_two_empty_charts() {
        let empty = history(0, 0);
        let band = Band {
            name: "",
            history: &empty,
            load: None,
            failed: false,
        };
        let frame = Frame::draw(&Bands::new(vec![band]).unwrap());
        // White at 85% on black.
        let line = [217; 3];
        assert_frame(&frame, 1, 64, |_, x, y| {
            let on_frame = [0, 31, 62].contains(&x) || [0, 63].contains(&y);
            if on_frame {
                line
            } else {
                BLACK
            }
        });
    }

    /// The failure mark of one band changes the frame of that band only.
    #[test]
    fn a_band_with_the_failure_mark_has_a_red_frame_and_the_same_columns() {
        let [red, green, blue, _] = CRITICAL;
        for (count, height) in HEIGHTS {
            let histories: Vec<_> = (0..3).map(|seed| history(seed, 30)).collect();
            for failed in 0..count {
                let bands = histories.iter().take(count).enumerate();
                let bands = bands.map(|(index, history)| Band {
                    name: "",
                    history,
                    load: None,
                    failed: index == failed,
                });
                let frame = Frame::draw(&Bands::new(bands.collect()).unwrap());
                let images: Vec<_> = histories.iter().map(|h| charts(h, height)).collect();
                assert_frame(&frame, count, height, |band, x, y| {
                    let on_frame = [0, 31, 62].contains(&x) || [0, height - 1].contains(&y);
                    if band == failed && on_frame {
                        [red, green, blue]
                    } else {
                        on_black(images[band].pixel(x, y))
                    }
                });
            }
        }
    }

    /// Each band has its own name, in the second row of text below its top frame.
    #[test]
    fn each_band_shows_its_name_over_its_charts() {
        const NAMES: [&str; 3] = ["M4-Pro-Mac-Mini", "m1-ts", "tim@studio.example.com"];
        for (count, height) in HEIGHTS {
            let histories: Vec<_> = (0..3).map(|seed| history(seed, 30)).collect();
            let bands = histories.iter().zip(NAMES).take(count);
            let bands = bands.map(|(history, name)| Band {
                name,
                history,
                load: None,
                failed: false,
            });
            let frame = Frame::draw(&Bands::new(bands.collect()).unwrap());
            let images: Vec<_> = histories
                .iter()
                .zip(NAMES)
                .map(|(history, name)| {
                    let plain = charts(history, height);
                    let mut named = plain.clone();
                    let area = TextArea {
                        left: 1,
                        top: 8,
                        width: 61,
                        height: 7,
                        alignment: Alignment::Center,
                    };
                    let glyphs = font::glyphs(name, IMAGE_WIDTH, height, area);
                    named.paint_label(&glyphs, Appearance::Dark).unwrap();
                    assert_ne!(named.bytes(), plain.bytes(), "{name} has no ink");
                    named
                })
                .collect();
            assert_frame(&frame, count, height, |band, x, y| {
                on_black(images[band].pixel(x, y))
            });
        }
    }

    /// The frame of one wide band.
    fn wide_frame(name: &str, history: &History<Sample>, failed: bool) -> Frame {
        Frame::draw(&Bands::wide(Band {
            name,
            history,
            load: None,
            failed,
        }))
    }

    /// Asserts that the last row of the panel is black, and that each other pixel
    /// is the one that `expected` gives for the column and the row.
    fn assert_wide_frame(frame: &Frame, expected: impl Fn(usize, usize) -> Rgb) {
        assert_eq!(frame.rgb().len(), 64 * 64 * 3);
        for y in 0..64 {
            for x in 0..64 {
                let color = if y < 63 { expected(x, y) } else { BLACK };
                assert_eq!(pixel(frame, x, y), color, "({x}, {y})");
            }
        }
    }

    /// Whether a pixel of a wide band is on a border of a chart.
    fn on_wide_border(x: usize, y: usize) -> bool {
        [0, 63].contains(&x) || [0, 31, 62].contains(&y)
    }

    #[test]
    fn a_wide_band_is_the_wide_image_of_the_charts_on_black() {
        let history = history(0, WIDE_SAMPLES);
        let geometry = Geometry::new(32, NonZeroU16::new(62).unwrap(), 1).unwrap();
        let geometry = geometry.with_layout(Layout::Wide);
        let image = chart::render(&history, geometry, Appearance::Dark);
        assert_wide_frame(&wide_frame("", &history, false), |x, y| {
            let [x, y] = [x, y].map(|side| u32::try_from(side).unwrap());
            on_black(image.pixel(x, y))
        });
    }

    #[test]
    fn a_wide_band_with_no_sample_shows_two_empty_charts_one_above_the_other() {
        // White at 85% on black.
        let line = [217; 3];
        assert_wide_frame(&wide_frame("", &history(0, 0), false), |x, y| {
            if on_wide_border(x, y) {
                line
            } else {
                BLACK
            }
        });
    }

    /// The columns and the rows of the pixels that are different in two frames.
    fn differences(one: &Frame, other: &Frame) -> Vec<(usize, usize)> {
        (0..64)
            .flat_map(|y| (0..64).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(one, x, y) != pixel(other, x, y))
            .collect()
    }

    #[test]
    fn a_wide_band_with_one_sample_has_ink_only_in_the_column_62() {
        let empty = wide_frame("", &history(1, 0), false);
        let ink = differences(&wide_frame("", &history(1, 1), false), &empty);
        assert!(ink.iter().all(|&(x, _)| x == 62), "{ink:?}");
        // The sample has a busy CPU and memory in use, so each chart has a column
        // that stands on its bottom border.
        assert!(ink.contains(&(62, 30)), "no CPU column: {ink:?}");
        assert!(ink.contains(&(62, 61)), "no memory column: {ink:?}");
    }

    #[test]
    fn a_wide_band_with_the_failure_mark_has_red_borders_and_the_same_columns() {
        let [red, green, blue, _] = CRITICAL;
        let history = history(2, WIDE_SAMPLES);
        let plain = wide_frame("", &history, false);
        assert_wide_frame(&wide_frame("", &history, true), |x, y| {
            if on_wide_border(x, y) {
                [red, green, blue]
            } else {
                pixel(&plain, x, y)
            }
        });
    }

    /// The name is only in the interior of the CPU chart, over empty charts and
    /// over full ones.
    #[test]
    fn the_name_of_a_wide_band_changes_no_pixel_of_the_memory_chart() {
        for samples in [0, WIDE_SAMPLES] {
            let history = history(3, samples);
            let plain = wide_frame("", &history, false);
            for name in ["m1-ts", "M4-Pro-Mac-Mini", "M4-Pro-Mac-Mini2"] {
                let ink = differences(&wide_frame(name, &history, false), &plain);
                assert!(!ink.is_empty(), "{name} has no ink");
                for (x, y) in ink {
                    let inside = (1..=62).contains(&x) && (1..=30).contains(&y);
                    assert!(inside, "{name}, {samples} samples: ({x}, {y})");
                }
            }
        }
    }

    /// A layout of the panel: its bands with one item each, the height of a band, and
    /// the number of columns of the CPU chart.
    type PanelLayout = (Bands<()>, usize, usize);

    /// The layouts of the panel: 1, 2, and 3 bands, and the wide band.
    fn panel_layouts() -> [PanelLayout; 4] {
        let bands = |count| Bands::new(vec![(); count]).unwrap();
        [
            (bands(1), 64, 30),
            (bands(2), 32, 30),
            (bands(3), 21, 30),
            (Bands::wide(()), 63, 62),
        ]
    }

    /// The frame of `layout` whose bands all show the same host.
    fn same_bands(
        layout: &Bands<()>,
        name: &str,
        history: &History<Sample>,
        load: Option<Load>,
    ) -> Frame {
        Frame::draw(&layout.map(|()| Band {
            name,
            history,
            load,
            failed: false,
        }))
    }

    fn load(average: f64, cores: u32) -> Load {
        Load::new(average, NonZeroU32::new(cores).unwrap()).unwrap()
    }

    /// The samples of a host whose user processes use all of the CPU.
    fn full_cpu() -> History<Sample> {
        let mut history = History::new(NonZeroUsize::new(62).unwrap());
        let ticks = Ticks {
            user: 100,
            ..Ticks::default()
        };
        for _ in 0..WIDE_SAMPLES {
            history.push(Sample {
                cpu: CpuShare::between(Ticks::default(), ticks),
                pressure: Pressure::from_raw(1, 50),
                load: None,
            });
        }
        history
    }

    /// The row 0 of a band is its frame. The load has the rows 1 to 7 and the name has
    /// the rows 8 to 14, with an empty first and last row in each one. The two texts
    /// change no pixel that the other text changes.
    #[test]
    fn each_layout_shows_the_load_in_the_top_row_and_the_name_in_the_row_below() {
        for (layout, height, columns) in panel_layouts() {
            for history in [history(0, 0), full_cpu()] {
                let plain = same_bands(&layout, "", &history, None);
                let ink = |name, load| -> BTreeSet<_> {
                    let frame = same_bands(&layout, name, &history, load);
                    differences(&frame, &plain).into_iter().collect()
                };
                for average in [3.42, 12345.67] {
                    let load = Some(load(average, 20_000));
                    let only_load = ink("", load);
                    let only_name = ink("M4-Pro-Mac-Mini", None);
                    for &(x, y) in &only_load {
                        let inside = (1..=columns).contains(&x) && (1..=7).contains(&(y % height));
                        assert!(inside, "{average}, {columns} columns: load at ({x}, {y})");
                    }
                    for &(x, y) in &only_name {
                        let inside = (1..=62).contains(&x) && (9..=13).contains(&(y % height));
                        assert!(inside, "{columns} columns: name at ({x}, {y})");
                    }
                    for band in 0..layout.iter().count() {
                        // The bottom left corner of a `1` or a `3`, and the top left
                        // corner of an `M`.
                        let top = band * height;
                        assert!(only_load.contains(&(2, top + 6)), "no load in {band}");
                        assert!(only_name.contains(&(2, top + 9)), "no name in {band}");
                    }
                    let both: BTreeSet<_> = only_load.union(&only_name).copied().collect();
                    assert_eq!(ink("M4-Pro-Mac-Mini", load), both);
                }
            }
        }
    }

    /// The shape of `3.90` in the font, from its top row.
    const LOAD_ART: [&str; 5] = [
        "###.....###.###",
        "..#.....#.#.#.#",
        "###.....###.#.#",
        "..#.......#.#.#",
        "###..#..###.###",
    ];

    /// The pixels of a band around the text `3.90`: the text with a margin of one
    /// pixel. `ink` is the color of the text, and `other` is the color around it.
    fn assert_load(frame: &Frame, top: usize, ink: Rgb, other: Rgb) {
        for y in 0..LOAD_ART.len() + 2 {
            for x in 0..LOAD_ART[0].len() + 2 {
                let has_ink = y
                    .checked_sub(1)
                    .zip(x.checked_sub(1))
                    .and_then(|(row, column)| LOAD_ART.get(row)?.as_bytes().get(column))
                    .is_some_and(|mark| *mark == b'#');
                let expected = if has_ink { ink } else { other };
                let (x, y) = (1 + x, top + 1 + y);
                assert_eq!(pixel(frame, x, y), expected, "({x}, {y})");
            }
        }
    }

    /// The three hosts have the same load and different numbers of cores, so each band
    /// has its own color.
    #[test]
    fn the_load_of_each_band_has_the_color_of_the_cores_of_its_own_host() {
        const COLORS: [(u32, Rgb); 3] =
            [(2, [255, 59, 48]), (4, [255, 204, 0]), (64, [52, 199, 89])];
        for (cpu, on_columns) in [(history(0, 0), false), (full_cpu(), true)] {
            let bands = COLORS.map(|(cores, _)| Band {
                name: "m1-ts",
                history: &cpu,
                load: Some(load(3.90, cores)),
                failed: false,
            });
            let frame = Frame::draw(&Bands::new(bands.to_vec()).unwrap());
            for (band, (_, color)) in COLORS.into_iter().enumerate() {
                let (ink, other) = if on_columns {
                    (BLACK, color)
                } else {
                    (color, BLACK)
                };
                assert_load(&frame, band * 21, ink, other);
            }
        }
    }

    #[test]
    fn a_frame_has_from_1_to_3_bands() {
        let empty = history(0, 0);
        let band = Band {
            name: "m1-ts",
            history: &empty,
            load: None,
            failed: false,
        };
        for count in [0, 4, 5] {
            let refused = Bands::new(vec![band; count]);
            assert_eq!(refused.err(), Some(BandCountError { count }));
        }
        for count in 1..=3 {
            assert!(Bands::new(vec![band; count]).is_ok(), "{count} bands");
        }
        let message = BandCountError { count: 4 }.to_string();
        assert!(message.contains("from 1 to 3 hosts"), "{message}");
        assert!(message.contains("4 is not"), "{message}");
    }
}
