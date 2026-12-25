//! Tests for the fast-forward filter.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::filters;
use crate::types::{
    Clip, ClipId, EditProject, Event, EventType, Recording, Seconds, TimelineTrack, TrackId,
    Transition,
};

fn ev(time: f64) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: format!("e{time}"),
    }
}

fn events(times: &[f64]) -> Vec<Event> {
    times.iter().copied().map(ev).collect()
}

fn times(events: &[Event]) -> Vec<f64> {
    events.iter().map(|e| e.time).collect()
}

fn range(start: f64, end: f64) -> FilterRegion {
    FilterRegion::Range {
        start: Seconds::new(start).unwrap(),
        end: Seconds::new(end).unwrap(),
    }
}

fn run_times(input: &[f64], filters_list: &[AppliedFilter]) -> Vec<f64> {
    let out = filters::registry()
        .run(events(input), filters_list)
        .unwrap();
    times(&out)
}

fn skip(start: f64, end: f64) -> AppliedFilter {
    applied(range(start, end), Mode::SkipToEnd)
}

#[test]
fn acceleration_accepts_finite_values_above_one() {
    for good in [1.5, 20.0, 50.0] {
        assert_eq!(Acceleration::new(good).unwrap().get(), good);
    }
}

#[test]
fn acceleration_refuses_bad_values() {
    for bad in [
        1.0,
        0.5,
        0.0,
        -1.0,
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ] {
        assert!(
            matches!(
                Acceleration::new(bad),
                Err(NleError::InvalidAcceleration(_))
            ),
            "{bad} must be refused"
        );
    }
}

#[test]
fn skip_to_end_moves_region_events_to_the_start_and_removes_the_length() {
    let got = run_times(&[5.0, 12.0, 15.0, 25.0], &[skip(10.0, 20.0)]);
    assert_eq!(got, vec![5.0, 10.0, 10.0, 15.0]);
}

#[test]
fn skip_to_end_of_a_region_with_no_event_removes_the_length() {
    let got = run_times(&[5.0, 25.0], &[skip(10.0, 20.0)]);
    assert_eq!(got, vec![5.0, 15.0]);
}

#[test]
fn skip_to_end_keeps_type_data_and_order_of_events() {
    let input = vec![
        Event {
            time: 12.0,
            event_type: EventType::Input,
            data: "first".to_string(),
        },
        Event {
            time: 12.0,
            event_type: EventType::Output,
            data: "second".to_string(),
        },
        Event {
            time: 14.0,
            event_type: EventType::Output,
            data: "third".to_string(),
        },
    ];

    let out = filters::registry().run(input, &[skip(10.0, 20.0)]).unwrap();

    let got: Vec<(f64, EventType, &str)> = out
        .iter()
        .map(|e| (e.time, e.event_type.clone(), e.data.as_str()))
        .collect();
    assert_eq!(
        got,
        vec![
            (10.0, EventType::Input, "first"),
            (10.0, EventType::Output, "second"),
            (10.0, EventType::Output, "third"),
        ]
    );
}

#[test]
fn skip_to_end_with_the_whole_region_puts_every_event_at_zero() {
    let recording = Recording {
        version: 2,
        width: 80,
        height: 24,
        timestamp: 0.0,
        duration: 10.0,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events: events(&[0.0, 2.0, 4.0, 8.0]),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };
    let mut project = EditProject::from_recording(Arc::new(recording)).unwrap();
    project
        .filters
        .push(applied(FilterRegion::All, Mode::SkipToEnd));

    let rendered = filters::registry().render(&project).unwrap();

    assert_eq!(times(&rendered.events), vec![0.0, 0.0, 0.0, 0.0]);
    assert_eq!(rendered.duration, 0.0);
}

#[test]
fn the_registry_holds_the_fast_forward_filter() {
    assert!(filters::registry().contains(&kind()));
}

fn accelerate(start: f64, end: f64, value: f64) -> AppliedFilter {
    applied(
        range(start, end),
        Mode::Accelerate(Acceleration::new(value).unwrap()),
    )
}

#[test]
fn accelerate_divides_times_and_length_and_moves_later_events() {
    let got = run_times(&[4.0, 12.0, 24.0], &[accelerate(8.0, 24.0, 16.0)]);
    assert_eq!(got, vec![4.0, 8.25, 9.0]);
}

fn with_options(options: FilterOptions) -> AppliedFilter {
    AppliedFilter {
        kind: kind(),
        region: range(10.0, 20.0),
        options,
    }
}

#[test]
fn bad_options_fail_the_run() {
    let cases = [
        ("no mode", FilterOptions::new()),
        ("number mode", FilterOptions::new().with(MODE_OPTION, 3)),
        (
            "unknown mode",
            FilterOptions::new().with(MODE_OPTION, "rewind"),
        ),
        (
            "no speed",
            FilterOptions::new().with(MODE_OPTION, ACCELERATE),
        ),
        (
            "string speed",
            FilterOptions::new()
                .with(MODE_OPTION, ACCELERATE)
                .with(SPEED_OPTION, "fast"),
        ),
        (
            "speed one",
            FilterOptions::new()
                .with(MODE_OPTION, ACCELERATE)
                .with(SPEED_OPTION, 1.0),
        ),
        (
            "speed below one",
            FilterOptions::new()
                .with(MODE_OPTION, ACCELERATE)
                .with(SPEED_OPTION, 0.5),
        ),
    ];
    for (name, options) in cases {
        let result = filters::registry().run(events(&[5.0, 12.0]), &[with_options(options)]);
        match result {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains(KIND), "{name}: {message}");
            }
            other => panic!("{name}: expected a render error, got {other:?}"),
        }
    }
}

#[test]
fn a_speed_of_one_or_below_names_the_option_and_the_reason() {
    let option = format!("\"{SPEED_OPTION}\"");
    for speed in [1.0, 0.5] {
        let options = FilterOptions::new()
            .with(MODE_OPTION, ACCELERATE)
            .with(SPEED_OPTION, speed);
        match filters::registry().run(events(&[5.0]), &[with_options(options)]) {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains(&option), "{speed}: {message}");
                assert!(
                    message.contains(&format!("Invalid acceleration: {speed}")),
                    "{speed}: {message}"
                );
            }
            other => panic!("{speed}: expected a render error, got {other:?}"),
        }
    }
}

