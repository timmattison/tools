//! Tests of the drag of the bar of an annotation.

use super::*;
use crate::annotation::{AnnotationId, AnnotationMarker, AnnotationPreset};
use crate::timeline::{AnnotationDrag, BarEnds, Span};

/// The place of each press, from the top. An annotation is on no track, thus
/// the place changes nothing.
const BAR_Y: f64 = 190.0;

/// The annotation `id` from `start` for `duration` seconds.
fn annotation(id: u64, start: f64, duration: f64) -> AnnotationMarker {
    AnnotationMarker {
        id: AnnotationId(id),
        start: seconds(start),
        duration: seconds(duration),
        content: AnnotationPreset::CalloutBox.content(format!("Text {id}")),
    }
}

/// `project` with annotation 1 from `start` for `duration` seconds.
fn with_annotation(mut project: EditProject, start: f64, duration: f64) -> EditProject {
    project.annotations.push(annotation(1, start, duration));
    project
}

/// One clip that fills the timeline of 60 s, and annotation 1 from `start` for
/// `duration` seconds. The only snap targets are 0 s, 60 s, and the playhead.
fn full_timeline(start: f64, duration: f64) -> EditProject {
    with_annotation(arranged(vec![vec![clip(1, 0.0, 60.0)]]), start, duration)
}

/// The press on annotation 1 of `project` at `x` pixels in the window of
/// `frame`, at the height `BAR_Y`.
fn press_at_x(project: &EditProject, x: f64, frame: Frame) -> AnnotationDrag {
    let pointer = Point { x, y: BAR_Y };
    AnnotationDrag::press_at(project, AnnotationId(1), pointer, frame)
        .expect("an annotation of the project")
}

/// The press on annotation 1 of `project` at `time` seconds, in the window of
/// `frame()`: 20 pixels for each second.
fn press_bar(project: &EditProject, time: f64) -> AnnotationDrag {
    press_at_x(project, frame().x_of(time), frame())
}

/// `drag` after a move of the pointer to `time` seconds, with the playhead at
/// zero.
fn to_time(drag: AnnotationDrag, project: &EditProject, time: f64) -> AnnotationDrag {
    to_time_with_playhead(drag, project, time, 0.0)
}

/// `drag` after a move of the pointer to `time` seconds, with the playhead at
/// `playhead` seconds.
fn to_time_with_playhead(
    drag: AnnotationDrag,
    project: &EditProject,
    time: f64,
    playhead: f64,
) -> AnnotationDrag {
    let pointer = Point {
        x: frame().x_of(time),
        y: BAR_Y,
    };
    drag.follow(pointer, frame(), project, playhead)
}

/// The time span of the first annotation of `project`.
fn held(project: &EditProject) -> Span {
    Span::of(project.annotations.first().expect("an annotation"))
}

/// The time span that `drag` gives the annotation of `project`.
fn span(drag: AnnotationDrag, project: &EditProject) -> Span {
    drag.span(project).expect("a drag that started")
}

/// The start and the duration of the annotation after the drop of `drag` on
/// `project`. The drop must give one `Edit::UpdateAnnotation` that keeps the
/// content of the annotation.
fn dropped(drag: AnnotationDrag, project: &EditProject) -> (f64, f64) {
    let edit = drag.drop_edit(project).expect("an edit that is good");
    let Some(Edit::UpdateAnnotation { annotation }) = edit else {
        panic!("one update of the annotation expected: {edit:?}");
    };
    let before = project.annotations.first().expect("an annotation");
    assert_eq!(annotation.id, before.id);
    assert_eq!(annotation.content, before.content);
    (annotation.start.get(), annotation.duration.get())
}

