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
