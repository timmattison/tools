//! Tests of the splice of the clips.

use std::collections::BTreeMap;
use std::sync::Arc;

use termstate::{ColorSource, CursorLook, TerminalState, TerminalTheme};

use super::cut_text;
use crate::pipeline::FilterRegistry;
use crate::preview::PreviewTheme;
use crate::repaint::{glyph_of, pen_of, Glyph};
use crate::types::{
    Clip, ClipId, EditProject, Event, EventType, Fade, FadeTarget, Recording, Seconds,
    TimelineTrack, TrackId, Transition,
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
        zooms: Vec::new(),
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
        zooms: Vec::new(),
        analyzers: Vec::new(),
        renderers: Vec::new(),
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

/// Assert that the top-left `width` by `height` cells, the cursor, the look of
/// the cursor, and the pen of `actual` equal those of `expected`.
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
    assert_eq!(actual.cursor_look(), expected.cursor_look());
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

/// The text of row `row` of `terminal`, without the blanks at its end.
fn row_text(terminal: &TerminalState, row: usize) -> String {
    let text: String = terminal.get_grid()[row]
        .iter()
        .map(|cell| cell.ch)
        .collect();
    text.trim_end().to_string()
}

#[test]
fn a_trimmed_clip_keeps_the_sets_of_g0_and_g1_of_its_source_at_the_in_point() {
    // The source selects the line drawing set of G1 before the in point, then
    // selects G0 and G1 again after it.
    let source = recording(
        20,
        5,
        vec![
            output(0.5, "\x1b)0\x0e"),
            output(3.0, "\x0ftext"),
            output(3.5, "\r\n\x0elqk"),
        ],
        4.0,
    );
    let project = project_of(vec![clip(1, source, 2.5, 0.0)]);

    let actual = rendered_screen(&project, 1.0);

    assert_eq!(
        [row_text(&actual, 0), row_text(&actual, 1)],
        ["text", "┌─┐"]
    );
}

// Tests of the look of the cursor at a cut and at an in point (rules 6 and 11).

/// A source that writes `look` and then text before 2.5, and one event after
/// 2.5.
fn look_source(look: &str) -> Recording {
    recording(
        20,
        5,
        vec![output(0.5, look), output(1.0, "text"), output(3.0, "after")],
        4.0,
    )
}

#[test]
fn a_trimmed_clip_keeps_the_look_of_the_cursor_of_its_source_at_the_in_point() {
    for look in [
        "",
        "\x1b[6 q",
        "\x1b[3 q",
        "\x1b[1 q",
        "\x1b[?12h",
        "\x1b]12;#0a0b0c\x07",
        "\x1b[5 q\x1b]12;#ff8800\x07",
        "\x1b[5 q\x1b[!p",
    ] {
        let source = look_source(look);
        let expected = screen_of(20, 5, &source.events, |time| time < 2.5);
        let earlier = recording(20, 5, vec![output(0.0, "\x1b[3 q\x1b]12;#00ff00\x07")], 1.0);
        let first = project_of(vec![clip(1, source.clone(), 2.5, 0.0)]);
        let second = project_of(vec![clip(1, earlier, 0.0, 0.0), clip(2, source, 2.5, 1.0)]);

        for (project, start) in [(first, 0.0), (second, 1.0)] {
            println!("look {look:?}, a clip at {start} s");
            assert_same_screen(&rendered_screen(&project, start), &expected, 20, 5);
        }
    }
}

#[test]
fn the_next_clip_starts_with_the_default_look_of_the_cursor() {
    let fade = fade_of(0.5, FadeTarget::Black, PreviewTheme::Auto);
    // The look comes before the window of the fade, then in the window.
    for transition in [Transition::Cut, fade] {
        for time in [0.0, 1.75] {
            let a = recording(4, 2, vec![output(time, "\x1b[5 q\x1b]12;#ff8800\x07")], 2.0);
            let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
            let project = faded_project(a, transition, b);

            let actual = rendered_screen(&project, 2.0);

            assert_eq!(
                actual.cursor_look(),
                CursorLook::default(),
                "{transition:?}, the look at {time} s"
            );
        }
    }
}

// Tests of the fade at a cut (rule 12).

/// The fade of `duration` seconds to `target` in `theme`.
fn fade_of(duration: f64, target: FadeTarget, theme: PreviewTheme) -> Transition {
    Transition::Fade(Fade {
        duration: Seconds::new(duration).unwrap(),
        target,
        theme,
    })
}

/// A project of clip A, which starts at 0, and clip B, which starts at the end
/// of A and starts with `transition`.
fn faded_project(a: Recording, transition: Transition, b: Recording) -> EditProject {
    let offset = a.duration;
    let mut second = clip(2, b, 0.0, offset);
    second.transition = transition;
    project_of(vec![clip(1, a, 0.0, 0.0), second])
}

/// The render of `project` and, for each output event with a time in
/// `start..end`, the screen after that event.
fn frames_in(
    project: &EditProject,
    start: f64,
    end: f64,
) -> (crate::types::Recording, Vec<(f64, TerminalState)>) {
    let rendered = FilterRegistry::new().render(project).unwrap();
    let frames = rendered
        .events
        .iter()
        .enumerate()
        .filter(|(_, event)| {
            event.event_type == EventType::Output && event.time >= start && event.time < end
        })
        .map(|(index, event)| {
            let mut terminal = TerminalState::new(
                usize::from(rendered.width),
                usize::from(rendered.height),
                TerminalTheme::auto(),
            );
            for earlier in &rendered.events[..=index] {
                if earlier.event_type == EventType::Output {
                    terminal.process_output(&earlier.data).unwrap();
                }
            }
            (event.time, terminal)
        })
        .collect();
    (rendered, frames)
}

/// The color sources of the cell at `column` and `row`.
fn sources(terminal: &TerminalState, column: usize, row: usize) -> (ColorSource, ColorSource) {
    let cell = &terminal.get_grid()[row][column];
    (cell.fg_source, cell.bg_source)
}

/// The text of the source of a fade test: one cell with 24-bit colors that
/// halve exactly.
const COLORED: &str = "\x1b[38;2;200;100;50m\x1b[48;2;20;40;60mab";

#[test]
fn a_fade_goes_from_the_screen_of_the_earlier_clip_to_black_and_then_the_next_clip_starts_with_a_hard_cut(
) {
    let a = recording(4, 2, vec![output(0.0, COLORED)], 2.0);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let transition = fade_of(0.5, FadeTarget::Black, PreviewTheme::Auto);
    let project = faded_project(a, transition, b);

    let (rendered, frames) = frames_in(&project, 1.5, 2.0);

    assert_eq!(frames.len(), 15);
    assert_eq!(frames[0].0, 1.5);
    assert_eq!(
        sources(&frames[0].1, 0, 0),
        (ColorSource::Rgb(200, 100, 50), ColorSource::Rgb(20, 40, 60))
    );
    assert_eq!(
        sources(&frames[7].1, 0, 0),
        (ColorSource::Rgb(100, 50, 25), ColorSource::Rgb(10, 20, 30))
    );
    assert_eq!(
        sources(&frames[14].1, 0, 0),
        (ColorSource::Rgb(0, 0, 0), ColorSource::Rgb(0, 0, 0))
    );
    let after: Vec<&Event> = rendered
        .events
        .iter()
        .filter(|event| event.event_type == EventType::Output && event.time >= 2.0)
        .collect();
    assert_eq!(after[0].time, 2.0);
    assert_eq!(after[0].data, cut_text(None));
    assert_eq!(after[1].data, "b0");
}

/// Assert, for `theme`, that a fade to the background of the theme starts with
/// the default colors and a base color of that theme, and ends on its
/// background.
fn assert_theme_colors(theme: PreviewTheme) {
    let palette = theme.palette();
    let rgb = |(r, g, b): (u8, u8, u8)| ColorSource::Rgb(r, g, b);
    let a = recording(4, 2, vec![output(0.0, "ab\x1b[31mc")], 2.0);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let project = faded_project(a, fade_of(0.5, FadeTarget::Background, theme), b);

    let (_, frames) = frames_in(&project, 1.5, 2.0);

    let first = &frames[0].1;
    assert_eq!(
        sources(first, 0, 0),
        (rgb(palette.foreground), rgb(palette.background))
    );
    assert_eq!(sources(first, 2, 0).0, rgb(palette.red));
    assert_eq!(sources(first, 3, 1).1, rgb(palette.background));
    let last = &frames.last().unwrap().1;
    for row in 0..2 {
        for column in 0..4 {
            assert_eq!(sources(last, column, row).1, rgb(palette.background));
        }
    }
}

#[test]
fn the_default_colors_of_a_fade_come_from_the_theme_of_the_fade() {
    assert_theme_colors(PreviewTheme::Dracula);
    assert_theme_colors(PreviewTheme::SolarizedLight);
}

#[test]
fn the_earlier_clip_keeps_playing_under_the_fade() {
    let a = recording(
        4,
        2,
        vec![
            output(0.0, "ab"),
            output(1.75, "\x1b[2;1H\x1b[38;2;140;70;0mZ"),
        ],
        2.0,
    );
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let project = faded_project(a, fade_of(0.5, FadeTarget::Black, PreviewTheme::Auto), b);

    let (rendered, frames) = frames_in(&project, 1.5, 2.0);

    // Frame 7 is at 1.7333 and frame 8 is at 1.7667, thus the event at 1.75
    // shows from frame 8 on, at 8 / 14 of the way to black.
    assert_eq!(frames[7].1.get_grid()[1][0].ch, ' ');
    let shown = &frames[8].1.get_grid()[1][0];
    assert_eq!(shown.ch, 'Z');
    assert_eq!(shown.fg_source, ColorSource::Rgb(60, 30, 0));
    // The raw data of the event is not in the render, only its effect.
    assert!(rendered
        .events
        .iter()
        .all(|event| !event.data.contains("140;70;0")));
}

#[test]
fn a_fade_resolves_the_colors_of_its_screen_again_only_after_a_feed() {
    let a = recording(4, 2, vec![output(0.0, "ab"), output(1.75, "Z")], 2.0);
    let clip = clip(1, a, 0.0, 0.0);
    let fade = Fade {
        duration: Seconds::new(0.5).unwrap(),
        target: FadeTarget::Black,
        theme: PreviewTheme::Auto,
    };
    let mut resolutions = 0;

    super::fade::faded_with(&clip, 2.0, fade, clip.source.events.clone(), |terminal| {
        resolutions += 1;
        super::fade::resolve(terminal)
    })
    .unwrap();

    // One resolution before the first frame, and one for frame 8, the first
    // frame after the event at 1.75. The other 13 frames feed nothing.
    assert_eq!(resolutions, 2);
}

#[test]
fn a_fade_to_a_theme_background_leaves_no_text_and_no_attribute() {
    let a = recording(4, 2, vec![output(0.0, "\x1b[1;4mab")], 2.0);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let transition = fade_of(0.5, FadeTarget::Background, PreviewTheme::Dracula);
    let project = faded_project(a, transition, b);

    let (_, frames) = frames_in(&project, 1.5, 2.0);

    let last = &frames.last().unwrap().1;
    for cell in last.get_grid().iter().flatten() {
        assert_eq!(cell.ch, ' ');
        assert!(!cell.bold && !cell.underline);
    }
    // Before the end, the text still shows with its attributes.
    let first = &frames[0].1.get_grid()[0][0];
    assert!(first.ch == 'a' && first.bold && first.underline);
}

#[test]
fn a_fade_covers_only_the_rows_and_the_columns_of_the_earlier_clip() {
    let a = recording(4, 2, vec![output(0.0, COLORED)], 2.0);
    let b = recording(8, 4, vec![output(0.0, "b0")], 1.0);
    let project = faded_project(a, fade_of(0.5, FadeTarget::Black, PreviewTheme::Auto), b);

    let (_, frames) = frames_in(&project, 1.5, 2.0);

    let last = &frames.last().unwrap().1;
    assert_eq!(
        sources(last, 0, 0),
        (ColorSource::Rgb(0, 0, 0), ColorSource::Rgb(0, 0, 0))
    );
    assert_eq!(sources(last, 3, 1).1, ColorSource::Rgb(0, 0, 0));
    assert_eq!(
        sources(last, 6, 3),
        (ColorSource::Default, ColorSource::Default)
    );
    assert_eq!(
        sources(last, 4, 0),
        (ColorSource::Default, ColorSource::Default)
    );
    assert_eq!(
        sources(last, 0, 2),
        (ColorSource::Default, ColorSource::Default)
    );
}

#[test]
fn a_fade_longer_than_the_earlier_clip_takes_the_whole_part_of_that_clip() {
    let a = recording(4, 2, vec![output(0.0, COLORED)], 1.0);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let project = faded_project(a, fade_of(5.0, FadeTarget::Black, PreviewTheme::Auto), b);

    let (_, frames) = frames_in(&project, 0.0, 1.0);

    assert_eq!(frames.len(), 30);
    assert_eq!(frames[0].0, 0.0);
    assert_eq!(frames[0].1.get_grid()[0][0].ch, 'a');
    assert_eq!(
        sources(&frames[0].1, 0, 0),
        (ColorSource::Rgb(200, 100, 50), ColorSource::Rgb(20, 40, 60))
    );
    assert!(frames[29].0 < 1.0);
}

#[test]
fn a_fade_of_a_clip_with_g1_selected_paints_ascii_text_as_ascii() {
    let a = recording(4, 2, vec![output(0.0, "\x1b)0text\x0e")], 2.0);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let project = faded_project(a, fade_of(0.5, FadeTarget::Black, PreviewTheme::Auto), b);

    let (_, frames) = frames_in(&project, 1.5, 2.0);

    assert_eq!(row_text(&frames[0].1, 0), "text");
}

#[test]
fn a_fade_of_a_trimmed_clip_starts_from_the_screen_of_its_source_at_the_in_point() {
    // The one event of A comes before its in point, thus only the screen at
    // the in point holds the text.
    let a = recording(4, 2, vec![output(0.0, COLORED)], 2.5);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let mut second = clip(2, b, 0.0, 2.0);
    second.transition = fade_of(0.5, FadeTarget::Black, PreviewTheme::Auto);
    let project = project_of(vec![clip(1, a, 0.5, 0.0), second]);

    let (_, frames) = frames_in(&project, 1.5, 2.0);

    assert_eq!(frames.len(), 15);
    assert_eq!(frames[0].1.get_grid()[0][0].ch, 'a');
    assert_eq!(
        sources(&frames[0].1, 0, 0),
        (ColorSource::Rgb(200, 100, 50), ColorSource::Rgb(20, 40, 60))
    );
    assert_eq!(
        sources(&frames[7].1, 0, 0),
        (ColorSource::Rgb(100, 50, 25), ColorSource::Rgb(10, 20, 30))
    );
}

#[test]
fn a_wide_character_of_a_fade_keeps_its_pair_and_ends_as_two_spaces() {
    let a = recording(4, 2, vec![output(0.0, "日x")], 2.0);
    let b = recording(4, 2, vec![output(0.0, "b0")], 1.0);
    let transition = fade_of(0.5, FadeTarget::Background, PreviewTheme::Dracula);
    let project = faded_project(a, transition, b);

    let (_, frames) = frames_in(&project, 1.5, 2.0);

    let middle = &frames[7].1.get_grid()[0];
    assert_eq!(middle[0].ch, '日');
    assert_eq!(middle[1].ch, termstate::WIDE_CONTINUATION);
    assert_eq!(middle[2].ch, 'x');
    let last = &frames.last().unwrap().1.get_grid()[0];
    assert!(last.iter().all(|cell| cell.ch == ' '));
}

// Tests of the join of the clips of a cut (rule 13).

/// A clip of `source` from `in_point` to `out_point`, at `offset`.
fn piece(id: u64, source: &Arc<Recording>, in_point: f64, out_point: f64, offset: f64) -> Clip {
    Clip {
        id: ClipId(id),
        source: Arc::clone(source),
        in_point: Seconds::new(in_point).unwrap(),
        out_point: Seconds::new(out_point).unwrap(),
        timeline_offset: Seconds::new(offset).unwrap(),
        transition: Transition::Cut,
    }
}

/// A source of 8 s with an output event every 2 s.
fn four_events() -> Arc<Recording> {
    Arc::new(recording(
        20,
        5,
        vec![
            output(0.0, "a\r\n"),
            output(2.0, "b\r\n"),
            output(4.0, "c\r\n"),
            output(6.0, "d\r\n"),
        ],
        8.0,
    ))
}

/// The events that the splice of `project` gives.
fn spliced_events(project: &EditProject) -> Vec<Event> {
    super::splice(project).unwrap().unwrap().events
}

/// The number of hard cuts in `events`. A cut into a clip with an in point
/// above 0 holds the repaint after the cut text.
fn count_cuts(events: &[Event]) -> usize {
    events
        .iter()
        .filter(|event| event.data.starts_with(&cut_text(None)))
        .count()
}

#[test]
fn two_pieces_of_one_cut_splice_as_the_clip_before_the_cut() {
    let source = four_events();
    let whole = project_of(vec![piece(1, &source, 0.0, 8.0, 0.0)]);
    let cut = project_of(vec![
        piece(1, &source, 0.0, 4.0, 0.0),
        piece(2, &source, 4.0, 8.0, 4.0),
    ]);

    assert_eq!(spliced_events(&cut), spliced_events(&whole));
    assert_eq!(count_cuts(&spliced_events(&cut)), 0);
}

#[test]
fn a_move_of_the_second_piece_ends_the_join_and_gives_it_a_hard_cut() {
    let source = four_events();
    let project = project_of(vec![
        piece(1, &source, 0.0, 4.0, 0.0),
        piece(2, &source, 4.0, 8.0, 5.0),
    ]);

    let events = spliced_events(&project);

    assert_eq!(count_cuts(&events), 1);
    let cut = events
        .iter()
        .find(|event| event.data.starts_with(&cut_text(None)))
        .unwrap();
    assert_eq!(cut.time, 5.0);
}

#[test]
fn a_move_of_the_second_piece_by_1_ms_ends_the_join() {
    let source = four_events();
    // A drag moves a clip on a grid of 1 ms, so 1 ms is the smallest move.
    for offset in [3.999, 4.001] {
        let project = project_of(vec![
            piece(1, &source, 0.0, 4.0, 0.0),
            piece(2, &source, 4.0, 8.0, offset),
        ]);

        assert_eq!(
            count_cuts(&spliced_events(&project)),
            1,
            "a start at {offset} s"
        );
    }
}

#[test]
fn a_trim_of_the_start_of_the_second_piece_ends_the_join() {
    let source = four_events();
    let project = project_of(vec![
        piece(1, &source, 0.0, 4.0, 0.0),
        piece(2, &source, 5.0, 8.0, 5.0),
    ]);

    assert_eq!(count_cuts(&spliced_events(&project)), 1);
}

#[test]
fn a_second_piece_that_skips_part_of_the_source_is_not_joined() {
    let source = four_events();
    // It starts where the first piece ends on the timeline, but its in point
    // is 1 s after the out point of the first piece.
    let project = project_of(vec![
        piece(1, &source, 0.0, 4.0, 0.0),
        piece(2, &source, 5.0, 8.0, 4.0),
    ]);

    assert_eq!(count_cuts(&spliced_events(&project)), 1);
}

#[test]
fn a_second_piece_with_a_fade_is_not_joined() {
    let source = four_events();
    let mut second = piece(2, &source, 4.0, 8.0, 4.0);
    second.transition = fade_of(1.0, FadeTarget::Black, PreviewTheme::Auto);
    let project = project_of(vec![piece(1, &source, 0.0, 4.0, 0.0), second]);

    assert_eq!(count_cuts(&spliced_events(&project)), 1);
}

#[test]
fn two_clips_of_equal_sources_that_are_not_one_source_are_not_joined() {
    let first_source = four_events();
    let second_source = four_events();
    let project = project_of(vec![
        piece(1, &first_source, 0.0, 4.0, 0.0),
        piece(2, &second_source, 4.0, 8.0, 4.0),
    ]);

    assert_eq!(count_cuts(&spliced_events(&project)), 1);
}

#[test]
fn a_clip_of_another_track_between_the_pieces_does_not_end_the_join() {
    let source = four_events();
    let other = Arc::new(recording(20, 5, vec![output(0.0, "z")], 1.0));
    let mut project = project_of(vec![
        piece(1, &source, 0.0, 4.0, 0.0),
        piece(2, &source, 4.0, 8.0, 4.0),
    ]);
    project.clips.push(piece(3, &other, 0.0, 1.0, 4.0));
    project.timeline.push(TimelineTrack {
        id: TrackId(2),
        clips: vec![ClipId(3)],
    });
    let mut other_first = project.clone();
    other_first.timeline.swap(0, 1);

    // In both orders, the clip of the other track cuts the joined clip at 4 s.
    // It has no in point, so its cut has no repaint. A piece with an in point
    // above 0 would have a cut with a repaint.
    for order in [&project, &other_first] {
        let events = spliced_events(order);
        let cuts: Vec<&Event> = events
            .iter()
            .filter(|event| event.data.starts_with(&cut_text(None)))
            .collect();
        assert_eq!(cuts.len(), 1);
        assert_eq!(cuts[0].data, cut_text(None));
    }
}
