//! The tests of the annotations in the frames of `beta export video`.

use image::{Rgb, RgbImage};
use serde_json::{json, Value};

use crate::support::{
    export, export_frames, BACKGROUND, CELL_HEIGHT, CELL_WIDTH, HIDE_CURSOR, MARGIN, THEME_TEXT,
};

/// The background color of each annotation of these tests.
const YELLOW: Rgb<u8> = Rgb([0xff, 0xd7, 0x5f]);

/// The text color of each annotation of these tests.
const DARK: Rgb<u8> = Rgb([0x1e, 0x1e, 0x1e]);

/// The background color of an annotation that is beside a yellow one.
const BLUE: Rgb<u8> = Rgb([0, 0, 255]);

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

/// Decision D-863-1: only the web export draws a highlight.
#[test]
fn a_video_does_not_draw_a_highlight_and_draws_the_text_beside_it() {
    let highlight = |region: Value| {
        json!({
            "start": 0.0, "duration": 4.0, "highlight": region,
            "transition": {"kind": "instant"},
        })
    };
    let text = note(1.0, 2.0, "Hi", &overlay(2, 5));
    let highlights = [
        highlight(json!({"kind": "rows", "first_row": 1, "last_row": 2})),
        highlight(json!({
            "kind": "box", "first_row": 0, "last_row": 0, "first_column": 0, "last_column": 3,
            "color": "#ff5555",
        })),
        highlight(json!({
            "kind": "arrow", "row": 0, "column": 4, "direction": "left", "color": "#ffd75f",
        })),
        text.clone(),
    ];
    assert!(frames_of(&recording(&highlights)) == frames_of(&recording(&[text])));
}

/// `annotation` with a fade of `seconds` at each end.
fn with_fade(mut annotation: Value, seconds: f64) -> Value {
    annotation["transition"] = json!({"kind": "fade", "seconds": seconds});
    annotation
}

/// The color of `YELLOW` over `BACKGROUND` at `opacity`.
fn yellow_at(opacity: f64) -> [f64; 3] {
    [0, 1, 2].map(|channel| {
        f64::from(YELLOW.0[channel]) * opacity + f64::from(BACKGROUND.0[channel]) * (1.0 - opacity)
    })
}

/// Asserts that a fade of `fade` seconds on an annotation from 1 s for
/// `duration` seconds shows with each opacity of `expected` at its time.
fn assert_fade(duration: f64, fade: f64, expected: &[(f64, f64)]) {
    let note = with_fade(note(1.0, duration, "Hi", &overlay(2, 5)), fade);
    let frames = export_frames(&recording(&[note]), "out.mp4", &["--fps", "4"]);
    for &(time, opacity) in expected {
        let index = (0..frames.len())
            .find(|index| (*index as f64 / 4.0 - time).abs() < 1e-9)
            .expect("a frame at the time");
        let actual = pixel(&frames[index], cell_corner(2, 5));
        for (actual, expected) in actual.0.into_iter().zip(yellow_at(opacity)) {
            assert!(
                (f64::from(actual) - expected).abs() <= 1.0,
                "at {time} s the pixel is {actual:?}, and opacity {opacity} gives {expected}"
            );
        }
    }
}

#[test]
fn a_fade_annotation_fades_in_after_its_start_and_out_before_its_end() {
    assert_fade(
        2.0,
        0.5,
        &[
            (0.75, 0.0),
            (1.0, 0.0),
            (1.25, 0.5),
            (1.5, 1.0),
            (2.5, 1.0),
            (2.75, 0.5),
            (3.0, 0.0),
        ],
    );
}

#[test]
fn a_fade_lasts_at_most_half_the_duration_of_the_annotation() {
    // Decision H-163-4: a fade of 5 s on an annotation of 1 s lasts 0.5 s.
    assert_fade(
        1.0,
        5.0,
        &[(1.0, 0.0), (1.25, 0.5), (1.5, 1.0), (1.75, 0.5), (2.0, 0.0)],
    );
}

#[test]
fn a_fade_that_is_not_above_0_shows_the_annotation_at_once() {
    for seconds in [0.0, -1.0] {
        let expected = [(0.75, 0.0), (1.0, 1.0), (2.0, 1.0), (2.75, 1.0), (3.0, 0.0)];
        assert_fade(2.0, seconds, &expected);
    }
}

/// The space above and below the box of a band.
const BAND_GAP: u32 = 20;

