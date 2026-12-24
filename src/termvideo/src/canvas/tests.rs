use std::path::PathBuf;

use image::{Rgb, RgbImage};

use super::*;

/// The size of the frame of each test.
const WIDTH: u32 = 120;
const HEIGHT: u32 = 80;

/// The color of each pixel of a new frame.
const GROUND: Rgb<u8> = Rgb([10, 20, 30]);

/// The width of one column of a text of 48 px: the size of the terminal text.
const COLUMN: u32 = 23;

const fn color(red: u8, green: u8, blue: u8, alpha: u8) -> Color {
    Color {
        red,
        green,
        blue,
        alpha,
    }
}

const RED: Color = color(255, 0, 0, 255);

const fn area(x: i32, y: i32, width: u32, height: u32) -> Area {
    Area {
        x,
        y,
        width,
        height,
    }
}

/// A frame of [`WIDTH`] and [`HEIGHT`] pixels with the fixture font.
fn canvas() -> Canvas {
    let package = std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo runs the tests");
    let font = PathBuf::from(package).join("tests/fixtures/fonts/SourceCodePro-Regular.ttf");
    Canvas {
        image: RgbImage::from_pixel(WIDTH, HEIGHT, GROUND),
        fonts: FontManager::new(Some(&font)).expect("the fixture font loads"),
    }
}

/// The places of the pixels that are not [`GROUND`].
fn changed(canvas: &Canvas) -> Vec<(u32, u32)> {
    let pixels = canvas.image.enumerate_pixels();
    pixels
        .filter(|(_, _, pixel)| **pixel != GROUND)
        .map(|(x, y, _)| (x, y))
        .collect()
}

/// The first and the last column of the pixels that are not [`GROUND`].
fn changed_columns(canvas: &Canvas) -> Option<(u32, u32)> {
    let columns = || changed(canvas).into_iter().map(|(x, _)| x);
    Some((columns().min()?, columns().max()?))
}

/// The bytes of `count` pixels of `color`.
fn bytes(color: Color, count: usize) -> Vec<u8> {
    [color.red, color.green, color.blue, color.alpha].repeat(count)
}

fn style(size: f64) -> TextStyle {
    TextStyle {
        size,
        color: RED,
        bold: false,
    }
}

/// A canvas with `text` in `style` at `(x, y)`.
fn canvas_with_text(x: i32, y: i32, text: &str, style: TextStyle) -> Canvas {
    let mut canvas = canvas();
    canvas
        .draw_text(x, y, text, style)
        .expect("the text agrees with the limits");
    canvas
}

#[test]
fn a_fill_changes_each_pixel_of_its_area_and_no_other_pixel() {
    let mut canvas = canvas();
    canvas.fill(area(3, 5, 2, 1), RED);
    assert_eq!(changed(&canvas), [(3, 5), (4, 5)]);
    assert_eq!(*canvas.image.get_pixel(4, 5), Rgb([255, 0, 0]));
}

#[test]
fn a_fill_blends_its_color_with_its_alpha() {
    let mut canvas = canvas();
    canvas.fill(area(0, 0, 1, 1), color(110, 20, 0, 51));
    // 51 is one fifth of 255.
    assert_eq!(*canvas.image.get_pixel(0, 0), Rgb([30, 20, 24]));
    canvas.fill(area(1, 0, 1, 1), color(255, 255, 255, 0));
    assert_eq!(*canvas.image.get_pixel(1, 0), GROUND);
}

/// The areas start and end outside the frame, on each side.
#[test]
fn an_area_that_leaves_the_frame_changes_only_its_part_in_the_frame() {
    let corner = |x, y, width, height| {
        let mut canvas = canvas();
        canvas.fill(area(x, y, width, height), RED);
        let pixels = area(x, y, width, height).byte_count() / PIXEL_BYTES;
        let mut written = self::canvas();
        written
            .write_pixels(area(x, y, width, height), &bytes(RED, pixels))
            .expect("the bytes agree with the area");
        assert!(canvas.image == written.image);
        changed(&canvas)
    };
    assert_eq!(corner(-4, -4, 5, 5), [(0, 0)]);
    assert_eq!(corner(119, 79, 9, 9), [(119, 79)]);
    assert_eq!(corner(-2, 7, 3, 1), [(0, 7)]);
    for (x, y, width, height) in [
        (-5, 0, 5, 5),
        (120, 0, 5, 5),
        (0, 80, 5, 5),
        (0, 0, 0, 5),
        (0, 0, 5, 0),
        (i32::MIN, i32::MIN, 1, 1),
        (i32::MAX, i32::MAX, 1, 1),
    ] {
        assert_eq!(corner(x, y, width, height), [], "{x} {y} {width} {height}");
    }
}

