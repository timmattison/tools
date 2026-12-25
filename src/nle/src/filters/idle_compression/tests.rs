//! Tests for the idle time compression filter.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::filters;
use crate::pipeline::{Mark, Rendered};
use crate::types::{EditProject, Event, EventType, Recording, Seconds};

/// The settings of most tests: compress each period of 3 s or more to 1 s.
fn settings() -> IdleCompression {
    IdleCompression::new(3.0, 1.0).unwrap()
}

fn assert_invalid(result: Result<IdleCompression, NleError>, needle: &str) {
    match result {
        Err(NleError::InvalidIdleCompression(message)) => {
            assert!(message.contains(needle), "{needle} missing in {message}");
        }
        other => panic!("expected InvalidIdleCompression with {needle}, got {other:?}"),
    }
}

// Tests of the settings.

#[test]
fn new_keeps_valid_settings() {
    let settings = IdleCompression::new(3.0, 0.5).unwrap();

    assert_eq!(settings.threshold(), 3.0);
    assert_eq!(settings.compress_to(), 0.5);
    assert_eq!(
        (settings.ignore_top_rows(), settings.ignore_bottom_rows()),
        (0, 0)
    );
}

#[test]
fn new_accepts_a_compressed_length_of_zero_and_one_equal_to_the_threshold() {
    assert!(IdleCompression::new(3.0, 0.0).is_ok());
    assert!(IdleCompression::new(3.0, 3.0).is_ok());
}

#[test]
fn new_refuses_a_bad_threshold() {
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_invalid(IdleCompression::new(bad, 0.0), "threshold");
    }
}

#[test]
fn new_refuses_a_bad_compressed_length() {
    for bad in [-0.5, 3.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        assert_invalid(IdleCompression::new(3.0, bad), "compressed length");
    }
}

#[test]
fn ignoring_rows_keeps_the_rows() {
    let ignoring = settings().ignoring_rows(1, 2);
    assert_eq!(
        (ignoring.ignore_top_rows(), ignoring.ignore_bottom_rows()),
        (1, 2)
    );
    assert_eq!(ignoring.threshold(), settings().threshold());
}

// Tests of the options.

#[test]
fn settings_of_reads_back_an_applied_filter() {
    let settings = settings().ignoring_rows(1, 2);
    let range = FilterRegion::Range {
        start: Seconds::new(1.0).unwrap(),
        end: Seconds::new(9.0).unwrap(),
    };

    for region in [FilterRegion::All, range] {
        let filter = applied(region.clone(), settings);
        assert_eq!(filter.kind, kind());
        assert_eq!(filter.region, region);
        assert_eq!(settings_of(&filter), Some(settings));
    }
}

#[test]
fn settings_of_is_none_for_another_kind() {
    let mut filter = applied(FilterRegion::All, settings());
    filter.kind = FilterKind::new("time-dilation");

    assert_eq!(settings_of(&filter), None);
}

/// The options of `settings()`, with `key` set to `value`.
fn options_with(key: &str, value: serde_json::Value) -> AppliedFilter {
    let mut filter = applied(FilterRegion::All, settings());
    filter.options = filter.options.with(key, value);
    filter
}

/// The options of `settings()`, with `key` taken out.
fn options_without(key: &str) -> AppliedFilter {
    let full = applied(FilterRegion::All, settings());
    let mut options = FilterOptions::new();
    for name in [
        THRESHOLD_OPTION,
        COMPRESS_TO_OPTION,
        IGNORE_TOP_ROWS_OPTION,
        IGNORE_BOTTOM_ROWS_OPTION,
    ] {
        if name != key {
            let value = full.options.get(name).cloned().unwrap();
            options = options.with(name, value);
        }
    }
    AppliedFilter { options, ..full }
}