/// The height of a box with `lines` lines of text at the terminal text size:
/// the lines, and a padding of 0.2 of the text size of 48 px at each end.
fn box_height(lines: u32) -> u32 {
    lines * CELL_HEIGHT + 19
}

/// The position of an annotation above the terminal.
fn above() -> Value {
    json!({"kind": "above"})
}

/// The position of an annotation below the terminal.
fn below() -> Value {
    json!({"kind": "below"})
}

/// The smallest box that holds each pixel of `frame` with `color`, as
/// `(left, top, right, bottom)`. The right and the bottom are not in the box.
fn color_box(frame: &RgbImage, color: Rgb<u8>) -> Option<(u32, u32, u32, u32)> {
    let matches = || {
        frame
            .enumerate_pixels()
            .filter(|(_, _, pixel)| **pixel == color)
    };
    Some((
        matches().map(|(x, _, _)| x).min()?,
        matches().map(|(_, y, _)| y).min()?,
        matches().map(|(x, _, _)| x).max()? + 1,
        matches().map(|(_, y, _)| y).max()? + 1,
    ))
}

/// The smallest box that holds each yellow pixel of `frame`.
fn yellow_box(frame: &RgbImage) -> Option<(u32, u32, u32, u32)> {
    color_box(frame, YELLOW)
}

/// The part of `frame` that holds the terminal, when the terminal starts at
/// the pixel row `top`.
fn terminal_part(frame: &RgbImage, top: u32) -> RgbImage {
    let (width, height) = (COLUMNS * CELL_WIDTH, ROWS * CELL_HEIGHT);
    image::imageops::crop_imm(frame, MARGIN, top, width, height).to_image()
}

#[test]
fn an_annotation_above_the_terminal_goes_into_a_band_over_it() {
    let plain = &frames_of(&recording(&[]))[1];
    let frames = frames_of(&recording(&[note(1.0, 2.0, "Hello", &above())]));
    let band = box_height(1) + 2 * BAND_GAP;

    assert_eq!(frames[1].width(), plain.width());
    assert_eq!(frames[1].height(), plain.height() + band);
    let shown: Vec<bool> = frames.iter().map(|f| yellow_box(f).is_some()).collect();
    assert_eq!(shown, [false, true, true, false]);

    let (left, top, right, bottom) = yellow_box(&frames[1]).expect("the box shows");
    assert_eq!(top, MARGIN + BAND_GAP);
    assert_eq!(bottom, top + box_height(1));
    // The box is in the middle of the terminal.
    let middle = MARGIN + COLUMNS * CELL_WIDTH / 2;
    assert!(
        (left + right).abs_diff(2 * middle) <= 2,
        "the box is in the columns {left}..{right}, and the middle is {middle}"
    );
    // The terminal moves down by the height of the band, and does not change.
    assert_eq!(
        terminal_part(&frames[1], MARGIN + band),
        terminal_part(plain, MARGIN)
    );
}

#[test]
fn an_annotation_below_the_terminal_goes_into_a_band_under_it() {
    let plain = &frames_of(&recording(&[]))[1];
    let frames = frames_of(&recording(&[note(1.0, 2.0, "Hello", &below())]));

    assert_eq!(
        frames[1].dimensions(),
        (plain.width(), plain.height() + box_height(1) + 2 * BAND_GAP)
    );
    let shown: Vec<bool> = frames.iter().map(|f| yellow_box(f).is_some()).collect();
    assert_eq!(shown, [false, true, true, false]);

    let (_, top, _, bottom) = yellow_box(&frames[1]).expect("the box shows");
    assert_eq!(top, MARGIN + ROWS * CELL_HEIGHT + BAND_GAP);
    assert_eq!(bottom, top + box_height(1));
    assert_eq!(
        terminal_part(&frames[1], MARGIN),
        terminal_part(plain, MARGIN)
    );
}

#[test]
fn a_band_keeps_the_height_of_its_tallest_annotation() {
    let plain = &frames_of(&recording(&[]))[0];
    let frames = frames_of(&recording(&[
        note(0.0, 1.0, "One", &below()),
        note(2.0, 1.0, "One\nTwo\nThree", &below()),
    ]));
    let height = plain.height() + box_height(3) + 2 * BAND_GAP;
    assert!(frames.iter().all(|frame| frame.height() == height));

    // Like the web export, each box of a band is as tall as the band.
    let rows = |frame: &RgbImage| yellow_box(frame).map(|(_, top, _, bottom)| (top, bottom));
    let top = MARGIN + ROWS * CELL_HEIGHT + BAND_GAP;
    let expected = Some((top, top + box_height(3)));
    assert_eq!(rows(&frames[0]), expected);
    assert_eq!(rows(&frames[1]), None);
    assert_eq!(rows(&frames[2]), expected);
}