#[test]
fn a_fill_of_the_largest_area_changes_each_pixel() {
    let mut canvas = canvas();
    canvas.fill(area(i32::MIN, i32::MIN, u32::MAX, u32::MAX), RED);
    assert_eq!(changed(&canvas).len(), (WIDTH * HEIGHT) as usize);
}

#[test]
fn the_pixels_of_an_area_come_row_by_row_and_a_pixel_outside_the_frame_is_empty() {
    let mut canvas = canvas();
    canvas.fill(area(0, 0, 1, 1), RED);
    let pixels = canvas.read_pixels(area(-1, 0, 2, 2), usize::MAX);
    assert_eq!(
        pixels,
        Some(vec![
            0, 0, 0, 0, 255, 0, 0, 255, 0, 0, 0, 0, 10, 20, 30, 255
        ])
    );
}

#[test]
fn a_write_of_the_pixels_of_a_read_changes_nothing() {
    let mut canvas = canvas_with_text(0, 0, "ab", style(48.0));
    let before = canvas.image.clone();
    let area = area(-7, -7, WIDTH, HEIGHT + 20);
    let pixels = canvas
        .read_pixels(area, usize::MAX)
        .expect("the limit is large");
    canvas
        .write_pixels(area, &pixels)
        .expect("the bytes agree with the area");
    assert!(canvas.image == before);
}

#[test]
fn a_read_of_more_bytes_than_the_limit_gives_nothing() {
    let canvas = canvas();
    let four = area(0, 0, 2, 2);
    assert_eq!(
        canvas.read_pixels(four, 16).map(|bytes| bytes.len()),
        Some(16)
    );
    assert_eq!(canvas.read_pixels(four, 15), None);
    // The full number of bytes does not fit into 64 bits.
    let largest = area(0, 0, u32::MAX, u32::MAX);
    assert_eq!(canvas.read_pixels(largest, usize::MAX - 1), None);
}

#[test]
fn a_write_puts_each_pixel_on_its_place_with_its_alpha() {
    let mut canvas = canvas();
    let pixels = [
        bytes(RED, 1),
        bytes(color(110, 20, 0, 51), 1),
        bytes(color(1, 2, 3, 255), 2),
    ];
    canvas
        .write_pixels(area(6, 7, 2, 2), &pixels.concat())
        .expect("the bytes agree with the area");
    let pixel = |x, y| *canvas.image.get_pixel(x, y);
    assert_eq!(pixel(6, 7), Rgb([255, 0, 0]));
    assert_eq!(pixel(7, 7), Rgb([30, 20, 24]));
    assert_eq!([pixel(6, 8), pixel(7, 8)], [Rgb([1, 2, 3]); 2]);
    assert_eq!(changed(&canvas).len(), 4);
}

#[test]
fn a_write_of_the_wrong_number_of_bytes_is_refused_and_changes_nothing() {
    for count in [0, 15, 17] {
        let mut canvas = canvas();
        let error = canvas
            .write_pixels(area(0, 0, 2, 2), &vec![255; count])
            .expect_err("the number of bytes is wrong")
            .to_string();
        assert!(error.contains(&format!("{count} bytes")), "{error}");
        assert!(error.contains("Give 16 bytes"), "{error}");
        assert_eq!(changed(&canvas), []);
    }
}

#[test]
fn a_text_shows_in_the_columns_of_its_characters() {
    // The 5 characters have the columns 0 to 4. The space draws nothing.
    for (text, column) in [("x", 0), (" x", 1), ("日x", 2), ("\n\u{7}x", 0)] {
        // The fixture font draws a box for `日`, thus only `x` counts.
        let canvas = canvas_with_text(0, 0, text, style(48.0));
        let (_, last) = changed_columns(&canvas).expect("the text shows");
        let start = column * COLUMN;
        assert!(
            (start + COLUMN / 2..start + COLUMN).contains(&last),
            "{text:?}: the last column is {last}"
        );
    }
}

