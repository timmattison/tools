//! Tests of the drag of a clip.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::timeline::{Extent, View};
use crate::types::{Clip, Recording, Seconds, TimelineTrack, TrackId, Transition};

/// The largest difference between two floats that the tests accept.
const TOLERANCE: f64 = 1e-9;
/// The place of the press of most tests, from the top.
const PRESS_Y: f64 = 20.0;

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

/// The press at `pointer` on the clip `id` of `project`, in the window of
/// `frame`, for a drag of `kind`.
fn press_in(
    project: &EditProject,
    id: u64,
    pointer: Point,
    frame: Frame,
    kind: DragKind,
) -> ClipDrag {
    ClipDrag::press(project, ClipId(id), pointer, frame, kind)
        .expect("a press on a clip of a track")
}

/// The press at `x` and `y` on the clip `id` of `project`.
fn press(project: &EditProject, id: u64, x: f64, y: f64) -> ClipDrag {
    press_in(project, id, Point { x, y }, frame(), DragKind::Move)
}

/// `drag` after a move of the pointer to `x` and `y` on `project`, with the
/// playhead at zero.
fn moved(drag: ClipDrag, project: &EditProject, x: f64, y: f64) -> ClipDrag {
    drag.follow(Point { x, y }, frame(), project, 0.0)
}

/// Where `drag` puts its clip.
fn placement(drag: ClipDrag) -> Placement {
    drag.placement().expect("a drag that started")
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
        assert_eq!(after.placement(), None, "a move to {x}, {y}");
        assert_eq!(after.offset(20.0), None, "a move to {x}, {y}");
        assert_eq!(after.drop_edit(&project).expect("an edit"), None);
    }
}

#[test]
fn a_move_of_the_threshold_starts_the_drag() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, 454.0, PRESS_Y);
    let place = placement(drag);
    assert_eq!(place.track, 0);
    assert_close(place.start, 20.2);
}

#[test]
fn a_drag_stays_a_drag_when_the_pointer_comes_back_near_the_press() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, 460.0, PRESS_Y);
    let back = moved(drag, &project, 451.0, PRESS_Y);
    assert_close(placement(back).start, 20.05);
}

#[test]
fn the_clip_keeps_the_time_of_the_press_under_the_pointer() {
    let project = one_clip();
    // 650 px is 32.5 s, and the press was 2.5 s into the clip.
    let drag = moved(grab_one_clip(&project), &project, 650.0, PRESS_Y);
    assert_close(placement(drag).start, 30.0);
}

#[test]
fn the_start_of_the_clip_stops_at_zero() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, -500.0, PRESS_Y);
    assert_close(placement(drag).start, 0.0);
}

#[test]
fn the_start_of_the_clip_is_on_a_whole_millisecond() {
    let project = one_clip();
    // 650.012 px is 32.5006 s, thus the start is 30.0006 s.
    let drag = moved(grab_one_clip(&project), &project, 650.012, PRESS_Y);
    assert_close(placement(drag).start, 30.001);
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
        let place = placement(after);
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
    let (right, down) = drag.offset(20.0).expect("an offset");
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
    let (right, down) = drag.offset(zoomed.pixels_per_second()).expect("an offset");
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
fn a_drop_at_the_place_of_the_press_gives_no_edit() {
    let project = one_clip();
    let drag = moved(grab_one_clip(&project), &project, 550.0, PRESS_Y);
    let back = moved(drag, &project, 450.0, PRESS_Y);
    assert!(back.placement().is_some(), "the drag started");
    assert_eq!(back.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_drop_on_a_track_that_the_project_lost_is_refused() {
    let project = one_clip();
    let drag = moved(
        grab_one_clip(&project),
        &project,
        650.0,
        PRESS_Y + 2.0 * TRACK_HEIGHT,
    );
    let smaller = arranged(vec![vec![clip(1, 20.0, 10.0)]]);
    let refused = drag.drop_edit(&smaller);
    assert!(
        matches!(refused, Err(NleError::EditError(_))),
        "{refused:?}"
    );
}

#[test]
fn a_press_on_a_clip_on_no_track_is_no_drag() {
    let mut project = one_clip();
    project.clips.push(clip(2, 0.0, 5.0));
    let drag = ClipDrag::press(
        &project,
        ClipId(2),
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
    placement(drag.follow(at(start), frame, project, playhead)).start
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
    assert!(drag.placement().is_some(), "the drag started");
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
    assert_eq!(placement(drag).track, 1);
    let (_, down) = drag.offset(20.0).expect("an offset");
    assert_close(down, TRACK_HEIGHT);
    assert_eq!(drag.insertion(), None);
    assert_eq!(drag.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_reorder_drag_shorter_than_the_threshold_is_a_click() {
    let project = three_in_a_row();
    let press = reorder_press(&project, 1, 5.0);
    let drag = moved(press, &project, frame().x_of(5.0) + 3.0, PRESS_Y);
    assert_eq!(drag.placement(), None);
    assert_eq!(drag.insertion(), None);
    assert_eq!(drag.drop_edit(&project).expect("an edit"), None);
}

#[test]
fn a_reorder_drag_does_not_snap() {
    let project = four_clips();
    let drag = reorder_press(&project, 3, 15.0);
    // A move drag snaps this start to 10 s, the end of clip 1.
    let drag = moved_to(drag, &project, 10.3);
    assert_close(placement(drag).start, 10.3);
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