#[test]
fn a_drag_of_the_body_moves_the_start_by_the_time_of_the_distance_and_keeps_the_duration() {
    let project = full_timeline(10.0, 5.0);
    // 140 px at 20 px each second.
    let drag = to_time(press_bar(&project, 12.0), &project, 19.0);
    assert_close(span(drag, &project).start, 17.0);
    assert_eq!(span(drag, &project).duration, 5.0);
    let (start, duration) = dropped(drag, &project);
    assert_close(start, 17.0);
    assert_eq!(duration, 5.0);
}

#[test]
fn a_move_of_an_annotation_shorter_than_the_threshold_is_a_click() {
    let project = full_timeline(10.0, 5.0);
    let press = press_bar(&project, 12.0);
    let near = Point {
        x: frame().x_of(12.0) + DRAG_THRESHOLD - 0.1,
        y: BAR_Y,
    };
    let click = press.follow(near, frame(), &project, 0.0);
    assert_eq!(click.span(&project), None);
    assert_eq!(click.drop_edit(&project).expect("no error"), None);

    let far = Point {
        x: frame().x_of(12.0) + DRAG_THRESHOLD,
        y: BAR_Y,
    };
    let drag = press.follow(far, frame(), &project, 0.0);
    assert!(drag.span(&project).is_some());
}

#[test]
fn the_start_of_an_annotation_stops_at_zero() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 12.0), &project, -30.0);
    assert_eq!(dropped(drag, &project), (0.0, 5.0));
}

#[test]
fn a_move_stops_when_the_end_of_the_bar_is_at_the_end_of_the_timeline() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 12.0), &project, 500.0);
    assert_eq!(dropped(drag, &project), (55.0, 5.0));
}

#[test]
fn a_move_stops_at_the_end_of_the_clips_that_play() {
    // The render ends at 12 s, and it drops an annotation that starts later.
    let project = with_annotation(
        arranged(vec![vec![clip(1, 0.0, 60.0)], vec![clip(2, 2.0, 10.0)]]),
        5.0,
        3.0,
    );
    let drag = to_time(press_bar(&project, 6.0), &project, 40.0);
    assert_eq!(dropped(drag, &project), (9.0, 3.0));
}

#[test]
fn a_move_puts_a_bar_that_passes_the_end_wholly_into_the_timeline() {
    let project = full_timeline(58.0, 5.0);
    let drag = to_time(press_bar(&project, 59.0), &project, 58.5);
    assert_eq!(dropped(drag, &project), (55.0, 5.0));
}

#[test]
fn a_move_puts_a_bar_longer_than_the_timeline_at_zero() {
    let project = full_timeline(5.0, 100.0);
    let drag = to_time(press_bar(&project, 20.0), &project, 40.0);
    assert_eq!(dropped(drag, &project), (0.0, 100.0));
}

#[test]
fn a_moved_bar_snaps_to_the_targets_of_a_clip_drag() {
    // Annotation 1 is 5 s long. 10 px, the snap distance, is 0.5 s.
    let project = with_annotation(
        arranged(vec![vec![clip(1, 0.0, 20.0), clip(2, 30.0, 30.0)]]),
        10.0,
        5.0,
    );
    let moved_start = |start: f64, playhead: f64| {
        let press = press_bar(&project, 10.0);
        let drag = to_time_with_playhead(press, &project, start, playhead);
        span(drag, &project).start
    };
    assert_close(moved_start(20.4, 0.0), 20.0);
    assert_close(moved_start(25.3, 0.0), 25.0);
    assert_close(moved_start(40.4, 40.0), 40.0);
    assert_close(moved_start(40.4, 0.0), 40.4);
    assert_close(moved_start(0.4, 40.0), 0.0);
}

#[test]
fn a_moved_bar_that_snaps_to_no_target_starts_on_a_whole_millisecond() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 12.0), &project, 19.123_456);
    assert_eq!(span(drag, &project).start, 17.123);
}