#[test]
fn settings_of_is_none_for_a_missing_or_bad_option() {
    let names = [
        THRESHOLD_OPTION,
        COMPRESS_TO_OPTION,
        IGNORE_TOP_ROWS_OPTION,
        IGNORE_BOTTOM_ROWS_OPTION,
    ];
    for name in names {
        assert_eq!(settings_of(&options_without(name)), None, "{name} missing");
        let text = serde_json::Value::from("3");
        assert_eq!(settings_of(&options_with(name, text)), None, "{name} text");
    }
    for name in [IGNORE_TOP_ROWS_OPTION, IGNORE_BOTTOM_ROWS_OPTION] {
        for bad in [
            serde_json::Value::from(1.5),
            serde_json::Value::from(-1),
            serde_json::Value::from(70_000),
        ] {
            assert_eq!(
                settings_of(&options_with(name, bad.clone())),
                None,
                "{name} {bad}"
            );
        }
    }
    // The value is of the right type, but the settings break a rule.
    let zero = serde_json::Value::from(0.0);
    assert_eq!(settings_of(&options_with(THRESHOLD_OPTION, zero)), None);
}

// Tests of the compression.

fn event(event_type: EventType, time: f64, data: &str) -> Event {
    Event {
        time,
        event_type,
        data: data.to_string(),
    }
}

fn output(time: f64, data: &str) -> Event {
    event(EventType::Output, time, data)
}

fn input(time: f64, data: &str) -> Event {
    event(EventType::Input, time, data)
}

fn times(events: &[Event]) -> Vec<f64> {
    events.iter().map(|e| e.time).collect()
}

fn mark_times(marks: &[Mark]) -> Vec<f64> {
    marks.iter().map(|mark| mark.time).collect()
}

/// A project of one recording of `duration` seconds on a screen of 20 columns
/// and 5 rows, with `events` and `filters`.
fn project_of(events: Vec<Event>, duration: f64, filters: Vec<AppliedFilter>) -> EditProject {
    project_on(20, 5, events, duration, filters)
}

/// A project of one recording of `duration` seconds on a screen of `width`
/// columns and `height` rows, with `events` and `filters`.
fn project_on(
    width: u16,
    height: u16,
    events: Vec<Event>,
    duration: f64,
    filters: Vec<AppliedFilter>,
) -> EditProject {
    let recording = Recording {
        version: 2,
        width,
        height,
        timestamp: 0.0,
        duration,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events,
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };
    let mut project = EditProject::from_recording(Arc::new(recording)).unwrap();
    project.filters = filters;
    project
}

/// The render of `events` in a recording of `duration` seconds, with one
/// idle compression of the whole timeline by `settings`.
fn compressed(events: Vec<Event>, duration: f64, settings: IdleCompression) -> Rendered {
    let filter = applied(FilterRegion::All, settings);
    filters::registry()
        .render_with_marks(&project_of(events, duration, vec![filter]))
        .unwrap()
}

#[test]
fn an_idle_gap_of_at_least_the_threshold_shrinks_to_the_compressed_length() {
    let rendered = compressed(vec![output(0.0, "a"), output(10.0, "b")], 11.0, settings());

    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0]);
    // The gap from 10 s to the end is 1 s, below the threshold, so it stays.
    assert_eq!(rendered.recording.duration, 2.0);
}

#[test]
fn a_gap_below_the_threshold_stays() {
    let events = vec![output(0.0, "a"), output(2.5, "b"), output(5.0, "c")];

    let rendered = compressed(events, 5.0, settings());

    assert_eq!(times(&rendered.recording.events), vec![0.0, 2.5, 5.0]);
    assert_eq!(rendered.recording.duration, 5.0);
}

#[test]
fn a_gap_of_exactly_the_threshold_shrinks() {
    let rendered = compressed(vec![output(0.0, "a"), output(3.0, "b")], 3.0, settings());

    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0]);
}

#[test]
fn a_compressed_length_of_zero_removes_the_gap() {
    let remove = IdleCompression::new(3.0, 0.0).unwrap();

    let rendered = compressed(vec![output(0.0, "a"), output(10.0, "b")], 10.0, remove);

    assert_eq!(times(&rendered.recording.events), vec![0.0, 0.0]);
    assert_eq!(rendered.recording.duration, 0.0);
}

