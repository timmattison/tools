//! Tests for zooms.

use serde_json::json;

use super::*;
use crate::types::Recording;

fn content() -> ZoomContent {
    ZoomContent {
        level: 2.0,
        region: ZoomRegion {
            first_row: 5,
            last_row: 10,
            first_column: 0,
            last_column: 39,
        },
        transition_duration: Seconds::new(0.5).expect("a time"),
    }
}

/// `content` with the region `[first_row, last_row, first_column, last_column]`.
fn with_region([first_row, last_row, first_column, last_column]: [u16; 4]) -> ZoomContent {
    ZoomContent {
        region: ZoomRegion {
            first_row,
            last_row,
            first_column,
            last_column,
        },
        ..content()
    }
}

#[test]
fn a_zoom_has_the_json_form_that_beta_reads() {
    let zoom = Zoom {
        start: 12.0,
        duration: 4.0,
        content: content(),
    };
    let expected = json!({
        "start": 12.0,
        "duration": 4.0,
        "level": 2.0,
        "region": {"first_row": 5, "last_row": 10, "first_column": 0, "last_column": 39},
        "transition_duration": 0.5
    });

    let value = serde_json::to_value(&zoom).expect("a zoom serializes");
    assert_eq!(value, expected);
    let parsed: Zoom = serde_json::from_value(expected.clone()).expect("the contract parses");
    assert_eq!(parsed, zoom);

    // The type of `beta` reads the same form, and it writes it back with no loss.
    let of_beta: termvideo::zoom::Zoom = serde_json::from_value(value).expect("beta reads it");
    assert_eq!(
        serde_json::to_value(&of_beta).expect("beta writes it"),
        expected
    );
}

/// `nle` gives a zoom to `beta` only through this key.
#[test]
fn a_recording_holds_its_zooms_at_the_key_zooms() {
    let mut recording = Recording::test_fixture();
    let value = serde_json::to_value(&recording).expect("a recording serializes");
    assert!(value.get("zooms").is_none(), "{value}");

    let zoom = Zoom {
        start: 12.0,
        duration: 4.0,
        content: content(),
    };
    recording.zooms = vec![zoom.clone()];
    let value = serde_json::to_value(&recording).expect("a recording serializes");
    assert_eq!(value.get("zooms"), Some(&json!([zoom])));
    let parsed: Recording = serde_json::from_value(value).expect("the recording parses");
    assert_eq!(parsed, recording);
}

#[test]
fn a_zoom_marker_adds_its_id_to_the_json_form() {
    let marker = ZoomMarker {
        id: ZoomId(7),
        start: Seconds::new(1.0).expect("a time"),
        duration: Seconds::new(3.0).expect("a time"),
        content: content(),
    };
    let expected = json!({
        "id": 7,
        "start": 1.0,
        "duration": 3.0,
        "level": 2.0,
        "region": {"first_row": 5, "last_row": 10, "first_column": 0, "last_column": 39},
        "transition_duration": 0.5
    });

    assert_eq!(
        serde_json::to_value(&marker).expect("a marker serializes"),
        expected
    );
    let parsed: ZoomMarker = serde_json::from_value(expected).expect("the contract parses");
    assert_eq!(parsed, marker);
}

#[test]
fn check_refuses_a_level_outside_its_range() {
    for level in [MIN_LEVEL, 1.5, MAX_LEVEL] {
        assert_eq!(
            ZoomContent { level, ..content() }.check(),
            Ok(()),
            "{level}"
        );
    }
    for (level, message) in [
        (0.99, "the zoom level 0.99 is not from 1 to 8"),
        (8.5, "the zoom level 8.5 is not from 1 to 8"),
        (-2.0, "the zoom level -2 is not from 1 to 8"),
        (f64::NAN, "the zoom level NaN is not from 1 to 8"),
        (f64::INFINITY, "the zoom level inf is not from 1 to 8"),
    ] {
        assert_eq!(
            ZoomContent { level, ..content() }.check(),
            Err(message.to_string())
        );
    }
}

#[test]
fn check_refuses_a_region_that_ends_before_it_starts() {
    assert_eq!(with_region([3, 3, 7, 7]).check(), Ok(()));
    assert_eq!(with_region([0, u16::MAX, 0, u16::MAX]).check(), Ok(()));
    assert_eq!(
        with_region([10, 5, 0, 1]).check(),
        Err("the first row 10 is after the last row 5".to_string())
    );
    assert_eq!(
        with_region([1, 2, 9, 8]).check(),
        Err("the first column 9 is after the last column 8".to_string())
    );
}
