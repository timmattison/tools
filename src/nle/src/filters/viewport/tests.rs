//! Tests of the viewport filter.

use std::sync::Arc;

use serde_json::json;
use termstate::{CursorLook, CursorShape, TerminalState, TerminalTheme};

use super::*;
use crate::error::NleError;
use crate::pipeline::{RegionView, TerminalSize};
use crate::preview::{MAX_COLUMNS, MAX_ROWS};
use crate::types::{AppliedFilter, EditProject, EventType, FilterRegion, Recording, Seconds};

/// An output event.
fn out(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    }
}

/// An input event.
fn input(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Input,
        data: data.to_string(),
    }
}

/// The options that `value`, a JSON object, gives.
fn options(value: serde_json::Value) -> FilterOptions {
    serde_json::from_value(value).unwrap()
}

/// The answer of the filter for `events` on the region `All` of a screen of
/// `width` by `height`.
fn call(
    width: u16,
    height: u16,
    events: &[Event],
    value: serde_json::Value,
) -> Result<Screen, String> {
    let view = ScreenView {
        region: RegionView {
            length: 100.0,
            open: true,
        },
        size: TerminalSize { width, height },
        before: &[],
        whole_timeline: true,
    };
    filter(events, view, &options(value))
}

/// Render `events` through the app registry, with the filter on `region`.
fn render_on(
    width: u16,
    height: u16,
    events: Vec<Event>,
    value: serde_json::Value,
    region: FilterRegion,
) -> Result<Recording, NleError> {
    let mut source = Recording::test_fixture();
    source.width = width;
    source.height = height;
    source.duration = 100.0;
    source.events = events;
    let mut project = EditProject::from_recording(Arc::new(source)).unwrap();
    project.filters.push(AppliedFilter {
        kind: FilterKind::new(VIEWPORT),
        region,
        options: options(value),
    });
    crate::filters::registry().render(&project)
}

/// Render `events` on a screen of 80 by 24, with the filter on `All`.
fn render(events: Vec<Event>, value: serde_json::Value) -> Recording {
    render_on(80, 24, events, value, FilterRegion::All).unwrap()
}

/// The text of the error of `call`, or a panic.
fn refusal(width: u16, height: u16, value: serde_json::Value) -> String {
    match call(width, height, &[out(0.0, "hi")], value.clone()) {
        Err(message) => message,
        Ok(screen) => panic!("{value}: expected an error, got {screen:?}"),
    }
}

/// A `(time, data)` pair for each event.
fn pairs(events: &[Event]) -> Vec<(f64, &str)> {
    events
        .iter()
        .map(|event| (event.time, event.data.as_str()))
        .collect()
}

// Tests of the options and the checks.

#[test]
fn no_option_gives_the_events_and_the_size_back() {
    let events = vec![
        out(0.0, "\x1b]2;t\x07hi\r\n"),
        input(0.5, "q"),
        out(1.0, "\x1b[2J"),
    ];

    let screen = call(80, 24, &events, json!({})).unwrap();

    assert_eq!(screen.events, events);
    assert_eq!(
        screen.size,
        TerminalSize {
            width: 80,
            height: 24
        }
    );
}

#[test]
fn a_crop_of_the_full_screen_gives_the_events_and_the_size_back() {
    let events = vec![out(0.0, "\x1b]2;t\x07hi\r\n"), out(1.0, "\x1b[2J")];

    for value in [
        json!({ "rows": { "start": 0, "end": 24 } }),
        json!({ "columns": { "start": 0, "end": 80 } }),
        json!({ "hide_rows": [], "hide_columns": [] }),
        json!({ "rows": { "start": 0, "end": 24 }, "columns": { "start": 0, "end": 80 } }),
    ] {
        let screen = call(80, 24, &events, value.clone()).unwrap();

        assert_eq!(screen.events, events, "{value}");
        assert_eq!(
            screen.size,
            TerminalSize {
                width: 80,
                height: 24
            },
            "{value}"
        );
    }
}

#[test]
fn an_unknown_option_is_refused_and_named() {
    let message = refusal(80, 24, json!({ "colour": 1 }));

    assert!(message.contains("unknown field"), "{message}");
    assert!(message.contains("colour"), "{message}");
}

#[test]
fn an_unknown_key_of_a_crop_is_refused_and_named() {
    let message = refusal(
        80,
        24,
        json!({ "rows": { "start": 0, "end": 2, "step": 1 } }),
    );

    assert!(message.contains("step"), "{message}");
}

#[test]
fn a_value_of_the_wrong_type_is_refused() {
    for value in [
        json!({ "rows": "all" }),
        json!({ "rows": { "start": 0 } }),
        json!({ "hide_rows": 3 }),
        json!({ "hide_columns": ["a"] }),
    ] {
        let message = refusal(80, 24, value.clone());

        assert!(!message.is_empty(), "{value}");
    }
}

#[test]
fn a_screen_with_no_cell_is_refused() {
    assert_eq!(
        refusal(0, 24, json!({ "hide_rows": [0] })),
        "the screen of 0x24 has no cells"
    );
    assert_eq!(
        refusal(80, 0, json!({ "hide_rows": [0] })),
        "the screen of 80x0 has no cells"
    );
}

#[test]
fn a_screen_above_the_limits_of_the_preview_is_refused() {
    let too_wide = u16::try_from(MAX_COLUMNS + 1).unwrap();
    let too_high = u16::try_from(MAX_ROWS + 1).unwrap();

    assert_eq!(
        refusal(too_wide, 10, json!({ "hide_rows": [0] })),
        format!("the screen of {too_wide}x10 is larger than {MAX_COLUMNS}x{MAX_ROWS}, the limit of the preview")
    );
    assert_eq!(
        refusal(10, too_high, json!({ "hide_rows": [0] })),
        format!("the screen of 10x{too_high} is larger than {MAX_COLUMNS}x{MAX_ROWS}, the limit of the preview")
    );
}

#[test]
fn a_screen_at_the_limits_of_the_preview_is_accepted() {
    let width = u16::try_from(MAX_COLUMNS).unwrap();
    let height = u16::try_from(MAX_ROWS).unwrap();

    let screen = call(width, height, &[], json!({ "hide_rows": [0] })).unwrap();

    assert_eq!(
        screen.size,
        TerminalSize {
            width,
            height: height - 1
        }
    );
}

#[test]
fn a_crop_that_starts_at_or_after_its_end_is_refused() {
    assert_eq!(
        refusal(80, 24, json!({ "rows": { "start": 3, "end": 3 } })),
        "rows: the start 3 is not before the end 3"
    );
    assert_eq!(
        refusal(80, 24, json!({ "columns": { "start": 5, "end": 2 } })),
        "columns: the start 5 is not before the end 2"
    );
}

#[test]
fn a_crop_that_ends_after_the_screen_is_refused() {
    assert_eq!(
        refusal(80, 24, json!({ "rows": { "start": 0, "end": 25 } })),
        "rows: the end 25 is after the last row of the screen (24 rows)"
    );
    assert_eq!(
        refusal(80, 24, json!({ "columns": { "start": 0, "end": 81 } })),
        "columns: the end 81 is after the last column of the screen (80 columns)"
    );
}

