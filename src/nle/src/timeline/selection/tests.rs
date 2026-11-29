//! Tests of the selection of a region.

use super::*;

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
    assert_eq!(span(Selection::between(seconds(2.0), seconds(5.0))), (2.0, 5.0));
    assert_eq!(span(Selection::between(seconds(5.0), seconds(2.0))), (2.0, 5.0));
}

#[test]
fn between_the_same_time_is_a_region_with_no_length() {
    assert_eq!(span(Selection::between(seconds(3.0), seconds(3.0))), (3.0, 3.0));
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
