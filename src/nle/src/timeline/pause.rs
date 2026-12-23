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
use crate::filters::{PauseInsertion, END_TOLERANCE};
use crate::format::format_clock;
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

/// The pauses of the project of `editor`, in the order of their times. Two
/// pauses at one time keep the order of their filters.
#[must_use]
pub fn pause_marks(editor: &Editor) -> Vec<PauseMark> {
    let stages = editor.rendered_stages().unwrap_or_default();
    let mut marks: Vec<PauseMark> = editor
        .project()
        .filters
        .iter()
        .enumerate()
        .filter_map(|(index, filter)| {
            let pause = PauseInsertion::of(filter)?;
            Some(PauseMark {
                index,
                time: stages
                    .get(index)
                    .map(|stage| pause_time(pause, &filter.region, stage)),
                duration: pause.duration,
            })
        })
        .collect();
    let place = |mark: &PauseMark| mark.time.unwrap_or_default();
    marks.sort_by(|a, b| place(a).total_cmp(&place(b)));
    marks
}

/// The edit that puts a pause of `duration` at `click`, a project time, into
/// the project of `editor`.
///
/// The pause has the region `All`. Its filter goes to the end of the filter
/// list, but before the pauses at the end of the list that are at or before
/// `click`. The new filter moves only the times at or after `click`, so it
/// moves none of those pauses, and they do not move it. Thus the pauses that a
/// person adds one after the other are independent: a new duration of one
/// pause, or its removal, moves no other pause.
///
/// # Errors
/// Returns the errors of the render of the project, and `NleError::EditError`
/// when `click` is past the end of the edited recording. The render refuses
/// such a pause (see `crate::filters::PAUSE_INSERTION`).
pub fn insert_pause(editor: &Editor, click: Seconds, duration: Seconds) -> Result<Edit, NleError> {
    let stages = editor.rendered_stages()?;
    let filters = &editor.project().filters;
    let earlier = filters
        .iter()
        .zip(stages)
        .rev()
        .take_while(|(filter, stage)| {
            filter.region == FilterRegion::All
                && PauseInsertion::of(filter)
                    .is_some_and(|pause| pause_time(pause, &filter.region, stage) <= click.get())
        })
        .count();
    let index = filters.len() - earlier;
    let region = FilterRegion::All;
    let stage = stages.get(index).ok_or_else(|| {
        NleError::RenderError(format!("the render has no timeline for filter {index}"))
    })?;
    let at = pause_point(click, &region, stage).ok_or_else(|| {
        let end = format_clock(stage.time_map.rendered_to_project(stage.end), true);
        NleError::EditError(format!(
            "the edited recording ends at {end} of the timeline, so a pause cannot start at {}. Click at or before {end}",
            format_clock(click.get(), true)
        ))
    })?;
    Ok(Edit::AddFilter {
        index,
        filter: PauseInsertion { at, duration }.applied(region),
    })
}

/// The edit that gives the pause at `index` in the filters of `project` the
/// length `duration`. The point and the region of the pause stay. The answer
/// is `None` when the pause has that length already, and when the project has
/// no pause at `index`.
#[must_use]
pub fn resize_pause(project: &EditProject, index: usize, duration: Seconds) -> Option<Edit> {
    let filter = project.filters.get(index)?;
    let pause = PauseInsertion::of(filter)?;
    (pause.duration != duration).then(|| Edit::ReplaceFilter {
        index,
        filter: PauseInsertion { duration, ..pause }.applied(filter.region.clone()),
    })
}

/// The option `at` of a pause in `region` for a click at `click`, a project
/// time: the time of the click on the timeline of `stage`, from the start of
/// the region. `stage` is the timeline that the filter of the pause gets.
///
/// The answer is `None` for a click before the region, and for a click past
/// the end of the region by more than `END_TOLERANCE`. The region ends at the
/// end of the timeline when that comes first. A click past the end by less
/// than that gives the end, because the time map rounds.
fn pause_point(click: Seconds, region: &FilterRegion, stage: &Stage) -> Option<Seconds> {
    let (start, end) = match region {
        FilterRegion::All => (0.0, stage.end),
        FilterRegion::Range { start, end } => (start.get(), end.get().min(stage.end)),
    };
    let at = stage.time_map.project_to_rendered(click.get()) - start;
    let length = end - start;
    if length < 0.0 || at > length + END_TOLERANCE {
        return None;
    }
    Seconds::new(at.min(length)).ok()
}

/// The project time of `pause`, whose filter has the region `region` and gets
/// the timeline of `stage`. It is the way back of `pause_point`.
fn pause_time(pause: PauseInsertion, region: &FilterRegion, stage: &Stage) -> f64 {
    let start = match region {
        FilterRegion::All => 0.0,
        FilterRegion::Range { start, .. } => start.get(),
    };
    stage.time_map.rendered_to_project(start + pause.at.get())
}

#[cfg(test)]
mod tests;