#[test]
fn a_return_to_the_press_puts_the_annotation_back_and_gives_no_edit() {
    // A start off the millisecond comes back too.
    for start in [10.0, 10.0004] {
        let project = full_timeline(start, 5.0);
        let press = press_bar(&project, 12.0);
        let back = to_time(to_time(press, &project, 19.0), &project, 12.0);
        assert_close(span(back, &project).start, start);
        assert_eq!(
            back.drop_edit(&project).expect("no error"),
            None,
            "a start at {start}"
        );
    }
}

#[test]
fn a_move_to_a_place_that_is_not_finite_changes_nothing() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 12.0), &project, 19.0);
    assert!(drag.span(&project).is_some(), "the drag started");
    assert_eq!(to_time(drag, &project, f64::NAN), drag);
    assert_eq!(to_time(drag, &project, f64::INFINITY), drag);
}

#[test]
fn a_press_on_an_annotation_that_the_project_does_not_have_is_no_drag() {
    let project = full_timeline(10.0, 5.0);
    let pointer = Point { x: 240.0, y: BAR_Y };
    assert_eq!(
        AnnotationDrag::press_at(&project, AnnotationId(9), pointer, frame()),
        None
    );
}

#[test]
fn a_drop_of_an_annotation_that_the_project_lost_is_refused() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 12.0), &project, 19.0);
    let mut lost = project;
    lost.annotations.clear();
    let refused = drag.drop_edit(&lost).expect_err("no annotation to change");
    assert_eq!(
        refused.to_string(),
        NleError::EditError("annotation 1 does not exist".to_owned()).to_string()
    );
}

#[test]
fn a_drop_keeps_a_change_of_the_content_during_the_drag() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 12.0), &project, 19.0);
    let mut changed = project;
    let marker = changed.annotations.first_mut().expect("an annotation");
    marker.content.text_mut().text = "New text".to_owned();
    // `dropped` compares the content with the content of the project now.
    let (start, _) = dropped(drag, &changed);
    assert_close(start, 17.0);
}

/// A copy of `project` whose first annotation is from `start` for `duration`
/// seconds, as an undo during a drag can leave it.
fn with_times(project: &EditProject, start: f64, duration: f64) -> EditProject {
    let mut changed = project.clone();
    let marker = changed.annotations.first_mut().expect("an annotation");
    marker.start = seconds(start);
    marker.duration = seconds(duration);
    changed
}

#[test]
fn a_drop_keeps_a_change_of_the_other_time_during_the_drag() {
    let project = full_timeline(10.0, 5.0);

    let drag = to_time(press_bar(&project, 12.0), &project, 19.0);
    let changed = with_times(&project, 10.0, 8.0);
    assert_eq!(dropped(drag, &changed), (17.0, 8.0), "a move");

    let drag = to_time(press_bar(&project, 15.0), &project, 22.0);
    let changed = with_times(&project, 8.0, 5.0);
    assert_eq!(dropped(drag, &changed), (8.0, 14.0), "a drag of the handle");
}

#[test]
fn a_move_after_a_change_of_the_other_time_uses_that_time() {
    let project = full_timeline(10.0, 5.0);

    let changed = with_times(&project, 10.0, 8.0);
    let drag = to_time(press_bar(&project, 12.0), &changed, 500.0);
    assert_eq!(dropped(drag, &changed), (52.0, 8.0), "a move");

    let changed = with_times(&project, 8.0, 5.0);
    let drag = to_time(press_bar(&project, 15.0), &changed, 22.0);
    assert_eq!(dropped(drag, &changed), (8.0, 14.0), "a drag of the handle");

    // The start is now after the edge that the drag holds.
    let changed = with_times(&project, 20.0, 5.0);
    let drag = to_time(press_bar(&project, 15.0), &changed, 17.0);
    assert_eq!(
        dropped(drag, &changed),
        (20.0, MIN_TRIM_WIDTH / 20.0),
        "a handle before the start"
    );
}

