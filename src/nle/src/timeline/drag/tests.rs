//! Tests of the drag of a clip.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::timeline::{Extent, View};
use crate::types::{Clip, Recording, Seconds, TimelineTrack, TrackId, Transition};

mod annotation;

/// The largest difference between two floats that the tests accept.
const TOLERANCE: f64 = 1e-9;
/// The place of the press of most tests, from the top.
const PRESS_Y: f64 = 20.0;
/// The `expect` text of a press on a clip that a track of the project holds.
const ON_A_TRACK: &str = "a press on a clip of a track";

/// Fails the test when `actual` is not within `TOLERANCE` of `expected`.
fn assert_close(actual: f64, expected: f64) {
    assert!(
        (actual - expected).abs() <= TOLERANCE,
        "{actual} is not {expected}"
    );
}

/// The window of a project of 60 seconds in 1,200 pixels: 20 pixels for each
/// second, from time zero.
fn frame() -> Frame {
    View::default().frame(Extent::new(60.0, 1200.0))
}

/// The window of a project of 60 seconds in 6,000 pixels: 100 pixels for each
/// second, from time zero. A distance in pixels is thus a different time than
/// in `frame`.
fn zoomed_frame() -> Frame {
    let zoomed = View::default().frame(Extent::new(60.0, 6000.0));
    assert_close(zoomed.pixels_per_second(), 100.0);
    zoomed
}

/// The window of a project of 60.2 seconds in 1,180 pixels. The smallest block
/// at this zoom is 23.999999999999993 px wide in doubles, a rounding error
/// below `MIN_TRIM_WIDTH`.
fn uneven_frame() -> Frame {
    View::default().frame(Extent::new(60.2, 1180.0))
}

/// A time in seconds.
fn seconds(value: f64) -> Seconds {
    Seconds::new(value).expect("a valid time")
}

/// A recording of 60 seconds with no event.
fn source() -> Arc<Recording> {
    Arc::new(Recording {
        version: 2,
        width: 80,
        height: 24,
        timestamp: 0.0,
        duration: 60.0,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    })
}

/// The clip `id` of `length` seconds from the start of the source, at
/// `start` seconds on the timeline.
fn clip(id: u64, start: f64, length: f64) -> Clip {
    Clip {
        id: ClipId(id),
        source: source(),
        in_point: Seconds::ZERO,
        out_point: seconds(length),
        timeline_offset: seconds(start),
        transition: Transition::Cut,
    }
}

/// A project with one track for each list of clips, in order. The ids of the
/// tracks count from 1.
fn arranged(tracks: Vec<Vec<Clip>>) -> EditProject {
    let mut project = EditProject::default();
    for (index, clips) in (1..).zip(tracks) {
        project.timeline.push(TimelineTrack {
            id: TrackId(index),
            clips: clips.iter().map(|clip| clip.id).collect(),
        });
        project.clips.extend(clips);
    }
    project
}

/// Three tracks. The first holds clip 1, 10 s long at 20 s, and the other two
/// are empty.
fn one_clip() -> EditProject {
    arranged(vec![vec![clip(1, 20.0, 10.0)], Vec::new(), Vec::new()])
}

/// The press at `pointer` on the body of the block of the clip `id` of
/// `project`, in the window of `frame`, for a drag of `kind`.
fn press_in(
    project: &EditProject,
    id: u64,
    pointer: Point,
    frame: Frame,
    kind: DragKind,
) -> ClipDrag {
    ClipDrag::press(project, ClipId(id), Grip::Body, pointer, frame, kind).expect(ON_A_TRACK)
}

/// The press at `x` and `y` on the clip `id` of `project`.
fn press(project: &EditProject, id: u64, x: f64, y: f64) -> ClipDrag {
    press_in(project, id, Point { x, y }, frame(), DragKind::Move)
}

/// The press at `x` and `y` on the part `grip` of the block of the clip `id`
/// of `project`, for a move drag.
fn press_grip(project: &EditProject, id: u64, grip: Grip, x: f64, y: f64) -> ClipDrag {
    ClipDrag::press(
        project,
        ClipId(id),
        grip,
        Point { x, y },
        frame(),
        DragKind::Move,
    )
    .expect(ON_A_TRACK)
}

/// `drag` after a move of the pointer to `x` and `y` on `project`, with the
/// playhead at zero.
fn moved(drag: ClipDrag, project: &EditProject, x: f64, y: f64) -> ClipDrag {
    drag.follow(Point { x, y }, frame(), project, 0.0)
}

/// Where `drag` puts its clip of `project`.
fn placement(drag: ClipDrag, project: &EditProject) -> Placement {
    drag.placement(project).expect("a drag that started")
}

/// The press on clip 1 of `one_clip` at 22.5 s, which is 2.5 s into the clip.
fn grab_one_clip(project: &EditProject) -> ClipDrag {
    press(project, 1, 450.0, PRESS_Y)
}

#[test]
fn a_move_shorter_than_the_threshold_is_a_click() {
    let project = one_clip();
    let drag = grab_one_clip(&project);
    for (x, y) in [
        (453.0, PRESS_Y),
        (452.5, PRESS_Y + 2.5),
        (450.0, PRESS_Y - 3.9),
    ] {
        let after = moved(drag, &project, x, y);
        assert_eq!(after.placement(&project), None, "a move to {x}, {y}");
        assert_eq!(after.offset(&project, 20.0), None, "a move to {x}, {y}");
        assert_eq!(after.drop_edit(&project).expect("an edit"), None);
    }
}

#[test]
fn a_move_of_the_threshold_starts_the_drag() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, 454.0, PRESS_Y);
    let place = placement(drag, &project);
    assert_eq!(place.track, 0);
    assert_close(place.start, 20.2);
}

#[test]
fn a_drag_stays_a_drag_when_the_pointer_comes_back_near_the_press() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, 460.0, PRESS_Y);
    let back = moved(drag, &project, 451.0, PRESS_Y);
    assert_close(placement(back, &project).start, 20.05);
}

#[test]
fn the_clip_keeps_the_time_of_the_press_under_the_pointer() {
    let project = one_clip();
    // 650 px is 32.5 s, and the press was 2.5 s into the clip.
    let drag = moved(grab_one_clip(&project), &project, 650.0, PRESS_Y);
    assert_close(placement(drag, &project).start, 30.0);
}

#[test]
fn the_start_of_the_clip_stops_at_zero() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, -500.0, PRESS_Y);
    assert_close(placement(drag, &project).start, 0.0);
}

#[test]
fn the_start_of_the_clip_is_on_a_whole_millisecond() {
    let project = one_clip();
    // 650.012 px is 32.5006 s, thus the start is 30.0006 s.
    let drag = moved(grab_one_clip(&project), &project, 650.012, PRESS_Y);
    assert_close(placement(drag, &project).start, 30.001);
}

#[test]
fn a_vertical_move_of_half_a_track_or_more_moves_the_clip_to_the_next_track() {
    let project = one_clip();
    let drag = grab_one_clip(&project);
    let half = TRACK_HEIGHT / 2.0;
    for (down, track) in [
        (half - 1.0, 0),
        (half, 1),
        (TRACK_HEIGHT + half + 5.0, 2),
        (10.0 * TRACK_HEIGHT, 2),
        (-TRACK_HEIGHT, 0),
    ] {
        let after = moved(drag, &project, 450.0, PRESS_Y + down);
        let place = placement(after, &project);
        assert_eq!(place.track, track, "a move of {down} px down");
        assert_close(place.start, 20.0);
    }
}

#[test]
fn the_block_of_the_clip_moves_by_the_change_of_its_place() {
    let project = one_clip();
    let drag = moved(
        grab_one_clip(&project),
        &project,
        650.0,
        PRESS_Y + TRACK_HEIGHT,
    );
    let (right, down) = drag.offset(&project, 20.0).expect("an offset");
    // 10 s later at 20 px each second, and one track down.
    assert_close(right, 200.0);
    assert_close(down, TRACK_HEIGHT);
}

#[test]
fn the_block_of_the_clip_moves_by_the_change_of_its_place_at_the_zoom_of_the_window() {
    let project = one_clip();
    let zoomed = zoomed_frame();
    // The press is at 22.5 s, which is 2.5 s into the clip.
    let drag = press_in(
        &project,
        1,
        Point {
            x: zoomed.x_of(22.5),
            y: PRESS_Y,
        },
        zoomed,
        DragKind::Move,
    );
    let pointer = Point {
        x: zoomed.x_of(32.5),
        y: PRESS_Y + TRACK_HEIGHT,
    };
    let drag = drag.follow(pointer, zoomed, &project, 0.0);
    let (right, down) = drag
        .offset(&project, zoomed.pixels_per_second())
        .expect("an offset");
    // 10 s later at 100 px each second, and one track down.
    assert_close(right, 1000.0);
    assert_close(down, TRACK_HEIGHT);
}

#[test]
fn a_drop_gives_one_move_of_the_clip_to_its_new_place() {
    let project = one_clip();
    let drag = moved(
        grab_one_clip(&project),
        &project,
        650.0,
        PRESS_Y + TRACK_HEIGHT,
    );
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::MoveClip {
            id: ClipId(1),
            track: TrackId(2),
            timeline_offset: seconds(30.0),
        })
    );
}