#[test]
fn a_band_above_and_a_band_below_have_their_own_heights() {
    let plain = &frames_of(&recording(&[]))[1];
    let lower = with_style(note(1.0, 1.0, "1\n2", &below()), "background", "#0000ff");
    let upper = note(1.0, 1.0, "1", &above());
    let tallest_upper = note(2.0, 1.0, "1\n2\n3", &above());
    let frame = &frames_of(&recording(&[upper, tallest_upper, lower]))[1];

    let upper_top = MARGIN + BAND_GAP;
    let terminal_top = upper_top + box_height(3) + BAND_GAP;
    let lower_top = terminal_top + ROWS * CELL_HEIGHT + BAND_GAP;
    let bands = box_height(3) + box_height(2) + 4 * BAND_GAP;
    assert_eq!(frame.height(), plain.height() + bands);
    let rows = |color| color_box(frame, color).map(|(_, top, _, bottom)| (top, bottom));
    assert_eq!(rows(YELLOW), Some((upper_top, upper_top + box_height(3))));
    assert_eq!(rows(BLUE), Some((lower_top, lower_top + box_height(2))));
    assert_eq!(
        terminal_part(frame, terminal_top),
        terminal_part(plain, MARGIN)
    );
}

#[test]
fn a_band_that_makes_the_frame_too_high_fails_the_export_before_ffmpeg_starts() {
    let text = vec!["x"; 1300].join("\n");
    let recording = recording(&[note(1.0, 1.0, &text, &below())]);
    let run = export(&recording, "out.mp4", &["--fps", "1"]);

    let stderr = String::from_utf8_lossy(&run.output.stderr);
    assert!(
        !run.output.status.success(),
        "beta accepted a frame that is too high"
    );
    for part in ["below the terminal", "1300 lines", "shorter"] {
        assert!(stderr.contains(part), "{part:?} is not in {stderr:?}");
    }
    assert!(!run.ffmpeg_args_file("out.mp4").exists(), "ffmpeg started");
}

#[test]
fn a_resolution_gives_its_frame_size_also_when_a_band_is_too_high() {
    let text = vec!["x"; 1300].join("\n");
    let recording = recording(&[note(1.0, 1.0, &text, &below())]);
    for (resolution, dimensions) in [("390x300", (390, 300)), ("10x65536", (10, 65536))] {
        let frame = frame_at_resolution(&recording, resolution);
        assert_eq!(frame.dimensions(), dimensions);
    }
}

#[test]
fn an_overlay_annotation_moves_down_with_the_terminal() {
    let frames = frames_of(&recording(&[
        note(1.0, 1.0, "Hi", &overlay(2, 5)),
        note(3.0, 1.0, "Hello", &above()),
    ]));
    let (left, top) = cell_corner(2, 5);
    let band = box_height(1) + 2 * BAND_GAP;
    let (box_left, box_top, _, _) = yellow_box(&frames[1]).expect("the overlay shows");
    assert_eq!((box_left, box_top), (left, top + band));
}

#[test]
fn an_overlay_annotation_keeps_the_frame_size() {
    let plain = &frames_of(&recording(&[]))[0];
    let frames = frames_of(&recording(&[note(1.0, 2.0, "Hi", &overlay(2, 5))]));
    assert_eq!(frames[1].dimensions(), plain.dimensions());
}

/// The red of the last row of the terminal in the tests of `--resolution`.
const RED: Rgb<u8> = Rgb([255, 0, 0]);

/// A recording whose last terminal row is red.
fn recording_with_a_red_last_row(annotations: &[Value]) -> Value {
    let mut recording = recording(annotations);
    let spaces = " ".repeat(COLUMNS as usize);
    recording["events"][0]["data"] = json!(format!(
        "{HIDE_CURSOR}\u{1b}[{ROWS};1H\u{1b}[48;2;255;0;0m{spaces}"
    ));
    recording
}

/// The frame at 1 s of `recording` with `--resolution resolution`.
fn frame_at_resolution(recording: &Value, resolution: &str) -> RgbImage {
    let args = ["--fps", "1", "--resolution", resolution];
    export_frames(recording, "out.mp4", &args).remove(1)
}