#[test]
fn a_hidden_index_that_is_not_on_the_screen_is_refused() {
    assert_eq!(
        refusal(80, 24, json!({ "hide_rows": [0, 24] })),
        "hide_rows: the row 24 is not on the screen (24 rows)"
    );
    assert_eq!(
        refusal(80, 24, json!({ "hide_columns": [80] })),
        "hide_columns: the column 80 is not on the screen (80 columns)"
    );
}

#[test]
fn an_index_above_the_range_of_u16_is_refused_and_named() {
    for (value, option, number) in [
        (json!({ "hide_rows": [70000] }), "hide_rows", "70000"),
        (json!({ "hide_columns": [70000] }), "hide_columns", "70000"),
        (
            json!({ "rows": { "start": 0, "end": 70000 } }),
            "rows",
            "70000",
        ),
        (
            json!({ "columns": { "start": 70000, "end": 70001 } }),
            "columns",
            "70001",
        ),
    ] {
        let message = refusal(80, 24, value.clone());

        assert!(message.contains(option), "{value}: {message}");
        assert!(message.contains(number), "{value}: {message}");
    }
}

#[test]
fn a_negative_index_is_refused_and_named() {
    for (value, option) in [
        (json!({ "hide_rows": [-1] }), "hide_rows"),
        (json!({ "rows": { "start": -1, "end": 2 } }), "rows"),
    ] {
        let message = refusal(80, 24, value.clone());

        assert!(message.contains(option), "{value}: {message}");
        assert!(message.contains("-1"), "{value}: {message}");
    }
}

#[test]
fn a_screen_with_no_visible_row_or_column_is_refused() {
    assert_eq!(
        refusal(3, 2, json!({ "hide_rows": [0, 1] })),
        "no row is visible"
    );
    assert_eq!(
        refusal(
            3,
            2,
            json!({ "rows": { "start": 1, "end": 2 }, "hide_rows": [1] })
        ),
        "no row is visible"
    );
    assert_eq!(
        refusal(3, 2, json!({ "hide_columns": [0, 1, 2] })),
        "no column is visible"
    );
}

#[test]
fn the_checks_run_in_the_documented_order() {
    // The keys come before the screen, and the screen comes before the
    // options.
    let bad = json!({ "colour": 1, "hide_rows": [99] });
    assert!(refusal(0, 24, bad).contains("unknown field"));

    let bad = json!({ "rows": { "start": 5, "end": 5 } });
    assert!(refusal(0, 24, bad).starts_with("the screen"));

    // In a crop, the start before the end comes first, then the end after
    // the edge, then the start below 0.
    let bad = json!({ "rows": { "start": 99, "end": 30 } });
    assert!(refusal(80, 24, bad).contains("is not before the end"));

    let bad = json!({ "rows": { "start": -1, "end": 99 } });
    assert!(refusal(80, 24, bad).contains("is after the last row"));

    // The crop of the rows comes before the crop of the columns, and the
    // crops come before the hidden indexes.
    let bad = json!({
        "rows": { "start": 5, "end": 5 },
        "columns": { "start": 5, "end": 5 },
        "hide_rows": [99],
        "hide_columns": [99],
    });
    assert!(refusal(80, 24, bad).starts_with("rows:"));

    let bad = json!({
        "columns": { "start": 5, "end": 5 },
        "hide_rows": [99],
        "hide_columns": [99],
    });
    assert!(refusal(80, 24, bad).starts_with("columns:"));

    let bad = json!({ "hide_rows": [99], "hide_columns": [99] });
    assert!(refusal(80, 24, bad).starts_with("hide_rows:"));

    let bad = json!({ "hide_columns": [99], "hide_rows": [0, 1] });
    assert!(refusal(80, 2, bad).starts_with("hide_columns:"));

    let bad = json!({ "hide_rows": [0, 1], "hide_columns": [0, 1, 2] });
    assert_eq!(refusal(3, 2, bad), "no row is visible");
}

#[test]
fn the_render_error_names_the_filter() {
    let result = render_on(
        80,
        24,
        vec![out(0.0, "hi")],
        json!({ "hide_rows": [24] }),
        FilterRegion::All,
    );

    match result {
        Err(NleError::RenderError(message)) => assert!(
            message.contains(
                "filter \"viewport\" failed: hide_rows: the row 24 is not on the screen (24 rows)"
            ),
            "{message}"
        ),
        other => panic!("expected a RenderError, got {other:?}"),
    }
}

// Tests of the size.

#[test]
fn the_rendered_recording_is_the_visible_columns_by_the_visible_rows() {
    let rendered = render(
        vec![out(1.0, "hi")],
        json!({
            "rows": { "start": 2, "end": 20 },
            "columns": { "start": 10, "end": 70 },
            "hide_rows": [0, 5, 6],
            "hide_columns": [11, 69, 75],
        }),
    );

    assert_eq!((rendered.width, rendered.height), (58, 16));
}

// Tests of the bytes.

#[test]
fn a_line_longer_than_the_screen_wraps_in_the_crop() {
    let rendered = render_on(
        10,
        4,
        vec![out(1.0, "0123456789abc")],
        json!({ "columns": { "start": 0, "end": 5 } }),
        FilterRegion::All,
    )
    .unwrap();

    assert_eq!(pairs(&rendered.events), vec![(1.0, "01234\x1b[2;1Habc")]);
}

#[test]
fn one_red_bold_character_gives_one_sgr_and_the_character() {
    let rendered = render(vec![out(1.0, "\x1b[1;31mA")], json!({ "hide_rows": [23] }));

    assert_eq!(pairs(&rendered.events), vec![(1.0, "\x1b[0;1;31mA")]);
}