#[test]
fn a_drop_on_another_track_at_the_start_of_the_press_gives_a_move() {
    let project = one_clip();
    let drag = moved(
        grab_one_clip(&project),
        &project,
        450.0,
        PRESS_Y + TRACK_HEIGHT,
    );
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::MoveClip {
            id: ClipId(1),
            track: TrackId(2),
            timeline_offset: seconds(20.0),
        })
    );
}

#[test]
fn a_drop_at_the_place_of_the_press_gives_no_edit() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, 550.0, PRESS_Y);
    let back = moved(drag, &project, 450.0, PRESS_Y);
    assert!(back.placement(&project).is_some(), "the drag started");
    assert_eq!(back.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_drop_at_the_place_of_the_press_gives_no_edit_for_a_start_off_the_millisecond() {
    // A start that snaps to no target goes to the nearest whole millisecond,
    // or to its start at the press when that is as near. The nearest whole
    // millisecond of 20.0004 s is 20 s, and that of 20.0005 s is 20.001 s.
    // The start at the press is nearer than both.
    for start in [20.0004, 20.0005] {
        let project = arranged(vec![vec![clip(1, start, 10.0)]]);
        let drag = moved(press(&project, 1, 450.0, PRESS_Y), &project, 550.0, PRESS_Y);
        let back = moved(drag, &project, 450.0, PRESS_Y);
        assert!(back.placement(&project).is_some(), "the drag started");
        assert_eq!(
            back.drop_edit(&project).expect("an edit"),
            None,
            "a start at {start}"
        );
    }
}

#[test]
fn a_press_on_a_clip_on_no_track_is_no_drag() {
    let mut project = one_clip();
    project.clips.push(clip(2, 0.0, 5.0));
    let drag = ClipDrag::press(
        &project,
        ClipId(2),
        Grip::Body,
        Point { x: 50.0, y: 0.0 },
        frame(),
        DragKind::Move,
    );
    assert_eq!(drag, None);
}

/// Two tracks. The first holds clip 1 from 0 s to 10 s and clip 2 from 30 s
/// to 40 s. The second holds clip 3 from 15 s to 20 s, the clip that the snap
/// tests move, and clip 4 from 54 s to 58 s.
fn four_clips() -> EditProject {
    arranged(vec![
        vec![clip(1, 0.0, 10.0), clip(2, 30.0, 10.0)],
        vec![clip(3, 15.0, 5.0), clip(4, 54.0, 4.0)],
    ])
}

/// The start of clip 3 of `project` after a drag that puts its start at
/// `start` seconds before the snap, with the playhead at `playhead` seconds.
fn snapped(project: &EditProject, start: f64, playhead: f64) -> f64 {
    snapped_in(project, start, playhead, frame())
}

/// The start of clip 3 of `project` after a drag in the window of `frame`
/// that puts its start at `start` seconds before the snap, with the playhead
/// at `playhead` seconds.
fn snapped_in(project: &EditProject, start: f64, playhead: f64, frame: Frame) -> f64 {
    // The press is at the start of the clip, so the start follows the pointer.
    let at = |time: f64| Point {
        x: frame.x_of(time),
        y: PRESS_Y,
    };
    let drag = press_in(project, 3, at(15.0), frame, DragKind::Move);
    placement(drag.follow(at(start), frame, project, playhead), project).start
}

#[test]
fn the_start_snaps_to_the_end_of_a_clip_on_another_track() {
    assert_close(snapped(&four_clips(), 10.3, 0.0), 10.0);
}

#[test]
fn the_end_snaps_to_the_start_of_a_clip_on_another_track() {
    // The clip is 5 s long, so its end is at 29.8 s, 4 px from clip 2.
    assert_close(snapped(&four_clips(), 24.8, 0.0), 25.0);
}

#[test]
fn an_edge_snaps_to_an_edge_of_a_clip_on_its_own_track() {
    assert_close(snapped(&four_clips(), 57.8, 0.0), 58.0);
}

#[test]
fn the_clip_snaps_to_the_playhead() {
    assert_close(snapped(&four_clips(), 45.0, 45.3), 45.3);
}

#[test]
fn the_clip_snaps_to_time_zero() {
    let project = arranged(vec![vec![clip(3, 15.0, 5.0)]]);
    assert_close(snapped(&project, 0.4, 30.0), 0.0);
}

#[test]
fn an_edge_snaps_within_the_snap_distance_and_not_past_it() {
    let project = four_clips();
    // 9.8 px and 10.2 px from the end of clip 1, at 20 px each second.
    assert_close(snapped(&project, 10.49, 0.0), 10.0);
    assert_close(snapped(&project, 10.51, 0.0), 10.51);
}

#[test]
fn the_snap_distance_is_in_pixels_at_the_zoom_of_the_window() {
    let project = four_clips();
    let zoomed = zoomed_frame();
    // 9 px and 11 px from the end of clip 1, at 100 px each second.
    assert_close(snapped_in(&project, 10.09, 0.0, zoomed), 10.0);
    assert_close(snapped_in(&project, 10.11, 0.0, zoomed), 10.11);
}

#[test]
fn the_nearest_target_wins() {
    // The end of clip 1 is 5 px away, and the playhead is 3 px away.
    assert_close(snapped(&four_clips(), 10.25, 10.4), 10.4);
}

#[test]
fn a_nearer_end_edge_wins_over_a_start_edge() {
    // The end of the clip is at 29.8 s, 4 px from clip 2, and its start is
    // 6 px from the playhead.
    assert_close(snapped(&four_clips(), 24.8, 24.5), 25.0);
}

#[test]
fn a_nearer_start_edge_wins_over_an_end_edge() {
    // The start of the clip is 2 px from the playhead, and its end is at
    // 29.8 s, 4 px from clip 2.
    assert_close(snapped(&four_clips(), 24.8, 24.9), 24.9);
}

#[test]
fn a_clip_does_not_snap_to_its_own_edges() {
    // The clip was at 15 s, 4 px away.
    assert_close(snapped(&four_clips(), 15.2, 0.0), 15.2);
}

/// Two tracks. The first holds three clips one after the other: clip 1 from
/// 0 s to 10 s, clip 2 from 10 s to 14 s (its middle is at 12 s), and clip 3
/// from 14 s to 30 s (its middle is at 22 s). The second is empty.
fn three_in_a_row() -> EditProject {
    arranged(vec![
        vec![clip(1, 0.0, 10.0), clip(2, 10.0, 4.0), clip(3, 14.0, 16.0)],
        Vec::new(),
    ])
}

/// The press at `time` seconds on the clip `id` of `project`, for a drag that
/// reorders.
fn reorder_press(project: &EditProject, id: u64, time: f64) -> ClipDrag {
    press_in(
        project,
        id,
        Point {
            x: frame().x_of(time),
            y: PRESS_Y,
        },
        frame(),
        DragKind::Reorder,
    )
}

/// `drag` after a move of the pointer to `time` seconds, at the height of the
/// press.
fn moved_to(drag: ClipDrag, project: &EditProject, time: f64) -> ClipDrag {
    moved(drag, project, frame().x_of(time), PRESS_Y)
}

#[test]
fn a_reorder_drag_past_the_middle_of_the_next_clip_puts_the_clip_after_it() {
    let project = three_in_a_row();
    // The press is 5 s into clip 1, so the end of the clip is 5 s right of
    // the pointer, and 12.5 s is past the middle of clip 2.
    let drag = moved_to(reorder_press(&project, 1, 5.0), &project, 7.5);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 1));
    assert_close(place.time, 14.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(1),
            index: 1
        })
    );
}

#[test]
fn a_reorder_drag_past_the_last_clip_marks_the_end_of_the_last_clip() {
    let project = three_in_a_row();
    // The end of the clip is at 22.5 s, past the middle of clip 3.
    let drag = moved_to(reorder_press(&project, 1, 5.0), &project, 17.5);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 2));
    assert_close(place.time, 30.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(1),
            index: 2
        })
    );
}

#[test]
fn a_reorder_drag_past_the_middle_of_the_clip_before_puts_the_clip_before_it() {
    let project = three_in_a_row();
    // The press is 6 s into clip 3. The start of the clip is at 11.9 s, before
    // the middle of clip 2 and after the middle of clip 1.
    let drag = moved_to(reorder_press(&project, 3, 20.0), &project, 17.9);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 1));
    assert_close(place.time, 10.0);
    // The start of the clip is at 4.9 s, before the middle of clip 1.
    let drag = moved_to(drag, &project, 10.9);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 0));
    assert_close(place.time, 0.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(3),
            index: 0
        })
    );
}

#[test]
fn a_reorder_drag_counts_the_play_order_of_the_track() {
    let mut project = three_in_a_row();
    // The list of the track is not the play order. The play order is by start.
    if let Some(track) = project.timeline.first_mut() {
        track.clips = vec![ClipId(3), ClipId(1), ClipId(2)];
    }
    let drag = moved_to(reorder_press(&project, 3, 20.0), &project, 17.9);
    let place = drag.insertion().expect("an insertion");
    assert_eq!(place.index, 1);
    assert_close(place.time, 10.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(3),
            index: 1
        })
    );
}

/// Two tracks. The first holds clip 1 from 0 s to 40 s (its middle is at
/// 20 s) and clip 2 from 10 s to 14 s (its middle is at 12 s), which lies
/// inside clip 1. The play order is 1, 2. The second track is empty.
fn a_clip_inside_another() -> EditProject {
    arranged(vec![
        vec![clip(1, 0.0, 40.0), clip(2, 10.0, 4.0)],
        Vec::new(),
    ])
}