/// Asserts that a half-size frame with a band below holds the whole terminal
/// and the whole band, at half their natural size.
fn assert_half_size(resolution: &str, dimensions: (u32, u32)) {
    let recording = recording_with_a_red_last_row(&[note(1.0, 2.0, "Hello", &below())]);
    let frame = frame_at_resolution(&recording, resolution);
    assert_eq!(frame.dimensions(), dimensions);

    let terminal_bottom = MARGIN + ROWS * CELL_HEIGHT;
    let red_box = color_box(&frame, RED).expect("the last row shows");
    let natural = (
        MARGIN,
        terminal_bottom - CELL_HEIGHT,
        MARGIN + COLUMNS * CELL_WIDTH,
        terminal_bottom,
    );
    assert_near_half(red_box, natural);

    let (_, top, _, bottom) = yellow_box(&frame).expect("the annotation shows");
    let natural_top = terminal_bottom + BAND_GAP;
    assert!((2 * top).abs_diff(natural_top) <= 2, "the top is {top}");
    assert!(
        (2 * bottom).abs_diff(natural_top + box_height(1)) <= 2,
        "the bottom is {bottom}"
    );
}

/// Asserts that each edge of `half` is at half of the same edge of `natural`.
fn assert_near_half(half: (u32, u32, u32, u32), natural: (u32, u32, u32, u32)) {
    let pairs = [
        (half.0, natural.0),
        (half.1, natural.1),
        (half.2, natural.2),
        (half.3, natural.3),
    ];
    assert!(
        pairs
            .iter()
            .all(|(half, full)| (2 * half).abs_diff(*full) <= 2),
        "{half:?} is not at half of {natural:?}"
    );
}

#[test]
fn a_resolution_scales_a_recording_with_a_band_down_to_fit() {
    // The natural size is 780x750. The width limits the first frame, and the
    // height limits the second one.
    assert_half_size("390x700", (390, 700));
    assert_half_size("700x375", (700, 375));
}

#[test]
fn a_large_resolution_does_not_scale_a_recording_with_a_band_up() {
    let recording = recording_with_a_red_last_row(&[note(1.0, 2.0, "Hello", &below())]);
    let natural = &frames_of(&recording)[1];
    let large = frame_at_resolution(&recording, "1000x900");
    assert_eq!(large.dimensions(), (1000, 900));
    let part =
        image::imageops::crop_imm(&large, 0, 0, natural.width(), natural.height()).to_image();
    assert_eq!(&part, natural);
}

#[test]
fn a_resolution_does_not_scale_a_recording_with_no_band() {
    // The small frame cuts the box at its right and in the text of its last line.
    let text = "Hello, world\n".repeat(4);
    let annotated = [note(1.0, 2.0, &text, &overlay(1, 1))];
    for annotations in [&[][..], &annotated[..]] {
        let recording = recording_with_a_red_last_row(annotations);
        let natural = &frames_of(&recording)[1];
        let small = frame_at_resolution(&recording, "390x330");
        let part = image::imageops::crop_imm(natural, 0, 0, 390, 330).to_image();
        assert_eq!(small, part);
    }
}

#[test]
fn a_very_small_resolution_gives_a_frame() {
    let recording = recording_with_a_red_last_row(&[
        note(1.0, 2.0, "Hello", &below()),
        note(1.0, 2.0, "Hello", &overlay(1, 1)),
    ]);
    for (resolution, dimensions) in [("1x1", (1, 1)), ("16x9", (16, 9))] {
        assert_eq!(
            frame_at_resolution(&recording, resolution).dimensions(),
            dimensions
        );
    }
}

/// `annotation` with `value` for `key` of its style.
fn with_style(mut annotation: Value, key: &str, value: impl Into<Value>) -> Value {
    annotation["style"][key] = value.into();
    annotation
}

/// The frame at 1 s of a recording with one annotation "Hi" on row 1 and
/// column 2, with `value` for `key` of its style.
fn frame_with_style(key: &str, value: impl Into<Value>) -> RgbImage {
    let note = with_style(note(1.0, 1.0, "Hi", &overlay(1, 2)), key, value);
    frames_of(&recording(&[note])).remove(1)
}

/// The width and the height of the yellow box of `frame`.
fn yellow_size(frame: &RgbImage) -> (u32, u32) {
    let (left, top, right, bottom) = yellow_box(frame).expect("the annotation shows");
    (right - left, bottom - top)
}

