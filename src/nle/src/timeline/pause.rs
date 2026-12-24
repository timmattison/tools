//! The pauses of the timeline: the edit of a click with the pause tool, the
//! edits of a new duration and of a removal, and the place of each pause of a
//! project. The functions are pure, so a test needs no webview.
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
use crate::types::{AppliedFilter, FilterRegion, Seconds};

/// A pause of a project, as the timeline and the pause panel show it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PauseMark {
    /// The index of the filter of the pause in the filters of the project. A
    /// new pause goes to the end of the list, so a click changes no index.
    pub index: usize,
    /// The project time of the pause in seconds, or `None` when the project
    /// does not render, because the pause then has no place.
    pub time: Option<f64>,
    /// True for the pause that the render refuses, because its point is past
    /// the end of the recording. `time` is then `None`. Only the first such
    /// pause of the filter list has it, because the render stops there.
    pub past_end: bool,
    /// The length of the pause.
    pub duration: Seconds,
}

/// The pauses of the project of `editor`, in the order of their times. Two
/// pauses at one time keep the order of their filters.
#[must_use]
pub fn pause_marks(editor: &Editor) -> Vec<PauseMark> {
    let (stages, failed) = match editor.rendered_stages() {
        Ok(stages) => (stages, None),
        Err(_) => (Default::default(), failed_filter(editor)),
    };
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
                past_end: failed == Some(index),
                duration: pause.duration,
            })
        })
        .collect();
    let place = |mark: &PauseMark| mark.time.unwrap_or_default();
    marks.sort_by(|a, b| place(a).total_cmp(&place(b)));
    marks
}

/// The index of the filter that stops the render of the project of `editor`.
/// The answer is `None` when each filter runs, and when the clips do not render.
fn failed_filter(editor: &Editor) -> Option<usize> {
    let mut reached = None;
    let fitted = editor.fit_filters(editor.project().filters.clone(), |index, filter, _| {
        reached = Some(index);
        filter.clone()
    });
    fitted.err().and(reached)
}

/// The edit that puts a pause of `duration` at `click`, a project time, into
/// the project of `editor`.
///
/// The pause has the region `All`. Its filter always goes to the end of the
/// filter list, so the index of an earlier filter does not change. The new
/// filter changes no stage of an earlier filter, so it moves no pause. A new
/// duration of a pause, or its removal, moves no other pause (see
/// `resize_pause` and `remove_pause`).
///
/// # Errors
/// Returns the errors of the render of the project, and `NleError::EditError`
/// when `click` is past the end of the edited recording. The render refuses
/// such a pause (see `crate::filters::PAUSE_INSERTION`).
pub fn insert_pause(editor: &Editor, click: Seconds, duration: Seconds) -> Result<Edit, NleError> {
    let stages = editor.rendered_stages()?;
    let index = editor.project().filters.len();
    let region = FilterRegion::All;
    let stage = stages.get(index).ok_or_else(|| {
        NleError::RenderError(format!("the render has no timeline for filter {index}"))
    })?;
    let at = pause_point(click, &region, stage).ok_or_else(|| {
        let end = format_clock(stage.time_map.rendered_to_project(stage.end), true);
        NleError::EditError(format!(
            "the edited recording ends at {end} of the timeline, so a pause cannot start after that time. Click at or before {end}"
        ))
    })?;
    Ok(Edit::AddFilter {
        index,
        filter: PauseInsertion { at, duration }.applied(region),
    })
}

/// The edit that gives the pause at `index` in the filters of the project of
/// `editor` the length `duration`. The point and the region of the pause stay.
/// Each later pause of the filter list keeps its project time (see
/// `change_pause`). The answer is `None` when the pause has that length
/// already, and when the project has no pause at `index`.
///
/// # Errors
/// Returns the errors of the render of the new filters. Returns
/// `NleError::EditError` when the project does not render and the change can
/// move a later pause (see `refusal`).
pub fn resize_pause(
    editor: &Editor,
    index: usize,
    duration: Seconds,
) -> Result<Option<Edit>, NleError> {
    change_pause(editor, index, Some(duration))
}

/// The edit that removes the pause at `index` in the filters of the project of
/// `editor`. Each later pause of the filter list keeps its project time (see
/// `change_pause`). The answer is `None` when the project has no pause at
/// `index`.
///
/// # Errors
/// Returns the errors of the render of the new filters. Returns
/// `NleError::EditError` when the project does not render and the removal can
/// move a later pause (see `refusal`).
pub fn remove_pause(editor: &Editor, index: usize) -> Result<Option<Edit>, NleError> {
    change_pause(editor, index, None)
}

