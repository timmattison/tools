//! Tests of the pauses of the timeline.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::filters::color_scheme::{self, ColorScheme};
use crate::filters::fast_forward::{self, Acceleration, Mode};
use crate::filters::idle_compression::{self, IdleCompression};
use crate::filters::keystroke_hud::{self, HudOptions};
use crate::filters::redaction::{self, Find, Redaction, Replacement};
use crate::filters::time_dilation::{self, Speed};
use crate::pipeline::{Knot, TimeMap};
use crate::preview::PreviewTheme;
use crate::types::{
    AppliedFilter, Clip, ClipId, EditProject, Event, EventType, FilterKind, FilterOptions,
    Recording, TimelineTrack, TrackId, Transition,
};

/// The length of the fixture recording, in seconds.
const LENGTH: f64 = 60.0;
/// The largest difference between two times that the tests accept.
const TOLERANCE: f64 = 1e-9;

fn seconds(value: f64) -> Seconds {
    Seconds::new(value).unwrap()
}

fn range(start: f64, end: f64) -> FilterRegion {
    FilterRegion::Range {
        start: seconds(start),
        end: seconds(end),
    }
}

/// A recording of `LENGTH` seconds with an output event at each second.
fn recording() -> Arc<Recording> {
    Arc::new(Recording {
        version: 2,
        width: 80,
        height: 24,
        timestamp: 0.0,
        duration: LENGTH,
        command: "echo".into(),
        title: "Demo".into(),
        env: BTreeMap::new(),
        events: (0..60)
            .map(|index| Event {
                time: f64::from(index),
                event_type: EventType::Output,
                data: format!("{index};"),
            })
            .collect(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    })
}

/// An editor of the fixture recording that applied `filters`, each one at the
/// end of the list.
fn editor_with(filters: Vec<AppliedFilter>) -> Editor {
    let project = EditProject::from_recording(recording()).unwrap();
    let mut editor = Editor::new(project, Arc::new(crate::filters::registry())).unwrap();
    for (index, filter) in filters.into_iter().enumerate() {
        editor
            .apply_renderable(Edit::AddFilter { index, filter })
            .unwrap();
    }
    editor
}

/// The filter that plays the first 10 s in 5 s.
fn first_ten_seconds_twice_as_fast() -> AppliedFilter {
    time_dilation::applied(range(0.0, 10.0), Speed::new(2.0).unwrap())
}

/// A pause of `duration` at the point `at` of the whole timeline.
fn pause(at: f64, duration: f64) -> AppliedFilter {
    PauseInsertion {
        at: seconds(at),
        duration: seconds(duration),
    }
    .applied(FilterRegion::All)
}

/// Clicks `click` of the timeline of `editor` with a pause of `duration`.
fn click(editor: &mut Editor, click: f64, duration: f64) {
    let edit = insert_pause(editor, seconds(click), seconds(duration)).unwrap();
    editor.apply_renderable(edit).unwrap();
}

/// The time and the length of each pause of `editor`, in the order of
/// `pause_marks`.
fn places(editor: &Editor) -> Vec<(f64, f64)> {
    pause_marks(editor)
        .iter()
        .map(|mark| (mark.time.expect("a place"), mark.duration.get()))
        .collect()
}

/// Asserts that `places` of `editor` is `expected`, within `TOLERANCE`.
fn assert_places(editor: &Editor, expected: &[(f64, f64)]) {
    assert_places_with("the project", editor, expected);
}

/// The time on the edited recording of the event of the recording at the
/// second `index`.
fn plays_at(editor: &Editor, index: u32) -> f64 {
    let data = format!("{index};");
    editor
        .render()
        .unwrap()
        .events
        .iter()
        .find(|event| event.data == data)
        .expect("the event")
        .time
}

/// The index of the mark at `time` in the filters of the project of `editor`.
fn index_at(editor: &Editor, time: f64) -> usize {
    pause_marks(editor)
        .iter()
        .find(|mark| {
            mark.time
                .is_some_and(|place| (place - time).abs() <= TOLERANCE)
        })
        .expect("a pause at the time")
        .index
}

/// Gives the pause at `time` of `editor` the length `duration`, as the pause
/// panel does.
fn resize(editor: &mut Editor, time: f64, duration: f64) {
    let index = index_at(editor, time);
    let edit = resize_pause(editor, index, seconds(duration))
        .unwrap()
        .unwrap();
    editor.apply_renderable(edit).unwrap();
}

/// Removes the pause at `time` of `editor`, as the pause panel does.
fn remove(editor: &mut Editor, time: f64) {
    let index = index_at(editor, time);
    let edit = remove_pause(editor, index).unwrap().unwrap();
    editor.apply_renderable(edit).unwrap();
}

/// Each kind of filter that a panel of the window can add between two clicks,
/// with a name. No one removes the time 10 s or 20 s of the project.
fn filters_between_clicks() -> Vec<(&'static str, AppliedFilter)> {
    let redaction = Redaction::new(Find::Text("5;".to_owned()), Replacement::Asterisks, false);
    let accelerate = Mode::Accelerate(Acceleration::new(2.0).unwrap());
    let idle = IdleCompression::new(0.5, 0.25).unwrap();
    vec![
        (
            "redaction",
            redaction::applied(FilterRegion::All, &redaction.unwrap()),
        ),
        (
            "color scheme",
            color_scheme::applied(FilterRegion::All, &ColorScheme::new(PreviewTheme::Dracula)),
        ),
        (
            "keystroke HUD",
            keystroke_hud::applied(FilterRegion::All, &HudOptions::default()),
        ),
        (
            "speed",
            time_dilation::applied(range(0.0, 5.0), Speed::new(2.0).unwrap()),
        ),
        (
            "fast-forward that skips to the end",
            fast_forward::applied(range(0.0, 5.0), Mode::SkipToEnd),
        ),
        (
            "fast-forward that accelerates",
            fast_forward::applied(range(0.0, 5.0), accelerate),
        ),
        (
            "idle compression before the pauses",
            idle_compression::applied(range(0.0, 5.0), idle),
        ),
        (
            "idle compression after the pauses",
            idle_compression::applied(range(40.0, 50.0), idle),
        ),
    ]
}

/// An editor with a pause of 2 s at 10 s, then `between`, then a pause of 1 s
/// at 20 s.
fn two_pauses_around(between: AppliedFilter) -> Editor {
    let mut editor = editor_with(Vec::new());
    click(&mut editor, 10.0, 2.0);
    let index = editor.project().filters.len();
    editor
        .apply_renderable(Edit::AddFilter {
            index,
            filter: between,
        })
        .unwrap();
    click(&mut editor, 20.0, 1.0);
    editor
}

/// Asserts that `places` of `editor` is `expected` for the filter `name`.
fn assert_places_with(name: &str, editor: &Editor, expected: &[(f64, f64)]) {
    let got = places(editor);
    let close = got.len() == expected.len()
        && got
            .iter()
            .zip(expected)
            .all(|(a, b)| (a.0 - b.0).abs() <= TOLERANCE && (a.1 - b.1).abs() <= TOLERANCE);
    assert!(
        close,
        "{name}: expected the pauses {expected:?}, got {got:?}"
    );
}

/// A stage that ends at 55 s, after the first 10 s of 60 s play in 5 s.
fn fast_start() -> Stage {
    Stage {
        time_map: Arc::new(
            TimeMap::from_knots(vec![Knot::new(0.0, 0.0), Knot::new(10.0, 5.0)]).unwrap(),
        ),
        end: 55.0,
    }
}

/// A stage of a project with no filter that changes time.
fn unchanged(end: f64) -> Stage {
    Stage {
        time_map: Arc::new(TimeMap::identity()),
        end,
    }
}

#[test]
fn the_point_of_a_pause_in_the_whole_timeline_is_the_time_of_the_click_after_the_filters() {
    let at = |click: f64, stage: &Stage| pause_point(seconds(click), &FilterRegion::All, stage);

    assert_eq!(at(20.0, &unchanged(60.0)), Some(seconds(20.0)));
    // The first 10 s play in 5 s: 4 s goes to 2 s, and 20 s goes to 15 s.
    assert_eq!(at(4.0, &fast_start()), Some(seconds(2.0)));
    assert_eq!(at(20.0, &fast_start()), Some(seconds(15.0)));
    assert_eq!(at(0.0, &fast_start()), Some(Seconds::ZERO));
}

#[test]
fn the_point_of_a_pause_in_a_range_counts_from_the_start_of_the_range() {
    let region = range(12.0, 30.0);
    let at = |click: f64, stage: &Stage| pause_point(seconds(click), &region, stage);

    assert_eq!(at(20.0, &unchanged(60.0)), Some(seconds(8.0)));
    // 20 s of the project is 15 s of the timeline that the filter gets.
    assert_eq!(at(20.0, &fast_start()), Some(seconds(3.0)));
    // The start of the range.
    assert_eq!(at(17.0, &fast_start()), Some(Seconds::ZERO));
}

#[test]
fn a_click_outside_the_region_gives_no_point() {
    let at = |click: f64, region: &FilterRegion, stage: &Stage| {
        pause_point(seconds(click), region, stage)
    };

    // After the end of the timeline, before the range, and after the range.
    assert_eq!(at(8.0, &FilterRegion::All, &unchanged(7.0)), None);
    assert_eq!(at(16.0, &range(12.0, 30.0), &fast_start()), None);
    assert_eq!(at(36.0, &range(12.0, 30.0), &fast_start()), None);
    // The range ends at 30 s, but the timeline ends at 20 s.
    assert_eq!(at(21.0, &range(12.0, 30.0), &unchanged(20.0)), None);
    // The range starts after the end of the timeline.
    assert_eq!(at(21.0, &range(22.0, 30.0), &unchanged(20.0)), None);
}

#[test]
fn a_click_at_the_end_of_the_region_gives_the_end_and_never_a_point_past_it() {
    assert_eq!(
        pause_point(seconds(60.0), &FilterRegion::All, &unchanged(60.0)),
        Some(seconds(60.0))
    );
    // The rounding of the time map can put the end a little past the length.
    let rounded = unchanged(60.0 - 1e-12);
    assert_eq!(
        pause_point(seconds(60.0), &FilterRegion::All, &rounded),
        Some(seconds(60.0 - 1e-12))
    );
}

#[test]
fn a_click_puts_a_pause_that_plays_at_the_time_of_the_click() {
    let mut editor = editor_with(Vec::new());
    click(&mut editor, 20.0, 3.0);

    // The event of 19 s keeps its time, and the event of 20 s waits 3 s.
    assert_eq!(plays_at(&editor, 19), 19.0);
    assert_eq!(plays_at(&editor, 20), 23.0);
    assert_eq!(editor.rendered_duration().unwrap(), 63.0);
    assert_places(&editor, &[(20.0, 3.0)]);
}

#[test]
fn a_click_after_a_speed_change_puts_the_pause_at_the_content_under_the_click() {
    let mut editor = editor_with(vec![first_ten_seconds_twice_as_fast()]);
    click(&mut editor, 20.0, 3.0);

    assert_eq!(
        editor.project().filters,
        vec![first_ten_seconds_twice_as_fast(), pause(15.0, 3.0)]
    );
    assert_eq!(plays_at(&editor, 19), 14.0);
    assert_eq!(plays_at(&editor, 20), 18.0);
    // The mark shows at the time of the click, not at the option `at`.
    assert_places(&editor, &[(20.0, 3.0)]);
}

#[test]
fn a_click_in_a_removed_stretch_puts_the_pause_at_the_start_of_the_stretch() {
    let skip = fast_forward::applied(range(10.0, 20.0), Mode::SkipToEnd);
    let mut editor = editor_with(vec![skip]);

    click(&mut editor, 15.0, 3.0);

    assert_places(&editor, &[(10.0, 3.0)]);
}

#[test]
fn a_click_past_the_end_of_the_edited_recording_makes_no_filter_and_names_the_end() {
    // The clip on the second track starts at 5 s and ends the first clip. It
    // ends at 7 s, so the edited recording ends there.
    let mut editor = editor_with(Vec::new());
    let track = TrackId(2);
    editor.apply(Edit::AddTrack { id: track }).unwrap();
    editor
        .apply_renderable(Edit::AddClip {
            clip: Clip {
                id: ClipId(2),
                source: recording(),
                in_point: Seconds::ZERO,
                out_point: seconds(2.0),
                timeline_offset: seconds(5.0),
                transition: Transition::Cut,
            },
            track,
        })
        .unwrap();
    assert_eq!(editor.rendered_duration().unwrap(), 7.0);

    // The text of a time has tenths of a second. A click at 7.02 s thus has the
    // text of the end, so the message names only the end.
    for click in [9.0, 7.02] {
        let refused = insert_pause(&editor, seconds(click), seconds(1.0));

        assert_eq!(
            refused.unwrap_err().to_string(),
            "Edit refused: the edited recording ends at 0:07.0 of the timeline, so a pause cannot start after that time. Click at or before 0:07.0",
            "{click} s"
        );
    }
    // The end itself takes a pause.
    click(&mut editor, 7.0, 1.0);
    assert_eq!(editor.rendered_duration().unwrap(), 8.0);
}

#[test]
fn a_click_on_a_project_that_does_not_render_gives_the_reason() {
    let project = EditProject {
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: Vec::new(),
        }],
        ..EditProject::default()
    };
    let editor = Editor::new(project, Arc::new(crate::filters::registry())).unwrap();

    let refused = insert_pause(&editor, Seconds::ZERO, seconds(1.0));

    assert!(
        matches!(refused, Err(NleError::RenderError(_))),
        "{refused:?}"
    );
}