#[test]
fn the_font_scale_sets_the_size_of_the_text_and_of_its_box() {
    // At scale 1, two columns of 23 px and a padding of 0.6 of 48 px at each
    // side are 103.6 px, and one line of 53 px and a padding of 0.2 of 48 px
    // at each end are 72.2 px.
    for (scale, expected) in [(1.0, (104, 72)), (2.0, (207, 144)), (0.5, (52, 36))] {
        let size = yellow_size(&frame_with_style("font_scale", scale));
        assert_eq!(size, expected, "font scale {scale}");
    }

    let text_height = |scale: f64| {
        let frame = frame_with_style("font_scale", scale);
        let (_, top, _, bottom) = color_box(&frame, DARK).expect("the text shows");
        bottom - top
    };
    let (normal, double) = (text_height(1.0), text_height(2.0));
    assert!(
        double.abs_diff(2 * normal) <= 3,
        "the text is {normal} px high at scale 1, and {double} px at scale 2"
    );
}

#[test]
fn a_font_scale_outside_its_range_gets_the_nearest_limit() {
    // The limits of the web export: from 0.25 to 4.
    assert_eq!(yellow_size(&frame_with_style("font_scale", 0.0)), (26, 18));
    let largest = yellow_size(&frame_with_style("font_scale", 4.0));
    assert_eq!(largest, (414, 289));
    let above_it = yellow_size(&frame_with_style("font_scale", 1000.0));
    assert_eq!(above_it, largest);
}

/// Asserts that a box at `position` with the text `text`, the font scale
/// `font_scale`, and the corner radius `corner_radius` has round corners of
/// `radius` pixels. A `resolution` sets the size of the frame.
fn assert_radius(
    (text, position): (&str, &Value),
    (font_scale, corner_radius): (f64, f64),
    resolution: Option<&str>,
    radius: i32,
) {
    let note = with_style(note(1.0, 1.0, text, position), "font_scale", font_scale);
    let recording = recording(&[with_style(note, "corner_radius", corner_radius)]);
    let frame = match resolution {
        Some(resolution) => frame_at_resolution(&recording, resolution),
        None => frames_of(&recording).remove(1),
    };
    let (left, top, right, bottom) = yellow_box(&frame).expect("the annotation shows");
    // On the diagonal, the arc is `radius - radius / sqrt(2)` from each side.
    let arc = radius * 293 / 1000;
    for (name, x, y, inward_x, inward_y) in [
        ("top left", left, top, 1, 1),
        ("top right", right - 1, top, -1, 1),
        ("bottom left", left, bottom - 1, 1, -1),
        ("bottom right", right - 1, bottom - 1, -1, -1),
    ] {
        let at = |distance: i32| {
            let x = x.checked_add_signed(distance * inward_x).unwrap();
            let y = y.checked_add_signed(distance * inward_y).unwrap();
            pixel(&frame, (x, y))
        };
        let shown = [at(0), at(arc - 2), at(arc + 2)];
        let round = [BACKGROUND, BACKGROUND, YELLOW];
        assert_eq!(shown, round, "the {name} corner has {radius} px");
    }
}

#[test]
fn the_corner_radius_rounds_each_corner_of_the_box() {
    // The radius is 0.5 of the size of the annotation text, thus 24 px at the
    // text size of 48 px. It scales with the text and with the frame.
    assert_radius(("Hi", &overlay(1, 2)), (1.0, 0.5), None, 24);
    assert_radius(("Hi", &overlay(1, 2)), (2.0, 0.5), None, 48);
    assert_radius(("Hello\nHello", &below()), (1.0, 0.5), Some("390x402"), 12);
}

#[test]
fn a_corner_radius_is_at_most_2_text_sizes_and_half_the_width_of_the_box() {
    // The first line and the last line have no glyph near a corner.
    let wide = ("        \n2\n3\n ", &overlay(1, 2));
    assert_radius(wide, (1.0, 2.0), None, 96);
    assert_radius(wide, (1.0, 100.0), None, 96);
    // The box of one column is 80.6 px wide and 178.2 px high.
    assert_radius(("1\n2\n3", &overlay(1, 2)), (1.0, 2.0), None, 40);
}

