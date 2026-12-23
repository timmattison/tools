//! The pauses of the timeline: the edit of a click with the pause tool, the
//! edit of a new duration, and the place of each pause of a project. The
//! functions are pure, so a test needs no webview.
//!
//! The timeline shows project time, before the filters. The point of a pause
//! insertion (`crate::filters::PAUSE_INSERTION`) is on the timeline that its
//! filter gets, after the filters before it, and it counts from the start of
//! its region. The stage of that filter (`crate::pipeline::Stage`) turns the
//! one time into the other.

use crate::editor::{Edit, Editor};
use crate::error::NleError;
use crate::pipeline::Stage;
use crate::types::{EditProject, FilterRegion, Seconds};

/// A pause of a project, as the timeline and the pause panel show it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PauseMark {
    /// The index of the filter of the pause in the filters of the project.
    pub index: usize,
    /// The project time of the pause in seconds, or `None` when the project
    /// does not render, because the pause then has no place.
    pub time: Option<f64>,
    /// The length of the pause.
    pub duration: Seconds,
}

/// The pauses of the project of `editor`, in the order of their times.
#[must_use]
pub fn pause_marks(_editor: &Editor) -> Vec<PauseMark> {
    Vec::new()
}

/// The edit that puts a pause of `duration` at `click`, a project time, into
/// the project of `editor`.
///
/// # Errors
/// Returns the errors of the render of the project, and `NleError::EditError`
/// when `click` is past the end of the edited recording.
pub fn insert_pause(
    _editor: &Editor,
    _click: Seconds,
    _duration: Seconds,
) -> Result<Edit, NleError> {
    Err(NleError::EditError("no pause".to_owned()))
}

/// The edit that gives the pause at `index` in the filters of `project` the
/// length `duration`. The answer is `None` when no change is necessary.
#[must_use]
pub fn resize_pause(_project: &EditProject, _index: usize, _duration: Seconds) -> Option<Edit> {
    None
}

/// The option `at` of a pause in `region` for a click at `click`, a project
/// time. `stage` is the timeline that the filter of the pause gets.
fn pause_point(_click: Seconds, _region: &FilterRegion, _stage: &Stage) -> Option<Seconds> {
    None
}

#[cfg(test)]
mod tests;