#[test]
fn the_marks_of_a_project_that_does_not_render_have_no_place() {
    let project = EditProject {
        filters: vec![pause(1.0, 2.0)],
        ..EditProject::default()
    };
    let editor = Editor::new(project, Arc::new(crate::filters::registry())).unwrap();

    assert_eq!(
        pause_marks(&editor),
        vec![PauseMark {
            index: 0,
            time: None,
            past_end: false,
            duration: seconds(2.0),
        }]
    );
}

#[test]
fn the_mark_of_a_pause_in_a_range_shows_at_its_project_time() {
    // The range starts at 12 s of the timeline after the speed change, and
    // the pause is 3 s after that: 15 s, which is 20 s of the project.
    let in_range = PauseInsertion {
        at: seconds(3.0),
        duration: seconds(2.0),
    }
    .applied(range(12.0, 30.0));
    let editor = editor_with(vec![first_ten_seconds_twice_as_fast(), in_range]);

    assert_places(&editor, &[(20.0, 2.0)]);
}

#[test]
fn the_marks_are_in_the_order_of_their_times_for_each_order_of_the_clicks() {
    for clicks in [[10.0, 20.0, 30.0], [30.0, 10.0, 20.0], [20.0, 30.0, 10.0]] {
        let mut editor = editor_with(Vec::new());
        for time in clicks {
            click(&mut editor, time, time / 10.0);
        }

        assert_places(&editor, &[(10.0, 1.0), (20.0, 2.0), (30.0, 3.0)]);
        assert_eq!(plays_at(&editor, 10), 11.0, "{clicks:?}");
        assert_eq!(plays_at(&editor, 20), 23.0, "{clicks:?}");
        assert_eq!(plays_at(&editor, 30), 36.0, "{clicks:?}");
    }
}