#[test]
fn a_corner_radius_is_at_most_half_the_height_of_the_box() {
    // The radius of 2 times 48 px is above half the height of 72 px. Thus each
    // end of the box is a half circle, and its middle is at the full width.
    let frame = frame_with_style("corner_radius", 2.0);
    let (left, top) = cell_corner(1, 2);
    assert_eq!(pixel(&frame, (left + 1, top + 36)), YELLOW);
    assert_eq!(pixel(&frame, (left + 52, top)), YELLOW);
    assert_eq!(pixel(&frame, (left + 5, top + 5)), BACKGROUND);
}

#[test]
fn the_text_has_the_foreground_color_and_stays_in_its_box() {
    let frame = frame_with_style("foreground", "#1E1e1E");
    let (left, top) = cell_corner(1, 2);
    let (text_left, text_top, text_right, text_bottom) =
        color_box(&frame, DARK).expect("the text shows");
    assert!(text_left >= left + 28 && text_right <= left + 104 - 28);
    assert!(text_top >= top + 9 && text_bottom <= top + 72 - 9);
}

#[test]
fn a_color_that_is_not_rrggbb_gives_no_box_and_the_text_color_of_the_theme() {
    // The browser ignores such a color in the web export.
    let no_box = frame_with_style("background", "#ffd7é");
    assert_eq!(yellow_box(&no_box), None);
    assert!(color_box(&no_box, DARK).is_some(), "the text shows");

    let (left, top, right, bottom) = {
        let (left, top) = cell_corner(1, 2);
        (left, top, left + 104, top + 72)
    };
    let theme_text = frame_with_style("foreground", "none");
    assert_eq!(color_box(&theme_text, DARK), None);
    let shown = theme_text
        .enumerate_pixels()
        .filter(|(x, y, _)| (left..right).contains(x) && (top..bottom).contains(y))
        .any(|(_, _, pixel)| *pixel == THEME_TEXT);
    assert!(shown, "the text has the text color of the theme");
}

/// The width of a box whose widest line has `columns` columns, at font scale 1.
fn box_width(columns: u32) -> u32 {
    // A padding of 0.6 of the text size of 48 px is at each side.
    columns * CELL_WIDTH + 58
}

/// The yellow box of an annotation with `text` at `position`, at 1 s.
fn box_of(text: &str, position: &Value) -> (u32, u32, u32, u32) {
    let frames = frames_of(&recording(&[note(1.0, 1.0, text, position)]));
    yellow_box(&frames[1]).expect("the annotation shows")
}

/// Asserts that the box has a widest line of `columns` and `lines` lines.
fn assert_text_size(actual: (u32, u32, u32, u32), columns: u32, lines: u32) {
    let (left, top, right, bottom) = actual;
    assert!(
        (right - left).abs_diff(box_width(columns)) <= 1
            && (bottom - top).abs_diff(box_height(lines)) <= 1,
        "the box is {}x{}, and {columns} columns and {lines} lines give {}x{}",
        right - left,
        bottom - top,
        box_width(columns),
        box_height(lines)
    );
}

#[test]
fn a_long_text_in_a_band_wraps_at_the_width_of_the_terminal() {
    // The 20 columns of the terminal hold the padding and 17 columns of text:
    // "The quick brown", "fox jumps over", and "the lazy dog".
    let text = "The quick brown fox jumps over the lazy dog";
    assert_text_size(box_of(text, &below()), 15, 3);
}

#[test]
fn a_long_word_wraps_after_a_hyphen() {
    // A line holds 17 columns: "a-very-long-" and "hyphenated-name".
    assert_text_size(box_of("a-very-long-hyphenated-name", &below()), 15, 2);
}

#[test]
fn an_option_and_a_number_with_a_hyphen_stay_whole() {
    // The hyphen of each last word ends in the 17 columns of its line, and the
    // word does not.
    assert_text_size(box_of("cargo build --release", &below()), 11, 2);
    assert_text_size(box_of("build of 2026-12-22", &below()), 10, 2);
}

#[test]
fn a_text_of_wide_characters_wraps_between_its_characters() {
    // Each character has 2 columns, thus a line holds 8 of the 24 characters.
    assert_text_size(box_of(&"日本語テスト".repeat(4), &above()), 16, 3);
}

#[test]
fn an_overlay_text_near_the_right_edge_wraps_between_its_words() {
    // Five columns are free before the right edge of the terminal, and the
    // padding leaves two of them for the text. But no line is narrower than the
    // longest word.
    let text_box = box_of("a wonderful day", &overlay(1, 15));
    assert_text_size(text_box, 9, 3);
    assert_eq!((text_box.0, text_box.1), cell_corner(1, 15));

    // The frame has 355 px from the column 15 to its right edge. They hold the
    // padding and 12 columns, thus a longer word breaks there.
    assert_text_size(box_of(&"x".repeat(40), &overlay(1, 15)), 12, 4);
}

