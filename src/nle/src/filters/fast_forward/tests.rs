//! Tests for the fast-forward filter.

use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::filters;
use crate::types::{EditProject, Event, EventType, Recording, Seconds};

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
fn the_time_map_of_a_summary_that_drops_nothing_has_no_knot() {
    let rendered = rendered_lines(summary(10.0, 30.0, 6, 6));

    assert!(
        rendered.time_map.knots().is_empty(),
        "{:?}",
        rendered.time_map
    );
}