#[test]
fn a_reorder_drag_to_the_right_past_the_middle_of_a_clip_before_it_marks_no_place() {
    let project = a_clip_inside_another();
    // The end of clip 2 moves to 14.5 s. No other middle is before it.
    let drag = moved_to(reorder_press(&project, 2, 12.0), &project, 12.5);
    assert!(drag.insertion().is_none());
    assert_eq!(drag.drop_edit(&project).expect("no error"), None);
    // The end moves to 25 s. The middle of clip 1 is before it, but clip 1
    // is already before clip 2.
    let drag = moved_to(drag, &project, 23.0);
    assert!(drag.insertion().is_none());
    assert_eq!(drag.drop_edit(&project).expect("no error"), None);
}

#[test]
fn a_reorder_drag_to_the_left_puts_a_clip_before_the_clip_that_holds_it() {
    let project = a_clip_inside_another();
    // The start of clip 2 moves to 9.5 s. No other middle is before it, so
    // clip 2 goes before clip 1.
    let drag = moved_to(reorder_press(&project, 2, 12.0), &project, 11.5);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 0));
    assert_close(place.time, 0.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(2),
            index: 0
        })
    );
}

#[test]
fn a_reorder_drag_to_the_right_puts_a_clip_after_the_clip_that_lies_inside_it() {
    let project = a_clip_inside_another();
    // The end of clip 1 moves to 40.5 s. The middle of clip 2 is before it,
    // so clip 1 goes after clip 2, and the mark is at the end of clip 2.
    let drag = moved_to(reorder_press(&project, 1, 20.0), &project, 20.5);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 1));
    assert_close(place.time, 14.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(1),
            index: 1
        })
    );
}

#[test]
fn a_reorder_drag_to_the_right_counts_the_other_middles_before_the_end() {
    // Clip 1 is from 10 s to 20 s (middle 15 s). Clip 2 is from 12 s to 14 s
    // (middle 13 s), inside clip 1. Clip 3 is from 25 s to 35 s (middle 30 s).
    let project = arranged(vec![
        vec![clip(1, 10.0, 10.0), clip(2, 12.0, 2.0), clip(3, 25.0, 10.0)],
        Vec::new(),
    ]);
    // A move of the threshold puts the end of clip 1 at 20.2 s. The middle
    // of clip 2 is before it, so the mark shows at once, before clip 3.
    let press = reorder_press(&project, 1, 15.0);
    let drag = moved(
        press,
        &project,
        frame().x_of(15.0) + DRAG_THRESHOLD,
        PRESS_Y,
    );
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 1));
    assert_close(place.time, 25.0);
    // A drag back past the press puts the start at 9.5 s. No other middle is
    // before the start, so the clip keeps its place.
    let drag = moved_to(drag, &project, 14.5);
    assert!(drag.insertion().is_none());
    assert_eq!(drag.drop_edit(&project).expect("no error"), None);
    // The end moves to 31.5 s. The middles of clip 2 and clip 3 are before it.
    let drag = moved_to(drag, &project, 26.5);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 2));
    assert_close(place.time, 35.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(1),
            index: 2
        })
    );
}

#[test]
fn a_reorder_drag_to_the_left_counts_the_other_middles_before_the_start() {
    // Clip 1 is from 0 s to 6 s (middle 3 s). Clip 2 is from 10 s to 20 s
    // (middle 15 s). Clip 3 is from 12 s to 14 s (middle 13 s), inside clip 2.
    let project = arranged(vec![
        vec![clip(1, 0.0, 6.0), clip(2, 10.0, 10.0), clip(3, 12.0, 2.0)],
        Vec::new(),
    ]);
    // A move of the threshold puts the start of clip 3 at 11.8 s. Only the
    // middle of clip 1 is before it, so the mark shows at once, before
    // clip 2.
    let press = reorder_press(&project, 3, 13.0);
    let drag = moved(
        press,
        &project,
        frame().x_of(13.0) - DRAG_THRESHOLD,
        PRESS_Y,
    );
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 1));
    assert_close(place.time, 10.0);
    // A drag back past the press puts the end at 14.5 s. The middle of clip 2
    // is not before the end, so the clip keeps its place.
    let drag = moved_to(drag, &project, 13.5);
    assert!(drag.insertion().is_none());
    assert_eq!(drag.drop_edit(&project).expect("no error"), None);
    // The start moves to 2.5 s. No other middle is before it.
    let drag = moved_to(drag, &project, 3.5);
    let place = drag.insertion().expect("an insertion");
    assert_eq!((place.track, place.index), (0, 0));
    assert_close(place.time, 0.0);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(3),
            index: 0
        })
    );
}

#[test]
fn a_reorder_drag_short_of_the_middle_gives_no_insertion_and_no_edit() {
    let project = three_in_a_row();
    // The end of the clip is at 11.5 s, before the middle of clip 2.
    let drag = moved_to(reorder_press(&project, 1, 5.0), &project, 6.5);
    assert!(drag.placement(&project).is_some(), "the drag started");
    assert_eq!(drag.insertion(), None);
    assert_eq!(drag.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_reorder_drag_onto_another_track_gives_no_insertion_and_no_edit() {
    let project = three_in_a_row();
    let drag = moved(
        reorder_press(&project, 1, 5.0),
        &project,
        frame().x_of(7.5),
        PRESS_Y + TRACK_HEIGHT,
    );
    assert_eq!(placement(drag, &project).track, 1);
    let (_, down) = drag.offset(&project, 20.0).expect("an offset");
    assert_close(down, TRACK_HEIGHT);
    assert_eq!(drag.insertion(), None);
    assert_eq!(drag.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_reorder_drag_shorter_than_the_threshold_is_a_click() {
    let project = three_in_a_row();
    let press = reorder_press(&project, 1, 5.0);
    let drag = moved(press, &project, frame().x_of(5.0) + 3.0, PRESS_Y);
    assert_eq!(drag.placement(&project), None);
    assert_eq!(drag.insertion(), None);
    assert_eq!(drag.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_reorder_drag_does_not_snap() {
    let project = four_clips();
    let drag = reorder_press(&project, 3, 15.0);
    // A move drag snaps this start to 10 s, the end of clip 1.
    let drag = moved_to(drag, &project, 10.3);
    assert_close(placement(drag, &project).start, 10.3);
}

#[test]
fn a_move_drag_gives_no_insertion() {
    let project = three_in_a_row();
    let press = press(&project, 1, frame().x_of(5.0), PRESS_Y);
    let drag = moved_to(press, &project, 7.5);
    assert_eq!(drag.kind(), DragKind::Move);
    assert_eq!(drag.insertion(), None);
    assert!(matches!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::MoveClip { .. })
    ));
}

/// The press of a reorder drag at `time` seconds on the clip `id` of
/// `project`, with the grip that the place on its block gives. The clip must
/// have the grip `grip` there, so the test presses on the part it names.
fn alt_press_at(project: &EditProject, id: u64, time: f64, grip: Grip) -> ClipDrag {
    let found = project
        .clips
        .iter()
        .find(|known| known.id == ClipId(id))
        .expect("the clip");
    let start = found.timeline_offset.get();
    let width = (found.out_point.get() - found.in_point.get()) * frame().pixels_per_second();
    assert_eq!(
        Grip::at(frame().x_of(time) - frame().x_of(start), width),
        grip,
        "the press is on the {grip:?} part of the block"
    );
    ClipDrag::press_at(
        project,
        ClipId(id),
        Point {
            x: frame().x_of(time),
            y: PRESS_Y,
        },
        frame(),
        DragKind::Reorder,
    )
    .expect(ON_A_TRACK)
}

#[test]
fn an_alt_drag_of_the_end_handle_reorders_the_clip_and_trims_nothing() {
    let project = three_in_a_row();
    // The press is 0.1 s, 2 px, before the end of clip 1. A move of 2.5 s puts
    // the end of the clip at 12.5 s, past the middle of clip 2.
    let drag = moved_to(alt_press_at(&project, 1, 9.9, Grip::End), &project, 12.4);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(1),
            index: 1
        })
    );
    assert_eq!(drag.trim(&project), None);
    assert_eq!(drag.grip(), Grip::Body);
}

#[test]
fn an_alt_drag_of_the_start_handle_reorders_the_clip_and_trims_nothing() {
    let project = three_in_a_row();
    // The press is 0.1 s, 2 px, after the start of clip 2. A move of 5.5 s to
    // the left puts the start of the clip at 4.5 s, before the middle of
    // clip 1.
    let drag = moved_to(alt_press_at(&project, 2, 10.1, Grip::Start), &project, 4.6);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::ReorderClip {
            id: ClipId(2),
            index: 0
        })
    );
    assert_eq!(drag.trim(&project), None);
    assert_eq!(drag.grip(), Grip::Body);
}

/// The press on the end handle of clip 1 of `one_clip`: 10 s long at 20 s, so
/// its end is at 30 s, 600 px. The press is 2 px left of the end.
fn grab_end(project: &EditProject) -> ClipDrag {
    press_grip(project, 1, Grip::End, 598.0, PRESS_Y)
}

#[test]
fn a_press_remembers_its_grip() {
    let project = one_clip();
    assert_eq!(press(&project, 1, 450.0, PRESS_Y).grip(), Grip::Body);
    assert_eq!(grab_end(&project).grip(), Grip::End);
}