#[test]
fn a_word_that_is_wider_than_the_frame_breaks() {
    // The frame of 780 px holds the padding and 31 columns.
    assert_text_size(box_of(&"x".repeat(60), &below()), 31, 2);
}

#[test]
fn a_tab_goes_to_the_next_tab_stop_and_a_control_character_takes_no_column() {
    assert_text_size(box_of("a\tb", &above()), 9, 1);
    assert_text_size(box_of("a\u{7}b\r\nc", &above()), 2, 2);
    // A wide character moves the text two columns nearer to the tab stop.
    assert_text_size(box_of("日\tb", &above()), 9, 1);
}

/// The box of the text of an annotation at the corner of the terminal, from
/// the corner of its yellow box.
fn glyphs_of(text: &str, font_scale: f64) -> (u32, u32, u32, u32) {
    let note = with_style(
        note(1.0, 1.0, text, &overlay(1, 2)),
        "font_scale",
        font_scale,
    );
    let frame = &frames_of(&recording(&[note]))[1];
    let (left, top) = cell_corner(1, 2);
    let glyphs = color_box(frame, DARK).expect("the text shows");
    (
        glyphs.0 - left,
        glyphs.1 - top,
        glyphs.2 - left,
        glyphs.3 - top,
    )
}

#[test]
fn each_character_of_an_annotation_is_in_its_line_and_in_its_column() {
    let one = glyphs_of("x", 1.0);
    // The text starts 12 px below the top of the box: the padding of 9.6 px, and
    // 2.5 px that put it in the middle of its line. In the font, the first full
    // pixel row of an x is 20 px below the top of the text.
    assert_eq!(one.1, 32);
    let moved = |columns: u32, lines: u32| {
        let (right, down) = (columns * CELL_WIDTH, lines * CELL_HEIGHT);
        (one.0, one.1, one.2 + right, one.3 + down)
    };
    assert_eq!(glyphs_of("x\nx\nx", 1.0), moved(0, 2));
    assert_eq!(glyphs_of("x    x", 1.0), moved(5, 0));
    assert_eq!(glyphs_of("x\tx", 1.0), moved(8, 0));
    // The wide character is between the two others, and it has two columns.
    assert_eq!(glyphs_of("x日x", 1.0).2, moved(3, 0).2);

    let double = glyphs_of("x", 2.0);
    for (double, single) in [(double.0, one.0), (double.1, one.1)] {
        assert!(
            double.abs_diff(2 * single) <= 3,
            "{double} is not 2 * {single}"
        );
    }
}

#[test]
fn the_spaces_at_the_end_of_a_long_line_do_not_make_the_box_wider() {
    let text = format!("a{}", " ".repeat(40));
    assert_text_size(box_of(&text, &below()), 17, 1);
}

#[test]
fn an_overlay_annotation_goes_over_a_band_and_a_later_one_over_an_earlier_one() {
    // The box of three lines on the last row goes over the band below.
    let tall = |color: &str| {
        let note = note(1.0, 1.0, "1\n2\n3", &overlay(ROWS - 1, 8));
        with_style(note, "background", color)
    };
    let (left, _) = cell_corner(ROWS - 1, 8);
    let in_band = (left + 2, MARGIN + ROWS * CELL_HEIGHT + BAND_GAP + 2);
    let band = note(1.0, 1.0, "Hello", &below());

    let frames = frames_of(&recording(std::slice::from_ref(&band)));
    assert_eq!(pixel(&frames[1], in_band), YELLOW);
    let frames = frames_of(&recording(&[tall("#0000ff"), band.clone()]));
    assert_eq!(pixel(&frames[1], in_band), BLUE);
    let frames = frames_of(&recording(&[tall("#00ff00"), band, tall("#0000ff")]));
    assert_eq!(pixel(&frames[1], in_band), BLUE);
}

#[test]
fn a_gif_gets_the_frames_of_an_mp4() {
    let recording = recording(&[
        with_fade(note(0.5, 3.0, "Hi", &overlay(2, 5)), 1.0),
        note(1.0, 1.0, "Above", &above()),
        note(2.0, 1.0, "Below", &below()),
    ]);
    let args = ["--fps", "2"];
    let mp4 = export_frames(&recording, "out.mp4", &args);
    let gif = export_frames(&recording, "out.gif", &args);
    assert!(mp4 == gif, "the frames of the GIF differ");
    assert!(yellow_box(&gif[2]).is_some(), "the GIF shows an annotation");
}

