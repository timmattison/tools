//! Tests of the marks of the redactions.

use super::*;
use crate::timeline::{Extent, View};

/// The length of the project of the tests, in seconds.
const DURATION: f64 = 100.0;
/// The width of the window of the tests, in pixels.
const WIDTH: f64 = 1000.0;

/// The project of the tests in its window.
fn extent() -> Extent {
    Extent::new(DURATION, WIDTH)
}

/// The window that shows the whole project: 10 pixels each second.
fn whole() -> Frame {
    View::default().frame(extent())
}

/// A mark from `start` to `end` of `count` redactions.
fn mark(start: f64, end: f64, count: usize) -> RedactionMark {
    RedactionMark { start, end, count }
}

#[test]
fn no_time_gives_no_mark() {
    assert_eq!(redaction_marks(&[], whole()), Vec::new());
}

#[test]
fn times_that_are_far_apart_give_one_mark_each() {
    assert_eq!(
        redaction_marks(&[0.0, 5.0, 100.0], whole()),
        vec![mark(0.0, 0.0, 1), mark(5.0, 5.0, 1), mark(100.0, 100.0, 1)]
    );
}

#[test]
fn a_time_nearer_than_the_merge_distance_joins_the_mark_before_it() {
    // 0.75 s is 7.5 pixels, and 0.8 s is `MERGE_DISTANCE` pixels.
    assert_eq!(
        redaction_marks(&[0.0, 0.25, 0.75, 0.8], whole()),
        vec![mark(0.0, 0.75, 3), mark(0.8, 0.8, 1)]
    );
}

#[test]
fn an_event_that_two_redactions_changed_counts_two_times() {
    assert_eq!(
        redaction_marks(&[5.0, 5.0], whole()),
        vec![mark(5.0, 5.0, 2)]
    );
}

#[test]
fn a_long_run_of_events_gives_a_row_of_marks() {
    // One event each 0.25 s is one each 2.5 pixels. The fourth event after the
    // first one of a mark is 10 pixels after it, so it starts the next mark.
    let times: Vec<f64> = (0..400).map(|index| f64::from(index) / 4.0).collect();
    let marks = redaction_marks(&times, whole());
    assert_eq!(marks.len(), 100);
    assert_eq!(marks.first(), Some(&mark(0.0, 0.75, 4)));
    assert_eq!(marks.last(), Some(&mark(99.0, 99.75, 4)));
    assert_eq!(marks.iter().map(|mark| mark.count).sum::<usize>(), 400);
}

#[test]
fn a_zoom_in_divides_a_mark() {
    let times = [50.0, 50.5];
    assert_eq!(redaction_marks(&times, whole()), vec![mark(50.0, 50.5, 2)]);
    // 20 pixels each second put the two events 10 pixels apart.
    let near = View::default().zoom(extent(), 2.0, WIDTH / 2.0);
    assert_eq!(
        redaction_marks(&times, near.frame(extent())),
        vec![mark(50.0, 50.0, 1), mark(50.5, 50.5, 1)]
    );
}

#[test]
fn a_scroll_changes_no_mark_and_hides_the_marks_outside_the_window() {
    // One event each 0.25 s, at 20 pixels each second: two events each mark,
    // from an even count of half seconds.
    let times: Vec<f64> = (0..400).map(|index| f64::from(index) / 4.0).collect();
    let near = View::default().zoom(extent(), 2.0, WIDTH / 2.0);
    let start = near.frame(extent());
    // A scroll of 5 pixels puts the left edge between the two events of a mark.
    let moved = near.pan(extent(), 5.0).frame(extent());
    assert_eq!((start.start(), start.end()), (25.0, 75.0));
    assert_eq!((moved.start(), moved.end()), (25.25, 75.25));

    let first = redaction_marks(&times, start);
    let second = redaction_marks(&times, moved);

    assert_eq!(first.first(), Some(&mark(25.0, 25.25, 2)));
    assert_eq!(first.last(), Some(&mark(75.0, 75.25, 2)));
    // The mark at 25 s starts before the window, and its last event is in it.
    assert_eq!(second, first);

    let far = near.pan(extent(), 10.0).frame(extent());
    assert_eq!(far.start(), 25.5);
    assert_eq!(
        redaction_marks(&times, far).first(),
        Some(&mark(25.5, 25.75, 2))
    );
}

/// The widths of the windows of the tests of the last event, in pixels.
const END_WIDTHS: std::ops::RangeInclusive<u32> = 800..=1600;
/// The lengths of the projects of the tests of the last event, in seconds.
const END_DURATIONS: [f64; 3] = [59.9, 61.3, 100.1];
/// The zooms of the tests of the last event, as factors of the Fit zoom.
const END_ZOOMS: [f64; 3] = [1.0, 3.7, 10.0];
/// A scroll that goes to the end of each project of the tests, in pixels.
const TO_THE_END: f64 = 1e12;

#[test]
fn the_event_at_the_end_of_the_project_keeps_its_mark() {
    for factor in END_ZOOMS {
        // The count of the windows where the rounding puts the event past the
        // right edge. With no such window, this test proves nothing.
        let mut past_the_edge = 0;
        for duration in END_DURATIONS {
            for width in END_WIDTHS {
                let extent = Extent::new(duration, f64::from(width));
                let frame = View::default()
                    .zoom(extent, factor, 0.0)
                    .pan(extent, TO_THE_END)
                    .frame(extent);
                if frame.x_of(duration) > frame.width() {
                    past_the_edge += 1;
                }
                assert_eq!(
                    redaction_marks(&[duration], frame),
                    vec![mark(duration, duration, 1)],
                    "zoom {factor}, {frame:?}"
                );
            }
        }
        assert!(past_the_edge > 0, "zoom {factor}");
    }
}

#[test]
fn a_mark_that_starts_past_the_right_edge_does_not_show() {
    let one_pixel_past = whole().time_at(WIDTH + 1.0);
    assert_eq!(redaction_marks(&[one_pixel_past], whole()), Vec::new());
}