#[test]
fn an_unknown_mode_lists_the_known_modes() {
    let options = FilterOptions::new().with(MODE_OPTION, "rewind");
    match filters::registry().run(events(&[5.0]), &[with_options(options)]) {
        Err(NleError::RenderError(message)) => {
            assert!(
                message.contains("skip-to-end, accelerate, summary"),
                "{message}"
            );
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

#[test]
fn mode_of_reads_back_an_applied_filter() {
    let accelerate = Mode::Accelerate(Acceleration::new(20.0).unwrap());
    for mode in [Mode::SkipToEnd, accelerate] {
        assert_eq!(mode_of(&applied(range(1.0, 2.0), mode)), Some(mode));
    }
}

#[test]
fn mode_of_is_none_for_other_kinds_and_bad_options() {
    let other_kind = AppliedFilter {
        kind: FilterKind::new("other"),
        region: FilterRegion::All,
        options: FilterOptions::new().with(MODE_OPTION, SKIP_TO_END),
    };
    assert_eq!(mode_of(&other_kind), None);
    for options in [
        FilterOptions::new(),
        FilterOptions::new().with(MODE_OPTION, 3),
        FilterOptions::new().with(MODE_OPTION, "rewind"),
        FilterOptions::new().with(MODE_OPTION, ACCELERATE),
        FilterOptions::new()
            .with(MODE_OPTION, ACCELERATE)
            .with(SPEED_OPTION, 1.0),
    ] {
        assert_eq!(mode_of(&with_options(options)), None);
    }
}

#[test]
fn options_keep_their_json_form() {
    let accelerate = Mode::Accelerate(Acceleration::new(20.0).unwrap());
    let json = serde_json::to_value(&applied(FilterRegion::All, accelerate).options).unwrap();
    assert_eq!(
        json,
        serde_json::json!({"mode": "accelerate", "speed": 20.0})
    );
    let json = serde_json::to_value(&applied(FilterRegion::All, Mode::SkipToEnd).options).unwrap();
    assert_eq!(json, serde_json::json!({"mode": "skip-to-end"}));
}

fn summary_options(
    head: Option<serde_json::Value>,
    tail: Option<serde_json::Value>,
) -> FilterOptions {
    let mut options = FilterOptions::new().with(MODE_OPTION, SUMMARY);
    if let Some(head) = head {
        options = options.with(HEAD_OPTION, head);
    }
    if let Some(tail) = tail {
        options = options.with(TAIL_OPTION, tail);
    }
    options
}

#[test]
fn bad_summary_options_fail_the_run() {
    use serde_json::json;
    let cases = [
        ("no head", summary_options(None, Some(json!(1)))),
        (
            "negative head",
            summary_options(Some(json!(-1)), Some(json!(1))),
        ),
        (
            "fraction head",
            summary_options(Some(json!(1.5)), Some(json!(1))),
        ),
        (
            "string head",
            summary_options(Some(json!("3")), Some(json!(1))),
        ),
        ("no tail", summary_options(Some(json!(1)), None)),
    ];
    for (name, options) in cases {
        let result = filters::registry().run(events(&[5.0, 12.0]), &[with_options(options)]);
        match result {
            Err(NleError::RenderError(message)) => {
                assert!(message.contains(KIND), "{name}: {message}");
            }
            other => panic!("{name}: expected a render error, got {other:?}"),
        }
    }
}

#[test]
fn mode_of_reads_back_a_summary_and_keeps_its_json_form() {
    let mode = Mode::Summary { head: 3, tail: 2 };
    let filter = applied(range(1.0, 2.0), mode);
    assert_eq!(mode_of(&filter), Some(mode));
    assert_eq!(
        serde_json::to_value(&filter.options).unwrap(),
        serde_json::json!({"mode": "summary", "head": 3, "tail": 2})
    );
}

#[test]
fn mode_of_is_none_for_bad_summary_options() {
    use serde_json::json;
    assert_eq!(
        mode_of(&with_options(summary_options(None, Some(json!(1))))),
        None
    );
    assert_eq!(
        mode_of(&with_options(summary_options(
            Some(json!(-1)),
            Some(json!(1))
        ))),
        None
    );
}

type Triple = (f64, EventType, String);

fn triples(events: &[Event]) -> Vec<Triple> {
    events
        .iter()
        .map(|e| (e.time, e.event_type.clone(), e.data.clone()))
        .collect()
}

fn out(time: f64, data: &str) -> Triple {
    (time, EventType::Output, data.to_string())
}

fn event_of(triple: &Triple) -> Event {
    Event {
        time: triple.0,
        event_type: triple.1.clone(),
        data: triple.2.clone(),
    }
}

fn summary(start: f64, end: f64, head: usize, tail: usize) -> AppliedFilter {
    applied(range(start, end), Mode::Summary { head, tail })
}

fn run_summary(input: &[Triple], filter: &AppliedFilter) -> Vec<Triple> {
    let events: Vec<Event> = input.iter().map(event_of).collect();
    triples(
        &filters::registry()
            .run(events, std::slice::from_ref(filter))
            .unwrap(),
    )
}

#[test]
fn summary_of_one_event_for_each_line_drops_the_middle_and_the_time() {
    let mut input: Vec<Triple> = (1..=10)
        .map(|n| out(10.0 + f64::from(n), &format!("l{n}\r\n")))
        .collect();
    input.push(out(35.0, "late"));
    let got = run_summary(&input, &summary(10.0, 30.0, 2, 2));
    assert_eq!(
        got,
        vec![
            out(11.0, "l1\r\n"),
            out(12.0, "l2\r\n"),
            out(13.0, "...\r\n"),
            out(14.0, "l9\r\n"),
            out(15.0, "l10\r\n"),
            out(30.0, "late"),
        ]
    );
}

#[test]
fn summary_of_short_output_leaves_the_span_unchanged() {
    let input = vec![
        out(11.0, "a\r\nb\r\n"),
        out(12.0, "c\r\n"),
        out(13.0, "d\r\n"),
        out(35.0, "late"),
    ];
    let got = run_summary(&input, &summary(10.0, 30.0, 2, 2));
    assert_eq!(got, input);
}

#[test]
fn summary_of_all_lines_in_one_event_splits_the_event() {
    let input = vec![out(12.0, "a\r\nb\r\nc\r\nd\r\ne\r\n"), out(35.0, "late")];
    let got = run_summary(&input, &summary(10.0, 30.0, 1, 1));
    assert_eq!(
        got,
        vec![
            out(12.0, "a\r\n"),
            out(12.0, "...\r\n"),
            out(12.0, "e\r\n"),
            out(35.0, "late"),
        ]
    );
}

#[test]
fn summary_of_lines_that_cross_events_joins_their_pieces() {
    let input = vec![
        out(11.0, "a\r\nb"),
        out(12.0, "\r\nc\r\nd\r\n"),
        out(13.0, "e\r\nf"),
    ];
    let got = run_summary(&input, &summary(10.0, 30.0, 1, 2));
    assert_eq!(
        got,
        vec![
            out(11.0, "a\r\n"),
            out(11.0, "...\r\n"),
            out(12.0, "e\r\nf")
        ]
    );
}

#[test]
fn summary_keeps_multibyte_text_whole() {
    let input = vec![
        out(11.0, "日本語\r\n"),
        out(12.0, "🎉🎊\r\n"),
        out(13.0, "café\r\n"),
        out(14.0, "x\r\n"),
        out(15.0, "y\r\n"),
    ];
    let got = run_summary(&input, &summary(10.0, 30.0, 1, 1));
    assert_eq!(
        got,
        vec![
            out(11.0, "日本語\r\n"),
            out(12.0, "...\r\n"),
            out(13.0, "y\r\n")
        ]
    );

    let one = vec![out(12.0, "日本語\r\n🎉\r\ncafé\r\n")];
    let got = run_summary(&one, &summary(10.0, 30.0, 1, 1));
    assert_eq!(
        got,
        vec![
            out(12.0, "日本語\r\n"),
            out(12.0, "...\r\n"),
            out(12.0, "café\r\n")
        ]
    );
}

#[test]
fn summary_shortens_the_length_by_the_dropped_time() {
    let recording = Recording {
        version: 2,
        width: 80,
        height: 24,
        timestamp: 0.0,
        duration: 40.0,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events: (1..=10)
            .map(|n| Event {
                time: 10.0 + f64::from(n),
                event_type: EventType::Output,
                data: format!("l{n}\r\n"),
            })
            .chain([Event {
                time: 35.0,
                event_type: EventType::Output,
                data: "late".to_string(),
            }])
            .collect(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };
    let mut project = EditProject::from_recording(Arc::new(recording)).unwrap();
    project.filters.push(summary(10.0, 30.0, 2, 2));
    let rendered = filters::registry().render(&project).unwrap();
    assert_eq!(rendered.duration, 35.0);
    assert_eq!(rendered.events.last().map(|e| e.time), Some(30.0));
}

fn inp(time: f64, data: &str) -> Triple {
    (time, EventType::Input, data.to_string())
}

#[test]
fn summary_drops_inputs_between_dropped_output_and_moves_later_inputs() {
    let input = vec![
        inp(11.0, "i1"),
        out(12.0, "a\r\n"),
        out(13.0, "b\r\n"),
        inp(14.0, "i2"),
        out(15.0, "c\r\n"),
        out(16.0, "d\r\n"),
        inp(18.0, "i3"),
    ];
    let got = run_summary(&input, &summary(10.0, 30.0, 1, 1));
    assert_eq!(
        got,
        vec![
            inp(11.0, "i1"),
            out(12.0, "a\r\n"),
            out(13.0, "...\r\n"),
            out(14.0, "d\r\n"),
            inp(16.0, "i3"),
        ]
    );
}

#[test]
fn summary_with_no_tail_keeps_only_the_head() {
    let mut input: Vec<Triple> = (1..=5)
        .map(|n| out(10.0 + f64::from(n), &format!("l{n}\r\n")))
        .collect();
    input.push(inp(17.0, "i"));
    let got = run_summary(&input, &summary(10.0, 30.0, 1, 0));
    assert_eq!(
        got,
        vec![out(11.0, "l1\r\n"), out(12.0, "...\r\n"), inp(14.0, "i")]
    );
}

#[test]
fn summary_with_no_head_puts_the_marker_at_the_first_output() {
    let input: Vec<Triple> = (1..=4)
        .map(|n| out(10.0 + f64::from(n), &format!("l{n}\r\n")))
        .collect();
    let got = run_summary(&input, &summary(10.0, 30.0, 0, 1));
    assert_eq!(got, vec![out(11.0, "...\r\n"), out(12.0, "l4\r\n")]);
}

#[test]
fn summary_of_a_region_without_output_is_unchanged() {
    let only_inputs = vec![inp(11.0, "a\n"), inp(12.0, "b\n"), inp(13.0, "c\n")];
    assert_eq!(
        run_summary(&only_inputs, &summary(10.0, 30.0, 0, 0)),
        only_inputs
    );
    assert_eq!(run_summary(&[], &summary(10.0, 30.0, 0, 0)), vec![]);
}

/// A project of a recording of 80 by 24 with the output events `items`.
fn project_of(items: &[(f64, &str)], duration: f64) -> EditProject {
    let recording = Recording {
        version: 2,
        width: 80,
        height: 24,
        timestamp: 0.0,
        duration,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events: items
            .iter()
            .map(|(time, data)| Event {
                time: *time,
                event_type: EventType::Output,
                data: (*data).to_string(),
            })
            .collect(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };
    EditProject::from_recording(Arc::new(recording)).unwrap()
}

/// Render the events `items` through `filters_list`, in list order.
fn render_with(
    items: &[(f64, &str)],
    duration: f64,
    filters_list: Vec<AppliedFilter>,
) -> Result<Recording, NleError> {
    let mut project = project_of(items, duration);
    project.filters.extend(filters_list);
    filters::registry().render(&project)
}

fn render_summary(items: &[(f64, &str)], duration: f64, head: usize, tail: usize) -> Recording {
    render_with(
        items,
        duration,
        vec![applied(FilterRegion::All, Mode::Summary { head, tail })],
    )
    .unwrap()
}

#[test]
fn summary_length_never_falls_below_the_largest_time_after_rounding() {
    let items = [(0.0, "a\r\n"), (0.1, "b\r\n"), (0.4, "c\r\n")];
    let rendered = render_summary(&items, 0.4, 1, 0);
    assert_eq!(
        triples(&rendered.events),
        vec![out(0.0, "a\r\n"), out(0.1, "...\r\n")]
    );
    assert_eq!(rendered.duration, 0.1);
}

#[test]
fn summary_tail_never_moves_before_the_marker_after_rounding() {
    let items = [
        (0.0, "a\r\n"),
        (0.1, "b\r\n"),
        (0.4, "c\r\n"),
        (0.4, "d\r\n"),
    ];
    let rendered = render_summary(&items, 0.4, 1, 1);
    assert_eq!(
        triples(&rendered.events),
        vec![out(0.0, "a\r\n"), out(0.1, "...\r\n"), out(0.1, "d\r\n")]
    );
}

/// A viewport filter on `region`. `options` is a JSON object.
fn viewport(region: FilterRegion, options: serde_json::Value) -> AppliedFilter {
    AppliedFilter {
        kind: FilterKind::new(crate::filters::viewport::VIEWPORT),
        region,
        options: serde_json::from_value(options).unwrap(),
    }
}

/// A viewport crop that hides the last row, and so rewrites the screen.
fn crop(region: FilterRegion) -> AppliedFilter {
    viewport(region, serde_json::json!({"rows": {"start": 0, "end": 23}}))
}

/// The lines `l1`, `l2`, ... at the times `first`, `first + 1`, ...
fn numbered_lines(first: f64, count: u32) -> Vec<(f64, String)> {
    (1..=count)
        .map(|n| (first + f64::from(n - 1), format!("l{n}\r\n")))
        .collect()
}

fn borrowed(items: &[(f64, String)]) -> Vec<(f64, &str)> {
    items.iter().map(|(t, d)| (*t, d.as_str())).collect()
}

/// Assert that the render failed with the reason of the summary.
fn assert_summary_refused(result: Result<Recording, NleError>) {
    match result {
        Err(NleError::RenderError(message)) => {
            assert!(message.contains(KIND), "{message}");
            assert!(message.contains(SUMMARY_AFTER_SCREEN_FILTER), "{message}");
        }
        other => panic!("expected a render error, got {other:?}"),
    }
}

fn triples_from(recording: &Recording, from: f64) -> Vec<Triple> {
    triples(&recording.events)
        .into_iter()
        .filter(|t| t.0 >= from)
        .collect()
}

#[test]
fn summary_after_a_viewport_crop_of_its_region_fails_the_render() {
    let lines = numbered_lines(1.0, 10);
    let result = render_with(
        &borrowed(&lines),
        12.0,
        vec![crop(FilterRegion::All), summary_all(2, 2)],
    );
    assert_summary_refused(result);
}

fn summary_all(head: usize, tail: usize) -> AppliedFilter {
    applied(FilterRegion::All, Mode::Summary { head, tail })
}

#[test]
fn summary_after_a_viewport_range_that_a_slow_down_moved_into_its_region_fails_the_render() {
    let lines: Vec<(f64, String)> = (1..=30)
        .map(|n| (f64::from(n), format!("l{n}\r\n")))
        .collect();
    let result = render_with(
        &borrowed(&lines),
        31.0,
        vec![
            crop(range(10.0, 20.0)),
            time_dilation::applied(range(0.0, 10.0), Speed::new(0.5).unwrap()),
            summary(22.0, 28.0, 1, 1),
        ],
    );
    assert_summary_refused(result);
}

#[test]
fn summary_after_an_acceleration_that_moved_a_viewport_range_into_its_region_fails_the_render() {
    let lines: Vec<(f64, String)> = (1..=30)
        .map(|n| (f64::from(n), format!("l{n}\r\n")))
        .collect();
    let result = render_with(
        &borrowed(&lines),
        31.0,
        vec![
            crop(range(10.0, 20.0)),
            applied(
                range(0.0, 30.0),
                Mode::Accelerate(Acceleration::new(10.0).unwrap()),
            ),
            summary(0.0, 3.0, 1, 1),
        ],
    );
    assert_summary_refused(result);
}

#[test]
fn summary_after_a_speed_up_that_moved_a_viewport_range_out_of_its_region_drops_the_middle_lines() {
    let lines: Vec<(f64, String)> = (1..=40)
        .map(|n| (f64::from(n), format!("l{n}\r\n")))
        .collect();
    let rendered = render_with(
        &borrowed(&lines),
        41.0,
        vec![
            crop(range(10.0, 20.0)),
            time_dilation::applied(FilterRegion::All, Speed::new(2.0).unwrap()),
            summary(15.0, 20.0, 1, 1),
        ],
    )
    .unwrap();
    assert!(
        rendered
            .events
            .iter()
            .any(|e| e.time == 15.0 && e.data == "l30\r\n"),
        "{:?}",
        rendered.events
    );
    assert!(
        rendered.events.iter().any(|e| e.data == SUMMARY_MARKER),
        "{:?}",
        rendered.events
    );
    assert!(
        rendered.events.iter().all(|e| e.data != "l31\r\n"),
        "{:?}",
        rendered.events
    );
}

#[test]
fn summary_after_a_redaction_of_the_whole_timeline_and_a_viewport_range_drops_the_middle_lines() {
    use crate::filters::redaction::{Find, Redaction, Replacement};
    let lines: Vec<(f64, String)> = (1..=40)
        .map(|n| (f64::from(n), format!("l{n}\r\n")))
        .collect();
    let redaction = Redaction::new(
        Find::Text("secret".to_string()),
        Replacement::Asterisks,
        false,
    )
    .unwrap();
    let rendered = render_with(
        &borrowed(&lines),
        41.0,
        vec![
            crop(range(10.0, 20.0)),
            crate::filters::redaction::applied(FilterRegion::All, &redaction),
            summary(25.0, 35.0, 1, 1),
        ],
    )
    .unwrap();
    assert!(
        rendered
            .events
            .iter()
            .any(|e| e.time == 25.0 && e.data == "l25\r\n"),
        "{:?}",
        rendered.events
    );
    assert!(
        rendered.events.iter().any(|e| e.data == SUMMARY_MARKER),
        "{:?}",
        rendered.events
    );
    assert!(
        rendered.events.iter().all(|e| e.data != "l26\r\n"),
        "{:?}",
        rendered.events
    );
}

#[test]
fn summary_that_starts_where_a_viewport_range_ends_fails_the_render() {
    let lines = numbered_lines(11.0, 10);
    let result = render_with(
        &borrowed(&lines),
        30.0,
        vec![crop(range(0.0, 10.0)), summary(10.0, 30.0, 2, 2)],
    );
    assert_summary_refused(result);
}

#[test]
fn summary_after_a_viewport_range_elsewhere_drops_the_middle_lines() {
    let mut lines = numbered_lines(11.0, 10);
    lines.push((35.0, "late".to_string()));
    let rendered = render_with(
        &borrowed(&lines),
        36.0,
        vec![crop(range(0.0, 5.0)), summary(10.0, 30.0, 2, 2)],
    )
    .unwrap();
    assert_eq!(
        triples_from(&rendered, 10.0),
        vec![
            out(11.0, "l1\r\n"),
            out(12.0, "l2\r\n"),
            out(13.0, "...\r\n"),
            out(14.0, "l9\r\n"),
            out(15.0, "l10\r\n"),
            out(30.0, "late"),
        ]
    );
}

#[test]
fn summary_that_ends_where_a_viewport_range_starts_drops_the_middle_lines() {
    let items = [
        (1.0, "a\r\n"),
        (2.0, "b\r\n"),
        (3.0, "c\r\n"),
        (4.0, "d\r\n"),
    ];
    let rendered = render_with(
        &items,
        5.0,
        vec![crop(range(10.0, 20.0)), summary(0.0, 10.0, 1, 1)],
    )
    .unwrap();
    let early: Vec<Triple> = triples(&rendered.events)
        .into_iter()
        .filter(|t| t.0 < 10.0 && !t.2.starts_with('\x1b'))
        .collect();
    assert_eq!(
        early,
        vec![out(1.0, "a\r\n"), out(2.0, "...\r\n"), out(3.0, "d\r\n")]
    );
}

#[test]
fn summary_after_a_viewport_that_shows_every_cell_drops_the_middle_lines() {
    let items = [
        (1.0, "a\r\n"),
        (2.0, "b\r\n"),
        (3.0, "c\r\n"),
        (4.0, "d\r\n"),
    ];
    let rendered = render_with(
        &items,
        5.0,
        vec![
            viewport(FilterRegion::All, serde_json::json!({})),
            summary_all(1, 1),
        ],
    )
    .unwrap();
    assert!(
        rendered.events.iter().any(|e| e.data == SUMMARY_MARKER),
        "{:?}",
        rendered.events
    );
}

#[test]
fn skip_and_accelerate_after_a_viewport_crop_still_render() {
    let lines = numbered_lines(1.0, 10);
    for filter in [skip(1.0, 5.0), accelerate(1.0, 5.0, 20.0)] {
        let result = render_with(
            &borrowed(&lines),
            12.0,
            vec![crop(FilterRegion::All), filter],
        );
        assert!(result.is_ok(), "{result:?}");
    }
}

#[test]
fn summary_keeps_the_last_scroll_region_that_the_dropped_lines_set() {
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b[1;10rb\r\n"),
        out(2.0, "c\x1b[1;"),
        out(3.0, "20r\r\n"),
        out(4.0, "d\r\n"),
    ];
    assert_eq!(
        run_summary(&input, &summary(0.0, 5.0, 1, 1)),
        vec![
            out(0.0, "a\r\n"),
            out(1.0, "...\r\n"),
            out(1.0, "\x1b[1;20r"),
            out(2.0, "d\r\n"),
        ]
    );
}

#[test]
fn summary_skips_a_scroll_region_that_the_terminal_ignores() {
    // A DECSTBM whose top is not above its bottom has no effect, as in xterm
    // and termstate. The summary keeps the last DECSTBM that the terminal
    // applies, and the region after the span is that of the full render.
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b[1;10rb\r\n"),
        out(2.0, "c\x1b[5;5r\r\n"),
        out(3.0, "d\r\n"),
    ];
    let short = run_summary(&input, &summary(0.0, 4.0, 1, 1));
    assert_eq!(
        short,
        vec![
            out(0.0, "a\r\n"),
            out(1.0, "...\r\n"),
            out(1.0, "\x1b[1;10r"),
            out(2.0, "d\r\n"),
        ]
    );
    let outputs = |events: &[(f64, EventType, String)]| -> Vec<String> {
        events
            .iter()
            .filter(|(_, kind, _)| *kind == EventType::Output)
            .map(|(_, _, data)| data.clone())
            .collect()
    };
    let full = replayed(24, input.iter().map(|(_, _, data)| data.as_str()));
    let summarized = outputs(&short);
    let state = replayed(24, summarized.iter().map(String::as_str));
    assert_eq!(full.scroll_region(), (0, 9));
    assert_eq!(state.scroll_region(), full.scroll_region());
}

#[test]
fn summary_skips_a_scroll_region_below_the_screen() {
    // On 24 rows, a bottom beyond the screen reads as row 24, and a top of 30
    // is not above it. A top of 3 is above it, thus it applies.
    for (ignored, kept) in [("\x1b[30;40r", "\x1b[1;10r"), ("\x1b[24;r", "\x1b[1;10r")] {
        let input = [
            out(0.0, "a\r\n"),
            out(1.0, "\x1b[1;10rb\r\n"),
            out(2.0, &format!("{ignored}c\r\n")),
            out(3.0, "d\r\n"),
        ];
        assert_eq!(
            run_summary(&input, &summary(0.0, 4.0, 1, 1)),
            vec![
                out(0.0, "a\r\n"),
                out(1.0, "...\r\n"),
                out(1.0, kept),
                out(2.0, "d\r\n"),
            ],
            "ignored {ignored:?}"
        );
    }
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b[1;10rb\r\n"),
        out(2.0, "\x1b[3;99rc\r\n"),
        out(3.0, "d\r\n"),
    ];
    assert_eq!(
        run_summary(&input, &summary(0.0, 4.0, 1, 1)),
        vec![
            out(0.0, "a\r\n"),
            out(1.0, "...\r\n"),
            out(1.0, "\x1b[3;99r"),
            out(2.0, "d\r\n"),
        ]
    );
}

#[test]
fn summary_does_not_move_the_cursor_home_for_a_scroll_region_that_the_terminal_ignores() {
    // The ignored DECSTBM comes after the valid one, which sits between DECSC
    // and DECRC. It does not move the cursor home, thus the kept form stays
    // wrapped and the tail starts below the marker.
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b7\x1b[1;10r\x1b8b\r\n"),
        out(2.0, "\x1b[5;5rc\r\n"),
        out(3.0, "d\r\n"),
    ];
    assert_eq!(
        run_summary(&input, &summary(0.0, 4.0, 1, 1)),
        vec![
            out(0.0, "a\r\n"),
            out(1.0, "...\r\n"),
            out(1.0, "\x1b7\x1b[1;10r\x1b8"),
            out(2.0, "d\r\n"),
        ]
    );
}

#[test]
fn summary_keeps_a_whole_screen_scroll_region_after_a_reset_in_the_dropped_lines() {
    // The first change restores the cursor. DECSTR does not move the cursor,
    // thus the kept reset of a DECSTR sits between DECSC and DECRC. The
    // tests of the clear screen hold the rows of RIS.
    let reset = "\x1b[!p";
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b7\x1b[1;10r\x1b8b\r\n"),
        out(2.0, &format!("{reset}c\r\n")),
        out(3.0, "d\r\n"),
    ];
    assert_eq!(
        run_summary(&input, &summary(0.0, 4.0, 1, 1)),
        vec![
            out(0.0, "a\r\n"),
            out(1.0, "...\r\n"),
            out(1.0, "\x1b7\x1b[r\x1b8"),
            out(2.0, "d\r\n"),
        ],
        "reset {reset:?}"
    );
}

#[test]
fn summary_keeps_the_cursor_after_the_marker_when_the_dropped_lines_restore_it() {
    // The progress bar of apt and dpkg saves the cursor, sets the scroll
    // region, and restores the cursor, when it starts and when it stops. The
    // last restore here comes in a later event than its change.
    for (save, restore) in [("\x1b7", "\x1b8"), ("\x1b[s", "\x1b[u")] {
        let input = [
            out(0.0, "a\r\n"),
            out(1.0, &format!("{save}\x1b[1;23r{restore}b\r\n")),
            out(2.0, &format!("{save}\x1b[0;24r")),
            out(3.0, &format!("{restore}c\r\n")),
            out(4.0, "d\r\n"),
        ];
        assert_eq!(
            run_summary(&input, &summary(0.0, 5.0, 1, 1)),
            vec![
                out(0.0, "a\r\n"),
                out(1.0, "...\r\n"),
                out(1.0, "\x1b7\x1b[0;24r\x1b8"),
                out(2.0, "d\r\n"),
            ],
            "restore {restore:?}"
        );
    }
}

#[test]
fn summary_keeps_the_bare_scroll_region_when_the_dropped_lines_leave_the_cursor_at_home() {
    // DECSTBM moves the cursor home, and the text after it goes on from
    // there. A restore brings back a cursor that was saved at home, and DECSTR
    // puts the saved cursor at home. The tests of the clear screen hold the
    // rows of RIS.
    for (last, kept) in [
        ("\x1b[1;20r", "\x1b[1;20r"),
        ("\x1b[1;20rx\x1b[!p", "\x1b[r"),
        ("\x1b[1;20r\x1b7\x1b8", "\x1b[1;20r"),
        ("\x1b[!p\x1b8", "\x1b[r"),
    ] {
        let input = [
            out(0.0, "a\r\n"),
            out(1.0, "\x1b7\x1b[1;23r\x1b8b\r\n"),
            out(2.0, &format!("{last}c\r\n")),
            out(3.0, "d\r\n"),
        ];
        assert_eq!(
            run_summary(&input, &summary(0.0, 4.0, 1, 1)),
            vec![
                out(0.0, "a\r\n"),
                out(1.0, "...\r\n"),
                out(1.0, kept),
                out(2.0, "d\r\n"),
            ],
            "last change {last:?}"
        );
    }
}

#[test]
fn replayed_summary_of_an_apt_progress_bar_writes_the_tail_below_the_marker() {
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b7\x1b[1;23r\x1b8b\r\n"),
        out(2.0, "\x1b7\x1b[0;24r\x1b8c\r\n"),
        out(3.0, "d\r\n"),
    ];
    let short = run_summary(&input, &summary(0.0, 4.0, 1, 1));
    let outputs = short
        .iter()
        .filter(|(_, kind, _)| *kind == EventType::Output)
        .map(|(_, _, data)| data.as_str());
    let state = replayed(24, outputs);
    assert_eq!(text_rows(&state)[..3], ["a", "...", "d"]);
    assert_eq!(state.get_cursor_position(), (0, 3));
    assert_eq!(state.scroll_region(), (0, 23));
}

#[test]
fn summary_keeps_no_scroll_region_for_other_sequences_that_end_in_r() {
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b[?7rb\r\n"),
        out(2.0, "\x1b[2 rc\r\n"),
        out(3.0, "d\r\n"),
    ];
    assert_eq!(
        run_summary(&input, &summary(0.0, 4.0, 1, 1)),
        vec![out(0.0, "a\r\n"), out(1.0, "...\r\n"), out(2.0, "d\r\n")]
    );
}

/// A clip of `height` rows whose output events are `{prefix}{n}\r\n` at time
/// n, for n from 0 to 9, placed at `offset` on the timeline.
fn numbered_clip(id: u64, prefix: &str, height: u16, offset: f64) -> Clip {
    let recording = Recording {
        version: 2,
        width: 80,
        height,
        timestamp: 0.0,
        duration: 10.0,
        command: String::new(),
        title: String::new(),
        env: BTreeMap::new(),
        events: (0..10_u32)
            .map(|n| Event {
                time: f64::from(n),
                event_type: EventType::Output,
                data: format!("{prefix}{n}\r\n"),
            })
            .collect(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
    };
    Clip {
        id: ClipId(id),
        source: Arc::new(recording),
        in_point: Seconds::new(0.0).unwrap(),
        out_point: Seconds::new(10.0).unwrap(),
        timeline_offset: Seconds::new(offset).unwrap(),
        transition: Transition::Cut,
    }
}

/// `termstate` says which sequences change the scroll region. Thus a sequence
/// that `termstate` learns, and that the filter does not know, fails this test.
#[test]
fn summary_keeps_the_scroll_region_of_each_sequence_that_changes_it() {
    let mut prepared = termstate::TerminalState::new(10, 6, termstate::TerminalTheme::auto());
    prepared.process_output("\x1b[2;5r").unwrap();
    let changing: Vec<String> = crate::ansi::tests::short_sequences()
        .into_iter()
        .filter(|sequence| {
            let mut state = prepared.clone();
            state.process_output(sequence).unwrap();
            state.scroll_region() != prepared.scroll_region()
        })
        .collect();
    for known in ["\x1b[1;3r", "\x1b[!p", "\x1bc", "\x1b#8"] {
        assert!(
            changing.iter().any(|sequence| sequence == known),
            "the sweep did not find {known:?}"
        );
    }

    let mut failures = Vec::new();
    for sequence in &changing {
        let input = vec![
            out(11.0, "\x1b[2;5ra\r\n"),
            out(12.0, &format!("{sequence}b\r\n")),
            out(13.0, "c\r\n"),
            out(14.0, "d\r\n"),
        ];
        let summarized = run_summary(&input, &summary(10.0, 30.0, 1, 1));
        let full = replayed(24, input.iter().map(|(_, _, data)| data.as_str()));
        let short = replayed(24, summarized.iter().map(|(_, _, data)| data.as_str()));
        if short.scroll_region() != full.scroll_region() {
            failures.push(format!(
                "{sequence:?}: full {:?}, summary {:?}",
                full.scroll_region(),
                short.scroll_region()
            ));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A terminal of 80 columns and `rows` rows that replays `outputs`.
fn replayed<'a>(
    rows: usize,
    outputs: impl IntoIterator<Item = &'a str>,
) -> termstate::TerminalState {
    let mut state = termstate::TerminalState::new(80, rows, termstate::TerminalTheme::auto());
    for data in outputs {
        state.process_output(data).unwrap();
    }
    state
}

/// The text of each row of `state`, with no trailing space.
fn text_rows(state: &termstate::TerminalState) -> Vec<String> {
    state
        .get_grid()
        .iter()
        .map(|row| row.iter().map(|cell| cell.ch).collect::<String>())
        .map(|row| row.trim_end().to_owned())
        .collect()
}

/// A project of one track that plays `clips` in order.
fn one_track_project(clips: Vec<Clip>) -> EditProject {
    EditProject {
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: clips.iter().map(|clip| clip.id).collect(),
        }],
        clips,
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
    }
}

/// The scroll region of a terminal that replays the output of `recording`.
fn replayed_scroll_region(recording: &Recording) -> (usize, usize) {
    let outputs = recording
        .events
        .iter()
        .filter(|e| e.event_type == EventType::Output)
        .map(|e| e.data.as_str());
    replayed(40, outputs).scroll_region()
}

#[test]
fn summary_over_a_hard_cut_keeps_the_scroll_region_of_the_next_clip() {
    for (h1, h2) in [(24_u16, 40_u16), (40, 24)] {
        let project = one_track_project(vec![
            numbered_clip(1, "a", h1, 0.0),
            numbered_clip(2, "b", h2, 10.0),
        ]);
        let full = filters::registry().render(&project).unwrap();
        let mut summarized = project.clone();
        summarized.filters.push(applied(
            range(5.0, 15.0),
            Mode::Summary { head: 1, tail: 1 },
        ));
        let short = filters::registry().render(&summarized).unwrap();

        let expected = (0, usize::from(h2) - 1);
        assert_eq!(replayed_scroll_region(&full), expected, "full, {h1}/{h2}");
        assert_eq!(
            replayed_scroll_region(&short),
            expected,
            "summary, {h1}/{h2}"
        );
    }
}

#[test]
fn summary_over_a_hard_cut_writes_the_marker_and_the_tail_on_a_clear_screen() {
    for (h1, h2) in [(24_u16, 40_u16), (40, 24)] {
        let project = one_track_project(vec![
            numbered_clip(1, "\x1b[31ma-long-line-of-clip-a-", h1, 0.0),
            numbered_clip(2, "b", h2, 10.0),
        ]);
        let mut summarized = project;
        summarized.filters.push(applied(
            range(5.0, 15.0),
            Mode::Summary { head: 1, tail: 1 },
        ));
        let short = filters::registry().render(&summarized).unwrap();
        let outputs = short
            .events
            .iter()
            .filter(|e| e.event_type == EventType::Output)
            .map(|e| e.data.as_str());
        let state = replayed(40, outputs);

        let mut expected: Vec<String> = ["...", "b4", "b5", "b6", "b7", "b8", "b9"]
            .iter()
            .map(|row| (*row).to_owned())
            .collect();
        expected.resize(40, String::new());
        assert_eq!(text_rows(&state), expected, "{h1}/{h2}");
        for cell in state.get_grid().iter().flatten().filter(|c| c.ch != ' ') {
            assert_eq!(
                cell.fg_source,
                termstate::ColorSource::Default,
                "{h1}/{h2}: color of {:?}",
                cell.ch
            );
        }
    }
}

/// The text of the output events of `recording`, joined in order.
fn output_stream(recording: &Recording) -> String {
    recording
        .events
        .iter()
        .filter(|e| e.event_type == EventType::Output)
        .map(|e| e.data.as_str())
        .collect()
}

#[test]
fn summary_over_a_hard_cut_in_a_terminal_of_one_row_keeps_no_reset_and_no_clear() {
    // Each clip has 1 row, thus the terminal has 1 row, and the terminal
    // ignores the reset of the scroll region in the cut. The last event of
    // "b" has no line feed, thus its text stays on the row.
    let mut later = numbered_clip(2, "b", 1, 10.0);
    if let Some(last) = Arc::make_mut(&mut later.source).events.last_mut() {
        "b9".clone_into(&mut last.data);
    }
    let project = one_track_project(vec![numbered_clip(1, "\x1b[31ma", 1, 0.0), later]);
    let mut summarized = project.clone();
    summarized.filters.push(applied(
        range(5.0, 20.0),
        Mode::Summary { head: 1, tail: 1 },
    ));
    let full = filters::registry().render(&project).unwrap();
    let short = filters::registry().render(&summarized).unwrap();

    let full_stream = output_stream(&full);
    assert!(full_stream.contains(RESET_ATTRIBUTES), "{full_stream:?}");
    assert!(full_stream.contains(CLEAR_SCREEN), "{full_stream:?}");
    // The summary drops the cut, and it keeps no reset of the colors and no
    // clear.
    let short_stream = output_stream(&short);
    assert!(!short_stream.contains(RESET_ATTRIBUTES), "{short_stream:?}");
    assert!(!short_stream.contains(CLEAR_SCREEN), "{short_stream:?}");
    // Thus the tail shows in the color that the earlier clip left, but the
    // full render shows it in the default color.
    for (name, recording, color) in [
        ("full", &full, termstate::ColorSource::Default),
        ("summary", &short, termstate::ColorSource::Base(1)),
    ] {
        let state = replayed(1, recording.events.iter().map(|e| e.data.as_str()));
        assert_eq!(text_rows(&state), vec!["b9".to_owned()], "{name}");
        for cell in state.get_grid().iter().flatten().filter(|c| c.ch != ' ') {
            assert_eq!(cell.fg_source, color, "{name}: color of {:?}", cell.ch);
        }
    }
}

#[test]
fn summary_over_a_hard_cut_drops_the_mode_resets_of_the_cut() {
    // The mode resets of the hard cut: leave the alternate screen, reset
    // origin mode, select the ASCII set, and show the cursor.
    const MODE_RESETS: [&str; 4] = ["\x1b[?1049l", "\x1b[?6l", "\x1b(B", "\x1b[?25h"];
    // Clip "a" hides the cursor and selects the line-drawing set before the
    // span of the summary.
    let mut earlier = numbered_clip(1, "a", 24, 0.0);
    if let Some(first) = Arc::make_mut(&mut earlier.source).events.first_mut() {
        "\x1b[?25l\x1b(0a0\r\n".clone_into(&mut first.data);
    }
    let project = one_track_project(vec![earlier, numbered_clip(2, "b", 24, 10.0)]);
    let mut summarized = project.clone();
    summarized.filters.push(applied(
        range(5.0, 15.0),
        Mode::Summary { head: 1, tail: 1 },
    ));
    let full = filters::registry().render(&project).unwrap();
    let short = filters::registry().render(&summarized).unwrap();

    let full_stream = output_stream(&full);
    for reset in MODE_RESETS {
        assert!(full_stream.contains(reset), "full: {reset:?}");
    }
    // The summary clears the screen before the marker, but it drops the mode
    // resets.
    let short_stream = output_stream(&short);
    assert!(short_stream.contains(CLEAR_SCREEN), "{short_stream:?}");
    for reset in MODE_RESETS {
        assert!(!short_stream.contains(reset), "summary: {reset:?}");
    }
    // Thus the tail keeps the hidden cursor and the line-drawing set of the
    // earlier clip, but the full render resets both at the cut.
    for (name, recording, reset) in [("full", &full, true), ("summary", &short, false)] {
        let state = replayed(24, recording.events.iter().map(|e| e.data.as_str()));
        assert_eq!(state.is_cursor_visible(), reset, "{name}: cursor");
        assert_eq!(state.uses_line_drawing(), !reset, "{name}: line drawing");
    }
}

#[test]
fn summary_clears_the_screen_before_the_marker_when_the_dropped_lines_clear_it_and_leave_the_cursor_at_home(
) {
    for (last, kept) in [
        // The clear after the move home, as in a hard cut.
        ("\x1b[1;20r\x1b[2J", "\x1b[0m\x1b[1;20r\x1b[2J"),
        // The clear before the move home.
        ("\x1b[2J\x1b[1;20r", "\x1b[0m\x1b[1;20r\x1b[2J"),
        // Another spelling of ED 2.
        ("\x1b[1;20r\x1b[02;5J", "\x1b[0m\x1b[1;20r\x1b[2J"),
        // RIS.
        ("\x1bc", "\x1b[0m\x1b[r\x1b[2J"),
        // RIS, then a restore of the cursor that RIS put at home.
        ("\x1bc\x1b8", "\x1b[0m\x1b[r\x1b[2J"),
    ] {
        let input = [
            out(0.0, "a\r\n"),
            out(1.0, "\x1b7\x1b[1;23r\x1b8b\r\n"),
            out(2.0, &format!("{last}c\r\n")),
            out(3.0, "d\r\n"),
        ];
        assert_eq!(
            run_summary(&input, &summary(0.0, 4.0, 1, 1)),
            vec![
                out(0.0, "a\r\n"),
                out(1.0, kept),
                out(1.0, "...\r\n"),
                out(2.0, "d\r\n"),
            ],
            "last change {last:?}"
        );
    }
}

#[test]
fn summary_keeps_the_old_order_when_the_dropped_lines_do_not_clear_the_whole_screen() {
    for other in [
        "\x1b[J", "\x1b[0J", "\x1b[1J", "\x1b[3J", "\x1b[?2J", "\x1b[2 J",
    ] {
        let input = [
            out(0.0, "a\r\n"),
            out(1.0, "\x1b7\x1b[1;23r\x1b8b\r\n"),
            out(2.0, &format!("\x1b[1;20r{other}c\r\n")),
            out(3.0, "d\r\n"),
        ];
        assert_eq!(
            run_summary(&input, &summary(0.0, 4.0, 1, 1)),
            vec![
                out(0.0, "a\r\n"),
                out(1.0, "...\r\n"),
                out(1.0, "\x1b[1;20r"),
                out(2.0, "d\r\n"),
            ],
            "other {other:?}"
        );
    }
}

#[test]
fn summary_keeps_no_clear_when_the_dropped_lines_leave_the_cursor_away_from_home() {
    let input = [
        out(0.0, "a\r\n"),
        out(1.0, "\x1b7\x1b[1;23r\x1b8b\r\n"),
        out(2.0, "\x1b[2J\x1b7\x1b[1;20r\x1b8c\r\n"),
        out(3.0, "d\r\n"),
    ];
    assert_eq!(
        run_summary(&input, &summary(0.0, 4.0, 1, 1)),
        vec![
            out(0.0, "a\r\n"),
            out(1.0, "...\r\n"),
            out(1.0, "\x1b7\x1b[1;20r\x1b8"),
            out(2.0, "d\r\n"),
        ]
    );
}

// The marks of an earlier filter.

/// A mark of an earlier filter at `time`, with the text `label`.
fn mark(time: f64, label: &str) -> crate::pipeline::Mark {
    crate::pipeline::Mark {
        time,
        label: label.to_string(),
    }
}

fn mark_times(marks: &[crate::pipeline::Mark]) -> Vec<f64> {
    marks.iter().map(|mark| mark.time).collect()
}

fn mark_labels(marks: &[crate::pipeline::Mark]) -> Vec<&str> {
    marks.iter().map(|mark| mark.label.as_str()).collect()
}

/// The context of a span with no event around it, on a VT100.
fn bare_context() -> SpanContext<'static> {
    SpanContext {
        before: &[],
        after: &[],
        size: crate::pipeline::TerminalSize::VT100,
        screen_rewritten: false,
    }
}

#[test]
fn skip_to_end_moves_each_mark_to_the_start_of_the_region() {
    let span = Span {
        knots: Vec::new(),
        events: events(&[1.0, 4.0]),
        length: 6.0,
        marks: vec![mark(0.0, "first"), mark(2.5, "middle"), mark(6.0, "end")],
    };

    let answer = fast_forward(
        span,
        bare_context(),
        &applied(FilterRegion::All, Mode::SkipToEnd).options,
    )
    .unwrap();

    assert_eq!(answer.length, 0.0);
    assert_eq!(mark_times(&answer.marks), vec![0.0, 0.0, 0.0]);
    assert_eq!(mark_labels(&answer.marks), vec!["first", "middle", "end"]);
}

#[test]
fn summary_moves_each_mark_as_an_event_at_its_time() {
    let lines = [
        out(0.0, "1\r\n"),
        out(1.0, "2\r\n"),
        out(2.0, "3\r\n"),
        out(3.0, "4\r\n"),
        out(4.0, "5\r\n"),
    ];
    let span = Span {
        knots: Vec::new(),
        events: lines.iter().map(event_of).collect(),
        length: 5.0,
        marks: vec![
            mark(0.5, "before"),
            mark(1.0, "first dropped"),
            mark(2.5, "inside"),
            mark(3.0, "last dropped"),
            mark(4.5, "after"),
            mark(5.0, "end"),
        ],
    };

    let answer = fast_forward(
        span,
        bare_context(),
        &applied(FilterRegion::All, Mode::Summary { head: 1, tail: 1 }).options,
    )
    .unwrap();

    // The lines 2 to 4 drop, with the time from 1 s to 3 s.
    assert_eq!(
        triples(&answer.events),
        vec![
            out(0.0, "1\r\n"),
            out(1.0, SUMMARY_MARKER),
            out(2.0, "5\r\n")
        ]
    );
    assert_eq!(answer.length, 3.0);
    // A mark before the dropped time keeps its time. A mark in the dropped
    // time moves to the marker line. A mark after it moves back by the
    // dropped time.
    assert_eq!(
        mark_times(&answer.marks),
        vec![0.5, 1.0, 1.0, 1.0, 2.5, 3.0]
    );
    assert_eq!(
        mark_labels(&answer.marks),
        vec![
            "before",
            "first dropped",
            "inside",
            "last dropped",
            "after",
            "end"
        ]
    );
}

#[test]
fn skip_to_end_over_a_mark_of_idle_compression_renders() {
    use crate::filters::idle_compression::{self, IdleCompression};
    // Each output writes a character, so each event is activity. Idle
    // compression shortens the gap of 4 s to 1 s, and marks its start.
    let mut project = project_of(&[(0.5, "a"), (4.5, "b")], 5.0);
    project.filters = vec![idle_compression::applied(
        FilterRegion::All,
        IdleCompression::new(2.0, 1.0).unwrap(),
    )];
    let compressed = filters::registry().render_with_marks(&project).unwrap();
    assert_eq!(times(&compressed.recording.events), vec![0.5, 1.5]);
    assert_eq!(mark_times(&compressed.marks), vec![0.5]);
    project.filters.push(skip(0.25, 1.0));

    let rendered = filters::registry()
        .render_with_marks(&project)
        .expect("the render must not fail");

    // The region from 0.25 s to 1 s gets no length. The mark in it moves to
    // its start, as the event at its time does, and the later event moves
    // back by 0.75 s.
    assert_eq!(times(&rendered.recording.events), vec![0.25, 0.75]);
    assert_eq!(mark_times(&rendered.marks), vec![0.25]);
    assert_eq!(rendered.recording.duration, 1.25);
    assert_eq!(mark_labels(&rendered.marks), mark_labels(&compressed.marks));
}

// Tests of the time map.

use crate::pipeline::{Knot, Rendered};

/// The ten lines `l1` to `l10` at 11 s to 20 s, and the output `late` at 35 s.
fn ten_lines_then_late() -> Vec<(f64, String)> {
    let mut items = numbered_lines(11.0, 10);
    items.push((35.0, "late".to_string()));
    items
}

/// The render of `ten_lines_then_late`, 40 s long, through `filter`.
fn rendered_lines(filter: AppliedFilter) -> Rendered {
    let items = ten_lines_then_late();
    let mut project = project_of(&borrowed(&items), 40.0);
    project.filters.push(filter);
    filters::registry().render_with_marks(&project).unwrap()
}

#[test]
fn skip_to_end_answers_the_knots_of_its_region() {
    let span = Span {
        events: events(&[1.0, 4.0]),
        length: 6.0,
        marks: Vec::new(),
        knots: Vec::new(),
    };

    assert_eq!(
        skip_to_end(span).knots,
        vec![Knot::new(0.0, 0.0), Knot::new(6.0, 0.0)]
    );
}

#[test]
fn the_time_map_of_skip_to_end_puts_each_time_of_the_region_at_its_start() {
    let rendered = rendered_lines(skip(10.0, 30.0));

    rendered.time_map.assert_to_rendered(&[
        (5.0, 5.0),
        (10.0, 10.0),
        (15.0, 10.0),
        (30.0, 10.0),
        (35.0, 15.0),
    ]);
    rendered
        .time_map
        .assert_to_project(&[(10.0, 10.0), (15.0, 35.0)]);
}

#[test]
fn the_time_map_of_accelerate_scales_the_region_from_its_start() {
    let rendered = rendered_lines(accelerate(10.0, 30.0, 4.0));

    rendered
        .time_map
        .assert_to_rendered(&[(5.0, 5.0), (15.0, 11.25), (30.0, 15.0), (35.0, 20.0)]);
    rendered
        .time_map
        .assert_to_project(&[(11.25, 15.0), (20.0, 35.0)]);
}

#[test]
fn the_time_map_of_a_summary_maps_the_dropped_time_to_the_marker() {
    // The lines `l3` to `l8`, from 13 s to 18 s, go away. The marker takes
    // 13 s, and each later time moves 5 s earlier.
    let rendered = rendered_lines(summary(10.0, 30.0, 2, 2));
    let map = &rendered.time_map;

    map.assert_to_rendered(&[
        (5.0, 5.0),
        (12.0, 12.0),
        (13.0, 13.0),
        (15.0, 13.0),
        (18.0, 13.0),
        (19.0, 14.0),
        (25.0, 20.0),
        (35.0, 30.0),
    ]);
    let late = rendered.recording.events.last().unwrap();
    assert_eq!(late.data, "late");
    map.assert_to_rendered(&[(35.0, late.time)]);
    // The time of the marker gives back the start of the dropped lines.
    map.assert_to_project(&[(12.0, 12.0), (13.0, 13.0), (14.0, 19.0), (30.0, 35.0)]);
}

#[test]
fn a_chapter_in_a_summary_gets_the_rendered_time_of_the_time_map() {
    // The lines `l3` to `l8`, from 13 s to 18 s, go away, as in the test of
    // the time map above. A chapter before them keeps its time. A chapter
    // inside them goes to the marker at 13 s. A chapter after them moves
    // linearly to the end of the region, which moves 5 s earlier, and a
    // chapter after the region moves 5 s earlier. Thus the exported chapters
    // agree with the time map and with the marks.
    let items = ten_lines_then_late();
    let mut project = project_of(&borrowed(&items), 40.0);
    let project_times = [12.0, 15.0, 18.5, 25.0, 35.0];
    project.chapters = project_times
        .iter()
        .zip(1_u64..)
        .map(|(&time, id)| crate::types::ChapterMarker {
            id: crate::types::ChapterId(id),
            time: Seconds::new(time).unwrap(),
            label: format!("c{id}"),
        })
        .collect();
    project.filters.push(summary(10.0, 30.0, 2, 2));

    let rendered = filters::registry().render_with_marks(&project).unwrap();

    let got: Vec<f64> = rendered
        .recording
        .chapters
        .iter()
        .map(|chapter| chapter.time)
        .collect();
    let expected = [12.0, 13.0, 13.5, 20.0, 30.0];
    assert_eq!(got.len(), expected.len(), "{got:?} vs {expected:?}");
    for (time, want) in got.iter().zip(expected) {
        assert!((time - want).abs() <= 1e-9, "{got:?} vs {expected:?}");
    }
    let pairs: Vec<(f64, f64)> = project_times.into_iter().zip(got).collect();
    rendered.time_map.assert_to_rendered(&pairs);
}

#[test]
fn the_time_map_of_a_summary_that_drops_nothing_has_no_knot() {
    let rendered = rendered_lines(summary(10.0, 30.0, 6, 6));

    assert!(
        rendered.time_map.knots().is_empty(),
        "{:?}",
        rendered.time_map
    );
}