#[test]
fn a_change_of_one_pause_moves_no_other_pause() {
    for clicks in [[10.0, 20.0, 30.0], [30.0, 10.0, 20.0], [20.0, 30.0, 10.0]] {
        for changed in clicks {
            let mut editor = editor_with(Vec::new());
            for time in clicks {
                click(&mut editor, time, 1.0);
            }

            resize(&mut editor, changed, 5.0);
            let length = |time: f64| if time == changed { 5.0 } else { 1.0 };
            assert_places(
                &editor,
                &[10.0, 20.0, 30.0].map(|time| (time, length(time))),
            );

            remove(&mut editor, changed);
            let left: Vec<(f64, f64)> = [10.0, 20.0, 30.0]
                .into_iter()
                .filter(|time| *time != changed)
                .map(|time| (time, 1.0))
                .collect();
            assert_places(&editor, &left);
        }
    }
}

#[test]
fn a_new_pause_moves_no_pause_of_a_project_file_in_the_order_of_its_times() {
    // The second pause is at 12 s after the first one: 10 s of the project.
    let mut editor = editor_with(vec![pause(5.0, 2.0), pause(12.0, 1.0)]);
    assert_places(&editor, &[(5.0, 2.0), (10.0, 1.0)]);

    click(&mut editor, 7.0, 4.0);

    assert_places(&editor, &[(5.0, 2.0), (7.0, 4.0), (10.0, 1.0)]);
}

