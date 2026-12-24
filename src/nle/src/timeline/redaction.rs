//! The marks of the redactions on the timeline: one mark for the events that
//! are near each other at the zoom of the window. The function is pure, so a
//! test needs no webview.

use super::Frame;

/// The smallest distance between two marks of redactions, in pixels. A
/// redacted event that is nearer to the first event of a mark is a part of
/// that mark.
pub const MERGE_DISTANCE: f64 = 8.0;

/// How far past the right edge of the window a mark can start and still show,
/// in pixels. The last event of a recording is at the end of the project, and
/// the rounding can put it a little past the edge of a window that ends there.
const EDGE_TOLERANCE: f64 = 0.5;

/// A place on the timeline where redactions changed events.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RedactionMark {
    /// The project time of the first event of the mark, in seconds.
    pub start: f64,
    /// The project time of the last event of the mark, in seconds. It is
    /// `start` for a mark of one event.
    pub end: f64,
    /// The count of the redactions of the mark: one for each event that a
    /// redaction changed. An event that two redactions changed counts two
    /// times.
    pub count: usize,
}

/// The marks of the redactions at `times` that show in the window of `frame`,
/// from left to right. `times` holds project times in order, as
/// `crate::editor::Editor::rendered_redactions` gives them.
///
/// A mark holds the first time that no earlier mark holds, and each later time
/// that is less than `MERGE_DISTANCE` pixels after it at the zoom of `frame`.
/// Thus two marks are never nearer than that distance, and a long run of
/// events gives a row of marks and not one mark. The marks count from the first
/// time of the project, not from the edge of the window, so a scroll changes
/// no mark. A mark that starts before the window shows when its last event is
/// in the window.
#[must_use]
pub fn redaction_marks(times: &[f64], frame: Frame) -> Vec<RedactionMark> {
    let pixels_per_second = frame.pixels_per_second();
    let mut marks: Vec<RedactionMark> = Vec::new();
    for &time in times {
        match marks.last_mut() {
            Some(mark) if (time - mark.start) * pixels_per_second < MERGE_DISTANCE => {
                mark.end = time;
                mark.count += 1;
            }
            _ => marks.push(RedactionMark {
                start: time,
                end: time,
                count: 1,
            }),
        }
    }
    marks.retain(|mark| {
        frame.x_of(mark.end) >= 0.0 && frame.x_of(mark.start) <= frame.width() + EDGE_TOLERANCE
    });
    marks
}

#[cfg(test)]
mod tests;