/// An emoji sequence is one picture in some terminals, but the draw gives each of
/// its characters its own columns. The text after it must show too.
#[test]
fn a_text_after_an_emoji_sequence_shows_to_its_last_character() {
    for (text, letters) in [
        ("👨\u{200d}👩\u{200d}👧\u{200d}👦 trip", "AAAAAAAA trip"),
        ("👍🏽👍🏽 trip", "AAAAAAAA trip"),
    ] {
        let last = |text| {
            let canvas = canvas_with_text(0, 0, text, style(12.0));
            changed_columns(&canvas).expect("the text shows").1
        };
        assert_eq!(last(text), last(letters), "{text}");
    }
}

#[test]
fn the_size_of_a_text_scales_its_columns() {
    let last = |size| {
        let canvas = canvas_with_text(0, 0, "xx", style(size));
        changed_columns(&canvas).expect("the text shows").1
    };
    assert!(last(48.0).abs_diff(2 * last(24.0)) <= 2);
}

#[test]
fn a_text_that_leaves_the_frame_shows_only_its_part_in_the_frame() {
    // The full text on a frame of the same size, moved.
    let full = canvas_with_text(20, 20, "M", style(48.0));
    let left = canvas_with_text(-10, -10, "M", style(48.0));
    let moved: Vec<(u32, u32)> = changed(&full)
        .into_iter()
        .filter_map(|(x, y)| Some((x.checked_sub(30)?, y.checked_sub(30)?)))
        .collect();
    assert!(!moved.is_empty());
    assert_eq!(changed(&left), moved);

    for (x, y) in [
        (120, 0),
        (0, 80),
        (-500, 0),
        (0, -500),
        (i32::MIN, i32::MIN),
        (i32::MAX, i32::MAX),
        (i32::MAX, 0),
        (0, i32::MIN),
    ] {
        let canvas = canvas_with_text(x, y, "M日🎉", style(48.0));
        assert_eq!(changed(&canvas), [], "{x} {y}");
    }
}

/// Each glyph here adds to the row of the text in the direction of the end of the
/// range of an `i32`, thus a draw of the glyph overflows.
#[test]
fn a_text_far_above_or_below_the_frame_draws_nothing() {
    for (y, text, size) in [(i32::MIN, "█", 48.0), (i32::MAX, "g", MAX_TEXT_SIZE)] {
        let canvas = canvas_with_text(0, y, text, style(size));
        assert_eq!(changed(&canvas), [], "{y}");
    }
}

/// The pixel at the middle of a thick line has the full color, and a character
/// that covers a pixel two times does not blend it two times.
#[test]
fn a_text_blends_with_its_alpha_one_time() {
    let half = color(255, 0, 0, 128);
    for bold in [false, true] {
        let text = TextStyle {
            size: 48.0,
            color: half,
            bold,
        };
        let canvas = canvas_with_text(0, 0, "MM", text);
        let reddest = canvas.image.pixels().map(|pixel| pixel.0[0]).max();
        // 10 + (255 - 10) * 128 / 255.
        assert_eq!(reddest, Some(133), "bold {bold}");
    }
}

#[test]
fn a_bold_text_has_thicker_lines() {
    let count = |bold| {
        let text = TextStyle {
            bold,
            ..style(48.0)
        };
        changed(&canvas_with_text(0, 0, "l", text)).len()
    };
    assert!(
        count(true) > count(false),
        "{} {}",
        count(true),
        count(false)
    );
}

#[test]
fn a_text_outside_the_limits_is_refused_and_changes_nothing() {
    let long = "é".repeat(MAX_TEXT_CHARS + 1);
    let sizes = [0.0, -1.0, 1_000.5, f64::NAN, f64::INFINITY];
    let sizes = sizes.map(|size| ("x", size, "at most 1000 px"));
    for (text, size, next_step) in
        sizes
            .into_iter()
            .chain([(long.as_str(), 12.0, "at most 1000 characters")])
    {
        let mut canvas = canvas();
        let error = canvas
            .draw_text(0, 0, text, style(size))
            .expect_err("the text is outside the limits")
            .to_string();
        assert!(error.contains(next_step), "{size}: {error}");
        assert_eq!(changed(&canvas), []);
    }
    canvas_with_text(0, 0, &"é".repeat(MAX_TEXT_CHARS), style(MAX_TEXT_SIZE));
}
