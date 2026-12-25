//! The tests of the report that `beta export video` writes to its stdout.

use serde_json::{json, Value};

use crate::support::export;

/// A recording of 32 s with one chapter. At 1 frame each second, it gives 32
/// frames.
fn recording() -> Value {
    json!({
        "version": 2, "width": 2, "height": 1, "timestamp": 0.0, "duration": 32.0,
        "command": "sh", "title": "progress", "env": {},
        "events": [{"time": 0.0, "type": "o", "data": "a"}],
        "chapters": [{"time": 1.0, "label": "one"}],
    })
}

/// The arguments that give 1 small frame each second.
const SMALL_FRAMES: [&str; 4] = ["--fps", "1", "--resolution", "64x48"];

#[test]
fn the_report_is_text_for_a_person_by_default() {
    let run = export(&recording(), "out.mp4", &SMALL_FRAMES);
    assert_eq!(
        run.stdout_lines(),
        [
            "Generating and encoding video...".to_owned(),
            "Resolution: 64x48".to_owned(),
            "FPS: 1".to_owned(),
            "Theme: dracula".to_owned(),
            "Chapters: 1".to_owned(),
            "Loaded 1 fonts for better Unicode coverage".to_owned(),
            "Processed frame 1 / 32".to_owned(),
            "Processed frame 31 / 32".to_owned(),
            format!(
                "Video export saved to: {}",
                run.video_file("out.mp4").display()
            ),
            "Duration: 32.0s".to_owned(),
            "Frames: 32".to_owned(),
        ]
    );
}

/// The arguments of a small export with the report for a program.
const SMALL_FRAMES_JSON: [&str; 6] = ["--fps", "1", "--resolution", "64x48", "--progress", "json"];

#[test]
fn a_program_gets_one_json_object_on_each_line() {
    // The quotation marks prove that a message is a JSON string.
    let name = "a \"quoted\" name.mp4";
    let run = export(&recording(), name, &SMALL_FRAMES_JSON);
    let saved = format!("Video export saved to: {}", run.video_file(name).display());
    let message = |text: &str| json!({"event": "message", "text": text});
    let frame = |done: u32, percent: u32| json!({"event": "frame", "done": done, "total": 32, "percent": percent});

    let events: Vec<Value> = run
        .stdout_lines()
        .iter()
        .map(|line| {
            serde_json::from_str(line).unwrap_or_else(|e| panic!("{line:?} is not JSON: {e}"))
        })
        .collect();

    assert_eq!(
        events,
        [
            message("Generating and encoding video..."),
            message("Resolution: 64x48"),
            message("FPS: 1"),
            message("Theme: dracula"),
            message("Chapters: 1"),
            message("Loaded 1 fonts for better Unicode coverage"),
            frame(1, 3),
            frame(31, 96),
            frame(32, 100),
            message(&saved),
            message("Duration: 32.0s"),
            message("Frames: 32"),
        ]
    );
}

#[test]
fn a_program_gets_the_note_about_the_chapters_of_a_gif_as_a_message() {
    let run = export(&recording(), "out.gif", &SMALL_FRAMES_JSON);
    let lines = run.stdout_lines();
    let first: Value = serde_json::from_str(&lines[0]).expect("the first line is JSON");
    assert_eq!(
        first,
        json!({
            "event": "message",
            "text": "GIF has no chapters: the 1 chapter(s) are not in the GIF.",
        })
    );
}

#[test]
fn the_report_says_that_a_video_does_not_show_the_highlights() {
    let mut recording = recording();
    let note = json!({
        "start": 1.0, "duration": 2.0, "text": "Hi", "position": {"kind": "above"},
        "style": {
            "background": "#ffd75f", "foreground": "#1e1e1e",
            "font_scale": 1.0, "corner_radius": 0.0,
        },
        "transition": {"kind": "instant"},
    });
    let rows = json!({
        "start": 1.0, "duration": 2.0,
        "highlight": {"kind": "rows", "first_row": 0, "last_row": 0},
        "transition": {"kind": "instant"},
    });
    recording["annotations"] = json!([note, rows, rows]);
    let run = export(&recording, "out.mp4", &SMALL_FRAMES);
    assert_eq!(
        run.stdout_lines()[0],
        "A video does not show the highlights: the 2 highlight(s) are not in the video. \
         `beta export web` shows them."
    );
}

#[test]
fn the_report_says_that_a_video_does_not_show_the_zooms() {
    let mut recording = recording();
    let zoom = json!({
        "start": 1.0, "duration": 2.0, "level": 2.0,
        "region": {"first_row": 0, "last_row": 0, "first_column": 0, "last_column": 1},
        "transition_duration": 0.5,
    });
    recording["zooms"] = json!([zoom, zoom]);
    let run = export(&recording, "out.mp4", &SMALL_FRAMES);
    assert_eq!(
        run.stdout_lines()[0],
        "A video does not show the zooms: the 2 zoom(s) are not in the video. \
         `beta export web` shows them."
    );
}
