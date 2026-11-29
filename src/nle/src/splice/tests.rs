//! Tests of the splice of the clips.

use std::collections::BTreeMap;
use std::sync::Arc;

use termstate::{TerminalState, TerminalTheme};

use crate::pipeline::FilterRegistry;
use crate::repaint::{glyph_of, pen_of, Glyph};
use crate::types::{
    Clip, ClipId, EditProject, Event, EventType, Recording, Seconds, TimelineTrack, TrackId,
    Transition,
};

// Tests of the repaint of a clip whose in point is above 0 (rule 11).

/// An output event.
fn output(time: f64, data: &str) -> Event {
    Event {
        time,
        event_type: EventType::Output,
        data: data.to_string(),
    }
}

/// A recording of `width` by `height` with `events`.
fn recording(width: u16, height: u16, events: Vec<Event>, duration: f64) -> Recording {
    Recording {
        version: 2,
        width,
        height,
        timestamp: 1_700_000_000.0,
        duration,
        command: "run".to_string(),
        title: "t".to_string(),
        env: BTreeMap::new(),
        events,
        chapters: Vec::new(),
        annotations: Vec::new(),
    }
}

/// A clip of `source` from `in_point` to its end, at `offset`.
fn clip(id: u64, source: Recording, in_point: f64, offset: f64) -> Clip {
    let duration = source.duration;
    Clip {
        id: ClipId(id),
        source: Arc::new(source),
        in_point: Seconds::new(in_point).unwrap(),
        out_point: Seconds::new(duration).unwrap(),
        timeline_offset: Seconds::new(offset).unwrap(),
        transition: Transition::Cut,
    }
}

/// A project with the clips on one track, in the order given.
fn project_of(clips: Vec<Clip>) -> EditProject {
    let ids = clips.iter().map(|clip| clip.id).collect();
    EditProject {
        clips,
        timeline: vec![TimelineTrack {
            id: TrackId(1),
            clips: ids,
        }],
        filters: Vec::new(),
        chapters: Vec::new(),
        annotations: Vec::new(),
    }
}

/// A source of 20 by 5 with a screen of two rows of text, a color, a bold
/// pen, and a cursor move before 2.5, and one event after 2.5.
fn busy_source() -> Recording {
    recording(
        20,
        5,
        vec![
            output(0.5, "\x1b[31mred text\r\nrow two"),
            output(1.0, "\x1b[1m"),
            output(2.0, "\x1b[3;5H"),
            output(3.0, "after"),
        ],
        4.0,
    )
}

/// The emulator after the output events of `events` that `keep` accepts.
fn screen_of(
    width: u16,
    height: u16,
    events: &[Event],
    keep: impl Fn(f64) -> bool,
) -> TerminalState {
    let mut terminal = TerminalState::new(
        usize::from(width),
        usize::from(height),
        TerminalTheme::auto(),
    );
    for event in events {
        if event.event_type == EventType::Output && keep(event.time) {
            terminal.process_output(&event.data).unwrap();
        }
    }
    terminal
}

/// The screen of the render of `project` at `time`, with the events up to and
/// including `time`.
fn rendered_screen(project: &EditProject, time: f64) -> TerminalState {
    let rendered = FilterRegistry::new().render(project).unwrap();
    screen_of(rendered.width, rendered.height, &rendered.events, |at| {
        at <= time
    })
}

/// Assert that the top-left `width` by `height` cells, the cursor, and the pen
/// of `actual` equal those of `expected`.
fn assert_same_screen(actual: &TerminalState, expected: &TerminalState, width: u16, height: u16) {
    for row in 0..usize::from(height) {
        for column in 0..usize::from(width) {
            assert_eq!(
                glyph_of(&actual.get_grid()[row][column]),
                glyph_of(&expected.get_grid()[row][column]),
                "row {row}, column {column}"
            );
        }
    }
    assert_eq!(actual.get_cursor_position(), expected.get_cursor_position());
    assert_eq!(pen_of(actual), pen_of(expected));
}

#[test]
fn a_trimmed_clip_after_a_cut_starts_with_the_whole_screen_of_its_source_at_the_in_point() {
    let first = recording(20, 5, vec![output(0.0, "a0")], 1.0);
    let second = busy_source();
    let expected = screen_of(20, 5, &second.events, |time| time < 2.5);
    let project = project_of(vec![clip(1, first, 0.0, 0.0), clip(2, second, 2.5, 1.0)]);

    let actual = rendered_screen(&project, 1.0);

    assert_same_screen(&actual, &expected, 20, 5);
}

#[test]
fn a_trimmed_first_clip_starts_with_the_whole_screen_of_its_source_at_the_in_point() {
    let source = busy_source();
    let expected = screen_of(20, 5, &source.events, |time| time < 2.5);
    let project = project_of(vec![clip(1, source, 2.5, 0.0)]);

    let actual = rendered_screen(&project, 0.0);

    assert_same_screen(&actual, &expected, 20, 5);
}

#[test]
fn a_padded_terminal_keeps_the_repaint_in_the_rows_and_the_columns_of_the_clip() {
    let first = recording(20, 6, vec![output(0.0, "a0")], 1.0);
    let second = recording(
        10,
        3,
        vec![
            // The first line is wider than the clip, so it wraps at column 10.
            output(0.5, "\x1b[2J\x1b[Hxxxxxxxxxxxxxxx\r\nzzzzzzzzz"),
            output(2.0, "after"),
        ],
        3.0,
    );
    let expected = screen_of(10, 3, &second.events, |time| time < 1.0);
    let project = project_of(vec![clip(1, first, 0.0, 0.0), clip(2, second, 1.0, 1.0)]);

    let actual = rendered_screen(&project, 1.0);

    assert_same_screen(&actual, &expected, 10, 3);
    for (row, cells) in actual.get_grid().iter().enumerate() {
        for (column, cell) in cells.iter().enumerate() {
            if row >= 3 || column >= 10 {
                assert_eq!(
                    glyph_of(cell),
                    Glyph::BLANK,
                    "outside the clip: row {row}, column {column}"
                );
            }
        }
    }
}
