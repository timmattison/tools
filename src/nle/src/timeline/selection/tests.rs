//! Tests of the selection of a region.

use super::*;
use crate::timeline::{Extent, View, DRAG_THRESHOLD};

/// A time in seconds.
fn seconds(value: f64) -> Seconds {
    Seconds::new(value).expect("a valid time")
}

/// The selection between two times, as a pair of floats.
fn span(selection: Selection) -> (f64, f64) {
    (selection.start().get(), selection.end().get())
}

#[test]
fn between_orders_its_two_times() {
    assert_eq!(
        span(Selection::between(seconds(2.0), seconds(5.0))),
        (2.0, 5.0)
    );
    assert_eq!(
        span(Selection::between(seconds(5.0), seconds(2.0))),
        (2.0, 5.0)
    );
}

#[test]
fn between_the_same_time_is_a_region_with_no_length() {
    assert_eq!(
        span(Selection::between(seconds(3.0), seconds(3.0))),
        (3.0, 3.0)
    );
}

#[test]
fn start_with_no_selection_ends_at_the_end_of_the_timeline() {
    let selection = Selection::with_start(None, seconds(4.0), seconds(60.0));
    assert_eq!(span(selection), (4.0, 60.0));
}

#[test]
fn start_after_the_end_of_the_timeline_ends_at_the_playhead() {
    let selection = Selection::with_start(None, seconds(70.0), seconds(60.0));
    assert_eq!(span(selection), (70.0, 70.0));
}

#[test]
fn start_keeps_the_end_of_a_selection_at_or_after_the_playhead() {
    let current = Selection::between(seconds(1.0), seconds(10.0));
    let moved = Selection::with_start(Some(current), seconds(4.0), seconds(60.0));
    assert_eq!(span(moved), (4.0, 10.0));
    let at_end = Selection::with_start(Some(current), seconds(10.0), seconds(60.0));
    assert_eq!(span(at_end), (10.0, 10.0));
}

#[test]
fn start_after_the_end_of_a_selection_ends_at_the_end_of_the_timeline() {
    let current = Selection::between(seconds(1.0), seconds(10.0));
    let moved = Selection::with_start(Some(current), seconds(12.0), seconds(60.0));
    assert_eq!(span(moved), (12.0, 60.0));
}

#[test]
fn end_with_no_selection_starts_at_zero() {
    let selection = Selection::with_end(None, seconds(7.0));
    assert_eq!(span(selection), (0.0, 7.0));
}

#[test]
fn end_keeps_the_start_of_a_selection_at_or_before_the_playhead() {
    let current = Selection::between(seconds(3.0), seconds(10.0));
    let moved = Selection::with_end(Some(current), seconds(6.0));
    assert_eq!(span(moved), (3.0, 6.0));
    let at_start = Selection::with_end(Some(current), seconds(3.0));
    assert_eq!(span(at_start), (3.0, 3.0));
}

#[test]
fn end_before_the_start_of_a_selection_starts_at_zero() {
    let current = Selection::between(seconds(3.0), seconds(10.0));
    let moved = Selection::with_end(Some(current), seconds(2.0));
    assert_eq!(span(moved), (0.0, 2.0));
}

/// The window of a project of 60 seconds in 1,200 pixels: 20 pixels for each
/// second, from time zero.
fn frame() -> Frame {
    View::default().frame(Extent::new(60.0, 1200.0))
}

/// The duration of the project of `frame`, in seconds.
const DURATION: f64 = 60.0;

/// A press at `x` on `frame` with no selection before it.
fn press(x: f64) -> RegionDrag {
    RegionDrag::press(x, frame(), DURATION, None)
}

#[test]
fn a_press_seeks_its_anchor() {
    assert_eq!(press(100.0).anchor(), seconds(5.0));
}

#[test]
fn a_press_keeps_the_selection_before_it() {
    let before = Selected::new(Selection::between(seconds(1.0), seconds(2.0)));
    let drag = RegionDrag::press(100.0, frame(), DURATION, Some(before));
    assert_eq!(drag.before(), Some(before));
    assert_eq!(press(100.0).before(), None);
}

#[test]
fn a_press_with_no_move_selects_nothing() {
    assert_eq!(press(100.0).selection(), None);
}

#[test]
fn a_move_below_the_threshold_is_a_click() {
    let drag = press(100.0).follow(100.0 + DRAG_THRESHOLD - 0.5, frame(), DURATION);
    assert_eq!(drag.selection(), None);
    let left = press(100.0).follow(100.0 - DRAG_THRESHOLD + 0.5, frame(), DURATION);
    assert_eq!(left.selection(), None);
}

#[test]
fn a_move_of_the_threshold_starts_the_drag() {
    let drag = press(100.0).follow(100.0 + DRAG_THRESHOLD, frame(), DURATION);
    let region = drag.selection().expect("a drag past the threshold selects");
    assert_eq!(span(region), (5.0, 5.2));
}

#[test]
fn a_drag_to_the_right_selects_from_the_anchor_to_the_pointer() {
    let drag = press(100.0).follow(300.0, frame(), DURATION);
    assert_eq!(drag.selection().map(span), Some((5.0, 15.0)));
}

#[test]
fn a_drag_to_the_left_ends_at_the_anchor() {
    let drag = press(300.0).follow(100.0, frame(), DURATION);
    assert_eq!(drag.selection().map(span), Some((5.0, 15.0)));
    assert_eq!(drag.anchor(), seconds(15.0));
}

#[test]
fn the_drag_goes_on_when_the_pointer_comes_back_near_the_press() {
    let drag = press(100.0)
        .follow(300.0, frame(), DURATION)
        .follow(101.0, frame(), DURATION);
    assert_eq!(drag.selection().map(span), Some((5.0, 5.05)));
}

#[test]
fn a_scroll_of_the_window_keeps_the_anchor_at_its_time() {
    let extent = Extent::new(60.0, 1200.0);
    let scrolled = View::default()
        .zoom(extent, 2.0, 0.0)
        .pan(extent, 400.0)
        .frame(extent);
    assert!(scrolled.time_at(0.0) > 1.0, "the window scrolled");
    let under_pointer = scrolled.seek_time(300.0, DURATION);
    let drag = press(100.0).follow(300.0, scrolled, DURATION);
    // The anchor stays at 5 s, and the pointer seeks a time on the new window.
    let (start, end) = drag.selection().map(span).expect("a drag selects");
    assert_eq!(start, 5.0);
    assert_eq!(end, under_pointer);
}

#[test]
fn a_place_that_is_not_finite_seeks_time_zero() {
    let drag = press(100.0).follow(f64::NAN, frame(), DURATION);
    assert_eq!(drag.selection(), None);
    let far = press(100.0).follow(f64::INFINITY, frame(), DURATION);
    assert_eq!(far.selection().map(span), Some((0.0, 5.0)));
    let anchored = RegionDrag::press(f64::NAN, frame(), DURATION, None);
    assert_eq!(anchored.anchor(), Seconds::ZERO);
}
