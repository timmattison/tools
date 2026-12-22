//! The tests of the terminal in the frames of `beta export video`.

use image::{Rgb, RgbImage};
use serde_json::json;

use crate::support::{export_frames, CELL_HEIGHT, CELL_WIDTH, MARGIN};

/// The background of the theme `dracula`.
const BACKGROUND: Rgb<u8> = Rgb([40, 42, 54]);

/// The sequence that hides the cursor.
const HIDE_CURSOR: &str = "\u{1b}[?25l";

/// The one frame of a terminal of 12 columns and 4 rows that got `output`.
fn frame_of(output: &str) -> RgbImage {
    let recording = json!({
        "version": 2, "width": 12, "height": 4, "timestamp": 0.0, "duration": 0.5,
        "command": "sh", "title": "video", "env": {},
        "events": [{"time": 0.0, "type": "o", "data": output}],
    });
    let mut frames = export_frames(&recording, "out.mp4", &["--fps", "1"]);
    assert_eq!(frames.len(), 1, "0.5 s at 1 frame each second is one frame");
    frames.remove(0)
}

/// The smallest box that holds each pixel that is not the background, as
/// `(left, top, right, bottom)`. The right and the bottom are not in the box.
fn painted_box(frame: &RgbImage) -> (u32, u32, u32, u32) {
    let painted: Vec<(u32, u32)> = frame
        .enumerate_pixels()
        .filter(|(_, _, pixel)| **pixel != BACKGROUND)
        .map(|(x, y, _)| (x, y))
        .collect();
    assert!(!painted.is_empty(), "the frame holds no painted pixel");
    (
        painted.iter().map(|p| p.0).min().unwrap(),
        painted.iter().map(|p| p.1).min().unwrap(),
        painted.iter().map(|p| p.0).max().unwrap() + 1,
        painted.iter().map(|p| p.1).max().unwrap() + 1,
    )
}

#[test]
fn a_character_is_inside_the_row_that_holds_it() {
    // Row 1, column 2. The `g` and the `|` go below the baseline, and the
    // `|` and the `É` go high above it.
    let frame = frame_of(&format!("{HIDE_CURSOR}\r\n  g|É"));
    let (left, top, right, bottom) = painted_box(&frame);
    let row_top = MARGIN + CELL_HEIGHT;
    assert!(
        top >= row_top && bottom <= row_top + CELL_HEIGHT,
        "the text is in the pixel rows {top}..{bottom}, and its row is {row_top}..{}",
        row_top + CELL_HEIGHT
    );
    let text_left = MARGIN + 2 * CELL_WIDTH;
    assert!(
        left >= text_left && right <= text_left + 3 * CELL_WIDTH,
        "the text is in the pixel columns {left}..{right}, and its cells are {text_left}..{}",
        text_left + 3 * CELL_WIDTH
    );
}

#[test]
fn the_block_cursor_fills_its_cell() {
    // The cursor is on row 1, column 2, and the frame holds no character.
    let frame = frame_of("\r\n  ");
    let left = MARGIN + 2 * CELL_WIDTH;
    let top = MARGIN + CELL_HEIGHT;
    assert_eq!(
        painted_box(&frame),
        (left, top, left + CELL_WIDTH, top + CELL_HEIGHT)
    );
}

#[test]
fn a_character_under_the_cursor_shows_inside_the_cursor() {
    // The cursor goes back onto the `g`, thus the `g` has the background color.
    let frame = frame_of("g\u{8}");
    let cell_pixels = CELL_WIDTH * CELL_HEIGHT;
    let mut inverted = 0;
    for y in MARGIN..MARGIN + CELL_HEIGHT {
        for x in MARGIN..MARGIN + CELL_WIDTH {
            if *frame.get_pixel(x, y) == BACKGROUND {
                inverted += 1;
            }
        }
    }
    assert!(
        inverted > 50 && inverted < cell_pixels / 2,
        "{inverted} of the {cell_pixels} pixels of the cursor show the character"
    );
    assert_eq!(
        painted_box(&frame),
        (MARGIN, MARGIN, MARGIN + CELL_WIDTH, MARGIN + CELL_HEIGHT),
        "the character has no pixel outside the cursor"
    );
}