#[test]
fn a_drop_at_the_time_that_an_undo_gave_back_during_the_drag_gives_no_edit() {
    // An edit that changes nothing clears the redo of the undone edit.
    let project = full_timeline(10.0, 5.0);
    // The grip, the time of the press, the project after the undo, and the
    // time of the pointer that puts the bar at the times of that project.
    let cases = [
        (Grip::Body, 12.0, with_times(&project, 0.0, 5.0), 2.0),
        (Grip::End, 15.0, with_times(&project, 10.0, 3.0), 13.0),
    ];
    let edits = cases.map(|(grip, time, undone, back)| {
        let press = press_bar(&project, time);
        assert_eq!(press.grip(), grip);
        let drag = to_time(to_time(press, &project, 22.0), &undone, back);
        assert_eq!(span(drag, &undone), held(&undone), "the span, {grip:?}");
        drag.drop_edit(&undone).expect("no error")
    });
    assert_eq!(edits, [None, None]);
}

#[test]
fn the_drop_after_an_undo_puts_the_annotation_where_the_drag_shows_it() {
    let project = full_timeline(10.0, 5.0);
    // The start and the duration that each undo gives back. The clips end at
    // 60 s.
    let undos = [
        (8.0, 5.0),
        (30.0, 5.0),
        (62.0, 5.0),
        (10.0, 10.0),
        (10.0, 2.0),
    ];
    let mut failures = Vec::new();
    for (grip, press_time) in [(Grip::Body, 10.0), (Grip::End, 15.0)] {
        for (undone_start, undone_duration) in undos {
            let undone = with_times(&project, undone_start, undone_duration);
            for time in [-30.0, 8.0, press_time, 14.8, 18.0, 19.8, 20.0, 100.0] {
                let press = press_bar(&project, press_time);
                assert_eq!(press.grip(), grip);
                let moved = |drag, on: &EditProject, to| to_time_with_playhead(drag, on, to, 20.0);
                let away = moved(press, &project, press_time + 8.0);
                let before = moved(away, &project, time);
                // The undo occurs here, and then the release moves the pointer
                // to the same place again.
                let still = span(before, &undone);
                let released = moved(before, &undone, time);
                let at_release = span(released, &undone);
                let case = format!(
                    "undo to {undone_start} s for {undone_duration} s, {grip:?} to {time} s"
                );
                let result = match released.drop_edit(&undone) {
                    Ok(None) => held(&undone),
                    Ok(Some(Edit::UpdateAnnotation { annotation })) => Span::of(&annotation),
                    other => {
                        failures.push(format!("{case}: the drop gives {other:?}"));
                        continue;
                    }
                };
                let agrees = |shown: Span| {
                    (shown.start - result.start).abs() <= TOLERANCE
                        && (shown.duration - result.duration).abs() <= TOLERANCE
                };
                if !(agrees(still) && agrees(at_release)) {
                    failures.push(format!(
                        "{case}: shown before the release {still:?}, \
                         shown at the release {at_release:?}, result {result:?}"
                    ));
                }
            }
        }
    }
    assert!(
        failures.is_empty(),
        "the drag and its drop do not agree in {} cases:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_drop_of_an_annotation_is_one_undo() {
    let project = full_timeline(10.0, 5.0);
    let edit = to_time(press_bar(&project, 12.0), &project, 19.0)
        .drop_edit(&project)
        .expect("an edit that is good")
        .expect("an edit to apply");
    let before = project.clone();
    let mut editor = crate::editor::Editor::new(project, Arc::new(crate::filters::registry()))
        .expect("an editor");
    editor.apply(edit).expect("the edit applies");
    let moved = editor.project().annotations.first().expect("an annotation");
    assert_close(moved.start.get(), 17.0);
    assert!(editor.undo(), "one undo");
    assert_eq!(editor.project(), &before);
    assert!(!editor.can_undo(), "the drop is one edit");
}

/// A timeline of 60 s whose clips play for 12 s: clip 2 cuts clip 1 at 2 s and
/// ends at 12 s. It holds annotation 1 from `start` for `duration` seconds.
fn cut_short(start: f64, duration: f64) -> EditProject {
    let tracks = vec![vec![clip(1, 0.0, 60.0)], vec![clip(2, 2.0, 10.0)]];
    with_annotation(arranged(tracks), start, duration)
}

/// Whether the bar of annotation 1 of `project` has a handle in the window of
/// `frame`.
fn has_handle(project: &EditProject, frame: Frame) -> bool {
    let marker = project.annotations.first().expect("an annotation");
    BarEnds::of(project).has_handle(Span::of(marker), frame)
}

#[test]
fn a_drag_of_the_right_edge_changes_the_duration_and_keeps_the_start() {
    let project = full_timeline(10.0, 5.0);
    for (to, duration) in [(22.0, 12.0), (13.0, 3.0)] {
        let drag = to_time(press_bar(&project, 15.0), &project, to);
        assert_eq!(drag.grip(), Grip::End);
        assert_eq!(dropped(drag, &project), (10.0, duration));
    }
}

#[test]
fn a_press_on_the_last_8_px_of_a_bar_grips_its_right_edge_and_the_rest_moves_it() {
    // The bar is from 200 px to 300 px.
    let project = full_timeline(10.0, 5.0);
    let grip_at = |x: f64| press_at_x(&project, x, frame()).grip();
    assert_eq!(grip_at(300.0 - HANDLE_WIDTH), Grip::End);
    assert_eq!(grip_at(300.0 - HANDLE_WIDTH - 0.1), Grip::Body);
    // The left edge has no handle of its own.
    assert_eq!(grip_at(200.0), Grip::Body);
}

#[test]
fn a_drag_of_the_right_edge_stops_at_the_end_of_the_timeline() {
    let project = full_timeline(50.0, 5.0);
    let drag = to_time(press_bar(&project, 55.0), &project, 500.0);
    assert_eq!(dropped(drag, &project), (50.0, 10.0));
}

#[test]
fn a_drag_of_the_right_edge_leaves_the_bar_at_least_the_minimum_width() {
    let project = full_timeline(10.0, 5.0);
    let drag = to_time(press_bar(&project, 15.0), &project, -30.0);
    let (start, duration) = dropped(drag, &project);
    assert_eq!(start, 10.0);
    // 24 px at 20 px each second.
    assert_close(duration, MIN_TRIM_WIDTH / 20.0);
}

#[test]
fn a_zoom_out_during_the_drag_of_the_right_edge_does_not_make_a_short_bar_longer() {
    // The bar is 50 px wide at 100 px each second, and 10 px at 20 px.
    let project = full_timeline(10.0, 0.5);
    let press = press_at_x(&project, zoomed_frame().x_of(10.5), zoomed_frame());
    assert_eq!(press.grip(), Grip::End);
    let drag = to_time(press, &project, 0.0);
    assert_eq!(
        span(drag, &project),
        Span {
            start: 10.0,
            duration: 0.5
        }
    );
}

#[test]
fn the_right_edge_snaps_to_the_targets_of_a_clip_drag() {
    // 10 px, the snap distance, is 0.5 s.
    let project = with_annotation(
        arranged(vec![vec![clip(1, 0.0, 20.0), clip(2, 30.0, 30.0)]]),
        10.0,
        5.0,
    );
    let moved_end = |end: f64, playhead: f64| {
        let drag = to_time_with_playhead(press_bar(&project, 15.0), &project, end, playhead);
        assert_eq!(span(drag, &project).start, 10.0);
        span(drag, &project).end()
    };
    assert_close(moved_end(20.4, 0.0), 20.0);
    assert_close(moved_end(29.7, 0.0), 30.0);
    assert_close(moved_end(40.4, 40.0), 40.0);
    assert_close(moved_end(40.4, 0.0), 40.4);
}

#[test]
fn the_duration_of_a_resized_bar_has_no_rounding_error() {
    // In doubles, 12.5 - 10.2 is 2.3000000000000007. The form of the panel
    // shows the duration as text.
    let project = full_timeline(10.2, 5.0);
    let drag = to_time(press_bar(&project, 15.2), &project, 12.5);
    assert_eq!(dropped(drag, &project), (10.2, 2.3));
}

#[test]
fn the_start_of_a_bar_whose_end_snaps_has_no_rounding_error() {
    // In doubles, 30.1 - 5.2 is 24.900000000000002. Clip 2 has no length, and
    // its start is the target of the end of the bar.
    let project = with_annotation(
        arranged(vec![vec![clip(1, 0.0, 60.0)], vec![clip(2, 30.1, 0.0)]]),
        10.0,
        5.2,
    );
    let drag = to_time(press_bar(&project, 10.0), &project, 24.7);
    assert_eq!(dropped(drag, &project), (24.9, 5.2));
}

#[test]
fn a_return_of_the_right_edge_to_the_press_gives_no_edit() {
    // An end off the millisecond comes back too.
    for duration in [5.0, 5.0004] {
        let project = full_timeline(10.0, duration);
        let press = press_bar(&project, 15.0);
        assert_eq!(press.grip(), Grip::End);
        let back = to_time(to_time(press, &project, 22.0), &project, 15.0);
        assert!(back.span(&project).is_some(), "the drag started");
        assert_eq!(
            back.drop_edit(&project).expect("no error"),
            None,
            "a duration of {duration}"
        );
    }
}

#[test]
fn the_right_edge_of_a_bar_that_passes_the_timeline_is_at_the_end_of_the_timeline() {
    // The bar ends at 63 s, but the window cannot scroll past 60 s.
    let project = full_timeline(50.0, 13.0);
    assert!(has_handle(&project, frame()));
    let press = press_bar(&project, 60.0);
    assert_eq!(press.grip(), Grip::End);
    let shorter = to_time(press, &project, 57.0);
    assert_eq!(dropped(shorter, &project), (50.0, 7.0));
    // The edge back at the end of the timeline shows no change, thus the drop
    // gives no edit.
    let back = to_time(shorter, &project, 60.0);
    assert_eq!(back.drop_edit(&project).expect("no error"), None);
}

#[test]
fn the_right_edge_of_a_bar_past_the_clips_that_play_goes_to_the_end_of_those_clips() {
    // The bar shows from 5 s to 30 s, and the clips play until 12 s.
    let project = cut_short(5.0, 25.0);
    let press = press_bar(&project, 30.0);
    assert_eq!(press.grip(), Grip::End);
    let drag = to_time(press, &project, 28.0);
    assert_eq!(dropped(drag, &project), (5.0, 7.0));
}

#[test]
fn a_bar_has_a_handle_from_the_minimum_trim_width() {
    let minimum = MIN_TRIM_WIDTH / 20.0;
    assert!(has_handle(&full_timeline(10.0, minimum), frame()));
    let narrow = full_timeline(10.0, minimum - 0.01);
    assert!(!has_handle(&narrow, frame()));
    assert!(has_handle(&narrow, zoomed_frame()));
    // A press on the last pixels of a bar with no handle moves the bar.
    let press = press_bar(&narrow, 10.0 + minimum - 0.02);
    assert_eq!(press.grip(), Grip::Body);
}

#[test]
fn a_bar_that_a_drag_leaves_at_the_minimum_width_keeps_its_handle() {
    let project = with_annotation(arranged(vec![vec![clip(1, 0.2, 60.0)]]), 10.0, 5.0);
    let window = uneven_frame();
    let press = press_at_x(&project, window.x_of(15.0), window);
    assert_eq!(press.grip(), Grip::End);
    let pointer = Point {
        x: window.x_of(0.0),
        y: BAR_Y,
    };
    let drag = press.follow(pointer, window, &project, 0.0);
    let (start, duration) = dropped(drag, &project);
    let after = with_times(&project, start, duration);
    assert!(has_handle(&after, window), "a duration of {duration}");
    let marker = after.annotations.first().expect("an annotation");
    let right = window.x_of(Span::of(marker).end());
    assert_eq!(press_at_x(&after, right - 1.0, window).grip(), Grip::End);
}

#[test]
fn a_bar_with_less_than_the_minimum_width_in_the_timeline_has_no_handle() {
    // The bar is 5 s long, but only 1 s of it is in the timeline.
    assert!(!has_handle(&full_timeline(59.0, 5.0), frame()));
}

#[test]
fn a_bar_with_less_than_the_minimum_width_before_the_end_of_the_clips_that_play_has_no_handle() {
    // The clips play for 12 s, and 24 px is 1.2 s.
    assert!(has_handle(&cut_short(10.7, 5.0), frame()));
    for start in [10.9, 11.9] {
        let project = cut_short(start, 5.0);
        assert!(!has_handle(&project, frame()), "a start at {start}");
        let press = press_bar(&project, start + 4.9);
        assert_eq!(press.grip(), Grip::Body, "a start at {start}");
    }
}

#[test]
fn a_bar_that_starts_after_the_clips_that_play_has_no_handle() {
    // No duration puts such a bar into the timeline. A move does.
    for start in [12.0, 30.0] {
        let project = cut_short(start, 5.0);
        assert!(!has_handle(&project, frame()), "a start at {start}");
        let press = press_bar(&project, start + 5.0);
        assert_eq!(press.grip(), Grip::Body);
        let drag = to_time(press, &project, start + 6.0);
        assert_eq!(dropped(drag, &project), (7.0, 5.0));
    }
}

#[test]
fn a_drag_of_the_right_edge_changes_nothing_when_the_annotation_now_starts_after_the_clips_that_play(
) {
    let project = cut_short(5.0, 5.0);
    let press = press_bar(&project, 10.0);
    assert_eq!(press.grip(), Grip::End);
    let drag = to_time(press, &project, 9.0);
    let changed = with_times(&project, 30.0, 5.0);
    let drag = to_time(drag, &changed, 8.5);
    assert_eq!(drag.drop_edit(&changed).expect("no error"), None);
}

/// Each case of a bar that passes the end of the clips that play: the project,
/// the time of a press on the bar, the grip of that press, and a time that is
/// far from the press. A clamp changes the time span of each of these bars.
fn passing_bars() -> [(EditProject, f64, Grip, f64); 2] {
    [
        (full_timeline(58.0, 3.0), 59.0, Grip::Body, 40.0),
        (cut_short(5.0, 25.0), 30.0, Grip::End, 20.0),
    ]
}

/// Asserts that `drag`, a drag on `project`, started, that it shows the time
/// span of the annotation of `project`, and that its drop gives no edit.
fn assert_unchanged(drag: AnnotationDrag, project: &EditProject) {
    let grip = drag.grip();
    let held = held(project);
    assert_eq!(drag.span(project), Some(held), "the span, {grip:?}");
    assert_eq!(
        drag.drop_edit(project).expect("no error"),
        None,
        "the edit, {grip:?}"
    );
}

#[test]
fn a_move_straight_down_on_a_bar_that_passes_the_end_changes_nothing() {
    for (project, time, grip, _) in passing_bars() {
        let press = press_bar(&project, time);
        assert_eq!(press.grip(), grip);
        let below = Point {
            x: frame().x_of(time),
            y: BAR_Y + DRAG_THRESHOLD,
        };
        let drag = press.follow(below, frame(), &project, 0.0);
        assert_unchanged(drag, &project);
    }
}

#[test]
fn a_return_to_the_press_on_a_bar_that_passes_the_end_changes_nothing() {
    for (project, time, grip, far) in passing_bars() {
        let press = press_bar(&project, time);
        assert_eq!(press.grip(), grip);
        let back = to_time(to_time(press, &project, far), &project, time);
        assert_unchanged(back, &project);
    }
}