#[test]
fn sgr_39_and_49_give_the_default_colors_in_the_output() {
    let rendered = render(
        vec![out(1.0, "\x1b[31mr\x1b[39mp\x1b[42mg\x1b[49mq")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(
        pairs(&rendered.events),
        vec![(1.0, "\x1b[0;31mr\x1b[0mp\x1b[0;42mg\x1b[0mq")]
    );
}

#[test]
fn a_cell_that_the_cursor_is_not_on_gets_a_cup() {
    let rendered = render(
        vec![out(1.0, "\r\n\x1b[1;31mA")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(
        pairs(&rendered.events),
        vec![(1.0, "\x1b[2;1H\x1b[0;1;31mA")]
    );
}

#[test]
fn two_cells_next_to_each_other_give_one_cup() {
    let rendered = render(vec![out(1.0, "\r\nAB")], json!({ "hide_rows": [23] }));

    assert_eq!(pairs(&rendered.events), vec![(1.0, "\x1b[2;1HAB")]);
}

#[test]
fn a_cha_moves_the_cursor_of_the_output_to_its_column() {
    let rendered = render(vec![out(1.0, "abc\x1b[Gx")], json!({ "hide_rows": [23] }));

    assert_eq!(pairs(&rendered.events), vec![(1.0, "xbc\x1b[1;2H")]);
}

#[test]
fn a_cell_after_a_wide_character_gets_its_own_cup() {
    let rendered = render(vec![out(1.0, "日本")], json!({ "hide_rows": [23] }));

    assert_eq!(
        pairs(&rendered.events),
        vec![(1.0, "日\x1b[1;3H本\x1b[1;5H")]
    );
}

#[test]
fn a_wide_character_that_a_hidden_column_cuts_in_half_shows_as_a_space() {
    for options in [
        json!({ "hide_columns": [2] }),
        json!({ "hide_columns": [1] }),
    ] {
        let rendered = render_on(
            20,
            6,
            vec![out(1.0, "a日b")],
            options.clone(),
            FilterRegion::All,
        )
        .unwrap();

        assert_eq!(
            pairs(&rendered.events),
            vec![(1.0, "a\x1b[1;3Hb")],
            "{options}"
        );
    }
}

#[test]
fn a_wide_character_that_the_end_of_a_crop_cuts_in_half_shows_as_a_space() {
    let rendered = render_on(
        20,
        6,
        vec![out(1.0, "a日b")],
        json!({ "columns": { "start": 0, "end": 2 } }),
        FilterRegion::All,
    )
    .unwrap();

    assert_eq!(pairs(&rendered.events), vec![(1.0, "a\x1b[?25l")]);
}

#[test]
fn a_wide_character_that_the_mask_cuts_in_half_shows_as_a_space() {
    let rendered = render_on(
        20,
        6,
        vec![out(1.0, "a日b")],
        json!({ "hide_columns": [2] }),
        span(0.5, 2.0),
    )
    .unwrap();

    assert_eq!(
        pairs(&rendered.events),
        vec![
            (0.5, "\x1b[1;1H"),
            (1.0, "\x1b[0ma\x1b[1;4Hb"),
            (
                2.0,
                "\x1b[1;2H日\x1b[1;6r\x1b[?7h\x1b[0m\x1b[1;1H\x1b7\x1b[1;5H\x1b[?25h"
            ),
        ]
    );
}

#[test]
fn a_range_gives_back_a_pending_wrap_after_a_wide_character() {
    let stream = [
        (1.0, "start"),
        (4.0, "\x1b[2;1H012345678901234567日"),
        (7.0, "Z"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_cursor_on_a_hidden_row_is_hidden_at_the_start() {
    let rendered = render(vec![out(1.0, "x")], json!({ "hide_rows": [0] }));

    assert_eq!(rendered.events.first().map(|e| e.time), Some(0.0));
    assert_eq!(
        rendered.events.first().map(|e| e.data.as_str()),
        Some("\x1b[?25l")
    );
}

#[test]
fn a_cursor_that_comes_back_to_a_visible_row_is_shown_again() {
    let rendered = render(
        vec![out(1.0, "\x1b[24;1H"), out(2.0, "\x1b[1;1H")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(
        pairs(&rendered.events),
        vec![(1.0, "\x1b[?25l"), (2.0, "\x1b[?25h")]
    );
}

// Tests of the sequences that pass through.

#[test]
fn the_sequences_that_change_no_cell_pass_through() {
    for data in [
        "\x1b]2;a title\x07",
        "\x1b]4;1;#ff0000\x1b\\",
        "\x1b]12;#00ff00\x07",
        "\x1b[5 q",
        "\x1b[?12h",
        "\x1b[?12l",
        "\x07",
    ] {
        let rendered = render(vec![out(1.0, data)], json!({ "hide_rows": [23] }));

        assert_eq!(pairs(&rendered.events), vec![(1.0, data)], "{data:?}");
    }
}

#[test]
fn a_sequence_that_is_near_a_pass_through_form_does_not_pass_through() {
    // Mode 12 that is not private, a longer private mode that ends in 12, and
    // a final q with no space (DECLL).
    for data in ["\x1b[12h", "\x1b[?1012h", "\x1b[5q"] {
        let rendered = render(vec![out(1.0, data)], json!({ "hide_rows": [23] }));

        assert_eq!(pairs(&rendered.events), vec![], "{data:?}");
    }
}

#[test]
fn mode_12_passes_through_once_for_each_mention_in_a_list() {
    let rendered = render(
        vec![out(1.0, "\x1b[?12;25h"), out(2.0, "\x1b[?25;12l")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(
        pairs(&rendered.events),
        vec![(1.0, "\x1b[?12h"), (2.0, "\x1b[?12l\x1b[?25l")]
    );
}

#[test]
fn the_pass_through_comes_before_the_paint() {
    let rendered = render(vec![out(1.0, "\x07A")], json!({ "hide_rows": [23] }));

    assert_eq!(pairs(&rendered.events), vec![(1.0, "\x07A")]);
}

#[test]
fn the_sequences_that_the_paint_replaces_do_not_pass_through() {
    for data in ["\x1b[?1049h", "\x1b(0", "\x1b[2J", "\x1b[H", "\x1b[1;31m"] {
        let rendered = render(vec![out(1.0, data)], json!({ "hide_rows": [23] }));

        assert!(
            rendered
                .events
                .iter()
                .all(|event| !event.data.contains(data)),
            "{data:?}: {:?}",
            rendered.events
        );
    }
}

#[test]
fn an_osc_that_two_events_split_passes_in_the_event_where_it_ends() {
    let rendered = render(
        vec![out(1.0, "\x1b]2;ti"), out(2.0, "tle\x07")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(pairs(&rendered.events), vec![(2.0, "\x1b]2;title\x07")]);
}

// Tests of the events.

#[test]
fn an_input_event_stays_with_its_time() {
    let rendered = render(
        vec![input(0.5, "q"), out(1.0, "A"), input(2.0, "w")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(
        pairs(&rendered.events),
        vec![(0.5, "q"), (1.0, "A"), (2.0, "w")]
    );
    assert_eq!(rendered.events[0].event_type, EventType::Input);
    assert_eq!(rendered.events[2].event_type, EventType::Input);
}

#[test]
fn an_output_event_that_changes_nothing_is_removed() {
    let rendered = render(
        vec![out(1.0, "\x1b[2J"), out(2.0, "\x1b[?1049h"), out(3.0, "A")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(pairs(&rendered.events), vec![(3.0, "A")]);
}

// The core property: the output shows the crop of the screen.

/// A crop of the screen: what the options say.
#[derive(Clone, Default)]
struct Shape {
    rows: Option<(u16, u16)>,
    columns: Option<(u16, u16)>,
    hide_rows: Vec<u16>,
    hide_columns: Vec<u16>,
}

impl Shape {
    /// The options of the project file.
    fn options(&self) -> serde_json::Value {
        let mut value = json!({
            "hide_rows": self.hide_rows,
            "hide_columns": self.hide_columns,
        });
        if let Some((start, end)) = self.rows {
            value["rows"] = json!({ "start": start, "end": end });
        }
        if let Some((start, end)) = self.columns {
            value["columns"] = json!({ "start": start, "end": end });
        }
        value
    }

    /// The visible indexes of an axis of `len` cells.
    fn visible(len: u16, crop: Option<(u16, u16)>, hidden: &[u16]) -> Vec<usize> {
        let (start, end) = crop.unwrap_or((0, len));
        (start..end)
            .filter(|index| !hidden.contains(index))
            .map(usize::from)
            .collect()
    }
}

/// The shapes that the property runs for each stream.
fn shapes() -> Vec<Shape> {
    vec![
        Shape {
            hide_rows: vec![2],
            ..Shape::default()
        },
        Shape {
            hide_columns: vec![1, 5],
            ..Shape::default()
        },
        Shape {
            rows: Some((1, 5)),
            columns: Some((2, 15)),
            ..Shape::default()
        },
        Shape {
            hide_rows: vec![0, 2, 4],
            hide_columns: vec![3],
            ..Shape::default()
        },
        Shape {
            hide_rows: vec![3],
            columns: Some((0, 18)),
            hide_columns: vec![0, 17],
            ..Shape::default()
        },
    ]
}

/// The shapes that hide no column, for the streams with wide characters.
fn row_shapes() -> Vec<Shape> {
    shapes()
        .into_iter()
        .filter(|shape| shape.hide_columns.is_empty() && shape.columns.is_none())
        .collect()
}

const WIDTH: u16 = 20;
const HEIGHT: u16 = 6;

/// Feed each output event of `rendered` that is at or before `time` to
/// `terminal`, from the event at `next`.
fn feed_until(rendered: &Recording, next: &mut usize, terminal: &mut TerminalState, time: f64) {
    feed_events_until(&rendered.events, next, terminal, time);
}

/// Check that the grid and the cursor of `output` are the crop of `input`.
fn assert_crop(
    input: &TerminalState,
    output: &TerminalState,
    rows: &[usize],
    columns: &[usize],
    label: &str,
) {
    for (row_index, row) in rows.iter().enumerate() {
        for (column_index, column) in columns.iter().enumerate() {
            let want = &input.get_grid()[*row][*column];
            let got = &output.get_grid()[row_index][column_index];
            let at = format!("{label}: cell ({column}, {row})");
            assert_eq!(got.ch, want.ch, "{at}: character");
            assert_eq!(got.fg_source, want.fg_source, "{at}: foreground");
            assert_eq!(got.bg_source, want.bg_source, "{at}: background");
            assert_eq!(got.bold, want.bold, "{at}: bold");
            assert_eq!(got.italic, want.italic, "{at}: italic");
            assert_eq!(got.underline, want.underline, "{at}: underline");
            assert_eq!(got.dim, want.dim, "{at}: dim");
            assert_eq!(got.blink, want.blink, "{at}: blink");
            assert_eq!(got.reverse, want.reverse, "{at}: reverse");
            assert_eq!(got.hidden, want.hidden, "{at}: hidden");
            assert_eq!(got.strikethrough, want.strikethrough, "{at}: strikethrough");
            assert_eq!(got.fg_color, want.fg_color, "{at}: foreground rgb");
            assert_eq!(got.bg_color, want.bg_color, "{at}: background rgb");
        }
    }
    let (cursor_x, cursor_y) = input.get_cursor_position();
    let mapped = columns
        .iter()
        .position(|column| *column == cursor_x)
        .zip(rows.iter().position(|row| *row == cursor_y));
    match mapped {
        Some(position) if input.is_cursor_visible() => {
            assert!(output.is_cursor_visible(), "{label}: the cursor is hidden");
            assert_eq!(
                output.get_cursor_position(),
                position,
                "{label}: cursor position"
            );
        }
        _ => assert!(
            !output.is_cursor_visible(),
            "{label}: the cursor is shown at {:?}, the input cursor is at ({cursor_x}, {cursor_y})",
            output.get_cursor_position()
        ),
    }
}

/// Replay `stream` on a screen of `WIDTH` by `HEIGHT` and check, after each
/// event, that the replay of the rendered output is the crop of the replay of
/// the input. Both replays use `theme`.
fn assert_replays_as_crop(stream: &[&str], shape: &Shape, theme: fn() -> TerminalTheme) {
    let events: Vec<Event> = stream
        .iter()
        .enumerate()
        .map(|(index, data)| out(f64::from(u16::try_from(index + 1).unwrap()), data))
        .collect();
    let rendered = render_on(
        WIDTH,
        HEIGHT,
        events.clone(),
        shape.options(),
        FilterRegion::All,
    )
    .unwrap();
    let rows = Shape::visible(HEIGHT, shape.rows, &shape.hide_rows);
    let columns = Shape::visible(WIDTH, shape.columns, &shape.hide_columns);
    assert_eq!(
        (usize::from(rendered.width), usize::from(rendered.height)),
        (columns.len(), rows.len())
    );
    let mut input = TerminalState::new(usize::from(WIDTH), usize::from(HEIGHT), theme());
    let mut output = TerminalState::new(columns.len(), rows.len(), theme());
    let mut next = 0;

    feed_until(&rendered, &mut next, &mut output, 0.0);
    assert_crop(&input, &output, &rows, &columns, "at the start");
    for (index, event) in events.iter().enumerate() {
        input.process_output(&event.data).unwrap();
        feed_until(&rendered, &mut next, &mut output, event.time);
        let label = format!(
            "after event {index} ({:?}) of {:?}",
            event.data,
            shape.options()
        );
        assert_crop(&input, &output, &rows, &columns, &label);
    }
    assert_eq!(next, rendered.events.len(), "every event is replayed");
}

/// Run the property for `stream` with each of `shapes`.
fn assert_each_shape(stream: &[&str], shapes: &[Shape]) {
    for shape in shapes {
        assert_replays_as_crop(stream, shape, TerminalTheme::auto);
    }
}

#[test]
fn the_output_shows_the_crop_of_plain_text_on_several_lines() {
    assert_each_shape(
        &["one\r\n", "two\r\nthree\r\n", "four\r\n", "five six seven"],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_of_a_line_longer_than_the_screen() {
    assert_each_shape(
        &["a line that is longer than twenty columns\r\n", "next"],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_of_each_kind_of_color() {
    assert_each_shape(
        &[
            "\x1b[31mred \x1b[95mbright \x1b[38;5;200midx\x1b[0m\r\n",
            "\x1b[38;2;1;2;3mrgb \x1b[44mbg\x1b[1;3;4m styled\x1b[0m\r\n",
            "\x1b[48;5;21mx\x1b[48;2;9;8;7my\x1b[102mz\x1b[0m\r\n",
            "\x1b[4munder\x1b[24m\x1b[3mital\x1b[0m done",
        ],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_of_each_attribute() {
    assert_each_shape(
        &[
            "\x1b[2mdim\x1b[22m \x1b[7mrev\x1b[27m \x1b[9mstrike\x1b[0m\r\n",
            "\x1b[5mblink\x1b[25m \x1b[8mhid\x1b[28m \x1b[1;2mboth\x1b[22m\x1b[0m\r\n",
        ],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_after_a_scroll() {
    let lines: Vec<String> = (1..=12).map(|n| format!("line {n}\r\n")).collect();
    let stream: Vec<&str> = lines.iter().map(String::as_str).collect();

    assert_each_shape(&stream, &shapes());
}

#[test]
fn the_output_shows_the_crop_after_a_clear_and_an_erase() {
    assert_each_shape(
        &[
            "abc\r\ndef\r\nghi",
            "\x1b[2J",
            "\x1b[1;1Hxyz\x1b[K",
            "\x1b[2;3Hqrs\x1b[1;3H\x1b[K",
            "\x1b[41m\x1b[3;1H\x1b[K\x1b[0m",
        ],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_after_cursor_moves() {
    assert_each_shape(
        &[
            "\x1b[5;10Hx",
            "\x1b[Ay",
            "\x1b[2;1H\x1b[1;4;31mz",
            "\x1b[3;3H",
            "\x1b[B\x1b[C\x1b[Cw",
        ],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_of_line_drawing() {
    assert_each_shape(
        &[
            "\x1b(0lqqk\x1b(B\r\n",
            "\x1b(0x\x1b(B  \x1b(0x\x1b(B\r\n",
            "\x1b(0mqqj\x1b(B",
        ],
        &shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_of_wide_characters() {
    assert_each_shape(
        &["日本\r\n", "a日b\r\n", "\x1b[31m語\x1b[0mx"],
        &row_shapes(),
    );
}

#[test]
fn the_output_shows_the_crop_when_the_cursor_goes_to_a_hidden_row_and_back() {
    let hidden_third = Shape {
        hide_rows: vec![2],
        ..Shape::default()
    };
    let stream = [
        "a\r\nb\r\nc",
        "\x1b[3;2Hx",
        "\x1b[1;1Hy",
        "\x1b[3;1H",
        "\x1b[4;1Hz",
        "\x1b[?25l",
        "\x1b[?25hq",
    ];

    assert_each_shape(&stream, &[hidden_third]);
    assert_each_shape(&stream, &shapes());
}

#[test]
fn the_output_shows_the_crop_when_hidden_rows_are_not_next_to_each_other() {
    let apart = Shape {
        hide_rows: vec![0, 2, 4],
        hide_columns: vec![1, 3, 5],
        ..Shape::default()
    };

    assert_each_shape(
        &["abcdefgh\r\nijklmnop\r\nqrstuvwx\r\nyz012345\r\n6789abcd"],
        &[apart],
    );
}

#[test]
fn the_theme_still_applies_to_the_output() {
    for shape in shapes() {
        assert_replays_as_crop(
            &[
                "\x1b[31mred \x1b[95mbright \x1b[38;5;200midx\x1b[0m\r\n",
                "\x1b[44mbg\x1b[0m x\r\n",
            ],
            &shape,
            TerminalTheme::dracula,
        );
    }
}

// Tests of the region `Range`.

/// The region from `start` to `end` seconds.
fn span(start: f64, end: f64) -> FilterRegion {
    FilterRegion::Range {
        start: Seconds::new(start).unwrap(),
        end: Seconds::new(end).unwrap(),
    }
}

/// Feed each output event of `events` that is at or before `time` to
/// `terminal`, from the event at `next`.
fn feed_events_until(events: &[Event], next: &mut usize, terminal: &mut TerminalState, time: f64) {
    while let Some(event) = events.get(*next) {
        if event.time > time {
            break;
        }
        if event.event_type == EventType::Output {
            terminal.process_output(&event.data).unwrap();
        }
        *next += 1;
    }
}

/// Check that each cell of `output` is the cell of `reference`, or a blank
/// cell when `mask` gives the visible rows and columns. Check the cursor in
/// the same way.
fn assert_screen(
    reference: &TerminalState,
    output: &TerminalState,
    mask: Option<(&[usize], &[usize])>,
    label: &str,
) {
    let shown = |row: usize, column: usize| {
        mask.is_none_or(|(rows, columns)| rows.contains(&row) && columns.contains(&column))
    };
    for (row, cells) in reference.get_grid().iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            let want = if shown(row, column) {
                glyph_of(cell)
            } else {
                Glyph::BLANK
            };
            let got = glyph_of(&output.get_grid()[row][column]);
            assert_eq!(got, want, "{label}: cell ({column}, {row})");
        }
    }
    let (x, y) = reference.get_cursor_position();
    if reference.is_cursor_visible() && shown(y, x) {
        assert!(output.is_cursor_visible(), "{label}: the cursor is hidden");
        assert_eq!(output.get_cursor_position(), (x, y), "{label}: cursor");
    } else {
        assert!(!output.is_cursor_visible(), "{label}: the cursor is shown");
    }
}

/// Render `stream`, a list of `(time, data)` pairs, with the filter `shape` on
/// the region from `start` to `end`. Replay the whole rendered recording and
/// the original events side by side. At each time of an event, and at the
/// start and the end of the range, check the replay of the rendered recording
/// against the replay of the original. Inside the range it must show the
/// masked screen. At the start of the range and after it, it must show the
/// screen of the original, the cursor included, with no mask. Outside the
/// range it must also have the default colors that OSC 10 and OSC 11 gave the
/// original. At each time, inside the range too, it must have the look of the
/// cursor of the original.
///
/// Returns the rendered recording.
fn assert_range_property(stream: &[(f64, &str)], start: f64, end: f64, shape: &Shape) -> Recording {
    let events: Vec<Event> = stream.iter().map(|(time, data)| out(*time, data)).collect();
    let rendered = render_on(
        WIDTH,
        HEIGHT,
        events.clone(),
        shape.options(),
        span(start, end),
    )
    .unwrap();
    assert_eq!((rendered.width, rendered.height), (WIDTH, HEIGHT));
    let rows = Shape::visible(HEIGHT, shape.rows, &shape.hide_rows);
    let columns = Shape::visible(WIDTH, shape.columns, &shape.hide_columns);
    let closed = end < rendered.duration;
    let mut times: Vec<f64> = vec![start];
    times.extend(stream.iter().map(|(time, _)| *time));
    if closed {
        times.push(end);
    }
    times.sort_by(f64::total_cmp);
    times.dedup();
    let mut reference = TerminalState::new(
        usize::from(WIDTH),
        usize::from(HEIGHT),
        TerminalTheme::auto(),
    );
    let mut output = TerminalState::new(
        usize::from(WIDTH),
        usize::from(HEIGHT),
        TerminalTheme::auto(),
    );
    let (mut next_original, mut next_rendered) = (0, 0);
    for time in times {
        feed_events_until(&events, &mut next_original, &mut reference, time);
        feed_events_until(&rendered.events, &mut next_rendered, &mut output, time);
        let inside = time >= start && (!closed || time < end);
        let label = format!("at {time} s, {:?}", shape.options());
        let mask: Option<(&[usize], &[usize])> =
            inside.then_some((rows.as_slice(), columns.as_slice()));
        assert_screen(&reference, &output, mask, &label);
        assert_eq!(output.cursor_look(), reference.cursor_look(), "{label}");
        if !inside {
            assert_eq!(
                (output.foreground_override(), output.background_override()),
                (
                    reference.foreground_override(),
                    reference.background_override()
                ),
                "{label}: the default colors of the text and the background"
            );
        }
    }
    feed_events_until(&rendered.events, &mut next_rendered, &mut output, f64::MAX);
    assert_eq!(next_rendered, rendered.events.len());
    rendered
}

/// Run `assert_range_property` for each of `shapes()`.
fn assert_range_property_each_shape(stream: &[(f64, &str)], start: f64, end: f64) {
    for shape in shapes() {
        assert_range_property(stream, start, end, &shape);
    }
}

#[test]
fn a_range_masks_plain_text_and_gives_it_back_after_the_range() {
    let stream = [
        (1.0, "abcdefghijklmnop\r\nqrstuvwx"),
        (2.0, "\r\nyz0123456789"),
        (4.0, "\x1b[1;1HAAAAAAAAAAAAAAAAAAAA\r\nBBBBBBBBBBBBBBBBBBBB"),
        (5.0, "\r\nCCCCCCCCCCCCCCCCCCCC\r\nDDDDDDDDDDDDDDDDDDDD"),
        (7.0, "\r\nEEEEEEEEEEEEEEEEEEEE\x1b[2;3Hq"),
        (8.0, "\x1b[6;1Hend"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
    assert_range_property(
        &stream,
        3.0,
        6.0,
        &Shape {
            hide_rows: vec![0, 2, 4],
            hide_columns: vec![3],
            ..Shape::default()
        },
    );
}

#[test]
fn a_range_gives_the_pen_back_after_the_range() {
    let stream = [
        (1.0, "\x1b[32mgreen\x1b[0m\r\n"),
        (4.0, "\x1b[1;3;4;31;44mred bold\r\n"),
        (5.0, "\x1b[38;2;10;20;30mrgb \x1b[48;5;200mindexed\x1b[95m"),
        (7.0, "after one\r\nafter two"),
        (8.0, "\x1b[0mplain"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_keeps_the_look_of_the_cursor_and_gives_it_back_after_the_range() {
    let stream = [
        (1.0, "\x1b[5 q\x1b]12;#123456\x07ab"),
        (4.0, "\x1b[4 qcd"),
        (7.0, "ef"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_the_scroll_region_back_after_the_range() {
    let stream = [
        (1.0, "a\r\nb\r\nc\r\nd\r\ne\r\nf"),
        (4.0, "\x1b[2;4r\x1b[4;1Hinside"),
        (7.0, "\x1b[4;1H\r\nX\r\nY\r\nZ"),
        (8.0, "\x1b[4;1H\nW\n\n"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_the_saved_cursor_back_after_the_range() {
    let stream = [
        (1.0, "start\r\n"),
        (4.0, "\x1b[3;5H\x1b7\x1b[1;1Hz"),
        (7.0, "\x1b8Q"),
        (8.0, "\x1b[sR\x1b[1;1H\x1b[uS"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_back_a_pending_wrap() {
    let stream = [
        (1.0, "start"),
        (4.0, "\x1b[2;1H01234567890123456789"),
        (7.0, "Z"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_back_the_autowrap_mode() {
    let turned_off = [
        (1.0, "start"),
        (4.0, "\x1b[?7l"),
        (7.0, "\x1b[2;1Habcdefghijklmnopqrstuvwxyz"),
    ];
    let turned_on = [
        (1.0, "\x1b[?7lstart"),
        (4.0, "\x1b[?7h"),
        (7.0, "\x1b[2;1Habcdefghijklmnopqrstuvwxyz"),
    ];

    assert_range_property_each_shape(&turned_off, 3.0, 6.0);
    assert_range_property_each_shape(&turned_on, 3.0, 6.0);
}

#[test]
fn a_range_keeps_the_line_drawing_set_before_it_and_gives_it_back() {
    let stream = [
        (1.0, "\x1b(0lqk\r\nx"),
        (4.0, "lqqqk\r\nx   x\r\nmqqqj"),
        (7.0, "\x1b[1;10Hlqk"),
        (8.0, "\x1b(B\x1b[2;10Hlqk"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_the_line_drawing_set_back_when_the_range_turns_it_on() {
    let stream = [(1.0, "ab"), (4.0, "\x1b(0lqk\r\n"), (7.0, "\x1b[3;1Hmqj")];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_the_set_of_g1_back_when_the_range_designates_it() {
    // The program selects G1 with SO after the range, thus the restore must
    // give the designation of G1, although no cell shows it.
    let stream = [(1.0, "ab"), (4.0, "\x1b)0"), (7.0, "\x1b[3;1H\x0emqj\x0fq")];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_that_starts_with_g1_selected_repaints_ascii_text_as_ascii() {
    let stream = [
        (1.0, "\r\nquick\x1b)0\x0e"),
        (4.0, "\x1b[1S"),
        (7.0, "\x0fdone \x0eqq"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_that_starts_in_an_open_sequence_with_g1_selected_still_selects_g0() {
    // The OSC is open at the start of the range. The terminal drops an SI that
    // comes before an ESC.
    let stream = [
        (1.0, "ab\x0e\x1b]0;ti"),
        (4.0, "tle\x07\x1b)0\x0f"),
        (7.0, "\x1b[3;1Hlqk"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_that_starts_in_the_line_drawing_set_repaints_ascii_text_as_ascii() {
    // The letters q, u and k of "quick" are line-drawing characters in the
    // DEC set. The scroll in the range makes the filter paint them again.
    let stream = [
        (1.0, "\r\nquick\x1b(0"),
        (4.0, "\x1b[1S"),
        (7.0, "\x1b(Bdone"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_range_gives_the_cursor_visibility_back_after_the_range() {
    for stream in [
        [(1.0, "abc"), (4.0, "\x1b[?25ldef"), (7.0, "ghi")],
        [(1.0, "abc\x1b[?25l"), (4.0, "\x1b[?25hdef"), (7.0, "ghi")],
    ] {
        assert_range_property_each_shape(&stream, 3.0, 6.0);
    }
}

#[test]
fn a_range_from_the_start_that_holds_each_event_keeps_the_size_and_writes_no_restore() {
    let stream = [
        (1.0, "abcdefghij\r\nklmnopqrst"),
        (2.0, "\x1b[2;4r\x1b[32mgreen\x1b7"),
        (3.0, "\r\nmore\x1b[?25l"),
    ];

    for shape in shapes() {
        let rendered = assert_range_property(&stream, 0.0, 200.0, &shape);

        assert!(
            rendered.events.iter().all(|event| event.time <= 3.0),
            "{:?}",
            rendered.events
        );
        assert!(
            rendered
                .events
                .iter()
                .all(|event| !event.data.contains("\x1b7") && !event.data.contains("r\x1b[")),
            "{:?}",
            rendered.events
        );
    }
}

#[test]
fn a_range_in_the_middle_of_a_recording_writes_the_start_and_the_restore() {
    let rendered = render_on(
        20,
        6,
        vec![out(1.0, "ab")],
        json!({ "hide_rows": [0] }),
        span(3.0, 6.0),
    )
    .unwrap();

    assert_eq!(
        pairs(&rendered.events),
        vec![
            (1.0, "ab"),
            (3.0, "\x1b[1;1H\x1b[0m  \x1b[?25l"),
            (
                6.0,
                "\x1b[1;1Hab\x1b[1;6r\x1b[?7h\x1b[0m\x1b[1;1H\x1b7\x1b[1;3H\x1b[?25h"
            ),
        ]
    );
}

#[test]
fn a_paint_writes_dim_blink_reverse_hidden_and_strikethrough() {
    let rendered = render(
        vec![out(1.0, "\x1b[2;5;7;8;9mA")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(pairs(&rendered.events), vec![(1.0, "\x1b[0;2;5;7;8;9mA")]);
}

#[test]
fn sgr_22_takes_back_bold_and_dim() {
    let rendered = render(
        vec![out(1.0, "\x1b[1;2mA\x1b[22mB")],
        json!({ "hide_rows": [23] }),
    );

    assert_eq!(pairs(&rendered.events), vec![(1.0, "\x1b[0;1;2mA\x1b[0mB")]);
}

#[test]
fn a_range_starts_with_a_full_sgr_for_an_attribute_that_the_emulator_does_not_model() {
    let rendered = render_on(
        20,
        6,
        vec![out(1.0, "ab\x1b[53m")],
        json!({ "hide_rows": [0] }),
        span(3.0, 6.0),
    )
    .unwrap();

    assert!(
        pairs(&rendered.events).contains(&(3.0, "\x1b[1;1H\x1b[0m  \x1b[?25l")),
        "{:?}",
        pairs(&rendered.events)
    );
}

#[test]
fn the_restore_of_a_range_comes_before_an_event_after_it_at_the_same_time() {
    let rendered = render_on(
        20,
        6,
        vec![out(4.0, "x"), out(6.0, "y")],
        json!({ "hide_rows": [0] }),
        span(3.0, 6.0),
    )
    .unwrap();

    let at_end: Vec<&Event> = rendered.events.iter().filter(|e| e.time == 6.0).collect();
    assert_eq!(at_end.len(), 2, "{:?}", rendered.events);
    assert!(at_end[0].data.contains("\x1b7"), "{:?}", at_end[0]);
    assert_eq!(at_end[1].data, "y");
}

#[test]
fn the_rendered_size_of_a_range_is_the_size_of_the_screen() {
    for shape in shapes() {
        let rendered = render_on(
            WIDTH,
            HEIGHT,
            vec![out(1.0, "abc")],
            shape.options(),
            span(0.5, 2.0),
        )
        .unwrap();

        assert_eq!((rendered.width, rendered.height), (WIDTH, HEIGHT));
    }
}

#[test]
fn an_input_event_in_a_range_stays_and_one_before_it_is_not_fed_to_the_emulator() {
    let rendered = render_on(
        20,
        6,
        vec![input(1.0, "ab"), input(4.0, "q")],
        json!({ "hide_rows": [0] }),
        span(3.0, 6.0),
    )
    .unwrap();

    assert!(rendered
        .events
        .iter()
        .any(|event| event.event_type == EventType::Input
            && event.data == "q"
            && event.time == 4.0));
    // The emulator never saw "ab", thus the start has nothing to blank.
    assert_eq!(pairs(&rendered.events)[1], (3.0, "\x1b[?25l"));
}

#[test]
fn an_osc_that_the_start_of_a_range_splits_passes_in_the_first_event_of_the_range() {
    let rendered = render_on(
        20,
        6,
        vec![out(1.0, "\x1b]2;ti"), out(4.0, "tle\x07x")],
        json!({ "hide_rows": [5] }),
        span(3.0, 6.0),
    )
    .unwrap();

    let in_range: Vec<&Event> = rendered.events.iter().filter(|e| e.time == 4.0).collect();
    assert_eq!(in_range.len(), 1, "{:?}", rendered.events);
    assert!(
        in_range[0].data.starts_with("\x1b]2;title\x07"),
        "{:?}",
        in_range[0]
    );
}

#[test]
fn an_escape_sequence_that_the_start_of_a_range_splits_is_read_by_the_emulator() {
    let rendered = render_on(
        20,
        6,
        vec![out(1.0, "ab\x1b[3"), out(4.0, "1mred")],
        json!({ "hide_rows": [5] }),
        span(3.0, 6.0),
    )
    .unwrap();

    let in_range: Vec<&Event> = rendered.events.iter().filter(|e| e.time == 4.0).collect();
    assert_eq!(in_range.len(), 1, "{:?}", rendered.events);
    assert_eq!(in_range[0].data, "\x1b[0;31mred");
}

#[test]
fn a_control_sequence_that_the_end_of_a_range_splits_is_finished_after_the_range() {
    let stream = [
        (1.0, "before\r\n"),
        (4.0, "inside\x1b[3"),
        (7.0, "1mred after"),
        (8.0, "\r\nmore"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn an_osc_that_the_end_of_a_range_splits_is_finished_after_the_range() {
    let stream = [
        (1.0, "before\r\n"),
        (4.0, "inside\x1b]2;ti"),
        (7.0, "tle\x07after"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn each_form_of_an_open_sequence_that_the_end_of_a_range_splits_is_finished_after_the_range() {
    for stream in [
        // An ESC inside a control sequence starts a new one.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b[3\x1b["),
            (7.0, "31mred after"),
        ],
        // An ESC that does not start an ST ends an OSC.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b]2;ti\x1b["),
            (7.0, "31mred after"),
        ],
        // A C0 control inside a control sequence runs where it stands.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b[3\n"),
            (7.0, "1mred after"),
        ],
        // The end of the range splits the ST of an OSC.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b]2;ti\x1b"),
            (7.0, "\\after"),
        ],
    ] {
        assert_range_property_each_shape(&stream, 3.0, 6.0);
    }
}

#[test]
fn a_default_color_that_the_end_of_a_range_splits_is_set_after_the_range() {
    for stream in [
        // The end of the range splits the ST of an OSC. The emulator runs the
        // OSC at the ESC.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b]11;#ff0000\x1b"),
            (7.0, "\\after"),
        ],
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b]10;#00ff00\x1b"),
            (7.0, "\\after"),
        ],
        // The ESC starts a control sequence, and not an ST.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b]11;#ff0000\x1b"),
            (7.0, "[31mred after"),
        ],
        // The end of the range splits the text of the OSC. The color must not
        // change before the rest of the text comes.
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b]11;#ff0000"),
            (7.0, "\x1b\\after"),
        ],
    ] {
        assert_range_property_each_shape(&stream, 3.0, 6.0);
    }
}

#[test]
fn text_after_an_8_bit_introducer_shows_one_time_at_the_end_of_a_range() {
    // The emulator opens no sequence at an 8-bit introducer, thus it prints the
    // characters after it.
    for stream in [
        [
            (1.0, "before\r\n"),
            (4.0, "inside\u{9b}3"),
            (7.0, "1mred after"),
        ],
        [
            (1.0, "before\r\n"),
            (4.0, "inside\u{9d}2;ti"),
            (7.0, "tle\x07after"),
        ],
        [
            (1.0, "before\r\n"),
            (4.0, "inside\u{90}q"),
            (7.0, "text\x1b\\after"),
        ],
        [
            (1.0, "before\r\n"),
            (4.0, "inside\x1b[3\u{9b}"),
            (7.0, "1mred after"),
        ],
    ] {
        assert_range_property_each_shape(&stream, 3.0, 6.0);
    }
}

#[test]
fn a_shift_after_the_esc_that_ends_an_osc_runs_one_time_at_the_end_of_a_range() {
    // The ESC ends the OSC and starts a new sequence. The terminal runs the SI
    // and the SO inside that sequence, thus G1 stays selected.
    let stream = [
        (1.0, "ab\x1b)0\x0e"),
        (4.0, "\x1b]0;ti\x1b\x0f\x0e"),
        (7.0, "[3;1Hqqq"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_line_feed_after_the_esc_that_ends_an_osc_runs_one_time_at_the_end_of_a_range() {
    let stream = [
        (1.0, "before\r\n"),
        (4.0, "inside\x1b]0;ti\x1b\n"),
        (7.0, "[31mred after"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

#[test]
fn a_backspace_after_the_esc_that_ends_a_string_runs_one_time_at_the_end_of_a_range() {
    let stream = [
        (1.0, "before\r\n"),
        (4.0, "inside\x1bPtext\x1b\x08"),
        (7.0, "[31mred after"),
    ];

    assert_range_property_each_shape(&stream, 3.0, 6.0);
}

// Tests of the reset of the palette.

/// The sequence that sets color 200 of the palette to `#123456`.
const SET_COLOR: &str = "\x1b]4;200;#123456\x07";

/// The RGB values of `#123456`.
const SET_RGB: (u8, u8, u8) = (0x12, 0x34, 0x56);

/// The color that `terminal` shows for color 200 of its palette.
fn color_200(terminal: &TerminalState) -> (u8, u8, u8) {
    let mut printed = TerminalState::new(10, 3, TerminalTheme::auto());
    printed.process_output("\x1b[38;5;200mx").unwrap();
    terminal.resolve_cell_colors(&printed.get_grid()[0][0]).0
}

/// What `read` gives for a replay of `events` of `recording`: at 2 seconds,
/// and after the last event.
fn replayed<T>(recording: &Recording, read: impl Fn(&TerminalState) -> T) -> [T; 2] {
    let mut terminal = TerminalState::new(
        usize::from(recording.width),
        usize::from(recording.height),
        TerminalTheme::auto(),
    );
    let mut next = 0;
    [2.0, f64::MAX].map(|time| {
        feed_events_until(&recording.events, &mut next, &mut terminal, time);
        read(&terminal)
    })
}

/// Color 200 of a replay of `recording`, at the times of `replayed`.
fn colors_of(recording: &Recording) -> [(u8, u8, u8); 2] {
    replayed(recording, color_200)
}

/// Each of the `candidates` that changes what `read` gives for an emulator
/// that read `setup`. The sweep must find each of the `known` sequences.
fn sequences_that_change<T: PartialEq>(
    setup: &str,
    candidates: Vec<String>,
    known: &[&str],
    read: impl Fn(&TerminalState) -> T,
) -> Vec<String> {
    let mut prepared = TerminalState::new(10, 3, TerminalTheme::auto());
    prepared.process_output(setup).unwrap();
    let changing: Vec<String> = candidates
        .into_iter()
        .filter(|sequence| {
            let mut terminal = prepared.clone();
            terminal.process_output(sequence).unwrap();
            read(&terminal) != read(&prepared)
        })
        .collect();
    for sequence in known {
        assert!(
            changing.iter().any(|found| found == sequence),
            "the sweep did not find {sequence:?}"
        );
    }
    changing
}

/// Assert that the filter keeps what `read` gives for each of the `sequences`
/// after `setup`, on the region `All` and on a range.
fn assert_the_filter_keeps<T: PartialEq + std::fmt::Debug>(
    setup: &str,
    sequences: &[String],
    read: impl Fn(&TerminalState) -> T,
) {
    let mut failures = Vec::new();
    for sequence in sequences {
        let events = vec![out(1.0, setup), out(2.0, sequence), out(4.0, "x")];
        for region in [FilterRegion::All, span(1.5, 3.0)] {
            let label = format!("{sequence:?} on {region:?}");
            let rendered =
                render_on(10, 3, events.clone(), json!({"hide_rows": [2]}), region).unwrap();
            let mut original = Recording::test_fixture();
            original.width = 10;
            original.height = 3;
            original.events = events.clone();
            let (want, got) = (replayed(&original, &read), replayed(&rendered, &read));
            if want != got {
                failures.push(format!("{label}: want {want:?}, got {got:?}"));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_output_resets_the_palette_at_each_sequence_that_resets_it() {
    let mut prepared = TerminalState::new(10, 3, TerminalTheme::auto());
    prepared.process_output(SET_COLOR).unwrap();
    assert_eq!(color_200(&prepared), SET_RGB);
    let resetting = sequences_that_change(
        SET_COLOR,
        crate::ansi::tests::short_sequences(),
        &["\x1bc", "\x1b[!p"],
        color_200,
    );

    assert_the_filter_keeps(SET_COLOR, &resetting, color_200);
}

#[test]
fn a_palette_color_after_a_reset_in_the_same_event_stays() {
    let first = color_200(&TerminalState::new(10, 3, TerminalTheme::auto()));
    let set_again = "\x1b]4;200;#654321\x07";
    for reset in ["\x1bc", "\x1b[!p"] {
        for (event, want) in [
            (format!("{reset}{set_again}"), (0x65, 0x43, 0x21)),
            (format!("{SET_COLOR}{reset}"), first),
        ] {
            let events = vec![out(1.0, SET_COLOR), out(2.0, &event)];
            let rendered =
                render_on(10, 3, events, json!({"hide_rows": [2]}), FilterRegion::All).unwrap();
            assert_eq!(colors_of(&rendered), [want; 2], "{event:?}");
        }
    }
}

// Tests of the look of the cursor at a reset.

/// The sequences that give the cursor a blinking bar (DECSCUSR 5) and a color.
const SET_CURSOR: &str = "\x1b[5 q\x1b]12;#123456\x07";

#[test]
fn the_output_has_the_look_of_the_cursor_after_each_sequence_that_changes_it() {
    let mut candidates = crate::ansi::tests::short_sequences();
    candidates.extend(["\x1b[?12h".to_string(), "\x1b[?12l".to_string()]);
    let changing = sequences_that_change(
        SET_CURSOR,
        candidates,
        &["\x1bc", "\x1b[!p", "\x1b[62\"p", "\x1b[?12l"],
        TerminalState::cursor_look,
    );

    assert_the_filter_keeps(SET_CURSOR, &changing, TerminalState::cursor_look);
}

#[test]
fn a_cursor_style_after_a_reset_in_the_same_event_stays() {
    for reset in ["\x1bc", "\x1b[!p"] {
        for (event, shape) in [
            (format!("{reset}\x1b[4 q"), CursorShape::Underline),
            (format!("\x1b[4 q{reset}"), CursorShape::Block),
        ] {
            let events = vec![out(1.0, "\x1b[5 q"), out(2.0, &event)];
            let rendered =
                render_on(10, 3, events, json!({"hide_rows": [2]}), FilterRegion::All).unwrap();
            let want = CursorLook {
                shape,
                blink: false,
                color: None,
            };
            assert_eq!(
                replayed(&rendered, TerminalState::cursor_look),
                [want; 2],
                "{event:?}"
            );
        }
    }
}