#[test]
fn two_clicks_at_one_time_give_two_pauses_at_that_time() {
    let mut editor = editor_with(Vec::new());
    click(&mut editor, 20.0, 1.0);
    click(&mut editor, 20.0, 2.0);

    let mut lengths: Vec<f64> = places(&editor).iter().map(|(_, length)| *length).collect();
    lengths.sort_by(f64::total_cmp);
    assert_eq!(lengths, [1.0, 2.0]);
    assert!(places(&editor).iter().all(|(time, _)| *time == 20.0));
    assert_eq!(plays_at(&editor, 19), 19.0);
    assert_eq!(plays_at(&editor, 20), 23.0);

    // The second pause stays when the first one changes or goes away.
    let edit = resize_pause(&editor, 0, seconds(5.0)).unwrap().unwrap();
    editor.apply_renderable(edit).unwrap();
    assert_places(&editor, &[(20.0, 5.0), (20.0, 2.0)]);
    let edit = remove_pause(&editor, 0).unwrap().unwrap();
    editor.apply_renderable(edit).unwrap();
    assert_places(&editor, &[(20.0, 2.0)]);
}

#[test]
fn a_change_of_a_pause_moves_no_later_pause_in_a_range() {
    // The range starts at 12 s of the timeline after the first pause, and its
    // pause is 10 s after that: 22 s, which is 20 s of the project.
    let in_range = PauseInsertion {
        at: seconds(10.0),
        duration: seconds(1.0),
    }
    .applied(range(12.0, 40.0));
    let mut editor = editor_with(vec![pause(10.0, 2.0), in_range]);
    click(&mut editor, 30.0, 3.0);
    assert_places(&editor, &[(10.0, 2.0), (20.0, 1.0), (30.0, 3.0)]);

    resize(&mut editor, 10.0, 4.0);
    assert_places(&editor, &[(10.0, 4.0), (20.0, 1.0), (30.0, 3.0)]);
    remove(&mut editor, 10.0);
    assert_places(&editor, &[(20.0, 1.0), (30.0, 3.0)]);
}