/// The edit that gives the pause at `index` the length `duration`, or removes
/// it when `duration` is `None`.
///
/// A filter between two pauses can put the point of the later pause on a
/// timeline that holds the earlier pause. Thus the edit also writes the option
/// `at` of each later pause of the filter list again, so that each one keeps
/// its project time. A later pause shows at the start of a removed stretch
/// when a filter before it removes that time. A project that does not render
/// gives no project time of a later pause. The edit then writes no later point,
/// and `refusal` refuses each change that can move a later pause.
fn change_pause(
    editor: &Editor,
    index: usize,
    duration: Option<Seconds>,
) -> Result<Option<Edit>, NleError> {
    let old = &editor.project().filters;
    let Some((filter, pause)) = old
        .get(index)
        .and_then(|filter| Some((filter, PauseInsertion::of(filter)?)))
    else {
        return Ok(None);
    };
    if duration == Some(pause.duration) {
        return Ok(None);
    }
    let changed = duration
        .map(|duration| PauseInsertion { duration, ..pause }.applied(filter.region.clone()));
    // The index of the first later filter in the new list.
    let first_later = index + usize::from(changed.is_some());
    let stages = match editor.rendered_stages() {
        Ok(stages) => stages,
        Err(failure) => {
            if let Some(refused) = refusal(editor, index, &failure) {
                return Err(refused);
            }
            Default::default()
        }
    };
    // The project time of each later filter that is a pause.
    let times: Vec<Option<f64>> = old
        .iter()
        .enumerate()
        .skip(index + 1)
        .map(|(later, filter)| {
            let pause = PauseInsertion::of(filter)?;
            Some(pause_time(pause, &filter.region, stages.get(later)?))
        })
        .collect();
    let mut filters: Vec<AppliedFilter> = old.iter().take(index).cloned().collect();
    filters.extend(changed);
    filters.extend(old.iter().skip(index + 1).cloned());
    if times.iter().any(Option::is_some) {
        filters = editor.fit_filters(filters, |new_index, filter, stage| {
            new_index
                .checked_sub(first_later)
                .and_then(|later| times.get(later).copied().flatten())
                .and_then(|time| pause_at_time(filter, time, stage))
                .unwrap_or_else(|| filter.clone())
        })?;
    }
    Ok(Some(Edit::SetFilters { filters }))
}

/// The reason why the pause at `index` in the filters of the project of
/// `editor` cannot change, when the project does not render. `failure` is the
/// error of the render.
///
/// The answer is `None` for a change that moves no later pause. One such change
/// is a change of the pause that the render refuses: a later pause with a point
/// before that point does not move, and a later pause with a point after it is
/// past the end too. The other one is a change of a pause with no later pause
/// in the filter list. Thus the user can always start with the last pause, also
/// when a filter that is not a pause stops the render.
fn refusal(editor: &Editor, index: usize, failure: &NleError) -> Option<NleError> {
    let filters = &editor.project().filters;
    let is_pause = |filter: &AppliedFilter| PauseInsertion::of(filter).is_some();
    let failed = failed_filter(editor);
    if failed == Some(index) || !filters.iter().skip(index + 1).any(is_pause) {
        return None;
    }
    let remedy = if failed
        .and_then(|failed| filters.get(failed))
        .is_some_and(is_pause)
    {
        "Remove the pause past the end first".to_owned()
    } else {
        format!("Start with the last pause of the panel, or correct this error first: {failure}")
    };
    Some(NleError::EditError(format!(
        "the recording does not render, so this change can move a later pause. {remedy}"
    )))
}

/// The pause filter `filter` with the option `at` that puts it at `time`, a
/// project time, on `stage`. The answer is `None` when the filter stays as it
/// is: it is at that time already, or its region does not take the time.
fn pause_at_time(filter: &AppliedFilter, time: f64, stage: &Stage) -> Option<AppliedFilter> {
    let pause = PauseInsertion::of(filter)?;
    // An exact comparison, so that the rounding of the time map moves no point.
    if pause_time(pause, &filter.region, stage).to_bits() == time.to_bits() {
        return None;
    }
    let at = pause_point(Seconds::new(time).ok()?, &filter.region, stage)?;
    Some(PauseInsertion { at, ..pause }.applied(filter.region.clone()))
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