#[test]
fn a_character_with_no_width_does_not_show() {
    // The terminal gives no cell to such a character. The font has no glyph
    // for the joiner, and it gives a box for a glyph that it does not have.
    let shown = |text: &str| {
        let note = note(1.0, 1.0, text, &overlay(1, 2));
        frames_of(&recording(&[note])).remove(1)
    };
    let plain = shown("ab");
    assert!(shown("a\u{200d}b\u{fe0f}") == plain, "the joiner shows");
    assert!(shown("a\u{301}b") == plain, "the accent shows");
}

#[test]
fn an_annotation_with_an_unusable_time_does_not_show_and_gives_no_band() {
    let plain = frames_of(&recording(&[]));
    let annotated = frames_of(&recording(&[
        note(-1.0, 3.0, "Hello", &above()),
        note(1.0, 0.0, "Hello", &below()),
        note(3.0, -2.0, "Hello", &below()),
    ]));
    assert!(plain == annotated, "an annotation changes the frames");
}

#[test]
fn an_overlay_annotation_outside_the_terminal_goes_to_the_last_cell() {
    let (left, top, _, _) = box_of("Hi", &overlay(ROWS + 10, COLUMNS + 10));
    assert_eq!((left, top), cell_corner(ROWS - 1, COLUMNS - 1));
}

#[test]
fn a_box_that_is_larger_than_the_rest_of_the_frame_stops_at_its_edges() {
    let last_cell = overlay(ROWS - 1, COLUMNS - 1);
    let note = with_style(
        note(1.0, 1.0, "1\n2\n3\n4\n5", &last_cell),
        "font_scale",
        4.0,
    );
    let frame = &frames_of(&recording(&[note]))[1];
    let (left, top) = cell_corner(ROWS - 1, COLUMNS - 1);
    let expected = (left, top, frame.width(), frame.height());
    assert_eq!(yellow_box(frame), Some(expected));
}

#[test]
fn a_box_that_the_frame_cuts_keeps_the_corners_of_its_full_size() {
    let last_cell = overlay(ROWS - 1, COLUMNS - 1);
    let text = vec!["x"; 40].join("\n");
    let note = with_style(note(1.0, 1.0, &text, &last_cell), "font_scale", 4.0);
    let note = with_style(note, "corner_radius", 2.0);
    let frame = &frames_of(&recording(&[note]))[1];

    // The top-left corner is in the frame, thus it is round.
    assert_eq!(pixel(frame, cell_corner(ROWS - 1, COLUMNS - 1)), BACKGROUND);
    // The frame cuts the box here, thus this corner is not round.
    let bottom_right = (frame.width() - 1, frame.height() - 1);
    assert_eq!(pixel(frame, bottom_right), YELLOW);
}

#[test]
fn the_text_of_an_annotation_scales_with_the_frame() {
    let recording = recording(&[note(1.0, 2.0, "Hello", &below())]);
    // The number of pixel rows of the box that hold a part of the text.
    let text_height = |frame: &RgbImage| {
        let (left, top, right, bottom) = yellow_box(frame).expect("the annotation shows");
        (top..bottom)
            .filter(|&y| (left..right).any(|x| pixel(frame, (x, y)) != YELLOW))
            .count()
    };
    let natural = text_height(&frames_of(&recording)[1]);
    let half = text_height(&frame_at_resolution(&recording, "390x375"));
    assert!(
        (2 * half).abs_diff(natural) <= 3,
        "the text is {natural} px high, and {half} px in a frame of half the size"
    );
}

#[test]
fn an_underline_of_the_terminal_shows_at_a_very_small_scale() {
    let mut recording = recording(&[note(1.0, 2.0, "Hello", &below())]);
    recording["events"][0]["data"] = json!(format!("{HIDE_CURSOR}\u{1b}[4;38;2;255;0;0m....."));
    // The scale is 86 / 780, thus the underline goes from 13.8 px to 14.2 px,
    // and the two edges round to one pixel row.
    let frame = frame_at_resolution(&recording, "86x90");
    let (_, top, _, bottom) = color_box(&frame, RED).expect("the underline shows");
    assert_eq!(bottom - top, 1);
}