#[test]
fn each_click_puts_its_filter_at_the_end_of_the_list() {
    let mut editor = editor_with(Vec::new());
    for time in [10.0, 30.0, 20.0] {
        let length = editor.project().filters.len();
        let edit = insert_pause(&editor, seconds(time), seconds(1.0)).unwrap();

        assert!(
            matches!(edit, Edit::AddFilter { index, .. } if index == length),
            "the click at {time} s after {length} filters gave {edit:?}"
        );
        editor.apply_renderable(edit).unwrap();
    }
}

#[test]
fn a_new_duration_keeps_the_point_and_the_region_of_the_pause() {
    let in_range = |duration: f64| {
        PauseInsertion {
            at: seconds(3.0),
            duration: seconds(duration),
        }
        .applied(range(12.0, 30.0))
    };
    let editor = editor_with(vec![first_ten_seconds_twice_as_fast(), in_range(2.0)]);
    let resized =
        |index: usize, duration: f64| resize_pause(&editor, index, seconds(duration)).unwrap();

    assert_eq!(
        resized(1, 4.5),
        Some(Edit::SetFilters {
            filters: vec![first_ten_seconds_twice_as_fast(), in_range(4.5)],
        })
    );
    // The same duration, a filter that is no pause, and an index with no
    // filter give no edit.
    assert_eq!(resized(1, 2.0), None);
    assert_eq!(resized(0, 4.5), None);
    assert_eq!(resized(2, 4.5), None);
}

#[test]
fn a_change_of_a_pause_moves_no_later_pause_after_another_filter() {
    for (name, between) in filters_between_clicks() {
        let mut editor = two_pauses_around(between.clone());
        assert_places_with(name, &editor, &[(10.0, 2.0), (20.0, 1.0)]);
        resize(&mut editor, 10.0, 10.0);
        assert_places_with(name, &editor, &[(10.0, 10.0), (20.0, 1.0)]);

        let mut editor = two_pauses_around(between);
        remove(&mut editor, 10.0);
        assert_places_with(name, &editor, &[(20.0, 1.0)]);
    }
}

#[test]
fn the_removal_of_a_pause_keeps_a_pause_at_the_end_of_the_recording() {
    let mut editor = editor_with(Vec::new());
    click(&mut editor, 10.0, 2.0);
    editor
        .apply_renderable(Edit::AddFilter {
            index: 1,
            filter: first_ten_seconds_twice_as_fast(),
        })
        .unwrap();
    click(&mut editor, LENGTH, 1.0);

    remove(&mut editor, 10.0);

    assert_places(&editor, &[(LENGTH, 1.0)]);
}

#[test]
fn one_undo_takes_back_a_new_duration_and_the_later_points() {
    let redaction = filters_between_clicks().remove(0).1;
    let mut editor = two_pauses_around(redaction.clone());
    let before = editor.project().filters.clone();

    resize(&mut editor, 10.0, 10.0);

    // The later pause got a new point.
    assert_eq!(
        editor.project().filters,
        vec![pause(10.0, 10.0), redaction, pause(30.0, 1.0)]
    );
    assert!(editor.undo());
    assert_eq!(editor.project().filters, before);
}