#[test]
fn a_move_of_the_end_handle_shorter_than_the_threshold_is_a_click() {
    let project = one_clip();
    let drag = grab_end(&project);
    for (x, y) in [(601.0, PRESS_Y), (598.0, PRESS_Y + 3.9)] {
        let after = moved(drag, &project, x, y);
        assert_eq!(after.trim(&project), None, "a move to {x}, {y}");
        assert_eq!(after.drop_edit(&project).expect("an edit"), None);
    }
}

#[test]
fn a_drag_of_the_end_handle_moves_the_out_point_with_the_pointer() {
    let project = one_clip();
    // 658 px is 32.9 s, and the press was 2 px (0.1 s) left of the end.
    let drag = moved(grab_end(&project), &project, 658.0, PRESS_Y);
    let trim = drag.trim(&project).expect("a trim");
    assert_close(trim.out_point, 13.0);
    assert_close(trim.in_point, 0.0);
    assert_close(trim.start, 20.0);
}

#[test]
fn a_drag_of_the_end_handle_to_the_left_shortens_the_clip() {
    let project = one_clip();
    let drag = moved(grab_end(&project), &project, 498.0, PRESS_Y);
    assert_close(drag.trim(&project).expect("a trim").out_point, 5.0);
}

#[test]
fn a_vertical_move_changes_no_track_of_a_trim() {
    let project = one_clip();
    let drag = moved(
        grab_end(&project),
        &project,
        658.0,
        PRESS_Y + 3.0 * TRACK_HEIGHT,
    );
    assert_close(drag.trim(&project).expect("a trim").out_point, 13.0);
    assert_eq!(drag.placement(&project), None);
}

#[test]
fn a_trim_has_no_placement_and_no_offset() {
    let project = one_clip();
    let drag = moved(grab_end(&project), &project, 658.0, PRESS_Y);
    assert!(drag.trim(&project).is_some(), "the trim started");
    assert_eq!(drag.placement(&project), None);
    assert_eq!(drag.offset(&project, 20.0), None);
}

/// A clip `id` that shows 10 s of the source from `in_point`, at `start`
/// seconds on the timeline.
fn cut(id: u64, in_point: f64, start: f64) -> Clip {
    Clip {
        in_point: seconds(in_point),
        out_point: seconds(in_point + 10.0),
        ..clip(id, start, 10.0)
    }
}

/// One track that holds clip 1: 10 s of the source from 5 s, at 20 s on the
/// timeline. Its start is at 400 px.
fn cut_clip() -> EditProject {
    arranged(vec![vec![cut(1, 5.0, 20.0)]])
}

/// The press on the start handle of clip 1 of `cut_clip`, 2 px right of its
/// start.
fn grab_start(project: &EditProject) -> ClipDrag {
    press_grip(project, 1, Grip::Start, 402.0, PRESS_Y)
}

#[test]
fn a_drag_of_the_start_handle_moves_the_in_point_and_the_start_together() {
    let project = cut_clip();
    // 442 px is 22.1 s, and the press was 0.1 s right of the start: the edge
    // moves 2 s to the right.
    let drag = moved(grab_start(&project), &project, 442.0, PRESS_Y);
    let trim = drag.trim(&project).expect("a trim");
    assert_close(trim.in_point, 7.0);
    assert_close(trim.start, 22.0);
    assert_close(trim.out_point, 15.0);
}

#[test]
fn a_drag_of_the_start_handle_to_the_left_lengthens_the_clip() {
    let project = cut_clip();
    let drag = moved(grab_start(&project), &project, 322.0, PRESS_Y);
    let trim = drag.trim(&project).expect("a trim");
    assert_close(trim.in_point, 1.0);
    assert_close(trim.start, 16.0);
    assert_close(trim.out_point, 15.0);
}

#[test]
fn a_trim_of_the_start_keeps_the_content_at_its_time_on_the_timeline() {
    let project = cut_clip();
    for x in [442.0, 322.0, 410.0] {
        let trim = moved(grab_start(&project), &project, x, PRESS_Y)
            .trim(&project)
            .expect("a trim");
        assert_close(trim.start - trim.in_point, 20.0 - 5.0);
    }
}

#[test]
fn a_move_of_the_start_handle_shorter_than_the_threshold_is_a_click() {
    let project = cut_clip();
    let after = moved(grab_start(&project), &project, 405.0, PRESS_Y);
    assert_eq!(after.trim(&project), None);
    assert_eq!(after.placement(&project), None);
}

#[test]
fn a_drag_of_the_start_handle_has_no_placement_and_no_offset() {
    let project = cut_clip();
    let drag = moved(
        grab_start(&project),
        &project,
        442.0,
        PRESS_Y + TRACK_HEIGHT,
    );
    assert!(drag.trim(&project).is_some(), "the trim started");
    assert_eq!(drag.placement(&project), None);
    assert_eq!(drag.offset(&project, 20.0), None);
}

/// The trim of `drag` after a move of the pointer to `x` in the window of
/// `frame`, with the playhead at zero.
fn trimmed_in(drag: ClipDrag, project: &EditProject, x: f64, frame: Frame) -> Trim {
    drag.follow(Point { x, y: PRESS_Y }, frame, project, 0.0)
        .trim(project)
        .expect("a trim")
}

/// The press on the handle `grip` of clip 1 of `project`, exactly at its
/// edge, in the window of `frame`.
fn press_at_edge(project: &EditProject, grip: Grip, frame: Frame) -> ClipDrag {
    let found = project.clips.first().expect("a clip");
    let start = found.timeline_offset.get();
    let edge = match grip {
        Grip::End => start + (found.out_point.get() - found.in_point.get()),
        Grip::Start | Grip::Body => start,
    };
    ClipDrag::press(
        project,
        found.id,
        grip,
        Point {
            x: frame.x_of(edge),
            y: PRESS_Y,
        },
        frame,
        DragKind::Move,
    )
    .expect(ON_A_TRACK)
}

#[test]
fn the_end_stops_at_the_end_of_the_source() {
    let project = one_clip();
    let drag = press_at_edge(&project, Grip::End, frame());
    let trim = trimmed_in(drag, &project, 5000.0, frame());
    assert_eq!(trim.out_point.to_bits(), 60.0_f64.to_bits());
    assert_close(trim.in_point, 0.0);
}

#[test]
fn the_start_stops_at_the_start_of_the_source() {
    let project = cut_clip();
    let drag = press_at_edge(&project, Grip::Start, frame());
    let trim = trimmed_in(drag, &project, -500.0, frame());
    assert_eq!(trim.in_point.to_bits(), 0.0_f64.to_bits());
    assert_close(trim.start, 15.0);
    assert_close(trim.out_point, 15.0);
}

#[test]
fn the_start_stops_at_time_zero_of_the_timeline() {
    let project = arranged(vec![vec![cut(1, 10.0, 4.0)]]);
    let drag = press_at_edge(&project, Grip::Start, frame());
    let trim = trimmed_in(drag, &project, -500.0, frame());
    assert_close(trim.start, 0.0);
    assert_close(trim.in_point, 6.0);
}

#[test]
fn a_trim_leaves_the_clip_at_least_the_minimum_width_at_the_zoom_of_the_window() {
    let project = one_clip();
    for window in [frame(), zoomed_frame()] {
        let minimum = MIN_TRIM_WIDTH / window.pixels_per_second();
        for grip in [Grip::Start, Grip::End] {
            let drag = press_at_edge(&project, grip, window);
            // Past the other edge of the clip.
            let target = if grip == Grip::End { 15.0 } else { 35.0 };
            let trim = trimmed_in(drag, &project, window.x_of(target), window);
            assert_close(trim.out_point - trim.in_point, minimum);
        }
    }
}

#[test]
fn a_clip_shorter_than_the_minimum_gets_no_shorter_but_can_get_longer() {
    // 0.5 s is 10 px at 20 px each second, less than the minimum.
    let project = arranged(vec![vec![clip(1, 20.0, 0.5)]]);
    let end = press_at_edge(&project, Grip::End, frame());
    assert_close(trimmed_in(end, &project, 0.0, frame()).out_point, 0.5);
    assert_close(trimmed_in(end, &project, 450.0, frame()).out_point, 2.5);
    let start = press_at_edge(&project, Grip::Start, frame());
    let shorter = trimmed_in(start, &project, 800.0, frame());
    assert_close(shorter.in_point, 0.0);
    assert_close(shorter.start, 20.0);
}

#[test]
fn a_block_has_trim_handles_from_the_minimum_trim_width() {
    assert!(!has_handles(MIN_TRIM_WIDTH - 0.01));
    assert!(has_handles(MIN_TRIM_WIDTH));
    assert!(has_handles(500.0));
    assert!(!has_handles(0.0));
    assert!(!has_handles(f64::NAN));
}

#[test]
fn a_clip_whose_start_a_trim_leaves_at_the_minimum_width_keeps_its_handles() {
    let project = arranged(vec![vec![clip(1, 0.2, 60.0)]]);
    let window = uneven_frame();
    let pointer = Point {
        x: window.x_of(60.2),
        y: PRESS_Y,
    };
    let drag = press_at_edge(&project, Grip::Start, window).follow(pointer, window, &project, 0.0);
    let edit = drag.drop_edit(&project).expect("an edit that is good");
    let Some(Edit::TrimClipStart {
        in_point,
        timeline_offset,
        ..
    }) = edit
    else {
        panic!("one trim of the start expected: {edit:?}");
    };
    let after = placed(in_point.get(), 60.0, timeline_offset.get());
    let grip_at = |x: f64| {
        ClipDrag::press_at(
            &after,
            ClipId(1),
            Point { x, y: PRESS_Y },
            window,
            DragKind::Move,
        )
        .expect(ON_A_TRACK)
        .grip()
    };
    let left = window.x_of(timeline_offset.get());
    assert_eq!(grip_at(left + 1.0), Grip::Start);
    assert_eq!(grip_at(left + MIN_TRIM_WIDTH - 1.0), Grip::End);
}

