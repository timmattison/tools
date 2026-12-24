//! Tests of the drag of the bar of an annotation.

use super::*;
use crate::annotation::{AnnotationId, AnnotationMarker, AnnotationPreset};
use crate::timeline::{AnnotationDrag, Span};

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

/// The press on annotation 1 of `project` at `time` seconds, in the window of
/// `frame()`: 20 pixels for each second.
fn press_bar(project: &EditProject, time: f64) -> AnnotationDrag {
    let pointer = Point {
        x: frame().x_of(time),
        y: BAR_Y,
    };
    AnnotationDrag::press_at(project, AnnotationId(1), pointer, frame())
        .expect("an annotation of the project")
}

/// `drag` after a move of the pointer to `time` seconds, with the playhead at
/// zero.
fn to_time(drag: AnnotationDrag, project: &EditProject, time: f64) -> AnnotationDrag {
    let pointer = Point {
        x: frame().x_of(time),
        y: BAR_Y,
    };
    drag.follow(pointer, frame(), project, 0.0)
}

/// The time span that `drag` gives its annotation.
fn span(drag: AnnotationDrag) -> Span {
    drag.span().expect("a drag that started")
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
    assert_close(span(drag).start, 17.0);
    assert_eq!(span(drag).duration, 5.0);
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
    assert_eq!(click.span(), None);
    assert_eq!(click.drop_edit(&project).expect("no error"), None);

    let far = Point {
        x: frame().x_of(12.0) + DRAG_THRESHOLD,
        y: BAR_Y,
    };
    assert!(press.follow(far, frame(), &project, 0.0).span().is_some());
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
    // Clip 2 cuts clip 1 at 2 s and ends at 12 s. Thus the render ends at
    // 12 s, and it drops an annotation that starts later.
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
        let pointer = Point {
            x: frame().x_of(start),
            y: BAR_Y,
        };
        span(press_bar(&project, 10.0).follow(pointer, frame(), &project, playhead)).start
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
    assert_eq!(span(drag).start, 17.123);
}

#[test]
fn a_return_to_the_press_puts_the_annotation_back_and_gives_no_edit() {
    // A start off the millisecond comes back too.
    for start in [10.0, 10.0004] {
        let project = full_timeline(start, 5.0);
        let press = press_bar(&project, 12.0);
        let back = to_time(to_time(press, &project, 19.0), &project, 12.0);
        assert_close(span(back).start, start);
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
    assert!(drag.span().is_some(), "the drag started");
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
    marker.content.text = "New text".to_owned();
    // `dropped` compares the content with the content of the project now.
    let (start, _) = dropped(drag, &changed);
    assert_close(start, 17.0);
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
