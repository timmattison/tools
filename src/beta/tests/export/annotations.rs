//! The tests of the annotations in the frames of `beta export video`.

use image::{Rgb, RgbImage};
use serde_json::{json, Value};

use crate::support::{export_frames, CELL_HEIGHT, CELL_WIDTH, MARGIN};

/// The background color of each annotation of these tests.
const YELLOW: Rgb<u8> = Rgb([0xff, 0xd7, 0x5f]);

/// The background of the theme `dracula`.
const BACKGROUND: Rgb<u8> = Rgb([40, 42, 54]);

/// The number of columns of the terminal of each recording.
const COLUMNS: u32 = 20;

/// The number of rows of the terminal of each recording.
const ROWS: u32 = 6;

/// A recording of 4 s with `annotations` and some text on its first row.
fn recording(annotations: &[Value]) -> Value {
    json!({
        "version": 2, "width": COLUMNS, "height": ROWS, "timestamp": 0.0, "duration": 4.0,
        "command": "sh", "title": "annotations", "env": {},
        "events": [{"time": 0.0, "type": "o", "data": "$ ls"}],
        "annotations": annotations,
    })
}

/// The position of an overlay annotation.
fn overlay(row: u32, column: u32) -> Value {
    json!({"kind": "overlay", "row": row, "column": column})
}

/// A yellow annotation with dark text, square corners, and no fade.
fn note(start: f64, duration: f64, text: &str, position: &Value) -> Value {
    json!({
        "start": start, "duration": duration, "text": text, "position": position,
        "style": {
            "background": "#ffd75f", "foreground": "#1e1e1e",
            "font_scale": 1.0, "corner_radius": 0.0,
        },
        "transition": {"kind": "instant"},
    })
}

/// The frames of `recording` at 0 s, 1 s, 2 s, and 3 s.
fn frames_of(recording: &Value) -> Vec<RgbImage> {
    let frames = export_frames(recording, "out.mp4", &["--fps", "1"]);
    assert_eq!(frames.len(), 4, "4 s at 1 frame each second is 4 frames");
    frames
}

/// The top-left pixel of the cell at `row` and `column`, with no band above.
fn cell_corner(row: u32, column: u32) -> (u32, u32) {
    (MARGIN + column * CELL_WIDTH, MARGIN + row * CELL_HEIGHT)
}

/// The color of the pixel at `(x, y)`.
fn pixel(frame: &RgbImage, (x, y): (u32, u32)) -> Rgb<u8> {
    *frame.get_pixel(x, y)
}

#[test]
fn an_overlay_annotation_shows_on_its_cell_only_during_its_time() {
    // The annotation shows from 1 s to 3 s.
    let frames = frames_of(&recording(&[note(1.0, 2.0, "Hi", &overlay(2, 5))]));
    let corner = cell_corner(2, 5);
    let colors: Vec<Rgb<u8>> = frames.iter().map(|frame| pixel(frame, corner)).collect();
    assert_eq!(colors, [BACKGROUND, YELLOW, YELLOW, BACKGROUND]);

    // The top-left corner of the box is on the corner of the cell.
    assert_eq!(pixel(&frames[1], (corner.0 - 1, corner.1)), BACKGROUND);
    assert_eq!(pixel(&frames[1], (corner.0, corner.1 - 1)), BACKGROUND);
}

#[test]
fn a_frame_outside_the_time_of_each_annotation_does_not_change() {
    let plain = frames_of(&recording(&[]));
    let annotated = frames_of(&recording(&[note(1.0, 2.0, "Hi", &overlay(0, 0))]));
    let same: Vec<bool> = plain.iter().zip(&annotated).map(|(a, b)| a == b).collect();
    assert_eq!(same, [true, false, false, true]);
}