#[test]
fn a_key_ends_an_idle_period_also_when_the_screen_does_not_change() {
    let events = vec![output(0.0, "a"), input(5.0, "x"), output(10.0, "b")];

    let rendered = compressed(events, 10.0, settings());

    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0, 2.0]);
    assert_eq!(rendered.recording.duration, 2.0);
}

#[test]
fn output_that_changes_no_cell_does_not_end_an_idle_period() {
    let events = vec![
        output(0.0, "a"),
        // A cursor move, a window title, and a redraw of the same "a".
        output(4.0, "\x1b[H"),
        output(6.0, "\x1b]0;title\x07"),
        output(8.0, "\x1b[1;1Ha"),
        output(10.0, "b"),
    ];

    let rendered = compressed(events.clone(), 10.0, settings());

    // One period of 10 s becomes 1 s, and the times inside it shrink to a tenth.
    assert_eq!(
        times(&rendered.recording.events),
        vec![0.0, 0.4, 0.6, 0.8, 1.0]
    );
    // Each event keeps its type, its data, and its place.
    let kept: Vec<(&EventType, &str)> = rendered
        .recording
        .events
        .iter()
        .map(|e| (&e.event_type, e.data.as_str()))
        .collect();
    let given: Vec<(&EventType, &str)> = events
        .iter()
        .map(|e| (&e.event_type, e.data.as_str()))
        .collect();
    assert_eq!(kept, given);
}

#[test]
fn multi_byte_output_that_changes_a_cell_is_activity() {
    let events = vec![
        output(0.0, "日本語"),
        output(2.0, "🎉"),
        output(4.0, "café"),
    ];

    let rendered = compressed(events, 4.0, IdleCompression::new(1.5, 0.5).unwrap());

    assert_eq!(times(&rendered.recording.events), vec![0.0, 0.5, 1.0]);
}

/// A clock that ticks on the bottom row of the 20x5 screen at 4 s and at 8 s,
/// between a change of the top row at 0 s and at 10 s.
fn bottom_clock() -> Vec<Event> {
    vec![
        output(0.0, "a"),
        output(4.0, "\x1b[5;1H12:00"),
        output(8.0, "\x1b[5;1H12:01"),
        output(10.0, "\x1b[1;2Hb"),
    ]
}

#[test]
fn a_change_of_an_ignored_bottom_row_is_not_activity() {
    let ignoring = settings().ignoring_rows(0, 1);

    let rendered = compressed(bottom_clock(), 10.0, ignoring);

    assert_eq!(times(&rendered.recording.events), vec![0.0, 0.4, 0.8, 1.0]);
}

#[test]
fn a_change_of_a_watched_bottom_row_is_activity() {
    let rendered = compressed(bottom_clock(), 10.0, settings());

    // The gaps of 4 s shrink to 1 s, and the gap of 2 s stays.
    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0, 2.0, 4.0]);
}

#[test]
fn a_change_of_an_ignored_top_row_is_not_activity() {
    let ignoring = settings().ignoring_rows(1, 0);
    let events = vec![
        output(0.0, "\x1b[2;1Ha"),
        output(4.0, "\x1b[1;1H12:00"),
        output(10.0, "\x1b[2;2Hb"),
    ];

    let rendered = compressed(events, 10.0, ignoring);

    assert_eq!(times(&rendered.recording.events), vec![0.0, 0.4, 1.0]);
}

#[test]
fn with_each_row_ignored_only_a_key_is_activity() {
    let ignoring = settings().ignoring_rows(2, 3);
    let events = vec![output(0.0, "a"), input(5.0, "x"), output(10.0, "b")];

    let rendered = compressed(events, 10.0, ignoring);

    // The periods are 0 s to 5 s and 5 s to 10 s. The output at 10 s is not
    // activity, so it is the end of the timeline that ends the second one.
    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0, 2.0]);
}

