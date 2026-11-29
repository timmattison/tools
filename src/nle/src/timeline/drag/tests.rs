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

/// The press at `x` and `y` on the clip `id` of `project`.
fn press(project: &EditProject, id: u64, x: f64, y: f64) -> ClipDrag {
    ClipDrag::press(project, ClipId(id), Point { x, y }, frame())
        .expect("a press on a clip of a track")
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
    for (x, y) in [(453.0, PRESS_Y), (452.5, PRESS_Y + 2.5), (450.0, PRESS_Y - 3.9)] {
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
    let drag = ClipDrag::press(&project, ClipId(2), Point { x: 50.0, y: 0.0 }, frame());
    assert_eq!(drag, None);
}