#[test]
fn a_pause_that_stops_the_render_can_be_removed() {
    let project = EditProject {
        filters: vec![pause(LENGTH + 1.0, 1.0)],
        ..EditProject::from_recording(recording()).unwrap()
    };
    let mut editor = Editor::new(project, Arc::new(crate::filters::registry())).unwrap();
    assert!(editor.render().is_err());

    let edit = remove_pause(&editor, 0).unwrap().unwrap();
    editor.apply_renderable(edit).unwrap();

    assert!(editor.project().filters.is_empty());
}

/// The message of a change that the pause past the end does not permit.
const PAST_END_REFUSAL: &str = "Edit refused: the recording does not render, so this change can move a later pause. Remove the pause past the end first";

/// An editor of a project that does not render, because two pauses are past
/// the end. The speed 0.5 doubled the 60 s recording for the clicks, and then
/// the speed went away. The pauses have the durations 4 s, 1 s, 2 s, and 3 s,
/// and the durations are their names. The pause of 1 s is at 40 s of the
/// project.
fn two_pauses_past_the_end() -> Editor {
    let slow = time_dilation::applied(FilterRegion::All, Speed::new(0.5).unwrap());
    let mut editor = editor_with(vec![slow]);
    for (time, duration) in [(5.0, 4.0), (20.0, 1.0), (50.0, 2.0), (55.0, 3.0)] {
        click(&mut editor, time, duration);
    }
    editor.apply(Edit::RemoveFilter { index: 0 }).unwrap();
    assert!(editor.render().is_err());
    editor
}

/// Removes the pause of `duration` as the pause panel does: with a render
/// check only when the project renders already.
fn remove_by_duration(editor: &mut Editor, duration: f64) -> Result<(), NleError> {
    let index = pause_marks(editor)
        .iter()
        .find(|mark| mark.duration == seconds(duration))
        .expect("a pause of the duration")
        .index;
    let renders = editor.rendered_stages().is_ok();
    let edit = remove_pause(editor, index)?.expect("an edit");
    if renders {
        editor.apply_renderable(edit)
    } else {
        editor.apply(edit)
    }
}

#[test]
fn the_removal_of_a_pause_moves_no_later_pause_of_a_project_that_does_not_render() {
    for order in [
        [4.0, 2.0, 3.0],
        [4.0, 3.0, 2.0],
        [2.0, 4.0, 3.0],
        [2.0, 3.0, 4.0],
        [3.0, 4.0, 2.0],
        [3.0, 2.0, 4.0],
    ] {
        let mut editor = two_pauses_past_the_end();
        let mut left = order.to_vec();
        for _pass in 0..2 {
            left.retain(|&duration| {
                let Err(failure) = remove_by_duration(&mut editor, duration) else {
                    return false;
                };
                assert_eq!(duration, 4.0, "{order:?}: {failure}");
                assert_eq!(failure.to_string(), PAST_END_REFUSAL, "{order:?}");
                true
            });
        }

        assert!(left.is_empty(), "{order:?}: {left:?} stay");
        assert_places_with(&format!("{order:?}"), &editor, &[(40.0, 1.0)]);
    }
}

#[test]
fn a_new_duration_of_a_pause_moves_no_later_pause_of_a_project_that_does_not_render() {
    let editor = two_pauses_past_the_end();

    let refused = resize_pause(&editor, 0, seconds(60.0));

    assert_eq!(
        refused.map_err(|failure| failure.to_string()),
        Err(PAST_END_REFUSAL.to_owned())
    );
}

#[test]
fn a_filter_that_does_not_run_holds_each_pause_but_the_last_one() {
    let absent = AppliedFilter {
        kind: FilterKind::new("absent"),
        region: FilterRegion::All,
        options: FilterOptions::new(),
    };
    let project = EditProject {
        filters: vec![absent.clone(), pause(10.0, 2.0), pause(20.0, 1.0)],
        ..EditProject::from_recording(recording()).unwrap()
    };
    let mut editor = Editor::new(project, Arc::new(crate::filters::registry())).unwrap();
    let failure = editor.render().unwrap_err();

    let refused = remove_pause(&editor, 1);

    assert_eq!(
        refused.map_err(|refusal| refusal.to_string()),
        Err(format!(
            "Edit refused: the recording does not render, so this change can move a later pause. Start with the last pause of the panel, or correct this error first: {failure}"
        ))
    );
    for index in [2, 1] {
        let edit = remove_pause(&editor, index).unwrap().unwrap();
        editor.apply(edit).unwrap();
    }
    assert_eq!(editor.project().filters, vec![absent]);
}