#[test]
fn idle_time_at_the_start_and_at_the_end_shrinks() {
    let rendered = compressed(vec![output(5.0, "a")], 20.0, settings());

    assert_eq!(times(&rendered.recording.events), vec![1.0]);
    assert_eq!(rendered.recording.duration, 2.0);
}

#[test]
fn a_range_with_no_event_shrinks_and_the_later_events_move() {
    let region = FilterRegion::Range {
        start: Seconds::new(2.0).unwrap(),
        end: Seconds::new(12.0).unwrap(),
    };
    let filter = applied(region, settings());
    let project = project_of(
        vec![output(0.0, "a"), output(15.0, "b")],
        15.0,
        vec![filter],
    );

    let rendered = filters::registry().render_with_marks(&project).unwrap();

    // The range of 10 s becomes 1 s, so the event at 15 s moves by -9 s.
    assert_eq!(times(&rendered.recording.events), vec![0.0, 6.0]);
    assert_eq!(rendered.recording.duration, 6.0);
}

/// The region from 10 s to 30 s.
fn ten_to_thirty() -> FilterRegion {
    FilterRegion::Range {
        start: Seconds::new(10.0).unwrap(),
        end: Seconds::new(30.0).unwrap(),
    }
}

#[test]
fn a_range_replays_the_screen_before_its_start_and_marks_its_periods() {
    let events = vec![
        output(0.0, "a"),
        // A key before the range. Only output draws on the screen, so the
        // replay does not write this "b" after the "a".
        input(5.0, "b"),
        // A redraw of the "a" from before the range. The replay starts from
        // the screen at 10 s, which shows the "a", so this redraw changes no
        // cell.
        output(16.0, "\x1b[1;1Ha"),
        // A "b" in the blank cell after the "a".
        output(22.0, "b"),
        // A cursor move inside the idle period from 22 s to the end at 30 s.
        output(26.0, "\x1b[H"),
        output(35.0, "c"),
    ];
    let project = project_of(events, 40.0, vec![applied(ten_to_thirty(), settings())]);

    let rendered = filters::registry().render_with_marks(&project).unwrap();

    // Relative to 10 s, the activity is at 12, and the range ends at 20. The
    // periods from 0 to 12 and from 12 to 20 each become 1 s, so the range of
    // 20 s becomes 2 s. The redraw at 6 is half way into its period of 12 s,
    // the cursor move at 16 is half way into its period of 8 s, and the event
    // at 35 s moves by -18 s.
    assert_eq!(
        times(&rendered.recording.events),
        vec![0.0, 5.0, 10.5, 11.0, 11.5, 17.0]
    );
    assert_eq!(rendered.recording.duration, 22.0);
    assert_eq!(
        rendered.marks,
        vec![
            Mark {
                time: 10.0,
                label: "Idle time: 0m 12.0s compressed to 0m 1.0s".to_string()
            },
            Mark {
                time: 11.0,
                label: "Idle time: 0m 8.0s compressed to 0m 1.0s".to_string()
            },
        ]
    );
}

#[test]
fn a_clear_inside_a_range_erases_the_text_from_before_it_and_is_activity() {
    let events = vec![output(0.0, "hello"), output(20.0, "\x1b[2J")];
    let project = project_of(events, 30.0, vec![applied(ten_to_thirty(), settings())]);

    let rendered = filters::registry().render_with_marks(&project).unwrap();

    // Relative to 10 s, the clear at 10 is activity, so the range holds two
    // periods of 10 s, and each becomes 1 s.
    assert_eq!(times(&rendered.recording.events), vec![0.0, 11.0]);
    assert_eq!(rendered.recording.duration, 12.0);
    assert_eq!(mark_times(&rendered.marks), vec![10.0, 11.0]);
}

#[test]
fn the_filter_replays_on_the_columns_of_the_screen() {
    let events = vec![
        output(0.0, "\x1b[1;30Hb"),
        // Column 25 is a blank cell on a screen of 40 columns.
        output(5.0, "\x1b[1;25Hb"),
        output(10.0, "\x1b[2;1Hc"),
    ];
    let filter = applied(FilterRegion::All, settings());
    let project = project_on(40, 10, events, 10.0, vec![filter]);

    let rendered = filters::registry().render_with_marks(&project).unwrap();

    // Each event changes a cell, so the two periods of 5 s each become 1 s.
    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0, 2.0]);
}

