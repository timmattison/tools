//! The report that `beta export video` writes to its stdout while it runs.
//!
//! A person reads text. A program, for example the `nle` editor, asks for JSON
//! with `--progress json`, and thus it does not depend on the words of the text.
//! The README of `beta` gives the JSON form.

use clap::ValueEnum;
use serde::Serialize;

/// The number of frames from one report of a frame to the next one.
const FRAMES_PER_REPORT: usize = 30;

/// The form of the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum ProgressFormat {
    /// Text for a person
    Text,
    /// One JSON object on each line, for a program
    Json,
}

/// One line of the JSON form.
#[derive(Serialize)]
#[serde(tag = "event", rename_all = "lowercase")]
enum JsonLine<'a> {
    /// Text for a person.
    Message { text: &'a str },
    /// FFmpeg got `done` of `total` frames. `percent` is rounded down, thus 100
    /// means that FFmpeg got each frame.
    Frame {
        done: usize,
        total: usize,
        percent: usize,
    },
}

impl ProgressFormat {
    /// Reports `text`, which is one line for a person.
    pub(super) fn message(self, text: &str) {
        match self {
            Self::Text => println!("{text}"),
            Self::Json => print_json(&JsonLine::Message { text }),
        }
    }

    /// Reports that FFmpeg got `done` of `total` frames. Call it after each
    /// frame: it skips most of them. The JSON form also has the last frame,
    /// because a progress bar must get to its end.
    pub(super) fn frame(self, done: usize, total: usize) {
        let is_periodic = done % FRAMES_PER_REPORT == 1;
        match self {
            Self::Text if is_periodic => println!("Processed frame {done} / {total}"),
            Self::Json if is_periodic || done == total => print_json(&JsonLine::Frame {
                done,
                total,
                percent: percent(done, total),
            }),
            Self::Text | Self::Json => {}
        }
    }
}

/// Writes `line` to the stdout as one line of JSON, with its keys in the order
/// of the type.
fn print_json(line: &JsonLine) {
    let json = serde_json::to_string(line).expect("text and numbers always go into JSON");
    println!("{json}");
}

/// How many percent of `total` `done` is, rounded down. With no frame at all,
/// the work is complete.
fn percent(done: usize, total: usize) -> usize {
    done.saturating_mul(100).checked_div(total).unwrap_or(100)
}