#[test]
fn the_clip_at_a_pixel_is_the_clip_under_it_in_a_window_that_starts_after_zero() {
    let project = arranged(vec![vec![clip(1, 22.0, 4.0), clip(2, 26.0, 4.0)]]);
    let extent = Extent::new(60.0, 1200.0);
    let view = View::default().zoom(extent, 4.0, 0.0).pan(extent, 1600.0);
    let frame = view.frame(extent);
    assert_close(frame.x_of(0.0), -1600.0);
    let at = |x: f64| clip_at(&project, 0, x, frame);
    let (first, second) = (Some(ClipId(1)), Some(ClipId(2)));
    assert_eq!([159.0, 160.0, 479.0].map(at), [None, first, first]);
    assert_eq!([480.0, 799.0, 800.0].map(at), [second, second, None]);
    assert_eq!(clip_at(&project, 1, 320.0, frame), None);
}

/// The trim of clip 3 of `four_clips` after a drag of its handle `grip` to
/// `time` seconds, with the playhead at `playhead` seconds, in the window of
/// `frame`. The press is exactly at the edge, so the edge follows the pointer.
fn trimmed_edge(grip: Grip, time: f64, playhead: f64, frame: Frame) -> Trim {
    let project = four_clips();
    let found = project
        .clips
        .iter()
        .find(|known| known.id == ClipId(3))
        .expect("clip 3");
    let edge = match grip {
        Grip::End => 20.0,
        Grip::Start | Grip::Body => found.timeline_offset.get(),
    };
    let press = Point {
        x: frame.x_of(edge),
        y: PRESS_Y,
    };
    let drag =
        ClipDrag::press(&project, ClipId(3), grip, press, frame, DragKind::Move).expect("a press");
    let pointer = Point {
        x: frame.x_of(time),
        y: PRESS_Y,
    };
    drag.follow(pointer, frame, &project, playhead)
        .trim(&project)
        .expect("a trim")
}

#[test]
fn the_end_edge_snaps_to_the_start_of_a_clip_on_another_track() {
    // 29.8 s is 4 px from the start of clip 2, at 30 s.
    let trim = trimmed_edge(Grip::End, 29.8, 0.0, frame());
    assert_close(trim.out_point, 15.0);
}

#[test]
fn the_start_edge_snaps_to_the_playhead() {
    // The start of clip 3 cannot go before 15 s, thus the target is the end
    // of a clip of the other track that is near 15 s: the playhead stands in.
    // 15.3 s is 4 px from the playhead at 15.5 s.
    let trim = trimmed_edge(Grip::Start, 15.3, 15.5, frame());
    assert_close(trim.start, 15.5);
    assert_close(trim.in_point, 0.5);
}

#[test]
fn a_trimmed_edge_snaps_to_an_edge_of_a_clip_on_its_own_track() {
    // 53.8 s is 4 px from the start of clip 4, at 54 s.
    let trim = trimmed_edge(Grip::End, 53.8, 0.0, frame());
    assert_close(trim.out_point, 39.0);
}

#[test]
fn the_end_edge_snaps_to_the_playhead() {
    let trim = trimmed_edge(Grip::End, 25.0, 25.3, frame());
    assert_close(trim.out_point, 10.3);
}

#[test]
fn a_trimmed_edge_snaps_within_the_snap_distance_and_not_past_it() {
    // 9.8 px and 10.2 px from the playhead, at 20 px each second.
    let near = trimmed_edge(Grip::End, 25.0 + 9.8 / 20.0, 25.0, frame());
    assert_close(near.out_point, 10.0);
    let far = trimmed_edge(Grip::End, 25.0 + 10.2 / 20.0, 25.0, frame());
    assert_close(far.out_point, 10.51);
}

#[test]
fn the_snap_distance_of_a_trim_is_in_pixels_at_the_zoom_of_the_window() {
    let zoomed = zoomed_frame();
    // 9 px and 11 px from the playhead, at 100 px each second.
    let near = trimmed_edge(Grip::End, 25.09, 25.0, zoomed);
    assert_close(near.out_point, 10.0);
    let far = trimmed_edge(Grip::End, 25.11, 25.0, zoomed);
    assert_close(far.out_point, 10.11);
}

#[test]
fn the_nearest_target_wins_for_a_trim() {
    // The playhead is 5 px away, and the start of clip 2 is 4 px away.
    let trim = trimmed_edge(Grip::End, 29.8, 29.55, frame());
    assert_close(trim.out_point, 15.0);
}

#[test]
fn a_trimmed_edge_that_snaps_to_no_target_is_on_a_whole_millisecond() {
    // 25.0006 s is 5.0006 s into the clip.
    let trim = trimmed_edge(Grip::End, 25.0006, 0.0, frame());
    assert_close(trim.out_point, 10.001);
}

#[test]
fn a_trimmed_clip_does_not_snap_to_its_own_edges() {
    // The end of the clip is at 20 s, 4 px from 20.2 s.
    let trim = trimmed_edge(Grip::End, 20.2, 0.0, frame());
    assert_close(trim.out_point, 5.2);
}

#[test]
fn a_drop_of_the_end_handle_gives_one_trim_of_the_out_point() {
    let project = one_clip();
    let drag = moved(grab_end(&project), &project, 658.0, PRESS_Y);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::TrimClip {
            id: ClipId(1),
            in_point: seconds(0.0),
            out_point: seconds(13.0),
        })
    );
}

#[test]
fn a_drop_of_the_start_handle_gives_one_trim_of_the_in_point_and_the_start() {
    let project = cut_clip();
    let drag = moved(grab_start(&project), &project, 442.0, PRESS_Y);
    assert_eq!(
        drag.drop_edit(&project).expect("an edit"),
        Some(Edit::TrimClipStart {
            id: ClipId(1),
            in_point: seconds(7.0),
            timeline_offset: seconds(22.0),
        })
    );
}

#[test]
fn a_drop_of_a_trim_at_the_origin_gives_no_edit() {
    let project = cut_clip();
    for grip in [Grip::Start, Grip::End] {
        let drag = press_at_edge(&project, grip, frame());
        let away = moved(drag, &project, 700.0, PRESS_Y);
        assert!(away.trim(&project).is_some(), "the trim started");
        let back = moved(away, &project, drag.press.at.x, PRESS_Y);
        assert_eq!(back.drop_edit(&project).expect("an edit"), None, "{grip:?}");
    }
}

/// One track that holds clip 1: the source from `in_point` to `out_point`
/// seconds, at `start` seconds on the timeline.
fn placed(in_point: f64, out_point: f64, start: f64) -> EditProject {
    arranged(vec![vec![Clip {
        in_point: seconds(in_point),
        out_point: seconds(out_point),
        ..clip(1, start, 1.0)
    }]])
}

#[test]
fn a_drop_of_a_trim_at_the_origin_gives_no_edit_for_an_edge_off_the_millisecond() {
    // The end of the first clip is at 6.4996 s, and an edge that snaps to no
    // target goes to the nearest whole millisecond, or to its time at the
    // press when that is as near. Both edges of the second clip are on a half
    // millisecond. The edge at the press is nearer than the whole
    // millisecond.
    for (index, project) in [placed(0.5004, 5.0, 2.0), placed(0.0, 5.0, 2.0005)]
        .into_iter()
        .enumerate()
    {
        for grip in [Grip::Start, Grip::End] {
            let drag = press_at_edge(&project, grip, frame());
            let away = moved(drag, &project, 700.0, PRESS_Y);
            assert!(away.trim(&project).is_some(), "the trim started");
            let back = moved(away, &project, drag.press.at.x, PRESS_Y);
            assert_eq!(
                back.drop_edit(&project).expect("an edit"),
                None,
                "{grip:?} of project {index}"
            );
        }
    }
}

#[test]
fn a_drop_one_millisecond_from_the_press_gives_an_edit() {
    let project = one_clip();
    // 0.02 px is one millisecond at 20 px each second.
    let drag = moved(grab_one_clip(&project), &project, 550.0, PRESS_Y);
    let back = moved(drag, &project, 450.02, PRESS_Y);
    let edit = back.drop_edit(&project);
    assert!(matches!(edit, Ok(Some(Edit::MoveClip { .. }))), "{edit:?}");
    let drag = press_at_edge(&project, Grip::End, frame());
    let away = moved(drag, &project, 700.0, PRESS_Y);
    let back = moved(away, &project, drag.press.at.x + 0.02, PRESS_Y);
    let edit = back.drop_edit(&project);
    assert!(matches!(edit, Ok(Some(Edit::TrimClip { .. }))), "{edit:?}");
}

/// A case of a drag during which an undo changes the clip: the part of the
/// block of the press, the time of the press, the project of the press, the
/// project after the undo, and the time of the drop.
type UndoCase = (Grip, f64, EditProject, EditProject, f64);