#[test]
fn the_ignored_rows_are_the_rows_of_the_screen() {
    let ignoring = settings().ignoring_rows(0, 1);
    let events = vec![
        output(0.0, "a"),
        // Row 5 of a screen of 10 rows is not its bottom row.
        output(5.0, "\x1b[5;1Hb"),
        output(10.0, "\x1b[1;2Hc"),
    ];
    let filter = applied(FilterRegion::All, ignoring);
    let project = project_on(20, 10, events, 10.0, vec![filter]);

    let rendered = filters::registry().render_with_marks(&project).unwrap();

    assert_eq!(times(&rendered.recording.events), vec![0.0, 1.0, 2.0]);
}

/// The message of the render error of `project`.
fn render_error(project: &EditProject) -> String {
    match filters::registry().render_with_marks(project) {
        Err(NleError::RenderError(message)) => message,
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

#[test]
fn more_ignored_rows_than_the_screen_has_fail_the_render() {
    let ignoring = settings().ignoring_rows(2, 2);
    let filter = applied(FilterRegion::All, ignoring);
    let project = project_on(20, 3, vec![output(0.0, "a")], 5.0, vec![filter]);

    let message = render_error(&project);

    assert!(message.contains(KIND), "{message}");
    assert!(
        message.contains(
            "the 2 top and 2 bottom rows to ignore are more than the 3 rows of the screen"
        ),
        "{message}"
    );
}

/// The answer of the filter for one event on a screen of `width` columns and
/// `height` rows.
fn compress_on(width: u16, height: u16) -> Result<Span, String> {
    let span = Span {
        knots: Vec::new(),
        events: vec![output(0.0, "a")],
        length: 5.0,
        marks: Vec::new(),
    };
    let context = SpanContext {
        before: &[],
        after: &[],
        size: crate::pipeline::TerminalSize { width, height },
        screen_rewritten: false,
    };
    compress(
        span,
        context,
        &applied(FilterRegion::All, settings()).options,
    )
}

#[test]
fn a_screen_with_no_cell_or_too_many_cells_fails_the_filter() {
    for (width, height) in [(0, 24), (80, 0), (0, 0), (u16::MAX, u16::MAX), (4097, 1024)] {
        let message = compress_on(width, height).unwrap_err();
        assert!(
            message.contains(&format!("the screen of {width}x{height} cells")),
            "{message}"
        );
        assert!(message.contains(&MAX_SCREEN_CELLS.to_string()), "{message}");
    }
    // Exactly `MAX_SCREEN_CELLS` cells.
    assert!(compress_on(4096, 1024).is_ok());
}

#[test]
fn events_out_of_time_order_replay_in_time_order() {
    let filter = applied(FilterRegion::All, settings());
    // In time order, the redraw at 5 s writes the first cell and the output
    // at 10 s writes the second cell. Out of time order, the redraw writes
    // the cell that the output at 10 s wrote, and changes no cell.
    let events = vec![output(10.0, "x"), output(5.0, "\x1b[1;1Hx")];

    let out = filters::registry().run(events, &[filter]).unwrap();

    assert_eq!(times(&out), vec![1.0, 2.0]);
}

#[test]
fn a_bad_option_fails_the_render_and_names_the_kind() {
    let filter = options_without(THRESHOLD_OPTION);
    let project = project_of(vec![output(0.0, "a")], 5.0, vec![filter]);

    let result = filters::registry().render_with_marks(&project);

    match result {
        Err(NleError::RenderError(message)) => {
            assert!(message.contains(KIND), "{message}");
            assert!(message.contains(THRESHOLD_OPTION), "{message}");
        }
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

// Tests of the marks.

#[test]
fn the_filter_marks_the_start_of_each_compressed_period() {
    let events = vec![output(0.0, "a"), output(10.0, "b"), output(20.0, "c")];

    let rendered = compressed(events, 20.0, settings());

    assert_eq!(
        rendered.marks,
        vec![
            Mark {
                time: 0.0,
                label: "Idle time: 0m 10.0s compressed to 0m 1.0s".to_string()
            },
            Mark {
                time: 1.0,
                label: "Idle time: 0m 10.0s compressed to 0m 1.0s".to_string()
            },
        ]
    );
}

#[test]
fn a_removed_period_has_a_mark_that_says_so() {
    let remove = IdleCompression::new(3.0, 0.0).unwrap();

    let rendered = compressed(vec![output(0.0, "a"), output(12.5, "b")], 12.5, remove);

    assert_eq!(
        rendered.marks,
        vec![Mark {
            time: 0.0,
            label: "Idle time: 0m 12.5s removed".to_string()
        }]
    );
}

#[test]
fn a_period_that_keeps_its_length_has_no_mark() {
    let same = IdleCompression::new(3.0, 3.0).unwrap();

    let rendered = compressed(vec![output(0.0, "a"), output(3.0, "b")], 3.0, same);

    assert_eq!(times(&rendered.recording.events), vec![0.0, 3.0]);
    assert!(rendered.marks.is_empty(), "{:?}", rendered.marks);
}

#[test]
fn a_compressed_length_equal_to_the_threshold_shortens_a_longer_period() {
    let same = IdleCompression::new(3.0, 3.0).unwrap();

    let rendered = compressed(vec![output(0.0, "a"), output(5.0, "b")], 5.0, same);

    assert_eq!(times(&rendered.recording.events), vec![0.0, 3.0]);
    assert_eq!(rendered.recording.duration, 3.0);
    assert_eq!(
        rendered.marks,
        vec![Mark {
            time: 0.0,
            label: "Idle time: 0m 5.0s compressed to 0m 3.0s".to_string()
        }]
    );
}

#[test]
fn an_earlier_mark_moves_with_the_time_that_it_is_in() {
    let mut registry = filters::registry();
    registry.register_span(
        FilterKind::new("mark"),
        |mut span: Span, _, _: &FilterOptions| {
            span.marks.push(Mark {
                time: 4.0,
                label: "earlier".to_string(),
            });
            span.marks.push(Mark {
                time: 12.0,
                label: "later".to_string(),
            });
            Ok(span)
        },
    );
    let mark = AppliedFilter {
        kind: FilterKind::new("mark"),
        region: FilterRegion::All,
        options: FilterOptions::new(),
    };
    let events = vec![output(0.0, "a"), output(10.0, "b"), output(12.0, "c")];
    let project = project_of(
        events,
        12.0,
        vec![mark, applied(FilterRegion::All, settings())],
    );

    let rendered = registry.render_with_marks(&project).unwrap();

    // The mark at 4 s is in the period of 10 s, which becomes 1 s. The mark
    // at 12 s comes after it, so it moves back by 9 s.
    assert_eq!(mark_times(&rendered.marks), vec![0.0, 0.4, 3.0]);
}

#[test]
fn the_shipped_registry_holds_idle_compression() {
    assert!(filters::registry().contains(&kind()));
}

// Tests of the time map.

/// The idle compression of the range from 1 s to 15 s of a recording of 21 s.
/// Its idle periods are from 2 s to 10 s, and from 11 s to the end of the
/// range at 15 s.
fn compressed_range(settings: IdleCompression) -> Rendered {
    let events = vec![
        output(0.0, "a"),
        output(2.0, "b"),
        output(10.0, "c"),
        output(11.0, "d"),
        output(20.0, "e"),
    ];
    let region = FilterRegion::Range {
        start: Seconds::new(1.0).unwrap(),
        end: Seconds::new(15.0).unwrap(),
    };
    filters::registry()
        .render_with_marks(&project_of(events, 21.0, vec![applied(region, settings)]))
        .unwrap()
}

#[test]
fn the_time_map_shrinks_a_time_inside_an_idle_period_in_proportion() {
    let rendered = compressed_range(settings());
    let map = &rendered.time_map;

    assert_eq!(
        times(&rendered.recording.events),
        vec![0.0, 2.0, 3.0, 4.0, 10.0]
    );
    map.assert_to_rendered(&[
        // Before the range, and before its first idle period.
        (0.5, 0.5),
        (2.0, 2.0),
        // The period of 8 s from 2 s becomes 1 s.
        (6.0, 2.5),
        (10.0, 3.0),
        (11.0, 4.0),
        // The period of 4 s from 11 s to the end of the range becomes 1 s.
        (13.0, 4.5),
        (15.0, 5.0),
        // After the range, 10 s earlier.
        (20.0, 10.0),
    ]);
    map.assert_to_project(&[(2.5, 6.0), (4.5, 13.0), (10.0, 20.0)]);
}

#[test]
fn the_time_map_maps_a_time_inside_a_removed_idle_period_to_the_start_of_the_cut() {
    let rendered = compressed_range(IdleCompression::new(3.0, 0.0).unwrap());
    let map = &rendered.time_map;

    // The two periods of 8 s and 4 s go away, so `e` moves 12 s earlier.
    assert_eq!(
        times(&rendered.recording.events),
        vec![0.0, 2.0, 2.0, 3.0, 8.0]
    );
    map.assert_to_rendered(&[
        (0.5, 0.5),
        (2.0, 2.0),
        (6.0, 2.0),
        (10.0, 2.0),
        (11.0, 3.0),
        (13.0, 3.0),
        (20.0, 8.0),
    ]);
    // The time of a cut gives back the start of the removed period.
    map.assert_to_project(&[(2.0, 2.0), (3.0, 11.0), (8.0, 20.0)]);
}

#[test]
fn a_speed_change_and_then_an_idle_compression_compose_into_one_time_map() {
    // The speed of 2 on the range from 0 s to 12 s puts `c` at 4.5 s, `d` at
    // 5 s, `e` at 12 s, and `f` at 24 s. The compression then shrinks the
    // gaps of 4 s, 7 s, and 12 s to 1 s each.
    let events = vec![
        output(0.0, "a"),
        output(1.0, "b"),
        output(9.0, "c"),
        output(10.0, "d"),
        output(18.0, "e"),
        output(30.0, "f"),
    ];
    let source: Vec<(String, f64)> = events.iter().map(|e| (e.data.clone(), e.time)).collect();
    let speed = crate::filters::time_dilation::applied(
        FilterRegion::Range {
            start: Seconds::ZERO,
            end: Seconds::new(12.0).unwrap(),
        },
        crate::filters::time_dilation::Speed::new(2.0).unwrap(),
    );
    let idle = applied(FilterRegion::All, settings());

    let rendered = filters::registry()
        .render_with_marks(&project_of(events, 31.0, vec![speed, idle]))
        .unwrap();
    let map = &rendered.time_map;

    assert_eq!(
        times(&rendered.recording.events),
        vec![0.0, 0.5, 1.5, 2.0, 3.0, 4.0]
    );
    // Each event goes where the map puts its time in the project, and each
    // time comes back.
    for (data, time) in source {
        let event = rendered
            .recording
            .events
            .iter()
            .find(|e| e.data == data)
            .unwrap();
        map.assert_to_rendered(&[(time, event.time)]);
        map.assert_to_project(&[(event.time, time)]);
    }
    // 5 s is 2.5 s after the speed change, halfway through the gap from `b`
    // to `c`. 14 s is 8 s after it, 3 s into the gap of 7 s from `d` to `e`.
    map.assert_to_rendered(&[(5.0, 1.0), (14.0, 2.0 + 3.0 / 7.0)]);
    map.assert_to_project(&[(1.0, 5.0), (2.0 + 3.0 / 7.0, 14.0)]);
    map.assert_to_rendered(&[(31.0, rendered.recording.duration)]);
}