/// The edit of the drop of `case`. The press moves to 40 s on the project of
/// the press. After the undo, it moves to the time of the drop.
fn drop_after_undo(case: &UndoCase) -> Option<Edit> {
    let (grip, time, pressed, undone, back) = case;
    let drag = press_grip(pressed, 1, *grip, frame().x_of(*time), PRESS_Y);
    let away = moved_to(drag, pressed, 40.0);
    moved_to(away, undone, *back)
        .drop_edit(undone)
        .expect("no error")
}

#[test]
fn a_drop_at_the_times_that_an_undo_gave_back_during_the_drag_gives_no_edit() {
    let cases: [UndoCase; 9] = [
        // An undo of a move.
        (
            Grip::Body,
            12.0,
            placed(0.0, 10.0, 10.0),
            placed(0.0, 10.0, 0.0),
            2.0,
        ),
        // An undo of a trim of the start.
        (
            Grip::Start,
            2.2,
            placed(0.7, 15.0, 2.2),
            placed(0.5, 15.0, 2.0),
            2.0,
        ),
        // An undo of a trim of the end.
        (
            Grip::End,
            33.0,
            placed(0.0, 13.0, 20.0),
            placed(0.0, 10.0, 20.0),
            30.0,
        ),
        // Two undos, which also put back the out point. The edit does not
        // write it.
        (
            Grip::Start,
            22.0,
            placed(7.0, 18.0, 22.0),
            placed(5.0, 15.0, 20.0),
            20.0,
        ),
        // Two undos, which also put back the start. The drop is at the end
        // that the project holds.
        (
            Grip::End,
            23.0,
            placed(0.0, 13.0, 10.0),
            placed(0.0, 10.0, 20.0),
            30.0,
        ),
        // Two undos, which also put back an earlier in point. The drop is at
        // the start that the project holds.
        (
            Grip::Start,
            22.0,
            placed(7.0, 15.0, 22.0),
            placed(3.0, 15.0, 20.0),
            20.0,
        ),
        // Two undos, which also put back an earlier in point. The drop is at
        // the end that the project holds.
        (
            Grip::End,
            35.0,
            placed(7.0, 20.0, 22.0),
            placed(5.0, 17.0, 20.0),
            32.0,
        ),
        // An undo of a trim of the end, with a rounding error: in doubles,
        // 0.7 + (4.4 - 2.2) is 2.9000000000000004.
        (
            Grip::End,
            6.5,
            placed(0.7, 5.0, 2.2),
            placed(0.7, 2.9, 2.2),
            4.4,
        ),
        // An undo of a move, with a rounding error: the end of clip 1 snaps to
        // the start of clip 2, and in doubles, 30.1 - 5.2 is
        // 24.900000000000002.
        (
            Grip::Body,
            10.0,
            arranged(vec![vec![clip(1, 10.0, 5.2), clip(2, 30.1, 5.0)]]),
            arranged(vec![vec![clip(1, 24.9, 5.2), clip(2, 30.1, 5.0)]]),
            24.9,
        ),
    ];
    let edits: Vec<_> = cases
        .iter()
        .enumerate()
        .filter_map(|(index, case)| drop_after_undo(case).map(|edit| (index, case.0, edit)))
        .collect();
    assert!(edits.is_empty(), "cases with an edit: {edits:#?}");
}

#[test]
fn a_drop_on_the_track_that_an_undo_gave_back_during_the_drag_gives_no_edit() {
    let pressed = arranged(vec![Vec::new(), vec![clip(1, 20.0, 10.0)]]);
    let undone = arranged(vec![vec![clip(1, 20.0, 10.0)], Vec::new()]);
    let drag = press(&pressed, 1, 450.0, PRESS_Y);
    let up = moved(drag, &pressed, 450.0, PRESS_Y - TRACK_HEIGHT);
    assert_eq!(up.drop_edit(&undone).expect("no error"), None);
}

#[test]
fn a_return_of_the_pointer_to_the_press_after_an_undo_changes_nothing() {
    // The edges at the press are not on a whole millisecond.
    let pressed = placed(7.0, 15.0, 22.0004);
    let undone = placed(5.0, 15.0, 20.0);
    for grip in [Grip::Body, Grip::Start, Grip::End] {
        let drag = press_at_edge(&pressed, grip, frame());
        let away = moved(drag, &pressed, 700.0, PRESS_Y);
        let back = moved(away, &undone, drag.press.at.x, PRESS_Y);
        assert_eq!(back.drop_edit(&undone).expect("no error"), None);
        let place = back.placement(&undone).map(|place| place.start);
        let trim = back.trim(&undone).map(|trim| trim.start);
        assert_eq!(place.or(trim), Some(20.0), "{grip:?}");
    }
}

/// The index of the track of the first clip of `project`, its start, and its
/// end, with the times in seconds.
fn held_block(project: &EditProject) -> [f64; 3] {
    let clip = project.clips.first().expect("a clip");
    let track = project
        .timeline
        .iter()
        .position(|track| track.clips.contains(&clip.id))
        .expect("the track of the clip");
    [
        track as f64,
        clip.timeline_offset.get(),
        clip.timeline_end(),
    ]
}

/// The same three values for the block that the view draws for the first clip
/// of `project` during `drag`, as `ClipBlock::of` draws it.
fn shown_block(drag: ClipDrag, project: &EditProject) -> [f64; 3] {
    let pixels_per_second = frame().pixels_per_second();
    let [track, start, end] = held_block(project);
    if let Some(block) = drag.trimmed_block(project, pixels_per_second) {
        return [
            track,
            block.left / pixels_per_second,
            (block.left + block.width) / pixels_per_second,
        ];
    }
    let (right, down) = drag
        .offset(project, pixels_per_second)
        .unwrap_or((0.0, 0.0));
    [
        track + down / TRACK_HEIGHT,
        start + right / pixels_per_second,
        end + right / pixels_per_second,
    ]
}

/// Two tracks. The track at the index `track` holds clip 1: the source from
/// `in_point` to `out_point` seconds, at `start` seconds on the timeline.
fn on_two_tracks(in_point: f64, out_point: f64, start: f64, track: usize) -> EditProject {
    let mut tracks = vec![Vec::new(), Vec::new()];
    tracks.get_mut(track).expect("a track").push(Clip {
        in_point: seconds(in_point),
        out_point: seconds(out_point),
        ..clip(1, start, 1.0)
    });
    arranged(tracks)
}

/// Drags the edge that `grip` holds, of the first clip of `pressed`, to `time`
/// seconds. Then an undo gives the project `undone`, and the release moves the
/// pointer to the same place again. The answer is the failure text for `case`
/// when the drop is refused, or when the block before the release or the block
/// at the release is not the result of the drop. Else it is `None`.
fn drop_disagrees(
    case: &str,
    pressed: &EditProject,
    undone: &EditProject,
    grip: Grip,
    time: f64,
) -> Option<String> {
    let [_, start, end] = held_block(pressed);
    let edge = if grip == Grip::End { end } else { start };
    let drag = press_grip(pressed, 1, grip, frame().x_of(edge), PRESS_Y);
    let away = moved_to(drag, pressed, edge + 8.0);
    let before = moved_to(away, pressed, time);
    let still = shown_block(before, undone);
    let released = moved_to(before, undone, time);
    let at_release = shown_block(released, undone);
    let mut editor =
        crate::editor::Editor::new(undone.clone(), Arc::new(crate::filters::registry()))
            .expect("an editor");
    let applied = released
        .drop_edit(undone)
        .and_then(|edit| edit.map_or(Ok(()), |edit| editor.apply(edit).map(drop)));
    if let Err(error) = applied {
        return Some(format!("{case}: the drop is refused: {error}"));
    }
    let result = held_block(editor.project());
    let agrees = |shown: [f64; 3]| {
        shown
            .iter()
            .zip(result)
            .all(|(shown, held)| (shown - held).abs() <= TOLERANCE)
    };
    (!(agrees(still) && agrees(at_release))).then(|| {
        format!(
            "{case}: shown before the release {still:?}, \
             shown at the release {at_release:?}, result {result:?}"
        )
    })
}

#[test]
fn the_drop_after_an_undo_puts_the_clip_where_the_drag_shows_it() {
    // The name of each undo, the project of the press, and the project after
    // the undo.
    let undos = [
        (
            "a trim of the start",
            on_two_tracks(7.0, 15.0, 22.0, 0),
            on_two_tracks(5.0, 15.0, 20.0, 0),
        ),
        (
            "a trim of the end",
            on_two_tracks(5.0, 12.0, 20.0, 0),
            on_two_tracks(5.0, 15.0, 20.0, 0),
        ),
        (
            "a move in time",
            on_two_tracks(5.0, 15.0, 10.0, 0),
            on_two_tracks(5.0, 15.0, 0.0, 0),
        ),
        (
            "a move to another track",
            on_two_tracks(5.0, 15.0, 30.0, 1),
            on_two_tracks(5.0, 15.0, 20.0, 0),
        ),
    ];
    let mut failures = Vec::new();
    for (name, pressed, undone) in &undos {
        for grip in [Grip::Body, Grip::Start, Grip::End] {
            for distance in [-4.0, 0.0, 2.0] {
                let [_, start, end] = held_block(pressed);
                let edge = if grip == Grip::End { end } else { start };
                let case = format!("{name}, {grip:?}, {distance} s");
                failures.extend(drop_disagrees(
                    &case,
                    pressed,
                    undone,
                    grip,
                    edge + distance,
                ));
            }
        }
    }
    assert!(
        failures.is_empty(),
        "the drag and its drop do not agree:\n{}",
        failures.join("\n")
    );
}

/// Two tracks. Track 1 holds clip 1, `length` seconds long, at 5 s. Track 2
/// holds clip 2, 5 s long, at `other` seconds.
fn with_a_target(length: f64, other: f64) -> EditProject {
    arranged(vec![vec![clip(1, 5.0, length)], vec![clip(2, other, 5.0)]])
}

#[test]
fn the_drop_after_an_undo_that_changes_a_snap_puts_the_clip_where_the_drag_shows_it() {
    // The name of each undo, the project of the press, the project after the
    // undo, the grip, the time of the pointer, the time of the gripped edge
    // before the undo, and its time after the undo.
    let cases = [
        (
            "a longer clip leaves a snap",
            with_a_target(8.0, 30.0),
            with_a_target(10.0, 30.0),
            Grip::Body,
            21.7,
            22.0,
            21.7,
        ),
        (
            "a longer clip comes to a snap",
            with_a_target(8.0, 30.0),
            with_a_target(10.0, 30.0),
            Grip::Body,
            19.7,
            19.7,
            20.0,
        ),
        (
            "a longer clip changes the snap",
            with_a_target(8.0, 30.0),
            with_a_target(8.8, 30.0),
            Grip::Body,
            21.6,
            22.0,
            21.2,
        ),
        (
            "a move of the target of a move",
            with_a_target(8.0, 30.0),
            with_a_target(8.0, 40.0),
            Grip::Body,
            21.7,
            22.0,
            21.7,
        ),
        (
            "a move of the target of a trim of the end",
            with_a_target(8.0, 16.0),
            with_a_target(8.0, 40.0),
            Grip::End,
            15.7,
            16.0,
            15.7,
        ),
        (
            "a move of the target of a trim of the start",
            with_a_target(8.0, 7.0),
            with_a_target(8.0, 40.0),
            Grip::Start,
            6.7,
            7.0,
            6.7,
        ),
    ];
    let mut failures = Vec::new();
    for (name, pressed, undone, grip, time, shown, after) in &cases {
        let index = if *grip == Grip::End { 2 } else { 1 };
        let [_, start, end] = held_block(pressed);
        let edge = if *grip == Grip::End { end } else { start };
        let drag = press_grip(pressed, 1, *grip, frame().x_of(edge), PRESS_Y);
        let before = moved_to(drag, pressed, *time);
        assert_close(shown_block(before, pressed)[index], *shown);
        let released = moved_to(before, undone, *time);
        assert_close(shown_block(released, undone)[index], *after);
        failures.extend(drop_disagrees(name, pressed, undone, *grip, *time));
    }
    assert!(
        failures.is_empty(),
        "the drag and its drop do not agree:\n{}",
        failures.join("\n")
    );
}

#[test]
fn a_move_to_a_track_that_an_undo_removes_puts_the_clip_on_the_last_track() {
    let pressed = arranged(vec![vec![clip(1, 5.0, 8.0)], Vec::new()]);
    let undone = arranged(vec![vec![clip(1, 5.0, 8.0)]]);
    let drag = press(&pressed, 1, frame().x_of(5.0), PRESS_Y);
    let down = moved(drag, &pressed, frame().x_of(12.0), PRESS_Y + TRACK_HEIGHT);
    assert_eq!(placement(down, &pressed).track, 1);

    let place = placement(down, &undone);

    assert_eq!(place.track, 0);
    assert_close(place.start, 12.0);
    assert_eq!(
        down.drop_edit(&undone).expect("an edit"),
        Some(Edit::MoveClip {
            id: ClipId(1),
            track: TrackId(1),
            timeline_offset: seconds(12.0),
        })
    );
}

/// Two tracks. Track 1 holds clip 1, 10 s long at 20 s. Track 2 holds clip 2
/// from 15.0003 s to 20.0003 s, and clip 3 from 30.0003 s to 35.0003 s. Thus
/// each edge of clip 1 has a snap target 0.3 ms to its right.
fn targets_near_the_press() -> EditProject {
    arranged(vec![
        vec![clip(1, 20.0, 10.0)],
        vec![clip(2, 15.0003, 5.0), clip(3, 30.0003, 5.0)],
    ])
}

/// Whether `time` is within `TOLERANCE` of `expected`.
fn is_close(time: Seconds, expected: f64) -> bool {
    (time.get() - expected).abs() <= TOLERANCE
}

#[test]
fn a_drop_that_snaps_to_a_target_near_the_press_gives_an_edit() {
    let project = targets_near_the_press();

    let drag = moved(grab_one_clip(&project), &project, 550.0, PRESS_Y);
    let back = moved(drag, &project, 450.0, PRESS_Y);
    let edit = back.drop_edit(&project);
    assert!(
        matches!(
            edit,
            Ok(Some(Edit::MoveClip { id: ClipId(1), track: TrackId(1), timeline_offset }))
                if is_close(timeline_offset, 20.0003)
        ),
        "body: {edit:?}"
    );

    let drag = press_at_edge(&project, Grip::End, frame());
    let away = moved(drag, &project, 700.0, PRESS_Y);
    let back = moved(away, &project, drag.press.at.x, PRESS_Y);
    let edit = back.drop_edit(&project);
    assert!(
        matches!(
            edit,
            Ok(Some(Edit::TrimClip { id: ClipId(1), in_point, out_point }))
                if is_close(in_point, 0.0) && is_close(out_point, 10.0003)
        ),
        "end: {edit:?}"
    );

    let drag = press_at_edge(&project, Grip::Start, frame());
    let away = moved(drag, &project, 500.0, PRESS_Y);
    let back = moved(away, &project, drag.press.at.x, PRESS_Y);
    let edit = back.drop_edit(&project);
    assert!(
        matches!(
            edit,
            Ok(Some(Edit::TrimClipStart { id: ClipId(1), in_point, timeline_offset }))
                if is_close(in_point, 0.0003) && is_close(timeline_offset, 20.0003)
        ),
        "start: {edit:?}"
    );
}

#[test]
fn a_trim_to_the_end_of_the_source_near_the_out_point_gives_an_edit() {
    // The source is 60 s long, and the out point is 0.3 ms before its end.
    let project = placed(0.0, 59.9997, 0.0);
    let drag = press_at_edge(&project, Grip::End, frame());
    let away = moved(drag, &project, 5000.0, PRESS_Y);
    assert_eq!(
        away.drop_edit(&project).expect("an edit"),
        Some(Edit::TrimClip {
            id: ClipId(1),
            in_point: seconds(0.0),
            out_point: seconds(60.0),
        })
    );
}

#[test]
fn a_drop_of_a_trim_is_one_undo() {
    let project = cut_clip();
    let drag = moved(grab_start(&project), &project, 442.0, PRESS_Y);
    let edit = drag
        .drop_edit(&project)
        .expect("an edit")
        .expect("an edit to apply");
    let mut editor = crate::editor::Editor::new(project, Arc::new(crate::filters::registry()))
        .expect("an editor");
    editor.apply(edit).expect("the edit applies");
    let trimmed = editor.project().clips.first().expect("a clip");
    assert_close(trimmed.in_point.get(), 7.0);
    assert_close(trimmed.timeline_offset.get(), 22.0);
    assert!(editor.undo(), "one undo");
    let restored = editor.project().clips.first().expect("a clip");
    assert_close(restored.in_point.get(), 5.0);
    assert_close(restored.timeline_offset.get(), 20.0);
    assert_close(restored.out_point.get(), 15.0);
}

#[test]
fn a_drop_of_a_move_that_is_not_a_valid_time_is_refused() {
    let project = one_clip();
    let mut drag = moved(grab_one_clip(&project), &project, 658.0, PRESS_Y);
    drag.change = Some(Change::To {
        pointed: Pointed {
            time: f64::INFINITY,
            playhead: 0.0,
            pixels_per_second: 20.0,
        },
        rows: 0,
    });
    let refused = drag.drop_edit(&project);
    assert!(
        matches!(refused, Err(NleError::InvalidTime(_))),
        "{refused:?}"
    );
}

#[test]
fn the_block_of_an_end_trim_keeps_its_left_edge_and_changes_its_width() {
    let project = one_clip();
    let drag = moved(grab_end(&project), &project, 658.0, PRESS_Y);
    let block = drag.trimmed_block(&project, 20.0).expect("a block");
    // The clip starts at 20 s, 400 px, and is 13 s, 260 px, long.
    assert_close(block.left, 400.0);
    assert_close(block.width, 260.0);
    assert_close(block.shift, 0.0);
}

#[test]
fn the_block_of_a_start_trim_moves_its_left_edge_and_shifts_its_content_back() {
    let project = cut_clip();
    // The start moves 2 s right: from 400 px to 440 px, and the clip is 8 s,
    // 160 px, long.
    let drag = moved(grab_start(&project), &project, 442.0, PRESS_Y);
    let block = drag.trimmed_block(&project, 20.0).expect("a block");
    assert_close(block.left, 440.0);
    assert_close(block.width, 160.0);
    assert_close(block.shift, -40.0);
    // The other way: 4 s left, 320 px.
    let drag = moved(grab_start(&project), &project, 322.0, PRESS_Y);
    let block = drag.trimmed_block(&project, 20.0).expect("a block");
    assert_close(block.left, 320.0);
    assert_close(block.width, 280.0);
    assert_close(block.shift, 80.0);
}

#[test]
fn the_block_of_a_trim_follows_the_zoom() {
    let project = one_clip();
    let drag = moved(grab_end(&project), &project, 658.0, PRESS_Y);
    let block = drag.trimmed_block(&project, 100.0).expect("a block");
    assert_close(block.left, 2000.0);
    assert_close(block.width, 1300.0);
}

#[test]
fn a_move_and_a_click_have_no_trimmed_block() {
    let project = one_clip();
    let body = moved(grab_one_clip(&project), &project, 650.0, PRESS_Y);
    assert_eq!(body.trim(&project), None);
    assert_eq!(body.trimmed_block(&project, 20.0), None);
    let click = moved(grab_end(&project), &project, 600.0, PRESS_Y);
    assert_eq!(click.trimmed_block(&project, 20.0), None);
    assert_eq!(grab_end(&project).trimmed_block(&project, 20.0), None);
}

#[test]
fn a_block_with_handles_has_a_start_handle_a_body_and_an_end_handle() {
    for width in [MIN_TRIM_WIDTH, 200.0] {
        assert_eq!(Grip::at(0.0, width), Grip::Start, "width {width}");
        assert_eq!(Grip::at(HANDLE_WIDTH - 0.1, width), Grip::Start);
        assert_eq!(Grip::at(HANDLE_WIDTH, width), Grip::Body);
        assert_eq!(Grip::at(width - HANDLE_WIDTH - 0.1, width), Grip::Body);
        assert_eq!(Grip::at(width - HANDLE_WIDTH, width), Grip::End);
        assert_eq!(Grip::at(width, width), Grip::End);
    }
}

#[test]
fn a_block_narrower_than_the_trim_width_is_all_body() {
    let width = MIN_TRIM_WIDTH - 0.1;
    for x in [0.0, 1.0, width / 2.0, width - 1.0, width] {
        assert_eq!(Grip::at(x, width), Grip::Body, "x {x}");
    }
}

#[test]
fn a_press_that_is_not_a_number_is_on_the_body() {
    assert_eq!(Grip::at(f64::NAN, 200.0), Grip::Body);
    assert_eq!(Grip::at(3.0, f64::NAN), Grip::Body);
}

#[test]
fn a_press_at_the_pointer_takes_its_grip_from_the_place_on_the_block() {
    let project = one_clip();
    let at = |x: f64| {
        ClipDrag::press_at(
            &project,
            ClipId(1),
            Point { x, y: PRESS_Y },
            frame(),
            DragKind::Move,
        )
        .expect(ON_A_TRACK)
        .grip()
    };
    assert_eq!(at(403.0), Grip::Start);
    assert_eq!(at(597.0), Grip::End);
    assert_eq!(at(500.0), Grip::Body);
    assert_eq!(
        ClipDrag::press_at(
            &project,
            ClipId(9),
            Point {
                x: 500.0,
                y: PRESS_Y
            },
            frame(),
            DragKind::Move
        ),
        None
    );
}

/// A case of a trim after an undo: the in point, the out point and the start
/// of the clip before the edit, the edit, the gripped edge, the time of the
/// press, the time of the drop, and the in point, the out point and the start
/// that the drop gives the clip.
type TrimAfterUndo = ([f64; 3], Edit, Grip, f64, f64, [f64; 3]);

#[test]
fn a_trim_after_an_undo_changes_only_the_gripped_edge_of_the_clip() {
    let move_to_10 = Edit::MoveClip {
        id: ClipId(1),
        track: TrackId(1),
        timeline_offset: seconds(10.0),
    };
    let cases: [TrimAfterUndo; 3] = [
        (
            [5.0, 15.0, 20.0],
            Edit::TrimClipStart {
                id: ClipId(1),
                in_point: seconds(7.0),
                timeline_offset: seconds(22.0),
            },
            Grip::End,
            30.0,
            32.0,
            [5.0, 17.0, 20.0],
        ),
        // The trim stops at 24 px, which is 1.2 s, and the end stays at 10 s.
        (
            [5.0, 15.0, 0.0],
            move_to_10.clone(),
            Grip::Start,
            10.0,
            12.0,
            [13.8, 15.0, 8.8],
        ),
        (
            [5.0, 15.0, 0.0],
            move_to_10,
            Grip::Start,
            10.0,
            4.0,
            [9.0, 15.0, 4.0],
        ),
    ];
    for ([in_point, out_point, start], edit, grip, time, back, expected) in cases {
        let mut editor = crate::editor::Editor::new(
            placed(in_point, out_point, start),
            Arc::new(crate::filters::registry()),
        )
        .expect("an editor");
        editor.apply(edit).expect("the edit applies");
        let pressed = editor.project().clone();
        let drag = press_grip(&pressed, 1, grip, frame().x_of(time), PRESS_Y);
        let away = moved_to(drag, &pressed, 40.0);
        assert!(editor.undo(), "one undo");
        let undone = editor.project().clone();
        let drop = moved_to(away, &undone, back)
            .drop_edit(&undone)
            .expect("no error")
            .expect("an edit");
        let [expected_in, expected_out, expected_start] = expected;
        match (grip, &drop) {
            (
                Grip::End,
                Edit::TrimClip {
                    in_point,
                    out_point,
                    ..
                },
            ) => {
                assert_close(in_point.get(), expected_in);
                assert_close(out_point.get(), expected_out);
            }
            (
                Grip::Start,
                Edit::TrimClipStart {
                    in_point,
                    timeline_offset,
                    ..
                },
            ) => {
                assert_close(in_point.get(), expected_in);
                assert_close(timeline_offset.get(), expected_start);
            }
            other => panic!("not the trim of the grip: {other:?}"),
        }
        editor.apply(drop).expect("the drop applies");
        let held = editor.project().clips.first().expect("a clip");
        assert_close(held.in_point.get(), expected_in);
        assert_close(held.out_point.get(), expected_out);
        assert_close(held.timeline_offset.get(), expected_start);
    }
}

/// A started drag of each part of clip 1 of `one_clip`.
fn started_drags(project: &EditProject) -> [ClipDrag; 3] {
    [Grip::Body, Grip::Start, Grip::End].map(|grip| {
        moved(
            press_at_edge(project, grip, frame()),
            project,
            700.0,
            PRESS_Y,
        )
    })
}

/// The tracks of `one_clip` with no clip.
fn no_clip() -> EditProject {
    arranged(vec![Vec::new(), Vec::new(), Vec::new()])
}

#[test]
fn a_drop_of_a_clip_that_the_project_lost_is_refused() {
    for drag in started_drags(&one_clip()) {
        let refused = drag.drop_edit(&no_clip());
        assert!(
            matches!(
                &refused,
                Err(NleError::EditError(message)) if message.contains("clip 1 does not exist")
            ),
            "{:?}: {refused:?}",
            drag.grip()
        );
    }
}

#[test]
fn a_move_of_the_pointer_after_the_project_lost_the_clip_changes_nothing() {
    for drag in started_drags(&one_clip()) {
        assert_eq!(
            moved(drag, &no_clip(), 800.0, PRESS_Y),
            drag,
            "{:?}",
            drag.grip()
        );
    }
}

#[test]
fn a_move_after_an_undo_of_a_trim_snaps_the_end_that_the_project_holds() {
    let pressed = four_clips();
    // After the undo, clip 3 is 3 s long and not 5 s.
    let undone = arranged(vec![
        vec![clip(1, 0.0, 10.0), clip(2, 30.0, 10.0)],
        vec![clip(3, 15.0, 3.0), clip(4, 54.0, 4.0)],
    ]);
    let drag = press(&pressed, 3, frame().x_of(15.0), PRESS_Y);
    // The end is at 29.8 s, 4 px from clip 2 at 30 s.
    let drag = moved_to(drag, &undone, 26.8);
    assert_eq!(
        drag.drop_edit(&undone).expect("no error"),
        Some(Edit::MoveClip {
            id: ClipId(3),
            track: TrackId(2),
            timeline_offset: seconds(27.0),
        })
    );
}

#[test]
fn a_reorder_after_an_undo_goes_from_the_place_that_the_project_holds() {
    let undone = three_in_a_row();
    let expected = Some(Edit::ReorderClip {
        id: ClipId(1),
        index: 1,
    });

    // The undo changes the start of the clip. The start is at 3.5 s, right of
    // 0 s, and the end at 13.5 s is past the middle of clip 2.
    let pressed = arranged(vec![
        vec![clip(2, 0.0, 4.0), clip(1, 4.0, 10.0), clip(3, 14.0, 16.0)],
        Vec::new(),
    ]);
    let drag = moved_to(reorder_press(&pressed, 1, 9.0), &undone, 8.5);
    assert_eq!(drag.drop_edit(&undone).expect("no error"), expected);

    // The undo changes the track of the clip. The end is at 13 s.
    let pressed = arranged(vec![
        vec![clip(2, 10.0, 4.0), clip(3, 14.0, 16.0)],
        vec![clip(1, 0.0, 10.0)],
    ]);
    let drag = moved(
        reorder_press(&pressed, 1, 5.0),
        &undone,
        frame().x_of(8.0),
        PRESS_Y - TRACK_HEIGHT,
    );
    assert_eq!(drag.drop_edit(&undone).expect("no error"), expected);
}
